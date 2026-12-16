//! Moving from another program: Thunderbird profiles (accounts, mail, address books, calendars)
//! and Outlook files (see outlook.rs). Their files are only read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

use regex::Regex;
use rusqlite::{Connection, OpenFlags, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::commands::Eng;
use crate::dav;
use crate::db::Db;
use crate::engine::Engine;
use crate::error::{AppError, AppResult};
use crate::ical;
use crate::model::{Account, Addr};
use crate::{outlook, transfer};

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    /// "thunderbird" | "outlook"
    kind: &'static str,
    path: PathBuf,
    name: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct FolderInfo {
    pub id: String,
    pub name: String,
    /// number of messages, -1 when only the size is known
    pub count: i64,
    pub size: u64,
    /// copy of a folder that is still on its server: not proposed by default
    pub remote: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Scan {
    pub accounts: Vec<Account>,
    pub folders: Vec<FolderInfo>,
    pub contacts: i64,
    pub events: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Want {
    pub folders: Vec<String>,
    pub contacts: bool,
    pub events: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Flags {
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub forwarded: bool,
    pub draft: bool,
}

/// One item read from the other program.
pub enum Found {
    Mail { folder: String, raw: Vec<u8>, flags: Flags },
    /// vCard
    Card { book: String, raw: String },
    /// iCalendar object
    Event { cal: String, raw: String },
    /// somebody already written to
    Known(Addr),
}

type Each<'a> = &'a mut dyn FnMut(Found) -> AppResult<()>;
type Tick<'a> = &'a mut dyn FnMut(u64, u64) -> AppResult<()>;

// ---- where they are

fn thunderbird_dirs() -> Vec<PathBuf> {
    // another place, also used by the tests of the whole application
    if let Some(d) = std::env::var_os("ORBIMAIL_THUNDERBIRD_DIR") {
        return vec![d.into()];
    }
    let Some(b) = directories::BaseDirs::new() else { return vec![] };
    if cfg!(windows) {
        return vec![b.config_dir().join("Thunderbird")];
    }
    let h = b.home_dir();
    [".thunderbird", "snap/thunderbird/common/.thunderbird", ".var/app/org.mozilla.Thunderbird/.thunderbird", ".var/app/org.mozilla.thunderbird/.thunderbird", "snap/betterbird/common/.thunderbird"].iter().map(|p| h.join(p)).collect()
}

/// Profiles of profiles.ini that were really used, the last one used first.
fn profiles(dir: &Path) -> Vec<(String, PathBuf)> {
    let ini = std::fs::read_to_string(dir.join("profiles.ini")).unwrap_or_default();
    let mut v: Vec<(std::time::SystemTime, String, PathBuf)> = vec![];
    for block in ini.split('[').filter(|b| b.starts_with("Profile")) {
        let get = |k: &str| block.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim).unwrap_or_default();
        let path = if get("IsRelative") == "0" { PathBuf::from(get("Path")) } else { dir.join(get("Path")) };
        if let Ok(t) = path.join("prefs.js").metadata().and_then(|m| m.modified()) {
            v.push((t, get("Name").into(), path));
        }
    }
    v.sort_by_key(|a| std::cmp::Reverse(a.0));
    v.into_iter().map(|x| (x.1, x.2)).collect()
}

fn sources() -> Vec<Source> {
    let mut out: Vec<Source> = thunderbird_dirs().iter().flat_map(|d| profiles(d)).map(|(name, path)| Source { kind: "thunderbird", path, name: format!("Thunderbird — {name}") }).collect();
    let mut dirs: Vec<PathBuf> = vec![];
    if let Some(d) = directories::UserDirs::new().and_then(|u| u.document_dir().map(Path::to_path_buf)) {
        dirs.extend([d.join("Outlook Files"), d.join("Fichiers Outlook"), d]);
    }
    if let Some(b) = directories::BaseDirs::new().filter(|_| cfg!(windows)) {
        dirs.push(b.data_local_dir().join("Microsoft/Outlook"));
    }
    for f in dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flat_map(|r| r.flatten()).map(|f| f.path()) {
        if f.extension().is_some_and(|e| e.eq_ignore_ascii_case("pst")) {
            out.push(Source { kind: "outlook", name: format!("Outlook — {}", f.file_name().unwrap_or_default().to_string_lossy()), path: f });
        }
    }
    out
}

// ---- Thunderbird: accounts

struct Prefs(HashMap<String, String>);

impl Prefs {
    fn read(profile: &Path) -> Prefs {
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?m)^user_pref\("([^"]+)", (.*)\);\s*$"#).expect("constant"));
        let t = std::fs::read(profile.join("prefs.js")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        Prefs(
            RE.captures_iter(&t)
                .map(|c| {
                    // a string is written as in JSON
                    let v = serde_json::from_str::<String>(&c[2]).unwrap_or_else(|_| c[2].trim_matches('"').to_string());
                    (c[1].to_string(), v)
                })
                .collect(),
        )
    }
    fn get(&self, k: &str) -> String {
        self.0.get(k).cloned().unwrap_or_default()
    }
}

struct Server {
    /// folder of its mail, relative to the profile
    dir: String,
    name: String,
    account: Option<Account>,
}

fn security(v: &str) -> &'static str {
    match v {
        "3" => "tls",
        "1" | "2" => "starttls",
        _ => "none",
    }
}

fn servers(profile: &Path, p: &Prefs) -> Vec<Server> {
    let list = |k: &str| p.get(k).split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect::<Vec<_>>();
    list("mail.accountmanager.accounts")
        .iter()
        .filter_map(|a| {
            let id = p.get(&format!("mail.account.{a}.server"));
            let s = |k: &str| p.get(&format!("mail.server.{id}.{k}"));
            let mut dir = s("directory-rel").replace("[ProfD]", "");
            if dir.is_empty() {
                dir = Path::new(&s("directory")).strip_prefix(profile).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            }
            let kind = s("type");
            let who = list(&format!("mail.account.{a}.identities")).into_iter().next();
            let i = |k: &str| who.as_ref().map(|w| p.get(&format!("mail.identity.{w}.{k}"))).unwrap_or_default();
            let account = (matches!(kind.as_str(), "imap" | "pop3") && i("useremail").contains('@')).then(|| {
                let out = Some(i("smtpServer")).filter(|o| !o.is_empty()).unwrap_or_else(|| p.get("mail.smtp.defaultserver"));
                let o = |k: &str| p.get(&format!("mail.smtpserver.{out}.{k}"));
                let host = Some(s("realhostname")).filter(|h| !h.is_empty()).unwrap_or_else(|| s("hostname"));
                let login = Some(s("realuserName")).filter(|u| !u.is_empty()).unwrap_or_else(|| s("userName"));
                let provider = match host.as_str() {
                    h if h.ends_with("gmail.com") || h.ends_with("googlemail.com") => "google",
                    h if h.ends_with("office365.com") || h.ends_with("outlook.com") => "microsoft",
                    _ => "",
                };
                let (tls, out_tls) = (security(&s("socketType")), security(&o("try_ssl")));
                let port = |v: String, d: u16| v.parse().unwrap_or(d);
                Account {
                    kind: kind.clone(),
                    label: i("useremail"),
                    name: i("fullName"),
                    email: i("useremail"),
                    smtp_login: Some(o("username")).filter(|u| *u != login).unwrap_or_default(),
                    login,
                    auth: if s("authMethod") == "10" && !provider.is_empty() { "oauth" } else { "password" }.into(),
                    provider: provider.into(),
                    in_port: port(s("port"), match (kind.as_str(), tls) { ("imap", "tls") => 993, ("imap", _) => 143, (_, "tls") => 995, _ => 110 }),
                    in_security: tls.into(),
                    in_host: host,
                    smtp_port: port(o("port"), if out_tls == "tls" { 465 } else { 587 }),
                    smtp_security: out_tls.into(),
                    smtp_host: o("hostname"),
                    save_sent: provider.is_empty(),
                    ..serde_json::from_str("{}").unwrap_or_default()
                }
            });
            Some(Server { dir: dir.replace('\\', "/").trim_end_matches('/').to_string(), name: if kind == "none" { String::new() } else { s("name") }, account }).filter(|s| !s.dir.is_empty() || s.account.is_some())
        })
        .collect()
}

// ---- Thunderbird: mail

/// Mail folders under `dir`: mbox files, or folders of files ("maildir"); those inside "X" are
/// in "X.sbd".
fn boxes(profile: &Path, dir: &Path, prefix: &str, remote: bool, out: &mut Vec<FolderInfo>) {
    use std::io::Read;
    let Ok(r) = std::fs::read_dir(dir) else { return };
    let mut l: Vec<PathBuf> = r.flatten().map(|f| f.path()).collect();
    l.sort();
    for f in l {
        let file = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let raw = file.strip_suffix(".sbd").unwrap_or(&file);
        let shown = if remote { utf7_imap::decode_utf7_imap(raw.to_string()) } else { raw.to_string() };
        let name = if prefix.is_empty() { shown } else { format!("{prefix}/{shown}") };
        let size = if f.is_dir() {
            if file.ends_with(".sbd") {
                boxes(profile, &f, &name, remote, out);
                continue;
            }
            let Ok(cur) = std::fs::read_dir(f.join("cur")) else { continue };
            cur.flatten().filter_map(|x| x.metadata().ok()).map(|m| m.len()).sum()
        } else {
            let mut head = [0u8; 5];
            if std::fs::File::open(&f).and_then(|mut x| x.read_exact(&mut head)).is_err() || &head != b"From " {
                continue;
            }
            f.metadata().map(|m| m.len()).unwrap_or(0)
        };
        if size > 0 {
            let id = f.strip_prefix(profile).unwrap_or(&f).to_string_lossy().replace('\\', "/");
            out.push(FolderInfo { id, name, count: -1, size, remote });
        }
    }
}

fn all_boxes(profile: &Path, servers: &[Server]) -> Vec<FolderInfo> {
    let mut out = vec![];
    for (top, remote) in [("Mail", false), ("ImapMail", true)] {
        let mut l: Vec<PathBuf> = std::fs::read_dir(profile.join(top)).map(|r| r.flatten().map(|f| f.path()).filter(|f| f.is_dir()).collect()).unwrap_or_default();
        l.sort();
        for d in l {
            let leaf = d.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let s = servers.iter().find(|s| s.dir == format!("{top}/{leaf}"));
            let name = s.map(|s| if s.name.is_empty() { s.account.as_ref().map(|a| a.email.clone()).unwrap_or_default() } else { s.name.clone() });
            // "Local Folders" is the account they go to: not repeated in their names
            let prefix = name.unwrap_or_else(|| if leaf == "Local Folders" { String::new() } else { leaf });
            boxes(profile, &d, &prefix.replace('/', "-"), remote, &mut out);
        }
    }
    out
}

// ---- Thunderbird: address books and calendars (SQLite)

/// Copy of a database that Thunderbird may hold open.
struct Copy {
    c: Connection,
    _dir: TempDir,
}

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Copy {
    fn open(f: &Path) -> AppResult<Copy> {
        let dir = TempDir(std::env::temp_dir().join(format!("orbimail-import-{}", uuid::Uuid::new_v4())));
        std::fs::create_dir_all(&dir.0)?;
        let to = dir.0.join("base.sqlite");
        std::fs::copy(f, &to)?;
        let wal = PathBuf::from(format!("{}-wal", f.display()));
        if wal.exists() {
            std::fs::copy(wal, dir.0.join("base.sqlite-wal"))?;
        }
        Ok(Copy { c: Connection::open_with_flags(&to, OpenFlags::SQLITE_OPEN_READ_WRITE)?, _dir: dir })
    }

    /// Rows as {column: text}: the columns change with the versions of Thunderbird.
    fn rows(&self, sql: &str) -> Vec<HashMap<String, String>> {
        let go = || -> rusqlite::Result<Vec<HashMap<String, String>>> {
            let mut st = self.c.prepare(sql)?;
            let names: Vec<String> = st.column_names().map(str::to_string).collect();
            let v = st.query_map([], |r| {
                Ok(names
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| {
                        let v = match r.get_ref(i).ok()? {
                            ValueRef::Null => return None,
                            ValueRef::Integer(x) => x.to_string(),
                            ValueRef::Real(x) => x.to_string(),
                            ValueRef::Text(t) | ValueRef::Blob(t) => String::from_utf8_lossy(t).into_owned(),
                        };
                        Some((n.clone(), v))
                    })
                    .collect())
            })?;
            v.collect()
        };
        go().unwrap_or_else(|e| {
            log::info!("import: {sql}: {e}");
            vec![]
        })
    }
}

