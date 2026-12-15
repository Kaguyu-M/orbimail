//! Passwords live only in the OS keyring:
//! Windows Credential Manager / Linux Secret Service (GNOME Keyring, KWallet…).
//!
//! On Linux the Secret Service may show its own "unlock the keyring" dialog, or never
//! answer at all (no provider, dialog dismissed): every call is therefore bounded in time
//! so a connection never hangs on it, and the caller falls back to asking the password.

use std::sync::Mutex;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::error::{AppError, AppResult};

const SERVICE: &str = "orbimail";
/// Long enough to type the keyring password in the system dialog.
const TIMEOUT: Duration = Duration::from_secs(90);
/// After a timeout, later calls fail at once for this long instead of waiting again.
const BACKOFF: Duration = Duration::from_secs(300);

static UNRESPONSIVE_SINCE: Mutex<Option<Instant>> = Mutex::new(None);

fn unavailable() -> AppError {
    AppError::Keyring(tr!("le trousseau de mots de passe du système ne répond pas (déverrouillage annulé ?)", "the system password keyring does not answer (unlocking cancelled?)"))
}

/// Runs a keyring operation on its own thread, bounded by [`TIMEOUT`].
fn guarded<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    if let Some(t) = *UNRESPONSIVE_SINCE.lock().unwrap()
        && t.elapsed() < BACKOFF
    {
        return Err(unavailable());
    }
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("keyring".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| AppError::Keyring(e.to_string()))?;
    // waiting may take long (system unlock dialog): let tokio move its other tasks away
    let wait = || rx.recv_timeout(TIMEOUT);
    let multi = tokio::runtime::Handle::try_current()
        .is_ok_and(|h| h.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
    let answer = if multi { tokio::task::block_in_place(wait) } else { wait() };
    match answer {
        Ok(r) => {
            *UNRESPONSIVE_SINCE.lock().unwrap() = None;
            r
        }
        Err(_) => {
            *UNRESPONSIVE_SINCE.lock().unwrap() = Some(Instant::now());
            log::warn!("keyring: no answer after {TIMEOUT:?}");
            Err(unavailable())
        }
    }
}

fn entry(session_id: &str) -> AppResult<keyring::Entry> {
    keyring::Entry::new(SERVICE, session_id).map_err(|e| AppError::Keyring(e.to_string()))
}

/// Windows keeps at most 1280 characters per entry; the refresh tokens of Microsoft are longer.
/// Longer values are cut into several entries, the first one saying how many.
const PART: usize = 1000;
const MARK: &str = "\u{1}parts:";

fn read(id: &str) -> AppResult<Option<String>> {
    match entry(id)?.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(AppError::Keyring(e.to_string())),
    }
}

fn parts(v: &Option<String>) -> usize {
    v.as_deref().and_then(|p| p.strip_prefix(MARK)).and_then(|n| n.parse().ok()).unwrap_or(0)
}

pub fn get_password(session_id: &str) -> AppResult<Option<String>> {
    let id = session_id.to_string();
    guarded(move || {
        let v = read(&id)?;
        let n = parts(&v);
        if n == 0 {
            return Ok(v);
        }
        let mut out = String::new();
        for i in 0..n {
            match read(&format!("{id}~{i}"))? {
                Some(p) => out.push_str(&p),
                None => return Ok(None),
            }
        }
        Ok(Some(out))
    })
}

/// Like [`get_password`], but a keyring failure counts as "no saved password"
/// (the user is then asked for it instead of the connection failing).
pub fn saved_password(session_id: &str) -> Option<String> {
    get_password(session_id).unwrap_or_else(|e| {
        log::warn!("keyring read failed: {e}");
        None
    })
}

pub fn set_password(session_id: &str, password: &str) -> AppResult<()> {
    let (id, pw) = (session_id.to_string(), password.to_string());
    guarded(move || {
        let put = |id: &str, v: &str| entry(id)?.set_password(v).map_err(|e| AppError::Keyring(e.to_string()));
        let chars: Vec<char> = pw.chars().collect();
        if chars.len() <= PART {
            return put(&id, &pw);
        }
        let cut: Vec<String> = chars.chunks(PART).map(|c| c.iter().collect()).collect();
        for (i, c) in cut.iter().enumerate() {
            put(&format!("{id}~{i}"), c)?;
        }
        put(&id, &format!("{MARK}{}", cut.len()))
    })
}

pub fn delete_password(session_id: &str) -> AppResult<()> {
    let id = session_id.to_string();
    guarded(move || {
        let del = |id: &str| match entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(AppError::Keyring(e.to_string())),
        };
        for i in 0..parts(&read(&id)?) {
            del(&format!("{id}~{i}"))?;
        }
        del(&id)
    })
}

#[test]
#[ignore = "writes to the system keyring"]
fn long_secrets() {
    let v = "é1234567".repeat(400);
    set_password("orbimail-test", &v).unwrap();
    assert_eq!(get_password("orbimail-test").unwrap().unwrap(), v);
    delete_password("orbimail-test").unwrap();
    assert!(get_password("orbimail-test").unwrap().is_none() && get_password("orbimail-test~0").unwrap().is_none());
}
