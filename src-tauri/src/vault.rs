//! Encryption of the local store (SQLCipher: AES-256, every page authenticated). The key is random
//! and lives in the system keyring; the user keeps a copy of it, the "recovery key".
//!
//! SQLCipher asks for its cryptography through a table of functions, filled here with the Rust
//! libraries instead of OpenSSL. `LIBSQLITE3_FLAGS` in `.cargo/config.toml` names [`orbimail_crypto`].

use std::ffi::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::NoPadding};
use hmac::{Hmac, Mac};
use rand::RngCore;
use rusqlite::Connection;
use tauri::{AppHandle, State};
use zeroize::Zeroizing;

use crate::db::Db;
use crate::engine::Engine;
use crate::error::{AppError, AppResult};
use crate::secrets;

// ---- cryptography of SQLCipher

const OK: c_int = 0;
const ERROR: c_int = 1;

type Ctx = *mut c_void;

/// `struct sqlcipher_provider` of SQLCipher 4. A change of its layout would make the tests below
/// fail: they open, change and reopen real stores.
#[repr(C)]
pub struct Provider {
    init: Option<extern "C" fn() -> c_int>,
    shutdown: Option<extern "C" fn()>,
    name: extern "C" fn(Ctx) -> *const c_char,
    add_random: extern "C" fn(Ctx, *const c_void, c_int) -> c_int,
    random: unsafe extern "C" fn(Ctx, *mut u8, c_int) -> c_int,
    hmac: unsafe extern "C" fn(Ctx, c_int, *const u8, c_int, *const u8, c_int, *const u8, c_int, *mut u8) -> c_int,
    kdf: unsafe extern "C" fn(Ctx, c_int, *const u8, c_int, *const u8, c_int, c_int, c_int, *mut u8) -> c_int,
    cipher: unsafe extern "C" fn(Ctx, c_int, *const u8, c_int, *const u8, *const u8, c_int, *mut u8) -> c_int,
    cipher_name: extern "C" fn(Ctx) -> *const c_char,
    key_size: extern "C" fn(Ctx) -> c_int,
    iv_size: extern "C" fn(Ctx) -> c_int,
    block_size: extern "C" fn(Ctx) -> c_int,
    hmac_size: extern "C" fn(Ctx, c_int) -> c_int,
    ctx_init: extern "C" fn(*mut Ctx) -> c_int,
    ctx_free: extern "C" fn(*mut Ctx) -> c_int,
    fips: extern "C" fn(Ctx) -> c_int,
    version: extern "C" fn(Ctx) -> *const c_char,
    next: *mut Provider,
}

/// # Safety
/// `p` points to `n` readable bytes, or `n` is 0.
unsafe fn slice<'a>(p: *const u8, n: c_int) -> Option<&'a [u8]> {
    match usize::try_from(n).ok()? {
        0 => Some(&[]),
        _ if p.is_null() => None,
        n => Some(unsafe { std::slice::from_raw_parts(p, n) }),
    }
}

extern "C" fn name(_: Ctx) -> *const c_char {
    c"rustcrypto".as_ptr()
}
extern "C" fn version(_: Ctx) -> *const c_char {
    c"1".as_ptr()
}
extern "C" fn cipher_name(_: Ctx) -> *const c_char {
    c"aes-256-cbc".as_ptr()
}
extern "C" fn add_random(_: Ctx, _: *const c_void, _: c_int) -> c_int {
    OK // the system's generator needs no help
}
extern "C" fn key_size(_: Ctx) -> c_int {
    32
}
extern "C" fn sixteen(_: Ctx) -> c_int {
    16
}
extern "C" fn hmac_size(_: Ctx, algorithm: c_int) -> c_int {
    if algorithm == 2 { 64 } else { 0 }
}
extern "C" fn ctx(_: *mut Ctx) -> c_int {
    OK
}
extern "C" fn fips(_: Ctx) -> c_int {
    0
}

