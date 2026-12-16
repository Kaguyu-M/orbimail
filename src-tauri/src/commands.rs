//! Commands of the interface: accounts, folders, messages, writing, libraries.
//! Every one is async: none runs on the window's thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use rusqlite::params;
use serde_json::{Value, json};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use crate::clean::ammonia_escape as esc;
use crate::db::{Db, now};
use crate::engine::{Action, Engine};
use crate::error::{AppError, AppResult};
use crate::model::*;
use crate::{clean, dav, feeds, imap, mime, oauth, pgp, pop3, reader, secrets, smime, spam, transfer, translate};

pub type Eng<'a> = State<'a, Arc<Engine>>;
const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

// ---- start, settings

#[tauri::command]
pub async fn set_lang(lang: String) {
    crate::i18n::set_lang(&lang);
}

#[tauri::command]
pub async fn boot(e: Eng<'_>) -> AppResult<Value> {
    let prefs: Value = e.db.kv("prefs").and_then(|p| serde_json::from_str(&p).ok()).unwrap_or(Value::Null);
    Ok(json!({
        "prefs": prefs,
        "accounts": e.db.accounts()?,
        "statuses": e.statuses(),
        "oauth": oauth::ready(),
        "version": env!("CARGO_PKG_VERSION"),
        "dir": e.db.dir,
        "args": std::env::args().skip(1).collect::<Vec<_>>(),
    }))
}

#[tauri::command]
pub async fn prefs_save(e: Eng<'_>, prefs: Value) -> AppResult<()> {
    e.db.kv_set("prefs", &prefs.to_string())?;
    oauth::load_clients(&e.db);
    Ok(())
}

/// Secrets that are not those of an account: OAuth application secrets.
#[tauri::command]
pub async fn secret_set(id: String, value: String) -> AppResult<()> {
    if !id.starts_with("oauth-secret-") && id != translate::SECRET {
        return Err(AppError::Config(id));
    }
    if value.is_empty() { secrets::delete_password(&id) } else { secrets::set_password(&id, &value) }
}

#[tauri::command]
pub async fn secret_has(id: String) -> bool {
    (id.starts_with("oauth-secret-") || id == translate::SECRET || id.ends_with("#oauth")) && secrets::saved_password(&id).is_some()
}

// ---- accounts

#[tauri::command]
pub async fn account_discover(email: String, password: String) -> AppResult<Account> {
    crate::discover::discover(&email, &password).await
}

/// Tries the incoming then the outgoing server with the password just typed.
async fn check(a: &Account) -> AppResult<()> {
    if a.kind == "pop3" {
        pop3::check(a).await?;
    } else if a.kind == "imap" {
        let mut s = imap::connect(a).await?;
        let _ = s.logout().await;
    }
    if !a.smtp_host.is_empty() {
        Engine::check_smtp(a).await?;
    }
    Ok(())
}

/// Saves an account. `password` / `smtp_password`: None leaves the one of the keyring.
/// With `test`, nothing is kept when the servers refuse.
#[tauri::command]
pub async fn account_save(e: Eng<'_>, mut account: Account, password: Option<String>, smtp_password: Option<String>, test: bool) -> AppResult<Account> {
    let new = account.id.is_empty();
    if new {
        account.id = uuid::Uuid::new_v4().to_string();
    }
    let old = if new { None } else { secrets::saved_password(&account.id) };
    if let Some(p) = password.as_ref().filter(|p| !p.is_empty()) {
        secrets::set_password(&account.id, p)?;
    }
    let smtp_id = format!("{}#smtp", account.id);
    if let Some(p) = smtp_password.as_ref().filter(|p| !p.is_empty()) {
        secrets::set_password(&smtp_id, p)?;
    }
    if test && let Err(x) = check(&account).await {
        match old {
            Some(p) => secrets::set_password(&account.id, &p)?,
            None => {
                secrets::delete_password(&account.id)?;
                secrets::delete_password(&smtp_id)?;
            }
        }
        return Err(x);
    }
    e.db.account_save(&account)?;
    e.restart(&account);
    Ok(account)
}

#[tauri::command]
pub async fn account_delete(e: Eng<'_>, id: String) -> AppResult<()> {
    e.stop(&id);
    e.db.account_delete(&id)?;
    for s in ["", "#smtp", "#oauth"] {
        let _ = secrets::delete_password(&format!("{id}{s}"));
    }
    e.changed();
    Ok(())
}

/// Sign-in with Google or Microsoft in the browser of the system; the account gets its id and,
/// when it has none yet, its address and its servers.
#[tauri::command]
pub async fn account_oauth(app: AppHandle, e: Eng<'_>, mut account: Account) -> AppResult<Account> {
    oauth::load_clients(&e.db);
    if account.id.is_empty() {
        account.id = uuid::Uuid::new_v4().to_string();
    }
    let who = oauth::sign_in(&account.id, &account.provider, &account.email, |u| app.opener().open_url(u, None::<&str>).map_err(|x| AppError::Other(x.to_string()))).await?;
    account.auth = "oauth".into();
    if account.in_host.is_empty() {
        if account.email.is_empty() || !who.email.is_empty() && account.email.eq_ignore_ascii_case(who.login()) {
            account.email = who.email.clone();
        }
        account.login = if who.login().is_empty() { account.email.clone() } else { who.login().into() };
        if account.name.is_empty() {
            account.name = who.name.clone();
        }
        if account.label.is_empty() {
            account.label = account.email.clone();
        }
        crate::discover::signed_in(&mut account);
    }
    if let Err(x) = check(&account).await {
        if e.db.account(&account.id).is_err() {
            let _ = secrets::delete_password(&format!("{}#oauth", account.id));
        }
        return Err(x);
    }
    e.db.account_save(&account)?;
    e.restart(&account);
    Ok(account)
}