/// (file, name) of the address books, the collected addresses apart.
fn books(profile: &Path, p: &Prefs) -> Vec<(PathBuf, String)> {
    let mut l: Vec<PathBuf> = std::fs::read_dir(profile).map(|r| r.flatten().map(|f| f.path()).collect()).unwrap_or_default();
    l.retain(|f| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("abook") && n.to_string_lossy().ends_with(".sqlite")));
    l.sort();
    l.into_iter()
        .map(|f| {
            let file = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let key = p.0.iter().find(|(k, v)| k.starts_with("ldap_2.servers.") && k.ends_with(".filename") && **v == file).map(|(k, _)| k.trim_end_matches("filename").to_string());
            let name = key.map(|k| p.get(&format!("{k}description"))).filter(|d| !d.is_empty() && !d.starts_with("chrome://"));
            (f, name.unwrap_or_else(|| "Thunderbird".into()))
        })
        .collect()
}

/// Cards of an address book: card → its properties.
fn cards(c: &Copy) -> Vec<(String, HashMap<String, String>)> {
    let mut out: Vec<(String, HashMap<String, String>)> = vec![];
    for r in c.rows("SELECT card,name,value FROM properties ORDER BY card") {
        let (Some(card), Some(name), Some(value)) = (r.get("card"), r.get("name"), r.get("value")) else { continue };
        if out.last().is_none_or(|l| l.0 != *card) {
            out.push((card.clone(), HashMap::new()));
        }
        if let Some(l) = out.last_mut() {
            l.1.insert(name.clone(), value.clone());
        }
    }
    out
}