unsafe extern "C" fn random(_: Ctx, out: *mut u8, n: c_int) -> c_int {
    let Ok(n) = usize::try_from(n) else { return ERROR };
    if out.is_null() {
        return ERROR;
    }
    // SAFETY: SQLCipher gives a buffer of the size it says
    let b = unsafe { std::slice::from_raw_parts_mut(out, n) };
    if rand::rngs::OsRng.try_fill_bytes(b).is_ok() { OK } else { ERROR }
}

/// Only SHA-512, the one SQLCipher 4 uses.
#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn mac(_: Ctx, algorithm: c_int, key: *const u8, key_n: c_int, a: *const u8, a_n: c_int, b: *const u8, b_n: c_int, out: *mut u8) -> c_int {
    // SAFETY: SQLCipher gives buffers of the sizes it says
    let (Some(key), Some(a), Some(b)) = (unsafe { slice(key, key_n) }, unsafe { slice(a, a_n) }, unsafe { slice(b, b_n) }) else { return ERROR };
    if algorithm != 2 || out.is_null() {
        return ERROR;
    }
    let Ok(mut h) = Hmac::<sha2::Sha512>::new_from_slice(key) else { return ERROR };
    h.update(a);
    h.update(b);
    let tag = h.finalize().into_bytes();
    // SAFETY: `out` holds the 64 bytes announced by `hmac_size`
    unsafe { std::ptr::copy_nonoverlapping(tag.as_ptr(), out, tag.len()) };
    OK
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn kdf(_: Ctx, algorithm: c_int, pass: *const u8, pass_n: c_int, salt: *const u8, salt_n: c_int, rounds: c_int, key_n: c_int, key: *mut u8) -> c_int {
    // SAFETY: as above
    let (Some(pass), Some(salt)) = (unsafe { slice(pass, pass_n) }, unsafe { slice(salt, salt_n) }) else { return ERROR };
    let (Ok(rounds @ 1..), Ok(key_n @ 1..)) = (u32::try_from(rounds), usize::try_from(key_n)) else { return ERROR };
    if algorithm != 2 || key.is_null() {
        return ERROR;
    }
    // computed aside: the output may be one of the inputs
    let mut k = Zeroizing::new(vec![0u8; key_n]);
    pbkdf2::pbkdf2_hmac::<sha2::Sha512>(pass, salt, rounds, &mut k);
    // SAFETY: `key` holds `key_n` bytes
    unsafe { std::ptr::copy_nonoverlapping(k.as_ptr(), key, key_n) };
    OK
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn cipher(_: Ctx, mode: c_int, key: *const u8, key_n: c_int, iv: *const u8, input: *const u8, n: c_int, out: *mut u8) -> c_int {
    // SAFETY: as above; the vector always has 16 bytes
    let (Some(key), Some(iv)) = (unsafe { slice(key, key_n) }, unsafe { slice(iv, 16) }) else { return ERROR };
    let Ok(n) = usize::try_from(n) else { return ERROR };
    if key.len() != 32 || n % 16 != 0 || input.is_null() || out.is_null() {
        return ERROR;
    }
    let (k, v) = (Zeroizing::new(<[u8; 32]>::try_from(key).unwrap_or_default()), <[u8; 16]>::try_from(iv).unwrap_or_default());
    // SAFETY: both buffers have `n` bytes; they may be the same one, hence the copy first
    let b = unsafe {
        std::ptr::copy(input, out, n);
        std::slice::from_raw_parts_mut(out, n)
    };
    let done = if mode == 1 {
        cbc::Encryptor::<aes::Aes256>::new((&*k).into(), &v.into()).encrypt_padded_mut::<NoPadding>(b, n).is_ok()
    } else {
        cbc::Decryptor::<aes::Aes256>::new((&*k).into(), &v.into()).decrypt_padded_mut::<NoPadding>(b).is_ok()
    };
    if done { OK } else { ERROR }
}

/// Called by SQLCipher when it starts.
#[unsafe(no_mangle)]
pub extern "C" fn orbimail_crypto(p: Option<&mut std::mem::MaybeUninit<Provider>>) -> c_int {
    let Some(p) = p else { return ERROR };
    p.write(Provider {
        init: None,
        shutdown: None,
        name,
        add_random,
        random,
        hmac: mac,
        kdf,
        cipher,
        cipher_name,
        key_size,
        iv_size: sixteen,
        block_size: sixteen,
        hmac_size,
        ctx_init: ctx,
        ctx_free: ctx,
        fips,
        version,
        next: std::ptr::null_mut(),
    });
    OK
}

// ---- key of the store

/// Beside the store: the name of its key in the keyring. Each data folder has its own.
const NAME: &str = "orbimail.cle";

/// 256 random bits, as 64 hexadecimal digits.
pub type Key = Zeroizing<String>;

pub(crate) fn new_key() -> Key {
    let mut b = Zeroizing::new([0u8; 32]);
    rand::rngs::OsRng.fill_bytes(&mut *b);
    Zeroizing::new(b.iter().map(|x| format!("{x:02X}")).collect())
}

/// As shown to the user: groups of four.
pub fn shown(k: &Key) -> String {
    k.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-")
}

/// What the user typed or pasted, dashes and spaces aside.
pub fn typed(s: &str) -> AppResult<Key> {
    let k: String = s.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_uppercase();
    if k.len() != 64 || !k.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::Config(tr!("Une clé de secours compte 64 chiffres et lettres de A à F.", "A recovery key has 64 digits and letters from A to F.")));
    }
    Ok(Zeroizing::new(k))
}