#[tauri::command]
pub async fn accounts_order(e: Eng<'_>, ids: Vec<String>) -> AppResult<()> {
    for (i, id) in ids.iter().enumerate() {
        let mut a = e.db.account(id)?;
        a.pos = i as i64;
        e.db.account_save(&a)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn sync_now(e: Eng<'_>, account: Option<String>) -> AppResult<()> {
    for a in e.db.accounts()?.iter().filter(|a| account.as_ref().is_none_or(|x| *x == a.id)) {
        e.wake(&a.id, None, true);
    }
    let x = e.inner().clone();
    tokio::spawn(async move {
        x.sync_dav(account.as_deref()).await;
        if account.is_none() || account.as_deref() == Some(feeds::ACCOUNT) {
            x.sync_feeds().await;
        }
    });
    Ok(())
}

// ---- folders

#[tauri::command]
pub async fn folders_list(app: AppHandle, e: Eng<'_>) -> AppResult<Vec<Folder>> {
    let f = e.db.folders(None)?;
    let unread: i64 = f.iter().filter(|f| f.role == "inbox").map(|f| f.unread).sum();
    crate::set_unread(&app, unread);
    Ok(f)
}

/// The user opened this folder: looked at first.
#[tauri::command]
pub async fn folder_open(e: Eng<'_>, id: i64) -> AppResult<()> {
    let f = e.db.folder(id)?;
    e.wake(&f.account_id, Some(id), false);
    Ok(())
}

#[tauri::command]
pub async fn folder_create(e: Eng<'_>, account: String, parent: Option<i64>, name: String) -> AppResult<()> {
    let a = e.db.account(&account)?;
    let name = name.trim().to_string();
    let p = parent.map(|p| e.db.folder(p)).transpose()?;
    let delim = p.as_ref().map(|p| p.delim.clone()).or(e.db.folders(Some(&account))?.first().map(|f| f.delim.clone())).unwrap_or("/".into());
    if name.is_empty() || name.contains(delim.as_str()) {
        return Err(AppError::Config(tr!("Nom de dossier invalide", "Invalid folder name")));
    }
    if a.kind == "imap" {
        let coded = utf7_imap::encode_utf7_imap(name.clone());
        let path = p.map(|p| format!("{}{delim}{coded}", p.path)).unwrap_or(coded);
        let mut s = imap::connect(&a).await?;
        s.create(&path).await?;
        let _ = s.subscribe(&path).await;
        imap::sync_folders(&mut s, &e.db, &a).await?;
        let _ = s.logout().await;
    } else {
        let path = p.map(|p| format!("{}{delim}{name}", p.path)).unwrap_or(name);
        e.db.folder_upsert(&account, &path, &path, "", &delim, true)?;
    }
    e.changed();
    Ok(())
}

#[tauri::command]
pub async fn folder_rename(e: Eng<'_>, id: i64, name: String) -> AppResult<()> {
    let f = e.db.folder(id)?;
    let a = e.db.account(&f.account_id)?;
    let name = name.trim().to_string();
    if name.is_empty() || name.contains(f.delim.as_str()) || f.role == "inbox" {
        return Err(AppError::Config(tr!("Nom de dossier invalide", "Invalid folder name")));
    }
    let up = |p: &str, n: &str| p.rsplit_once(f.delim.as_str()).map(|(h, _)| format!("{h}{}{n}", f.delim)).unwrap_or(n.to_string());
    let path = if a.kind == "imap" { up(&f.path, &utf7_imap::encode_utf7_imap(name.clone())) } else if a.kind == "rss" { f.path.clone() } else { up(&f.path, &name) };
    if a.kind == "imap" {
        let mut s = imap::connect(&a).await?;
        s.rename(&f.path, &path).await?;
        let _ = s.subscribe(&path).await;
        // the sub-folders follow: their messages are kept here too
        for x in e.db.folders(Some(&a.id))? {
            if let Some(rest) = x.path.strip_prefix(&format!("{}{}", f.path, f.delim)) {
                e.db.c().execute("UPDATE folders SET path=? WHERE id=?", params![format!("{path}{}{rest}", f.delim), x.id])?;
            }
        }
        e.db.c().execute("UPDATE folders SET path=?,name=? WHERE id=?", params![path, up(&f.name, &name), id])?;
        imap::sync_folders(&mut s, &e.db, &a).await?;
        let _ = s.logout().await;
    } else {
        let shown = if a.kind == "rss" { name } else { path.clone() };
        e.db.c().execute("UPDATE folders SET path=?,name=? WHERE id=?", params![path, shown, id])?;
    }
    e.changed();
    Ok(())
}

#[tauri::command]
pub async fn folder_delete(e: Eng<'_>, id: i64) -> AppResult<()> {
    let f = e.db.folder(id)?;
    let a = e.db.account(&f.account_id)?;
    if !f.role.is_empty() {
        return Err(AppError::Config(tr!("Ce dossier est utilisé par le compte : il ne peut pas être supprimé.", "This folder is used by the account: it cannot be deleted.")));
    }
    if a.kind == "rss" {
        feeds::remove(&e.db, id)?;
    } else {
        if a.kind == "imap" {
            let mut s = imap::connect(&a).await?;
            s.delete(&f.path).await?;
            let _ = s.unsubscribe(&f.path).await;
            let _ = s.logout().await;
        }
        e.db.folder_remove(id)?;
    }
    e.changed();
    Ok(())
}

#[tauri::command]
pub async fn folder_fav(e: Eng<'_>, id: i64, fav: bool) -> AppResult<()> {
    e.db.c().execute("UPDATE folders SET fav=? WHERE id=?", params![fav, id])?;
    e.changed();
    Ok(())
}

fn ids_of(db: &Db, folder: i64, unread: bool) -> AppResult<Vec<i64>> {
    let c = db.c();
    let mut st = c.prepare("SELECT id FROM messages WHERE folder_id=? AND (?=0 OR seen=0)")?;
    let v = st.query_map(params![folder, unread], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(v)
}

#[tauri::command]
pub async fn folder_all_read(e: Eng<'_>, id: i64) -> AppResult<()> {
    e.act(&ids_of(&e.db, id, true)?, &Action { kind: "read".into(), ..Default::default() }).await
}

/// Empties the trash or the junk folder (only those).
#[tauri::command]
pub async fn folder_empty(e: Eng<'_>, id: i64) -> AppResult<usize> {
    if !matches!(e.db.folder(id)?.role.as_str(), "trash" | "junk") {
        return Err(AppError::Config(tr!("Seuls la corbeille et les indésirables se vident.", "Only the trash and the junk folder can be emptied.")));
    }
    let ids = ids_of(&e.db, id, false)?;
    e.act(&ids, &Action { kind: "delete".into(), ..Default::default() }).await?;
    Ok(ids.len())
}

// ---- messages

#[tauri::command]
pub async fn msg_list(e: Eng<'_>, query: ListQuery) -> AppResult<ListPage> {
    e.db.list(&query)
}

#[tauri::command]
pub async fn msg_thread(e: Eng<'_>, id: i64) -> AppResult<Vec<MsgRow>> {
    e.db.thread(id)
}

#[tauri::command]
pub async fn msg_read(e: Eng<'_>, id: i64, images: bool) -> AppResult<Reading> {
    e.raw(id).await?;
    let from = e.db.msg(id)?.from.addr.to_lowercase();
    // senders the user trusts: prefs.images_from = ["a@b", "@domain"]
    let trusted = e.db.pref("images") == "always"
        || e.db.pref("images_from").as_array().is_some_and(|l| l.iter().filter_map(Value::as_str).any(|t| from == t.to_lowercase() || t.starts_with('@') && from.ends_with(&t.to_lowercase())));
    reader::read(&e.db, id, images || trusted).await
}

#[tauri::command]
pub async fn msg_source(e: Eng<'_>, id: i64) -> AppResult<String> {
    Ok(String::from_utf8_lossy(&e.raw(id).await?).into_owned())
}

#[tauri::command]
pub async fn msg_act(e: Eng<'_>, ids: Vec<i64>, action: Action) -> AppResult<()> {
    // what the user does with a message teaches the junk filter
    let junk = |id: i64| e.db.folder(id).map(|f| f.role == "junk").unwrap_or(false);
    let gone = matches!(action.kind.as_str(), "move") && e.db.folder(action.folder_id).is_ok_and(|f| f.role == "trash");
    let to_junk = action.kind == "junk" || (action.kind == "move" && junk(action.folder_id));
    for m in e.db.msgs(&ids)? {
        let spam = match action.kind.as_str() {
            "junk" | "move" if to_junk => true,
            "notjunk" | "archive" => false,
            "move" if !gone && junk(m.folder_id) => false,
            _ => break,
        };
        if let Err(x) = spam::learn(&e.db, &m, spam) {
            log::warn!("junk filter: {x}");
        }
    }
    e.act(&ids, &action).await
}

#[tauri::command]
pub async fn spam_state(e: Eng<'_>) -> AppResult<spam::State> {
    spam::state(&e.db)
}
#[tauri::command]
pub async fn spam_learn(e: Eng<'_>) -> AppResult<spam::State> {
    let x = e.inner().clone();
    tokio::task::spawn_blocking(move || spam::learn_from_folders(&x.db)).await.map_err(|x| AppError::Other(x.to_string()))?
}
#[tauri::command]
pub async fn spam_forget(e: Eng<'_>) -> AppResult<()> {
    spam::forget(&e.db)
}

/// Messages present several times in a folder, or in those of an account (folder 0).
#[tauri::command]
pub async fn dupes(e: Eng<'_>, account: String, folder: i64) -> AppResult<Vec<i64>> {
    e.db.dupes(&account, folder)
}

/// Translation of a message into the language of the interface, by the service the user set up.
#[tauri::command]
pub async fn msg_translate(e: Eng<'_>, id: i64, images: bool, to: String) -> AppResult<translate::Translation> {
    let r = reader::read(&e.db, id, images).await?;
    translate::translate(&e.db, &r.html, &to).await
}

#[tauri::command]
pub async fn msg_save(e: Eng<'_>, id: i64, path: PathBuf) -> AppResult<()> {
    Ok(std::fs::write(path, e.raw(id).await?)?)
}

#[tauri::command]
pub async fn rules_run(e: Eng<'_>, folder: i64, rule: Option<String>) -> AppResult<usize> {
    e.run_rules(&ids_of(&e.db, folder, false)?, rule.as_deref()).await
}

#[tauri::command]
pub async fn att_save(e: Eng<'_>, id: i64, idx: Option<usize>, path: PathBuf) -> AppResult<usize> {
    e.raw(id).await?;
    let raw = reader::clear_raw(&e.db, id)?;
    if let Some(i) = idx {
        std::fs::write(path, mime::attachment_data(&raw, i)?.1)?;
        return Ok(1);
    }
    let m = mail_parser::MessageParser::default().parse(&raw).ok_or_else(|| AppError::Other(tr!("message illisible", "unreadable message")))?;
    let mut n = 0;
    for a in mime::attachments(&m).iter().filter(|a| !a.inline) {
        std::fs::write(free(&path, &a.name), mime::attachment_data(&raw, a.idx)?.1)?;
        n += 1;
    }
    Ok(n)
}

/// "file.pdf", "file (2).pdf"…: never overwrites.
fn free(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = name.rsplit_once('.').map(|(s, e)| (s, format!(".{e}"))).unwrap_or((name, String::new()));
    (2..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).fold_first(dir.join(name))
}

trait FirstFree {
    fn fold_first(self, first: PathBuf) -> PathBuf;
}
impl<I: Iterator<Item = PathBuf>> FirstFree for I {
    fn fold_first(mut self, first: PathBuf) -> PathBuf {
        if !first.exists() { first } else { self.find(|p| !p.exists()).unwrap_or(first) }
    }
}

/// Files that run code when opened: only saved, never opened from a message.
fn runs(name: &str) -> bool {
    const BAD: &[&str] = &[
        "exe", "com", "scr", "pif", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "msi", "msp", "msix", "appx", "appinstaller", "lnk", "url",
        "reg", "cpl", "jar", "dll", "scf", "inf", "chm", "hlp", "iso", "img", "vhd", "vhdx", "application", "gadget", "msc", "sh", "desktop", "run", "appimage", "deb", "rpm",
        "xll", "docm", "xlsm", "pptm", "one", "library-ms", "search-ms", "settingcontent-ms", "theme", "website", "rdp", "ade", "adp", "mde", "py", "pyw", "svg", "html", "htm", "xhtml", "shtml", "mht",
    ];
    name.trim_end_matches(['.', ' ']).rsplit('.').next().is_some_and(|e| BAD.contains(&e.to_lowercase().as_str()))
}

#[tauri::command]
pub async fn att_open(app: AppHandle, e: Eng<'_>, id: i64, idx: usize) -> AppResult<()> {
    e.raw(id).await?;
    let (a, data) = mime::attachment_data(&reader::clear_raw(&e.db, id)?, idx)?;
    if runs(&a.name) {
        return Err(AppError::Config(tr!(
            "« {} » peut exécuter du code : enregistrez-le si vous êtes sûr de son origine.",
            "“{}” can run code: save it if you are sure of where it comes from.",
            a.name
        )));
    }
    let dir = std::env::temp_dir().join("orbimail").join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir)?;
    let p = dir.join(&a.name);
    std::fs::write(&p, data)?;
    // "from the Internet": Office then opens it in protected view
    #[cfg(windows)]
    let _ = std::fs::write(format!("{}:Zone.Identifier", p.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
    app.opener().open_path(p.to_string_lossy(), None::<&str>).map_err(|x| AppError::Other(x.to_string()))
}

/// Preview of an image, a PDF or a text (data: address).
#[tauri::command]
pub async fn att_data(e: Eng<'_>, id: i64, idx: usize) -> AppResult<String> {
    e.raw(id).await?;
    let (a, data) = mime::attachment_data(&reader::clear_raw(&e.db, id)?, idx)?;
    if data.len() > 30 << 20 {
        return Err(AppError::Other(tr!("Fichier trop volumineux pour l'aperçu", "File too large for the preview")));
    }
    Ok(format!("data:{};base64,{}", a.mime, B64.encode(data)))
}

/// Attachments of all the messages, newest first.
#[tauri::command]
pub async fn att_list(e: Eng<'_>, search: String, limit: i64) -> AppResult<Vec<Value>> {
    let c = e.db.c();
    let mut st = c.prepare(
        "SELECT a.msg_id,a.idx,a.name,a.mime,a.size,m.subject,m.from_name,m.from_addr,m.date FROM attachments a JOIN messages m ON m.id=a.msg_id
         JOIN folders f ON f.id=m.folder_id WHERE a.inline=0 AND f.role NOT IN ('trash','junk') AND (a.name LIKE ?1 ESCAPE '\\' OR m.subject LIKE ?1 ESCAPE '\\' OR m.from_addr LIKE ?1 ESCAPE '\\' OR m.from_name LIKE ?1 ESCAPE '\\')
         ORDER BY m.date DESC LIMIT ?2",
    )?;
    let v = st
        .query_map(params![crate::search::like(&search), limit.clamp(1, 2000)], |r| {
            Ok(json!({ "msg": r.get::<_, i64>(0)?, "idx": r.get::<_, i64>(1)?, "name": r.get::<_, String>(2)?, "mime": r.get::<_, String>(3)?, "size": r.get::<_, i64>(4)?,
                "subject": r.get::<_, String>(5)?, "from": { "name": r.get::<_, String>(6)?, "addr": r.get::<_, String>(7)? }, "date": r.get::<_, i64>(8)? }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

/// One-click unsubscription (RFC 8058), or the message asking for it. "" when done, else the
/// page to open.
#[tauri::command]
pub async fn unsubscribe(e: Eng<'_>, id: i64) -> AppResult<String> {
    let m = e.db.msg(id)?;
    let raw = e.raw(id).await?;
    let u = mail_parser::MessageParser::default().parse(&raw).as_ref().and_then(mime::unsubscribe).ok_or_else(|| AppError::NotFound(tr!("lien de désabonnement", "unsubscribe link")))?;
    if u.one_click {
        let r = reqwest::Client::new().post(&u.url).header("content-type", "application/x-www-form-urlencoded").body("List-Unsubscribe=One-Click").timeout(std::time::Duration::from_secs(20)).send().await?;
        if r.status().is_success() {
            return Ok(String::new());
        }
    }
    if !u.mailto.is_empty() {
        let x = url::Url::parse(&u.mailto)?;
        let q: std::collections::HashMap<_, _> = x.query_pairs().into_owned().collect();
        let d = Draft {
            account_id: m.account_id,
            to: vec![x.path().to_string()],
            subject: q.get("subject").cloned().unwrap_or_else(|| "unsubscribe".into()),
            html: esc(q.get("body").map(String::as_str).unwrap_or("unsubscribe")),
            plain: true,
            ..Default::default()
        };
        e.queue(&d, 0)?;
        return Ok(String::new());
    }
    Ok(u.url)
}

#[tauri::command]
pub async fn receipt_send(e: Eng<'_>, id: i64) -> AppResult<()> {
    let r = reader::read(&e.db, id, false).await?;
    let a = e.db.account(&r.row.account_id)?;
    let when = chrono::Local::now().format("%d/%m/%Y %H:%M");
    let d = Draft {
        account_id: a.id,
        to: vec![r.receipt_to],
        subject: tr!("Lu : {}", "Read: {}", r.row.subject),
        html: esc(&tr!("Votre message « {} » a été affiché le {when}. Cela ne garantit pas qu'il a été lu ni compris.", "Your message “{}” was displayed on {when}. This does not guarantee that it was read or understood.", r.row.subject)),
        in_reply_to: r.row.mid,
        plain: true,
        ..Default::default()
    };
    e.queue(&d, 0)?;
    Ok(())
}

// ---- writing

/// Address of the account (or alias) the message was sent to, to answer from it.
fn my_address(a: &Account, r: &Reading) -> String {
    let all: Vec<String> = r.row.to.iter().chain(&r.cc).map(|x| x.addr.to_lowercase()).collect();
    a.aliases.iter().find(|al| mime::mailbox(al).is_ok_and(|m| all.contains(&m.email.to_string().to_lowercase()))).cloned().unwrap_or_default()
}

fn prefix(p: &str, s: &str) -> String {
    let l = s.trim().to_lowercase();
    let has = if p == "Re: " { l.starts_with("re:") || l.starts_with("re :") } else { l.starts_with("fwd:") || l.starts_with("fw:") || l.starts_with("tr:") || l.starts_with("tr :") };
    if has { s.to_string() } else { format!("{p}{s}") }
}

/// Draft made from a message. mode: reply | replyall | forward | attach | edit
#[tauri::command]
pub async fn draft_from(e: Eng<'_>, id: i64, mode: String) -> AppResult<Draft> {
    e.raw(id).await?;
    let r = reader::read(&e.db, id, false).await?;
    let raw = reader::clear_raw(&e.db, id)?;
    let a = e.db.account(&r.row.account_id)?;
    let msg = mail_parser::MessageParser::default().parse(&raw).ok_or_else(|| AppError::Other(tr!("message illisible", "unreadable message")))?;
    let refs: Vec<String> = match msg.references() {
        mail_parser::HeaderValue::Text(t) => vec![t.to_string()],
        mail_parser::HeaderValue::TextList(l) => l.iter().map(|t| t.to_string()).collect(),
        _ => vec![],
    };
    let files = |inline: bool| -> AppResult<Vec<DraftFile>> {
        r.attachments
            .iter()
            .filter(|x| inline || !x.inline)
            .map(|x| {
                let (i, d) = mime::attachment_data(&raw, x.idx)?;
                Ok(DraftFile { name: i.name, mime: i.mime, size: d.len(), data: B64.encode(d), cid: String::new() })
            })
            .collect()
    };
    let mut d = Draft { id: uuid::Uuid::new_v4().to_string(), account_id: a.id.clone(), ..Default::default() };
    let list = |v: &[Addr]| v.iter().map(Addr::display).collect::<Vec<_>>();
    if mode == "edit" {
        d.from = if r.row.draft && !r.row.from.addr.eq_ignore_ascii_case(&a.email) { r.row.from.display() } else { String::new() };
        d.to = list(&r.row.to);
        d.cc = list(&r.cc);
        d.bcc = list(&r.bcc);
        d.subject = r.row.subject.clone();
        d.html = r.html.clone();
        d.attachments = files(false)?;
        if r.row.draft {
            d.server_draft = Some(id);
            d.references = refs;
            if let mail_parser::HeaderValue::Text(t) = msg.in_reply_to() {
                d.in_reply_to = t.to_string();
            }
        }
        return Ok(d);
    }
    d.reply_id = Some(id);
    d.references = refs;
    d.references.push(r.row.mid.clone());
    d.from = my_address(&a, &r);
    let when = chrono::DateTime::from_timestamp(r.row.date, 0).map(|t| t.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string()).unwrap_or_default();
    if mode == "forward" || mode == "attach" {
        d.forward = true;
        d.subject = prefix("Fwd: ", &r.row.subject);
        if mode == "attach" {
            d.attachments = vec![DraftFile { name: format!("{}.eml", mime::safe_name(&r.row.subject)), mime: "application/octet-stream".into(), size: raw.len(), data: B64.encode(&raw), cid: String::new() }];
            return Ok(d);
        }
        d.attachments = files(false)?;
        let cc = if r.cc.is_empty() { String::new() } else { format!("<b>Cc :</b> {}<br>", esc(&list(&r.cc).join(", "))) };
        d.html = format!(
            "<p><br></p><div class=\"orbi-quote\"><p>---------- {} ----------<br><b>{} :</b> {}<br><b>Date :</b> {when}<br><b>{} :</b> {}<br><b>{} :</b> {}<br>{cc}</p>{}</div>",
            tr!("Message transféré", "Forwarded message"),
            tr!("De", "From"),
            esc(&r.row.from.display()),
            tr!("Objet", "Subject"),
            esc(&r.row.subject),
            tr!("À", "To"),
            esc(&list(&r.row.to).join(", ")),
            r.html
        );
        return Ok(d);
    }
    d.in_reply_to = r.row.mid.clone();
    d.subject = prefix("Re: ", &r.row.subject);
    let mine = |x: &Addr| x.addr.eq_ignore_ascii_case(&a.email) || a.aliases.iter().any(|al| mime::mailbox(al).is_ok_and(|m| m.email.to_string().eq_ignore_ascii_case(&x.addr)));
    // answering a message I sent: to the same people
    let to: Vec<Addr> = if mine(&r.row.from) { r.row.to.clone() } else if r.reply_to.is_empty() { vec![r.row.from.clone()] } else { r.reply_to.clone() };
    d.to = list(&to);
    if mode == "replyall" {
        let mut seen: Vec<String> = to.iter().map(|x| x.addr.to_lowercase()).collect();
        for x in r.row.to.iter().chain(&r.cc).filter(|x| !mine(x)) {
            if !seen.contains(&x.addr.to_lowercase()) {
                seen.push(x.addr.to_lowercase());
                d.cc.push(x.display());
            }
        }
    }
    d.encrypt = matches!(r.crypto.as_str(), "encrypted" | "both");
    d.smime = d.encrypt && r.smime;
    let head = tr!("Le {when}, {} a écrit :", "On {when}, {} wrote:", esc(&r.row.from.display()));
    d.html = format!("<p><br></p><div class=\"orbi-quote\"><p>{head}</p><blockquote style=\"margin:0 0 0 8px;padding-left:10px;border-left:2px solid #c9bda6\">{}</blockquote></div>", r.html);
    Ok(d)
}

/// Reads files to attach.
#[tauri::command]
pub async fn files_read(paths: Vec<PathBuf>) -> AppResult<Vec<DraftFile>> {
    let mut out = vec![];
    for p in paths {
        let m = std::fs::metadata(&p)?;
        if m.is_dir() {
            continue;
        }
        if m.len() > 50 << 20 {
            return Err(AppError::Other(tr!("{} dépasse 50 Mo : aucun serveur de messagerie ne l'accepterait.", "{} is over 50 MB: no mail server would accept it.", p.display())));
        }
        let data = std::fs::read(&p)?;
        out.push(DraftFile { name: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), mime: mime_of(&p), size: data.len(), data: B64.encode(data), cid: String::new() });
    }
    Ok(out)
}

fn mime_of(p: &Path) -> String {
    match p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default().as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "zip" => "application/zip",
        "ics" => "text/calendar",
        "vcf" => "text/vcard",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
    .into()
}

/// Local copy while writing, kept through a crash.
#[tauri::command]
pub async fn draft_keep(e: Eng<'_>, draft: Draft) -> AppResult<()> {
    e.db.c().execute("INSERT OR REPLACE INTO drafts(id,json,saved_at) VALUES(?,?,?)", params![draft.id, serde_json::to_string(&draft)?, now()])?;
    Ok(())
}

#[tauri::command]
pub async fn drafts_kept(e: Eng<'_>) -> AppResult<Vec<Draft>> {
    let c = e.db.c();
    let mut st = c.prepare("SELECT json FROM drafts ORDER BY saved_at DESC")?;
    let v: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(v.iter().filter_map(|j| serde_json::from_str(j).ok()).collect())
}

/// Ends the local copy; `save`: the message goes to the Drafts folder of the account.
#[tauri::command]
pub async fn draft_close(e: Eng<'_>, draft: Draft, save: bool) -> AppResult<()> {
    if save {
        let a = e.db.account(&draft.account_id)?;
        let f = e.db.folder_role(&a.id, "drafts")?.ok_or_else(|| AppError::NotFound(tr!("dossier des brouillons de {}", "drafts folder of {}", a.label)))?;
        // an address being typed must not prevent the saving
        let mut d = draft.clone();
        for l in [&mut d.to, &mut d.cc, &mut d.bcc] {
            l.retain(|x| mime::mailbox(x).is_ok());
        }
        let (raw, _) = mime::build(&d, &a, true, None)?;
        e.add_raw(&f, &raw, true)?;
    }
    if let Some(old) = draft.server_draft.filter(|_| save)
        && e.db.msg(old).is_ok()
    {
        e.act(&[old], &Action { kind: "delete".into(), ..Default::default() }).await?;
    }
    e.db.c().execute("DELETE FROM drafts WHERE id=?", [&draft.id])?;
    e.changed();
    Ok(())
}

#[tauri::command]
pub async fn send(e: Eng<'_>, draft: Draft) -> AppResult<String> {
    let delay = e.db.pref("undo_seconds").as_i64().unwrap_or(10).clamp(0, 120);
    let g = e.queue(&draft, delay)?;
    e.db.c().execute("DELETE FROM drafts WHERE id=?", [&draft.id])?;
    Ok(g)
}

#[tauri::command]
pub async fn unsend(e: Eng<'_>, group: String) -> AppResult<Option<Draft>> {
    e.unsend(&group)
}

#[tauri::command]
pub async fn outbox_list(e: Eng<'_>) -> AppResult<Vec<OutItem>> {
    e.outbox()
}

#[tauri::command]
pub async fn outbox_now(e: Eng<'_>, id: i64) -> AppResult<()> {
    e.db.c().execute("UPDATE outbox SET state='waiting',tries=0,error='',send_at=? WHERE id=? AND state<>'sending'", params![now(), id])?;
    Ok(())
}

/// Addresses for the completion: contacts and lists first, then the people already written to.
#[tauri::command]
pub async fn addr_complete(e: Eng<'_>, text: String) -> AppResult<Vec<Value>> {
    let q = text.trim().to_lowercase();
    if q.is_empty() {
        return Ok(vec![]);
    }
    let mut out: Vec<Value> = vec![];
    let mut seen = std::collections::HashSet::new();
    for o in dav::objs(&e.db, "VCARD")? {
        let Some(k) = crate::ical::parse(&o.raw).first().map(crate::ical::contact) else { continue };
        if k.group && k.name.to_lowercase().contains(&q) {
            out.push(json!({ "name": k.name, "addr": "", "members": k.members }));
            continue;
        }
        for m in &k.emails {
            if format!("{} {} {}", k.name, k.org, m.value).to_lowercase().contains(&q) && seen.insert(m.value.to_lowercase()) {
                out.push(json!({ "name": k.name, "addr": m.value, "photo": k.photo.len() < 60_000 && !k.photo.is_empty() }));
            }
        }
    }
    let c = e.db.c();
    let mut st = c.prepare("SELECT name,addr FROM seen_addr WHERE addr LIKE ?1 ESCAPE '\\' OR name LIKE ?1 ESCAPE '\\' ORDER BY sent*20+hits DESC,last DESC LIMIT 30")?;
    for r in st.query_map([crate::search::like(&q)], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (name, addr) = r?;
        if seen.insert(addr.clone()) && !addr.contains("no-reply") && !addr.contains("noreply") {
            out.push(json!({ "name": name, "addr": addr }));
        }
    }
    out.truncate(12);
    Ok(out)
}

// ---- tags, libraries

#[tauri::command]
pub async fn tags_list(e: Eng<'_>) -> AppResult<Vec<Value>> {
    Ok(e.db.tags()?.into_iter().map(|(id, name, color, keyword)| json!({ "id": id, "name": name, "color": color, "keyword": keyword })).collect())
}

#[tauri::command]
pub async fn tag_save(e: Eng<'_>, id: i64, name: String, color: String) -> AppResult<()> {
    if id > 0 {
        e.db.c().execute("UPDATE tags SET name=?,color=? WHERE id=?", params![name, color, id])?;
    } else {
        // IMAP keyword: ASCII without special characters
        let k: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let k = format!("orbi_{}_{}", k.to_lowercase(), &uuid::Uuid::new_v4().to_string()[..4]);
        e.db.c().execute("INSERT INTO tags(name,color,keyword) VALUES(?,?,?)", params![name, color, k])?;
    }
    Ok(())
}

#[tauri::command]
pub async fn tag_delete(e: Eng<'_>, id: i64) -> AppResult<()> {
    let c = e.db.c();
    c.execute("DELETE FROM msg_tags WHERE tag_id=?", [id])?;
    c.execute("DELETE FROM tags WHERE id=?", [id])?;
    Ok(())
}

const KINDS: &[&str] = &["signature", "template", "quicktext", "rule", "quickaction", "smart", "chat", "note"];

#[tauri::command]
pub async fn lib_all(e: Eng<'_>) -> AppResult<Value> {
    let mut m = serde_json::Map::new();
    for k in KINDS {
        m.insert((*k).into(), Value::Array(e.db.lib_list(k)?));
    }
    Ok(Value::Object(m))
}

#[tauri::command]
pub async fn lib_save(e: Eng<'_>, kind: String, item: Value) -> AppResult<()> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(AppError::Config(kind));
    }
    e.db.lib_save(&kind, &item)
}

#[tauri::command]
pub async fn lib_delete(e: Eng<'_>, kind: String, id: String) -> AppResult<()> {
    e.db.lib_delete(&kind, &id)
}

#[tauri::command]
pub async fn feed_add(e: Eng<'_>, url: String) -> AppResult<i64> {
    let id = feeds::add(&e.db, &url).await?;
    e.changed();
    Ok(id)
}

// ---- OpenPGP

#[tauri::command]
pub async fn pgp_list(e: Eng<'_>) -> AppResult<Vec<pgp::KeyInfo>> {
    pgp::list(&e.db)
}
#[tauri::command]
pub async fn pgp_generate(e: Eng<'_>, name: String, email: String) -> AppResult<()> {
    let x = e.inner().clone();
    tokio::task::spawn_blocking(move || pgp::generate(&x.db, &name, &email)).await.map_err(|x| AppError::Crypto(x.to_string()))?
}
#[tauri::command]
pub async fn pgp_import(e: Eng<'_>, text: String, pass: String) -> AppResult<usize> {
    pgp::import(&e.db, &text, &pass)
}
#[tauri::command]
pub async fn pgp_export(e: Eng<'_>, fpr: String) -> AppResult<String> {
    pgp::export_public(&e.db, &fpr)
}
#[tauri::command]
pub async fn pgp_delete(e: Eng<'_>, fpr: String) -> AppResult<()> {
    pgp::delete(&e.db, &fpr)
}
/// Recipients without a public key.
#[tauri::command]
pub async fn pgp_missing(e: Eng<'_>, to: Vec<String>) -> AppResult<Vec<String>> {
    Ok(to.into_iter().filter(|t| !mime::mailbox(t).is_ok_and(|m| pgp::has_key(&e.db, m.email.as_ref()))).collect())
}

// ---- S/MIME

#[tauri::command]
pub async fn smime_list(e: Eng<'_>) -> AppResult<Vec<smime::CertInfo>> {
    smime::list(&e.db)
}
#[tauri::command]
pub async fn smime_import(e: Eng<'_>, path: PathBuf, pass: String) -> AppResult<usize> {
    let x = e.inner().clone();
    tokio::task::spawn_blocking(move || smime::import(&x.db, &std::fs::read(path)?, &pass)).await.map_err(|x| AppError::Crypto(x.to_string()))?
}
#[tauri::command]
pub async fn smime_export(e: Eng<'_>, fpr: String, path: PathBuf) -> AppResult<()> {
    Ok(std::fs::write(path, smime::export(&e.db, &fpr)?)?)
}
#[tauri::command]
pub async fn smime_delete(e: Eng<'_>, fpr: String) -> AppResult<()> {
    smime::delete(&e.db, &fpr)
}
/// Recipients without a certificate.
#[tauri::command]
pub async fn smime_missing(e: Eng<'_>, to: Vec<String>) -> AppResult<Vec<String>> {
    Ok(to.into_iter().filter(|t| !mime::mailbox(t).is_ok_and(|m| smime::has_cert(&e.db, m.email.as_ref()))).collect())
}

// ---- files

#[tauri::command]
pub async fn import_files(e: Eng<'_>, paths: Vec<PathBuf>, folder: Option<i64>, cal: Option<i64>) -> AppResult<usize> {
    let x = e.inner().clone();
    let n = tokio::task::spawn_blocking(move || -> AppResult<usize> {
        let mut n = 0;
        for p in &paths {
            n += transfer::import(&x.db, p, folder, cal)?;
        }
        Ok(n)
    })
    .await
    .map_err(|x| AppError::Other(x.to_string()))??;
    e.changed();
    e.sink.emit("cal-changed", Value::Null);
    Ok(n)
}

#[tauri::command]
pub async fn export_file(e: Eng<'_>, what: String, id: i64, path: PathBuf) -> AppResult<usize> {
    transfer::export(&e.db, &what, id, &path)
}

#[tauri::command]
pub async fn backup_now(e: Eng<'_>, path: PathBuf) -> AppResult<()> {
    let x = e.inner().clone();
    tokio::task::spawn_blocking(move || transfer::backup(&x.db, &path)).await.map_err(|x| AppError::Other(x.to_string()))?
}

#[tauri::command]
pub async fn restore(app: AppHandle, e: Eng<'_>, path: PathBuf, key: Option<String>) -> AppResult<()> {
    transfer::prepare_restore(&e.db, &path, key.as_deref())?;
    app.restart()
}

/// HTML written by the user or by a template, without anything active.
#[tauri::command]
pub async fn html_clean(html: String) -> String {
    clean::clean(&html, &Default::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_prefixes() {
        assert!(runs("Facture.pdf.EXE") && runs("a.js ") && runs("x.lnk.") && !runs("Facture.pdf") && !runs("photo"));
        assert_eq!(prefix("Re: ", "RE: Devis"), "RE: Devis");
        assert_eq!(prefix("Fwd: ", "Re: Devis"), "Fwd: Re: Devis");
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.txt"), "1").unwrap();
        assert_eq!(free(d.path(), "a.txt"), d.path().join("a (2).txt"));
        assert_eq!(free(d.path(), "b.txt"), d.path().join("b.txt"));
    }
}