fn vcard(id: &str, v: &HashMap<String, String>) -> String {
    if let Some(c) = v.get("_vCard").filter(|c| c.contains("BEGIN:VCARD")) {
        return if c.to_uppercase().contains("\nUID") { c.clone() } else { c.replacen("END:VCARD", &format!("UID:{id}\r\nEND:VCARD"), 1) };
    }
    let g = |k: &str| v.get(k).cloned().unwrap_or_default();
    let list = |l: &[(&str, &str)]| l.iter().map(|(k, t)| ical::Field { kind: (*t).into(), value: g(k) }).filter(|f| !f.value.is_empty()).collect::<Vec<_>>();
    let mut k = ical::Contact {
        uid: id.into(),
        name: g("DisplayName"),
        first: g("FirstName"),
        last: g("LastName"),
        org: g("Company"),
        job: g("JobTitle"),
        emails: list(&[("PrimaryEmail", ""), ("SecondEmail", "")]),
        phones: list(&[("WorkPhone", "work"), ("HomePhone", "home"), ("CellularNumber", "cell"), ("FaxNumber", "fax")]),
        note: g("Notes"),
        url: g("WebPage1"),
        ..Default::default()
    };
    if k.name.is_empty() {
        k.name = Some(format!("{} {}", k.first, k.last).trim().to_string()).filter(|n| !n.is_empty()).or_else(|| k.emails.first().map(|e| e.value.clone())).unwrap_or_default();
    }
    ical::merge_contact("", &k)
}