fn entry(dir: &Path) -> Option<String> {
    let id = std::fs::read_to_string(dir.join(NAME)).ok()?;
    uuid::Uuid::parse_str(id.trim()).ok().map(|u| format!("copie-{u}"))
}

/// Key of the store of this folder, from the keyring.
pub fn stored(dir: &Path) -> AppResult<Option<Key>> {
    let Some(e) = entry(dir) else { return Ok(None) };
    Ok(secrets::get_password(&e)?.map(Zeroizing::new))
}

/// Keeps the key, and makes sure that the keyring gives it back.
pub fn store(dir: &Path, k: &Key) -> AppResult<()> {
    if entry(dir).is_none() {
        std::fs::write(dir.join(NAME), uuid::Uuid::new_v4().to_string())?;
    }
    let e = entry(dir).ok_or_else(|| AppError::Other(NAME.into()))?;
    secrets::set_password(&e, k)?;
    if stored(dir)?.as_deref() != Some(&**k) {
        return Err(AppError::Keyring(tr!("la clé n'a pas pu y être enregistrée", "the key could not be saved in it")));
    }
    Ok(())
}

pub fn forget(dir: &Path) -> AppResult<()> {
    if let Some(e) = entry(dir) {
        secrets::delete_password(&e)?;
        std::fs::remove_file(dir.join(NAME))?;
    }
    Ok(())
}

/// Opens the store of a folder, with its key when it needs one.
pub fn open(dir: &Path) -> AppResult<Db> {
    if !is_encrypted(&dir.join("orbimail.db")) {
        return Db::open(dir);
    }
    let k = stored(dir)?.ok_or_else(|| AppError::Crypto(tr!("la clé de la copie locale n'est plus dans le trousseau", "the key of the local copy is no longer in the keyring")))?;
    Db::open_with(dir, Some(k))
}

/// Encrypts the store and what was kept in clear beside it. Gives the recovery key.
pub fn enable(db: &Db) -> AppResult<String> {
    if let Some(k) = db.key() {
        return Ok(shown(&k));
    }
    let k = new_key();
    store(&db.dir, &k)?;
    if let Err(e) = db.rekey(Some(k.clone())) {
        let _ = forget(&db.dir);
        return Err(e);
    }
    let _ = std::fs::remove_file(db.dir.join("orbimail-avant-restauration.db"));
    // the automatic backups made so far are in clear: a new one takes their place
    let dir = db.dir.join("sauvegardes");
    let old: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|x| x == "zip")).collect();
    if !old.is_empty() {
        crate::transfer::backup(db, &dir.join(chrono::Local::now().format("orbimail-%Y-%m-%d-%H%M%S.zip").to_string()))?;
        for p in old {
            std::fs::remove_file(p)?;
        }
    }
    Ok(shown(&k))
}

pub fn disable(db: &Db) -> AppResult<()> {
    if db.key().is_some() {
        db.rekey(None)?;
        forget(&db.dir)?;
    }
    Ok(())
}

/// A store that is not encrypted starts with the name of its format.
pub fn is_encrypted(file: &Path) -> bool {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open(file).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b != b"SQLite format 3\0"
}

fn pragma(k: &Key) -> Zeroizing<String> {
    Zeroizing::new(format!("\"x'{}'\"", k.as_str()))
}

/// Opens a store, encrypted when there is a key. The key is tried at once.
pub fn connect(file: &Path, key: Option<&Key>) -> AppResult<Connection> {
    let c = Connection::open(file)?;
    if let Some(k) = key {
        c.execute_batch(&Zeroizing::new(format!("PRAGMA key = {};", pragma(k).as_str())))?;
    }
    c.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .map_err(|_| AppError::Crypto(tr!("cette clé n'ouvre pas la copie locale", "this key does not open the local copy")))?;
    Ok(c)
}

/// Copy of a whole open store into a new file, with another key or none, checked before it is
/// given back.
pub fn convert(from: &Connection, to: &Path, key: Option<&Key>) -> AppResult<()> {
    let _ = std::fs::remove_file(to);
    let r = (|| -> AppResult<()> {
        let k = key.map(pragma).unwrap_or_else(|| Zeroizing::new("''".into()));
        let path = to.to_string_lossy().replace('\'', "''");
        from.execute_batch(&Zeroizing::new(format!("ATTACH DATABASE '{path}' AS copie KEY {};", k.as_str())))?;
        let done = (|| -> AppResult<()> {
            from.query_row("SELECT sqlcipher_export('copie')", [], |_| Ok(()))?;
            let v: i64 = from.query_row("PRAGMA main.user_version", [], |r| r.get(0))?;
            from.execute_batch(&format!("PRAGMA copie.user_version = {v};"))?;
            Ok(())
        })();
        from.execute_batch("DETACH DATABASE copie;")?;
        done?;
        let c = connect(to, key)?;
        let ok: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        let count = |c: &Connection| c.query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0));
        if ok != "ok" || count(&c)? != count(from)? {
            return Err(AppError::Crypto(tr!("la copie n'est pas identique, rien n'a été changé", "the copy is not identical, nothing was changed")));
        }
        Ok(())
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(to);
    }
    r
}

// ---- commands

/// Why the store could not be opened at the start, and where it is.
pub struct Locked(pub Mutex<Option<String>>, pub PathBuf);

/// What keeps the store closed, or null. The only command, with the next one, allowed before it opens.
#[tauri::command]
pub async fn vault_locked(l: State<'_, Locked>) -> AppResult<Option<String>> {
    Ok(l.0.lock().unwrap_or_else(|e| e.into_inner()).clone())
}

/// Opens the store with the recovery key, kept in the keyring from now on, or tries the keyring
/// again when there is none. Orbimail restarts.
#[tauri::command]
pub async fn vault_unlock(app: AppHandle, l: State<'_, Locked>, key: Option<String>) -> AppResult<()> {
    if let Some(k) = key {
        let k = typed(&k)?;
        connect(&l.1.join("orbimail.db"), Some(&k))?;
        store(&l.1, &k)?;
    }
    app.restart()
}

#[tauri::command]
pub async fn vault_on(e: State<'_, Arc<Engine>>) -> AppResult<bool> {
    Ok(e.db.key().is_some())
}

/// Recovery key, to write down.
#[tauri::command]
pub async fn vault_key(e: State<'_, Arc<Engine>>) -> AppResult<String> {
    e.db.key().map(|k| shown(&k)).ok_or_else(|| AppError::NotFound(tr!("clé de secours", "recovery key")))
}