fn read_books(profile: &Path, p: &Prefs, each: Each) -> AppResult<()> {
    for (file, book) in books(profile, p) {
        let c = Copy::open(&file)?;
        let all = cards(&c);
        for (id, v) in &all {
            let raw = vcard(id, v);
            each(Found::Card { book: book.clone(), raw })?;
        }
        let mail = |id: &String| all.iter().find(|x| x.0 == *id).and_then(|x| x.1.get("PrimaryEmail").cloned());
        let links = c.rows("SELECT list,card FROM list_cards");
        for l in c.rows("SELECT uid,name FROM lists") {
            let (Some(uid), Some(name)) = (l.get("uid"), l.get("name")) else { continue };
            let members = links.iter().filter(|x| x.get("list") == Some(uid)).filter_map(|x| mail(x.get("card")?)).collect();
            let k = ical::Contact { uid: uid.clone(), name: name.clone(), group: true, members, ..Default::default() };
            each(Found::Card { book: book.clone(), raw: ical::merge_contact("", &k) })?;
        }
    }
    let seen = profile.join("history.sqlite");
    if seen.exists() {
        for (_, v) in cards(&Copy::open(&seen)?) {
            if let Some(a) = v.get("PrimaryEmail").filter(|a| a.contains('@')) {
                each(Found::Known(Addr { name: v.get("DisplayName").cloned().unwrap_or_default(), addr: a.clone() }))?;
            }
        }
    }
    Ok(())
}

/// Date of Thunderbird's store (microseconds) as an iCalendar property.
fn stamp(name: &str, at: &str, zone: Option<&String>, allday: bool) -> Option<String> {
    let t = chrono::DateTime::from_timestamp(at.parse::<i64>().ok()?.div_euclid(1_000_000), 0)?;
    let z = zone.map(String::as_str).unwrap_or("UTC");
    Some(if allday {
        format!("{name};VALUE=DATE:{}", t.format("%Y%m%d"))
    } else if let Ok(tz) = z.parse::<chrono_tz::Tz>()
        && tz != chrono_tz::UTC
    {
        format!("{name};TZID={z}:{}", t.with_timezone(&tz).format("%Y%m%dT%H%M%S"))
    } else if z == "floating" {
        format!("{name}:{}", t.format("%Y%m%dT%H%M%S"))
    } else {
        format!("{name}:{}", t.format("%Y%m%dT%H%M%SZ"))
    })
}

/// Events and tasks: (calendar, iCalendar object). A series and its changed dates go together.
fn events(profile: &Path, p: &Prefs) -> AppResult<Vec<(String, String)>> {
    let f = profile.join("calendar-data/local.sqlite");
    if !f.exists() {
        return Ok(vec![]);
    }
    let c = Copy::open(&f)?;
    type Row = HashMap<String, String>;
    let key = |r: &Row, id: &str| [r.get("cal_id"), r.get(id), r.get("recurrence_id")].map(|x| x.cloned().unwrap_or_default());
    let group = |sql: &str| {
        let mut m: HashMap<[String; 3], Vec<Row>> = HashMap::new();
        for r in c.rows(sql) {
            m.entry(key(&r, "item_id")).or_default().push(r);
        }
        m
    };
    let more: Vec<_> = ["cal_recurrence", "cal_attendees", "cal_alarms"].iter().map(|t| group(&format!("SELECT * FROM {t}"))).collect();
    let props = group("SELECT * FROM cal_properties");
    let mut out: Vec<([String; 2], String)> = vec![];
    for (table, comp) in [("cal_events", "VEVENT"), ("cal_todos", "VTODO")] {
        for r in c.rows(&format!("SELECT * FROM {table} ORDER BY cal_id,id,recurrence_id")) {
            // 4: deleted, the server was to be told
            if r.get("offline_journal").is_some_and(|j| j == "4") {
                continue;
            }
            let k = key(&r, "id");
            let g = |n: &str| r.get(n).cloned().unwrap_or_default();
            let todo = comp == "VTODO";
            let allday = !todo && g("flags").parse::<i64>().unwrap_or(0) & 8 != 0;
            let mut l = vec![format!("BEGIN:{comp}"), format!("UID:{}", ical::escape(&k[1])), format!("SUMMARY:{}", ical::escape(&g("title")))];
            let mut date = |name: &str, col: &str, allday: bool| l.extend(r.get(col).and_then(|v| stamp(name, v, r.get(&format!("{col}_tz")), allday)));
            date("DTSTART", if todo { "todo_entry" } else { "event_start" }, allday);
            date(if todo { "DUE" } else { "DTEND" }, if todo { "todo_due" } else { "event_end" }, allday);
            date("RECURRENCE-ID", "recurrence_id", allday);
            date("COMPLETED", "todo_completed", false);
            for (n, col) in [("STATUS", "ical_status"), ("PRIORITY", "priority"), ("PERCENT-COMPLETE", "todo_complete")] {
                if !matches!(g(col).as_str(), "" | "0") {
                    l.push(format!("{n}:{}", g(col)));
                }
            }
            for x in props.get(&k).into_iter().flatten() {
                let (n, v) = (x.get("key").cloned().unwrap_or_default(), x.get("value").cloned().unwrap_or_default());
                match n.as_str() {
                    "LOCATION" | "DESCRIPTION" => l.push(format!("{n}:{}", ical::escape(&v))),
                    "URL" | "CATEGORIES" | "SEQUENCE" => l.push(format!("{n}:{}", v.replace(['\r', '\n'], " "))),
                    _ => {}
                }
            }
            l.extend(more.iter().flat_map(|m| m.get(&k).into_iter().flatten()).filter_map(|x| x.get("icalString")).map(|s| s.trim().to_string()));
            l.push(format!("END:{comp}"));
            let text = l.join("\r\n");
            let id = [k[0].clone(), k[1].clone()];
            match out.last_mut().filter(|o| o.0 == id) {
                Some(o) => o.1 += &format!("\r\n{text}"),
                None => out.push((id, text)),
            }
        }
    }
    Ok(out
        .into_iter()
        .map(|([cal, _], t)| {
            let name = p.get(&format!("calendar.registry.{cal}.name"));
            (if name.is_empty() { "Thunderbird".into() } else { name }, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Orbimail//FR\r\n{t}\r\nEND:VCALENDAR\r\n"))
        })
        .collect())
}

fn thunderbird_scan(profile: &Path) -> AppResult<Scan> {
    if !profile.join("prefs.js").exists() {
        return Err(AppError::Config(tr!("Ce dossier n'est pas un profil Thunderbird (prefs.js absent).", "This folder is not a Thunderbird profile (no prefs.js).")));
    }
    let p = Prefs::read(profile);
    let s = servers(profile, &p);
    let mut contacts = 0;
    for (f, _) in books(profile, &p) {
        contacts += cards(&Copy::open(&f)?).len() as i64;
    }
    Ok(Scan { folders: all_boxes(profile, &s), accounts: s.into_iter().filter_map(|s| s.account).collect(), contacts, events: events(profile, &p)?.len() as i64 })
}

fn thunderbird_read(profile: &Path, want: &Want, each: Each, tick: Tick) -> AppResult<usize> {
    let p = Prefs::read(profile);
    if want.contacts {
        read_books(profile, &p, each)?;
    }
    if want.events {
        for (cal, raw) in events(profile, &p)? {
            each(Found::Event { cal, raw })?;
        }
    }
    let mut l = all_boxes(profile, &servers(profile, &p));
    l.retain(|f| want.folders.contains(&f.id));
    let total: u64 = l.iter().map(|f| f.size).sum();
    let mut done = 0u64;
    for f in &l {
        let path = profile.join(&f.id);
        let start = done;
        let mut one = |raw: &[u8]| {
            tick(done, total)?;
            done += raw.len() as u64;
            match transfer::mozilla(raw) {
                Some(flags) => each(Found::Mail { folder: f.name.clone(), raw: raw.to_vec(), flags }),
                None => Ok(()), // deleted, waiting for the compaction of the folder
            }
        };
        if path.is_dir() {
            for x in std::fs::read_dir(path.join("cur"))?.flatten() {
                one(&std::fs::read(x.path())?)?;
            }
        } else {
            transfer::mbox(std::fs::File::open(&path)?, one)?;
        }
        done = start + f.size;
    }
    Ok(0)
}

// ---- into Orbimail

#[derive(Debug, Default, Serialize)]
pub struct Done {
    mails: usize,
    contacts: usize,
    events: usize,
    /// messages already there
    known: usize,
    /// unreadable items
    lost: usize,
    cancelled: bool,
}

struct Into<'a> {
    db: &'a Db,
    /// first part of the folder names ("" = none)
    top: String,
    folders: HashMap<String, crate::model::Folder>,
    cals: HashMap<(String, bool), i64>,
    done: Done,
}