#[tauri::command]
pub async fn vault_set(e: State<'_, Arc<Engine>>, on: bool) -> AppResult<String> {
    let x = e.inner().clone();
    let r = tokio::task::spawn_blocking(move || if on { enable(&x.db) } else { disable(&x.db).map(|()| String::new()) }).await;
    r.map_err(|x| AppError::Other(x.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_encrypted_then_back() {
        let d = tempfile::tempdir().unwrap();
        let (a, b, c) = (d.path().join("a.db"), d.path().join("b's.db"), d.path().join("c.db"));
        let k = new_key();
        let x = connect(&a, None).unwrap();
        x.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA user_version=7; CREATE TABLE kv(key TEXT, value TEXT); CREATE TABLE messages(id INTEGER PRIMARY KEY, t TEXT);
             CREATE VIRTUAL TABLE fts USING fts5(body); INSERT INTO messages VALUES(42,'phrase très secrète'); INSERT INTO fts(rowid,body) VALUES(42,'phrase très secrète');",
        )
        .unwrap();
        convert(&x, &b, Some(&k)).unwrap();
        assert!(!is_encrypted(&a) && is_encrypted(&b));
        assert!(!String::from_utf8_lossy(&std::fs::read(&b).unwrap()).contains("secr"));
        assert!(connect(&b, None).is_err() && connect(&b, Some(&new_key())).is_err());
        let y = connect(&b, Some(&typed(&shown(&k).to_lowercase()).unwrap())).unwrap();
        assert_eq!(y.query_row("PRAGMA cipher_provider", [], |r| r.get::<_, String>(0)).unwrap(), "rustcrypto");
        assert_eq!(y.query_row("SELECT rowid FROM fts WHERE fts MATCH 'secrete'", [], |r| r.get::<_, i64>(0)).unwrap(), 42);
        assert_eq!(y.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 7);
        y.execute("INSERT INTO messages VALUES(43,'suite')", []).unwrap();
        assert!(connect(&b, Some(&k)).is_ok());
        // a copy made by SQLite keeps the encryption
        y.execute("VACUUM INTO ?", [d.path().join("v.db").to_string_lossy()]).unwrap();
        assert!(is_encrypted(&d.path().join("v.db")) && connect(&d.path().join("v.db"), Some(&k)).is_ok());
        convert(&y, &c, None).unwrap();
        let z = connect(&c, None).unwrap();
        assert_eq!(z.query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
        drop(y);
        // one changed byte and the page is refused
        let mut raw = std::fs::read(&b).unwrap();
        let at = raw.len() - 2000;
        raw[at] ^= 1;
        std::fs::write(&b, raw).unwrap();
        assert!(connect(&b, Some(&k)).and_then(|c| Ok(c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))?)).map_or(true, |s| s != "ok"));
        assert!(typed("abc").is_err());
    }

    /// In place, then backups read by a store that has another key, or none.
    #[test]
    fn changed_in_place() {
        use crate::transfer::{apply_restore, backup, prepare_restore};
        let (d, db) = crate::db::tests::tmp();
        let (file, zip) = (d.path().join("orbimail.db"), d.path().join("s.zip"));
        db.kv_set("essai", "un").unwrap();
        let k = new_key();
        db.rekey(Some(k.clone())).unwrap();
        db.kv_set("essai", "deux").unwrap();
        assert!(is_encrypted(&file) && db.key() == Some(k.clone()) && !d.path().join("conversion.db").exists());
        backup(&db, &zip).unwrap();

        let (d2, other) = crate::db::tests::tmp();
        assert!(matches!(prepare_restore(&other, &zip, None), Err(AppError::Auth(_))));
        assert!(prepare_restore(&other, &zip, Some(&shown(&new_key()))).is_err() && !d2.path().join("restauration.db").exists());
        for mine in [None, Some(new_key())] {
            other.rekey(mine.clone()).unwrap();
            prepare_restore(&other, &zip, Some(&shown(&k))).unwrap();
            let c = connect(&d2.path().join("restauration.db"), mine.as_ref()).unwrap();
            assert_eq!(c.query_row("SELECT value FROM kv WHERE key='essai'", [], |r| r.get::<_, String>(0)).unwrap(), "deux");
        }
        assert!(std::fs::read_dir(d2.path()).unwrap().flatten().all(|f| !f.file_name().to_string_lossy().contains("part")));

        // the same store: no key to give
        db.kv_set("essai", "trois").unwrap();
        prepare_restore(&db, &zip, None).unwrap();
        drop(db);
        assert!(Db::open(d.path()).is_err() && Db::open_with(d.path(), Some(new_key())).is_err());
        apply_restore(d.path()).unwrap();
        let db = Db::open_with(d.path(), Some(k)).unwrap();
        assert_eq!(db.kv("essai").as_deref(), Some("deux"));
        db.rekey(None).unwrap();
        drop(db);
        assert_eq!(Db::open(d.path()).unwrap().kv("essai").as_deref(), Some("deux"));
    }

    #[test]
    #[ignore = "writes to the system keyring"]
    fn key_in_the_keyring() {
        let (d, db) = crate::db::tests::tmp();
        std::fs::create_dir_all(d.path().join("sauvegardes")).unwrap();
        crate::transfer::backup(&db, &d.path().join("sauvegardes/orbimail-2026-01-01-0000.zip")).unwrap();
        let shown = enable(&db).unwrap();
        let z: Vec<_> = std::fs::read_dir(d.path().join("sauvegardes")).unwrap().flatten().collect();
        assert!(z.len() == 1 && z[0].file_name() != "orbimail-2026-01-01-0000.zip");
        drop(db);
        let db = open(d.path()).unwrap();
        assert_eq!(super::shown(&db.key().unwrap()), shown);
        // key lost, then given back by the user
        forget(d.path()).unwrap();
        drop(db);
        assert!(open(d.path()).is_err());
        store(d.path(), &typed(&shown).unwrap()).unwrap();
        let db = open(d.path()).unwrap();
        disable(&db).unwrap();
        drop(db);
        assert!(stored(d.path()).unwrap().is_none() && open(d.path()).unwrap().key().is_none());
    }

    /// Known answers (RFC 4231, RFC 7914 §11 style, NIST SP 800-38A) through the table itself.
    #[test]
    fn known_answers() {
        let hex = |s: &str| (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect::<Vec<u8>>();
        let nul = std::ptr::null_mut();
        let mut out = [0u8; 64];
        let m = b"what do ya want for nothing?";
        // SAFETY: buffers of the right sizes
        unsafe {
            assert_eq!(mac(nul, 2, b"Jefe".as_ptr(), 4, m.as_ptr(), 8, m[8..].as_ptr(), 20, out.as_mut_ptr()), OK);
        }
        assert_eq!(out[..], hex("164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"));
        let (key, iv) = (hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4"), hex("000102030405060708090a0b0c0d0e0f"));
        let plain = hex("6bc1bee22e409f96e93d7e117393172a");
        let mut x = [0u8; 16];
        unsafe {
            assert_eq!(cipher(nul, 1, key.as_ptr(), 32, iv.as_ptr(), plain.as_ptr(), 16, x.as_mut_ptr()), OK);
            assert_eq!(x[..], hex("f58c4c04d6e5f1ba779eabfb5f7bfbd6"));
            assert_eq!(cipher(nul, 0, key.as_ptr(), 32, iv.as_ptr(), x.as_ptr(), 16, x.as_mut_ptr()), OK);
            assert_eq!(x[..], plain);
            assert_eq!(cipher(nul, 1, key.as_ptr(), 16, iv.as_ptr(), plain.as_ptr(), 16, x.as_mut_ptr()), ERROR);
            assert_eq!(cipher(nul, 1, key.as_ptr(), 32, iv.as_ptr(), plain.as_ptr(), 15, x.as_mut_ptr()), ERROR);
        }
    }
}