impl Into<'_> {
    fn folder(&mut self, name: &str) -> AppResult<crate::model::Folder> {
        if let Some(f) = self.folders.get(name) {
            return Ok(f.clone());
        }
        let a = transfer::local_account(self.db)?;
        let mut path = String::new();
        let mut id = 0;
        for part in [self.top.as_str(), name].iter().flat_map(|p| p.split('/')).filter(|p| !p.is_empty()) {
            path = if path.is_empty() { part.into() } else { format!("{path}/{part}") };
            id = self.db.folder_upsert(&a.id, &path, &path, "", "/", true)?;
        }
        let f = self.db.folder(id)?;
        self.folders.insert(name.into(), f.clone());
        Ok(f)
    }

    /// Local calendar or address book of that name, created when missing.
    fn cal(&mut self, name: &str, book: bool) -> AppResult<i64> {
        if let Some(id) = self.cals.get(&(name.to_string(), book)) {
            return Ok(*id);
        }
        let kind = if book { "localbook" } else { "local" };
        let id = match dav::cals(self.db)?.into_iter().find(|c| c.kind == kind && c.name == name) {
            Some(c) => c.id,
            None => dav::cal_save(
                self.db,
                &dav::Cal { kind: kind.into(), name: name.into(), color: if book { "#696b4d" } else { "#3d7ea6" }.into(), comps: if book { "VCARD" } else { "VEVENT,VTODO" }.into(), ..Default::default() },
            )?,
        };
        self.cals.insert((name.into(), book), id);
        Ok(id)
    }

    /// Stores an object; one already imported is replaced.
    fn object(&mut self, cal: i64, raw: &str) -> AppResult<usize> {
        let mut n = 0;
        for mut o in dav::split_file(raw) {
            o.cal_id = cal;
            o.id = self.db.c().query_row("SELECT id FROM objs WHERE cal_id=? AND uid=? AND deleted=0", params![cal, o.uid], |r| r.get(0)).unwrap_or(0);
            dav::obj_put(self.db, &o, false)?;
            n += 1;
        }
        Ok(n)
    }

    fn take(&mut self, f: Found) -> AppResult<()> {
        match f {
            Found::Mail { folder, raw, flags } => {
                let f = self.folder(&folder)?;
                if transfer::add(self.db, &f, &raw, flags)? { self.done.mails += 1 } else { self.done.known += 1 }
            }
            Found::Card { book, raw } => {
                let c = self.cal(&book, true)?;
                self.done.contacts += self.object(c, &raw)?;
            }
            Found::Event { cal, raw } => {
                let c = self.cal(&cal, false)?;
                self.done.events += self.object(c, &raw)?;
            }
            Found::Known(a) => self.db.addr_seen(&a, true)?,
        }
        Ok(())
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

fn run(db: &Db, kind: &str, path: &Path, password: &str, want: &Want, progress: impl Fn(u64, u64)) -> AppResult<Done> {
    let top = if kind == "outlook" { path.file_stem().map(|s| s.to_string_lossy().replace('/', "-")).unwrap_or_default() } else { String::new() };
    let mut to = Into { db, top, folders: HashMap::new(), cals: HashMap::new(), done: Done::default() };
    let mut shown = std::time::Instant::now();
    let mut tick = |done: u64, total: u64| {
        if STOP.load(Ordering::Relaxed) {
            return Err(AppError::Other("stop".into()));
        }
        if done == 0 || shown.elapsed().as_millis() > 200 {
            shown = std::time::Instant::now();
            progress(done, total);
        }
        Ok(())
    };
    let r = if kind == "outlook" { outlook::read(path, password, want, &mut |f| to.take(f), &mut tick) } else { thunderbird_read(path, want, &mut |f| to.take(f), &mut tick) };
    match r {
        Ok(lost) => to.done.lost = lost,
        Err(_) if STOP.load(Ordering::Relaxed) => to.done.cancelled = true,
        Err(e) => return Err(e),
    }
    Ok(to.done)
}

// ---- commands

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> AppResult<T> + Send + 'static) -> AppResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| AppError::Other(e.to_string()))?
}

#[tauri::command]
pub async fn migrate_sources() -> AppResult<Vec<Source>> {
    blocking(|| Ok(sources())).await
}

#[tauri::command]
pub async fn migrate_scan(e: Eng<'_>, kind: String, path: PathBuf, password: String) -> AppResult<Scan> {
    let mine: Vec<String> = e.db.accounts()?.into_iter().map(|a| a.email.to_lowercase()).collect();
    let mut s = blocking(move || if kind == "outlook" { outlook::scan(&path, &password) } else { thunderbird_scan(&path) }).await?;
    s.accounts.retain(|a| !mine.contains(&a.email.to_lowercase()));
    Ok(s)
}

/// Imports what was chosen; "migrate-progress" = { done, total }.
#[tauri::command]
pub async fn migrate_run(e: Eng<'_>, kind: String, path: PathBuf, password: String, want: Want) -> AppResult<Done> {
    STOP.store(false, Ordering::Relaxed);
    let x: Arc<Engine> = e.inner().clone();
    let r = blocking(move || run(&x.db, &kind, &path, &password, &want, |done, total| x.sink.emit("migrate-progress", json!({ "done": done, "total": total })))).await;
    e.changed();
    e.sink.emit("cal-changed", Value::Null);
    r
}

#[tauri::command]
pub async fn migrate_stop() {
    STOP.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// A profile as Thunderbird writes it.
    fn profile(d: &Path) -> PathBuf {
        write(&d.join("profiles.ini"), "[General]\nVersion=2\n\n[Profile1]\nName=vide\nIsRelative=1\nPath=Profiles/vide\n\n[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/x.default\n");
        let p = d.join("Profiles/x.default");
        write(
            &p.join("prefs.js"),
            r#"// Mozilla User Preferences
user_pref("calendar.registry.c1.name", "Maison \"été\"");
user_pref("ldap_2.servers.pab.filename", "abook.sqlite");
user_pref("ldap_2.servers.pab.description", "Mes contacts");
user_pref("mail.accountmanager.accounts", "account1,account2");
user_pref("mail.account.account1.server", "server1");
user_pref("mail.account.account1.identities", "id1");
user_pref("mail.account.account2.server", "server2");
user_pref("mail.identity.id1.fullName", "Marie Durand");
user_pref("mail.identity.id1.smtpServer", "smtp1");
user_pref("mail.identity.id1.useremail", "marie@x.fr");
user_pref("mail.server.server1.directory-rel", "[ProfD]ImapMail/imap.x.fr");
user_pref("mail.server.server1.hostname", "imap.x.fr");
user_pref("mail.server.server1.name", "marie@x.fr");
user_pref("mail.server.server1.port", 993);
user_pref("mail.server.server1.socketType", 3);
user_pref("mail.server.server1.type", "imap");
user_pref("mail.server.server1.userName", "marie");
user_pref("mail.server.server2.directory-rel", "[ProfD]Mail/Local Folders");
user_pref("mail.server.server2.name", "Dossiers locaux");
user_pref("mail.server.server2.type", "none");
user_pref("mail.smtpserver.smtp1.hostname", "smtp.x.fr");
user_pref("mail.smtpserver.smtp1.port", 587);
user_pref("mail.smtpserver.smtp1.try_ssl", 2);
user_pref("mail.smtpserver.smtp1.username", "marie");
"#,
        );
        let msg = |id: &str, status: &str, text: &str| format!("From - x\r\nX-Mozilla-Status: {status}\r\nMessage-ID: <{id}>\r\nFrom: Paul <paul@x.fr>\r\nSubject: {id}\r\nDate: Wed, 16 Dec 2026 10:00:00 +0100\r\n\r\n{text}\r\n\r\n");
        let m = p.join("Mail/Local Folders");
        write(&m.join("Archives"), &(msg("a1", "0001", "un") + &msg("a2", "0009", "supprimé") + &msg("a3", "0006", "trois")));
        write(&m.join("Archives.msf"), "// <!-- <mdb:mork");
        write(&m.join("Archives.sbd/2025"), &msg("b1", "1001", "quatre"));
        write(&m.join("msgFilterRules.dat"), "version=9");
        write(&m.join("Trash"), "");
        write(&p.join("ImapMail/imap.x.fr/Envoy&AOk-s"), &msg("c1", "0001", "cinq"));

        let c = Connection::open(p.join("abook.sqlite")).unwrap();
        c.execute_batch(
            "CREATE TABLE properties(card TEXT, name TEXT, value TEXT); CREATE TABLE lists(uid TEXT, name TEXT, nickName TEXT, description TEXT); CREATE TABLE list_cards(list TEXT, card TEXT);
             INSERT INTO properties VALUES('k1','DisplayName','Zoé'),('k1','PrimaryEmail','zoe@x.fr'),('k1','CellularNumber','06'),
               ('k2','PrimaryEmail','luc@x.fr'),('k2','_vCard','BEGIN:VCARD' || char(13,10) || 'VERSION:4.0' || char(13,10) || 'FN:Luc' || char(13,10) || 'EMAIL:luc@x.fr' || char(13,10) || 'END:VCARD' || char(13,10));
             INSERT INTO lists VALUES('l1','Équipe','',''); INSERT INTO list_cards VALUES('l1','k1'),('l1','k2');",
        )
        .unwrap();
        std::fs::create_dir_all(p.join("calendar-data")).unwrap();
        let c = Connection::open(p.join("calendar-data/local.sqlite")).unwrap();
        c.execute_batch(
            "CREATE TABLE cal_events(cal_id TEXT,id TEXT,title TEXT,flags INTEGER,event_start INTEGER,event_end INTEGER,event_start_tz TEXT,event_end_tz TEXT,recurrence_id INTEGER,recurrence_id_tz TEXT,offline_journal INTEGER);
             CREATE TABLE cal_todos(cal_id TEXT,id TEXT,title TEXT,flags INTEGER,todo_due INTEGER,todo_due_tz TEXT,ical_status TEXT,recurrence_id INTEGER,offline_journal INTEGER);
             CREATE TABLE cal_recurrence(item_id TEXT,cal_id TEXT,recurrence_id INTEGER,icalString TEXT);
             CREATE TABLE cal_properties(item_id TEXT,cal_id TEXT,key TEXT,value BLOB,recurrence_id INTEGER);
             CREATE TABLE cal_alarms(item_id TEXT,cal_id TEXT,recurrence_id INTEGER,icalString TEXT);
             INSERT INTO cal_events VALUES('c1','e1','Réunion',16,1796292000000000,1796295600000000,'Europe/Paris','Europe/Paris',NULL,NULL,NULL),
               ('c1','e1','Réunion déplacée',0,1796904000000000,1796907600000000,'Europe/Paris','Europe/Paris',1796896800000000,'Europe/Paris',NULL),
               ('c1','e2','Congés',8,1796256000000000,1796428800000000,'floating','floating',NULL,NULL,NULL),
               ('c1','e3','Effacé',0,1796256000000000,1796256000000000,'UTC','UTC',NULL,NULL,4);
             INSERT INTO cal_todos VALUES('c1','t1','Payer',0,1796292000000000,'Europe/Paris','NEEDS-ACTION',NULL,NULL);
             INSERT INTO cal_recurrence VALUES('e1','c1',NULL,'RRULE:FREQ=WEEKLY;COUNT=3' || char(13,10));
             INSERT INTO cal_properties VALUES('e1','c1','LOCATION','Salle 1; étage 2',NULL);
             INSERT INTO cal_alarms VALUES('e1','c1',NULL,'BEGIN:VALARM' || char(13,10) || 'ACTION:DISPLAY' || char(13,10) || 'TRIGGER:-PT15M' || char(13,10) || 'END:VALARM');",
        )
        .unwrap();
        p
    }

    #[test]
    fn whole_thunderbird_profile() {
        let d = tempfile::tempdir().unwrap();
        let p = profile(d.path());
        assert_eq!(profiles(d.path()), [("default-release".to_string(), p.clone())]);
        let s = thunderbird_scan(&p).unwrap();
        let a = &s.accounts[0];
        assert_eq!((a.email.as_str(), a.login.as_str(), a.in_host.as_str(), a.in_port, a.in_security.as_str()), ("marie@x.fr", "marie", "imap.x.fr", 993, "tls"));
        assert_eq!((a.smtp_host.as_str(), a.smtp_port, a.smtp_security.as_str(), a.smtp_login.as_str(), a.enabled), ("smtp.x.fr", 587, "starttls", "", true));
        let f: Vec<_> = s.folders.iter().map(|f| (f.name.as_str(), f.remote)).collect();
        assert_eq!(f, [("Dossiers locaux/Archives", false), ("Dossiers locaux/Archives/2025", false), ("marie@x.fr/Envoyés", true)].map(|x| (x.0.strip_prefix("Dossiers locaux/").unwrap_or(x.0), x.1)));
        assert_eq!((s.contacts, s.events), (2, 3));

        let (_keep, db) = crate::db::tests::tmp();
        let want = Want { folders: s.folders.iter().map(|f| f.id.clone()).collect(), contacts: true, events: true };
        let r = run(&db, "thunderbird", &p, "", &want, |_, _| {}).unwrap();
        assert_eq!((r.mails, r.contacts, r.events, r.lost, r.cancelled), (4, 3, 3, 0, false));
        // a second time: nothing is doubled
        let r = run(&db, "thunderbird", &p, "", &want, |_, _| {}).unwrap();
        assert_eq!((r.mails, r.known), (0, 4));
        let folders = db.folders(Some("local")).unwrap();
        let arch = folders.iter().find(|f| f.path == "Archives").unwrap();
        assert_eq!((arch.total, arch.unread), (2, 1));
        assert!(folders.iter().any(|f| f.path == "Archives/2025" && f.name == "Archives/2025" && f.total == 1));
        let a3 = db.by_mid("local", "a3").unwrap().remove(0);
        assert!(a3.flagged && a3.answered && !a3.seen);
        assert!(db.by_mid("local", "b1").unwrap()[0].forwarded);

        let cards = dav::objs(&db, "VCARD").unwrap();
        assert_eq!(cards.len(), 3);
        let team = cards.iter().map(|o| ical::contact(&ical::parse(&o.raw)[0])).find(|k| k.group).unwrap();
        assert_eq!((team.name.as_str(), team.members.len()), ("Équipe", 2));
        assert!(dav::cals(&db).unwrap().iter().any(|c| c.name == "Mes contacts") && dav::cals(&db).unwrap().iter().any(|c| c.name == "Maison \"été\""));
        let ev = dav::objs(&db, "VEVENT").unwrap();
        assert_eq!(ev.len(), 2);
        let e1 = ev.iter().find(|o| o.uid == "e1").unwrap();
        let l = ical::occurrences(&e1.raw, 1_796_000_000, 1_799_000_000);
        assert_eq!(l.iter().map(|o| o.start).collect::<Vec<_>>(), [1_796_292_000, 1_796_904_000, 1_797_501_600]);
        assert_eq!((l[1].title.as_str(), l[0].location.as_str(), l[0].reminders.as_slice()), ("Réunion déplacée", "Salle 1; étage 2", [15].as_slice()));
        let e2 = ical::event(&ical::main_comp(&ev.iter().find(|o| o.uid == "e2").unwrap().raw).unwrap());
        assert!(e2.allday && e2.start == 1_796_256_000 && e2.end == 1_796_428_800);
        assert!(thunderbird_scan(d.path()).is_err());
    }
}
