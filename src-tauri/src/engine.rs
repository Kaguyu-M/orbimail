//! The engine: one worker per account (waiting operations, synchronisation, IDLE), a clock
//! for what happens at a given time (delayed sending, snooze, follow-ups, reminders), rules.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::params;
use rusqlite::types::Value as Sql;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::dav;
use crate::db::{Db, now};
use crate::error::{AppError, AppResult};
use crate::model::*;
use crate::{feeds, ical, imap, mime, net, pgp, pop3, smime};

/// Events sent to the interface, and system notifications.
pub trait Sink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
    fn notify(&self, title: &str, body: &str);
}

struct Worker {
    wake: Arc<Notify>,
    /// folders to synchronise first (opened by the user)
    wanted: Arc<Mutex<Vec<i64>>>,
    full: Arc<AtomicBool>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.tasks.iter().for_each(JoinHandle::abort);
    }
}

pub struct Engine {
    pub db: Arc<Db>,
    pub sink: Arc<dyn Sink>,
    workers: Mutex<HashMap<String, Worker>>,
    /// sessions that fetch the messages opened by the user
    readers: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Option<imap::Session>>>>>,
    status: Mutex<HashMap<String, Value>>,
    /// one sending pass at a time: a message never leaves twice
    sending: tokio::sync::Mutex<()>,
    dav_lock: tokio::sync::Mutex<()>,
}

/// What can be done to messages: menu, shortcuts, quick actions and rules.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Action {
    /// read unread star unstar pin unpin mute unmute archive trash junk notjunk move copy
    /// delete tag untag snooze unsnooze note watch forward notify
    pub kind: String,
    pub folder_id: i64,
    pub tag: i64,
    /// snooze / watch: unix time; or minutes from now when `relative`
    pub until: i64,
    pub relative: bool,
    /// note text, address to forward to
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cond {
    /// from to subject body any size attachment newsletter account
    pub field: String,
    /// contains notcontains is starts ends regex
    pub op: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// every condition (true) or one of them
    pub all: bool,
    pub conds: Vec<Cond>,
    pub actions: Vec<Action>,
    /// following rules are not applied
    pub stop: bool,
    pub account_id: String,
}

fn holds(c: &Cond, m: &MsgRow, body: &str) -> bool {
    let list = |v: &[Addr]| v.iter().map(Addr::display).collect::<Vec<_>>().join(", ");
    let val = c.value.trim();
    let hay = match c.field.as_str() {
        "from" => m.from.display(),
        "to" => list(&m.to),
        "subject" => m.subject.clone(),
        "body" => body.to_string(),
        "any" => format!("{} {} {} {}", m.from.display(), list(&m.to), m.subject, body),
        "attachment" => return m.has_attach == (val != "no"),
        "newsletter" => return m.newsletter == (val != "no"),
        "size" => return val.parse::<i64>().is_ok_and(|k| if c.op == "less" { m.size < k * 1024 } else { m.size > k * 1024 }),
        _ => return false,
    }
    .to_lowercase();
    let v = val.to_lowercase();
    if v.is_empty() {
        return false; // an unfinished condition never catches everything
    }
    match c.op.as_str() {
        "notcontains" => !hay.contains(&v),
        "is" => hay == v || m.from.addr.to_lowercase() == v && c.field == "from",
        "starts" => hay.starts_with(&v),
        "ends" => hay.ends_with(&v) || c.field == "from" && m.from.addr.to_lowercase().ends_with(&v),
        "regex" => regex::RegexBuilder::new(val).case_insensitive(true).size_limit(1 << 20).build().is_ok_and(|r| r.is_match(&hay)),
        _ => hay.contains(&v),
    }
}

pub fn matches(r: &Rule, m: &MsgRow, body: &str) -> bool {
    if r.conds.is_empty() || !r.account_id.is_empty() && r.account_id != m.account_id {
        return false;
    }
    if r.all { r.conds.iter().all(|c| holds(c, m, body)) } else { r.conds.iter().any(|c| holds(c, m, body)) }
}

impl Engine {
    pub fn new(db: Arc<Db>, sink: Arc<dyn Sink>) -> Arc<Engine> {
        crate::oauth::load_clients(&db);
        Arc::new(Engine {
            db,
            sink,
            workers: Default::default(),
            readers: Default::default(),
            status: Default::default(),
            sending: Default::default(),
            dav_lock: Default::default(),
        })
    }

    pub fn start(self: &Arc<Self>) -> AppResult<()> {
        // cut during a sending: nobody knows whether it left, the user decides
        self.db.c().execute(
            "UPDATE outbox SET state='error',error=? WHERE state='sending'",
            [tr!("Envoi interrompu : vérifiez le dossier Envoyés avant de renvoyer.", "Sending interrupted: check the Sent folder before sending again.")],
        )?;
        self.db.c().execute("DELETE FROM kv WHERE key LIKE 'mass-%' AND substr(key,6) NOT IN (SELECT grp FROM outbox)", [])?;
        for a in self.db.accounts()? {
            self.restart(&a);
        }
        let e = self.clone();
        tokio::spawn(async move {
            let mut last_dav = 0;
            let mut last_feeds = 0;
            loop {
                if let Err(x) = e.tick().await {
                    log::warn!("clock: {x}");
                }
                if now() - last_dav > 600 {
                    last_dav = now();
                    let e = e.clone();
                    tokio::spawn(async move { e.sync_dav(None).await });
                }
                if now() - last_feeds > 1800 {
                    last_feeds = now();
                    let e = e.clone();
                    tokio::spawn(async move { e.sync_feeds().await });
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
        Ok(())
    }

    pub fn changed(&self) {
        self.sink.emit("mail-changed", Value::Null);
    }

    fn set_status(&self, acc: &str, state: &str, text: &str) {
        let v = json!({ "account": acc, "state": state, "text": text, "at": now() });
        let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if s.get(acc).is_none_or(|o| o["state"] != v["state"] || o["text"] != v["text"]) {
            self.sink.emit("sync-status", v.clone());
        }
        s.insert(acc.into(), v);
    }

    pub fn statuses(&self) -> Vec<Value> {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }

    /// (Re)starts the worker of an account after a change of its settings.
    pub fn restart(self: &Arc<Self>, a: &Account) {
        self.stop(&a.id);
        if !a.enabled {
            self.set_status(&a.id, "off", "");
            return;
        }
        if a.kind != "imap" && a.kind != "pop3" {
            let _ = pop3::local_folders(&self.db, a);
            self.set_status(&a.id, "ok", "");
            return;
        }
        let (wake, wanted, full) = (Arc::new(Notify::new()), Arc::new(Mutex::new(vec![])), Arc::new(AtomicBool::new(true)));
        let mut tasks = vec![];
        {
            let (e, a, wake, wanted, full) = (self.clone(), a.clone(), wake.clone(), wanted.clone(), full.clone());
            tasks.push(tokio::spawn(async move { e.work(a, wake, wanted, full).await }));
        }
        if a.kind == "imap" {
            let (e, a, wake, wanted) = (self.clone(), a.clone(), wake.clone(), wanted.clone());
            tasks.push(tokio::spawn(async move { e.watch_inbox(a, wake, wanted).await }));
        }
        self.workers.lock().unwrap_or_else(|e| e.into_inner()).insert(a.id.clone(), Worker { wake, wanted, full, tasks });
    }

    pub fn stop(&self, acc: &str) {
        self.workers.lock().unwrap_or_else(|e| e.into_inner()).remove(acc);
        self.readers.lock().unwrap_or_else(|e| e.into_inner()).remove(acc);
        self.status.lock().unwrap_or_else(|e| e.into_inner()).remove(acc);
    }

    /// Wakes a worker: operations to run, a folder to look at (None: everything when `full`).
    pub fn wake(&self, acc: &str, folder: Option<i64>, full: bool) {
        if let Some(w) = self.workers.lock().unwrap_or_else(|e| e.into_inner()).get(acc) {
            if let Some(f) = folder {
                w.wanted.lock().unwrap_or_else(|e| e.into_inner()).push(f);
            }
            if full {
                w.full.store(true, Ordering::Relaxed);
            }
            w.wake.notify_one();
        }
    }

    async fn work(self: Arc<Self>, a: Account, wake: Arc<Notify>, wanted: Arc<Mutex<Vec<i64>>>, full: Arc<AtomicBool>) {
        let mut session: Option<imap::Session> = None;
        let mut fails = 0u32;
        let mut first = true;
        loop {
            let everything = full.swap(false, Ordering::Relaxed);
            let folders: Vec<i64> = std::mem::take(&mut *wanted.lock().unwrap_or_else(|e| e.into_inner()));
            let reused = session.is_some();
            let r = if a.kind == "pop3" { self.pop(&a, everything).await } else { self.cycle(&a, &mut session, everything, &folders, first).await };
            let wait = match r {
                Ok(()) => {
                    fails = 0;
                    first = false;
                    self.set_status(&a.id, "ok", "");
                    Duration::from_secs(u64::from(a.poll_minutes.max(1)) * 60)
                }
                Err(e) => {
                    log::info!("{}: {e}", a.id);
                    session = None;
                    // what was asked is asked again
                    if everything {
                        full.store(true, Ordering::Relaxed);
                    }
                    wanted.lock().unwrap_or_else(|e| e.into_inner()).extend(folders);
                    // a connection the server closed while it was idle: again, at once
                    if reused && fails == 0 {
                        fails = 1;
                        continue;
                    }
                    let state = if e.kind() == "auth" { "auth" } else { "error" };
                    self.set_status(&a.id, state, &e.to_string());
                    fails += 1;
                    Duration::from_secs(if state == "auth" { 900 } else { (15u64 << fails.min(5)).min(300) })
                }
            };
            if tokio::time::timeout(wait, wake.notified()).await.is_err() {
                full.store(true, Ordering::Relaxed);
            }
        }
    }

    async fn pop(&self, a: &Account, everything: bool) -> AppResult<()> {
        if everything {
            self.set_status(&a.id, "sync", "");
            let new = pop3::sync(&self.db, a).await?;
            self.arrived(a, &new).await?;
            self.changed();
        }
        Ok(())
    }

    /// Runs the waiting operations. A refused one is dropped after a few tries so that it does
    /// not block the others for ever.
    async fn run_ops(&self, a: &Account, s: &mut imap::Session) -> AppResult<bool> {
        let mut any = false;
        while let Some((id, op, data, tries)) = self.db.op_next(&a.id, 0)? {
            log::debug!("{}: {op}", a.label);
            match imap::run_op(s, &op, data.as_deref()).await {
                Ok(()) => self.db.op_done(id)?,
                Err(e) if tries >= 2 => {
                    log::warn!("{}: operation dropped: {op} {e}", a.id);
                    self.db.op_done(id)?;
                    self.sink.emit("toast", json!({ "error": true, "text": tr!("{} : une action n'a pas été acceptée par le serveur ({e})", "{}: an action was not accepted by the server ({e})", a.label) }));
                    return Err(e);
                }
                Err(e) => {
                    self.db.op_failed(id, &e.to_string())?;
                    return Err(e);
                }
            }
            any = true;
        }
        Ok(any)
    }

    async fn cycle(&self, a: &Account, session: &mut Option<imap::Session>, everything: bool, wanted: &[i64], first: bool) -> AppResult<()> {
        if session.is_none() {
            self.set_status(&a.id, "connect", "");
            *session = Some(imap::connect(a).await?);
        }
        let s = session.as_mut().ok_or_else(|| AppError::Net("session".into()))?;
        self.run_ops(a, s).await?;
        if everything {
            self.set_status(&a.id, "sync", "");
            imap::sync_folders(s, &self.db, a).await?;
        }
        let all: Vec<Folder> = self.db.folders(Some(&a.id))?.into_iter().filter(|f| f.selectable).collect();
        let mut todo: Vec<&Folder> = vec![];
        for id in wanted {
            if let Some(f) = all.iter().find(|f| f.id == *id)
                && !todo.iter().any(|t| t.id == f.id)
            {
                todo.push(f);
            }
        }
        if everything {
            // "All mail" of Gmail would store every message twice
            todo.extend(all.iter().filter(|f| !wanted.contains(&f.id) && !matches!(f.role.as_str(), "all" | "starred")));
        }
        for f in &todo {
            log::debug!("{}: sync {}", a.label, f.path);
            let progress = |done: usize, total: usize| {
                if total > 200 {
                    self.set_status(&a.id, "sync", &format!("{} {done}/{total}", f.name));
                }
                self.changed();
            };
            let r = match imap::sync_folder(s, &self.db, a, f, first, &progress).await {
                Ok(r) => r,
                // a folder that cannot be opened does not stop the others
                Err(AppError::Net(m)) if m.to_lowercase().contains("no response") => {
                    log::info!("{}/{}: {m}", a.id, f.path);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if f.role == "inbox" && !r.new.is_empty() {
                let miss: Vec<(i64, i64)> = r.new.iter().take(50).filter_map(|i| self.db.msg(*i).ok()).filter(|m| m.size < 5 << 20).map(|m| (m.id, m.uid)).collect();
                if !miss.is_empty() {
                    imap::fetch_bodies(s, &self.db, &miss).await?;
                }
                self.arrived(a, &r.new).await?;
                self.run_ops(a, s).await?;
            }
            if r.changed {
                self.changed();
            }
            if self.run_ops(a, s).await? {
                self.changed();
            }
        }
        // bodies for the offline use and the search
        let since = if a.offline_days == 0 { 0 } else { now() - i64::from(a.offline_days) * 86400 };
        for f in &todo {
            loop {
                let list = self.db.missing_bodies(f.id, since, 3 << 20, 20)?;
                if list.is_empty() {
                    break;
                }
                s.select(&f.path).await?;
                if imap::fetch_bodies(s, &self.db, &list).await? == 0 {
                    break; // the server does not give them: not for ever
                }
                self.changed();
                self.run_ops(a, s).await?;
            }
        }
        Ok(())
    }

    async fn watch_inbox(self: Arc<Self>, a: Account, wake: Arc<Notify>, wanted: Arc<Mutex<Vec<i64>>>) {
        let mut seen = None;
        loop {
            // the first synchronisation creates the INBOX and checks the password
            tokio::time::sleep(Duration::from_secs(20)).await;
            let Ok(Some(inbox)) = self.db.folder_role(&a.id, "inbox") else { continue };
            let r: AppResult<()> = async {
                let mut s = imap::connect(&a).await?;
                if !s.capabilities().await?.has_str("IDLE") {
                    tokio::time::sleep(Duration::from_secs(3600)).await;
                }
                loop {
                    let (back, news) = imap::idle(s, &mut seen).await?;
                    s = back;
                    if news {
                        wanted.lock().unwrap_or_else(|e| e.into_inner()).push(inbox.id);
                        wake.notify_one();
                    }
                }
            }
            .await;
            if let Err(e) = r {
                log::debug!("idle {}: {e}", a.id);
                tokio::time::sleep(Duration::from_secs(if e.kind() == "auth" { 900 } else { 60 })).await;
            }
        }
    }

    // ---- arrival: rules, follow-ups, notifications

    async fn arrived(&self, a: &Account, ids: &[i64]) -> AppResult<()> {
        let rules: Vec<Rule> = self.db.lib_list("rule")?.into_iter().filter_map(|v| serde_json::from_value(v).ok()).filter(|r: &Rule| r.enabled).collect();
        let filter = self.db.pref("spam_filter").as_bool().unwrap_or(false);
        let mut show = vec![];
        for id in ids {
            let Ok(m) = self.db.msg(*id) else { continue };
            self.db.addr_seen(&m.from, false)?;
            // an answer ends the follow-up
            if !m.from.addr.eq_ignore_ascii_case(&a.email) {
                for t in self.db.thread(*id)? {
                    if t.watch_until > 0 {
                        self.db.set_meta(&t, "watch_until", Sql::Integer(0))?;
                    }
                }
            }
            if self.db.thread(*id)?.iter().any(|t| t.muted) {
                self.act(&[*id], &Action { kind: "read".into(), ..Default::default() }).await?;
                continue;
            }
            let quiet = self.apply_rules(&rules, &m).await?;
            if quiet {
                continue;
            }
            if filter && crate::spam::unwanted(&self.db, &m).unwrap_or(false) {
                match self.act(&[*id], &Action { kind: "junk".into(), ..Default::default() }).await {
                    Ok(()) => continue,
                    Err(e) => log::warn!("junk filter: {e}"),
                }
            }
            show.push(*id);
        }
        let show: Vec<MsgRow> = show.iter().filter_map(|i| self.db.msg(*i).ok()).filter(|m| !m.seen).collect();
        if !show.is_empty() {
            self.sink.emit("new-mail", json!({ "account": a.id, "count": show.len() }));
            if a.notify && !self.quiet_hours(&a.profile) {
                if show.len() > 3 {
                    self.sink.notify(&a.label, &tr!("{} nouveaux messages", "{} new messages", show.len()));
                } else {
                    for m in &show {
                        self.sink.notify(if m.from.name.is_empty() { &m.from.addr } else { &m.from.name }, &m.subject);
                    }
                }
            }
        }
        Ok(())
    }

    /// True when a rule put the message away (moved, read, deleted): no notification.
    async fn apply_rules(&self, rules: &[Rule], m: &MsgRow) -> AppResult<bool> {
        let mut quiet = false;
        if rules.is_empty() {
            return Ok(false);
        }
        let body: String = self.db.c().query_row("SELECT text_body FROM messages WHERE id=?", [m.id], |r| r.get(0)).unwrap_or_default();
        for r in rules.iter().filter(|r| matches(r, m, &body)) {
            for x in &r.actions {
                if x.kind == "notify" {
                    self.sink.notify(&r.name, &format!("{} — {}", m.from.display(), m.subject));
                    continue;
                }
                quiet |= matches!(x.kind.as_str(), "move" | "archive" | "trash" | "junk" | "delete" | "read" | "snooze");
                if let Err(e) = self.act(&[m.id], x).await {
                    log::warn!("rule {}: {e}", r.name);
                }
            }
            if r.stop {
                break;
            }
        }
        Ok(quiet)
    }

    /// Applies the rules to messages already there; gives how many were concerned.
    pub async fn run_rules(&self, ids: &[i64], only: Option<&str>) -> AppResult<usize> {
        let rules: Vec<Rule> =
            self.db.lib_list("rule")?.into_iter().filter_map(|v| serde_json::from_value(v).ok()).filter(|r: &Rule| only.map_or(r.enabled, |o| o == r.id)).collect();
        let mut n = 0;
        for id in ids {
            let m = self.db.msg(*id)?;
            let body: String = self.db.c().query_row("SELECT text_body FROM messages WHERE id=?", [id], |r| r.get(0)).unwrap_or_default();
            if rules.iter().any(|r| matches(r, &m, &body)) {
                n += 1;
                self.apply_rules(&rules, &m).await?;
            }
        }
        self.changed();
        Ok(n)
    }

    /// "Do not disturb" of a profile: prefs.quiet = { pro: { on, from: "18:00", to: "08:00", weekend } }
    fn quiet_hours(&self, profile: &str) -> bool {
        use chrono::{Datelike, Timelike};
        let q = self.db.pref("quiet")[profile].clone();
        if !q["on"].as_bool().unwrap_or(false) {
            return false;
        }
        let t = chrono::Local::now();
        if q["weekend"].as_bool().unwrap_or(false) && t.weekday().number_from_monday() > 5 {
            return true;
        }
        let min = |k: &str| q[k].as_str().and_then(|s| s.split_once(':')).and_then(|(h, m)| Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?));
        let n = t.hour() * 60 + t.minute();
        match (min("from"), min("to")) {
            (Some(a), Some(b)) if a <= b => n >= a && n < b,
            (Some(a), Some(b)) => n >= a || n < b,
            _ => false,
        }
    }

    // ---- actions

    fn remote(&self, acc: &str) -> bool {
        self.db.account(acc).is_ok_and(|a| a.kind == "imap")
    }

    /// Queues an operation, one per source folder.
    fn op(&self, rows: &[MsgRow], extra: Value) -> AppResult<()> {
        let mut by: HashMap<(String, i64), Vec<&MsgRow>> = HashMap::new();
        for m in rows {
            by.entry((m.account_id.clone(), m.folder_id)).or_default().push(m);
        }
        for ((acc, folder), list) in by {
            if !self.remote(&acc) {
                continue;
            }
            let mut o = extra.clone();
            o["folder"] = json!(self.db.folder(folder)?.path);
            o["uids"] = json!(list.iter().map(|m| m.uid).collect::<Vec<_>>());
            o["mids"] = json!(list.iter().map(|m| m.mid.clone()).collect::<Vec<_>>());
            self.db.op_add(&acc, &o, None)?;
            self.wake(&acc, None, false);
        }
        Ok(())
    }

    async fn move_to(&self, rows: &[MsgRow], target: impl Fn(&MsgRow) -> AppResult<Folder>) -> AppResult<()> {
        let mut by: HashMap<i64, (Folder, Vec<MsgRow>)> = HashMap::new();
        for m in rows {
            let f = target(m)?;
            if f.id != m.folder_id {
                by.entry(f.id).or_insert_with(|| (f, vec![])).1.push(m.clone());
            }
        }
        for (f, list) in by.into_values() {
            let (same, other): (Vec<_>, Vec<_>) = list.into_iter().partition(|m| m.account_id == f.account_id);
            if !same.is_empty() {
                self.op(&same, json!({ "op": "move", "to": f.path }))?;
                for m in &same {
                    self.db.move_local(m.id, f.id)?;
                }
                self.wake(&f.account_id, Some(f.id), false);
            }
            // to another account: the message is copied there, then deleted here
            for m in other {
                let raw = self.raw(m.id).await?;
                self.add_raw(&f, &raw, m.seen)?;
                self.delete(&[m])?;
            }
        }
        Ok(())
    }

    /// Puts a whole message into a folder (and on its server).
    pub fn add_raw(&self, f: &Folder, raw: &[u8], seen: bool) -> AppResult<Option<i64>> {
        let mut n = mime::summary(raw);
        n.uid = self.db.local_uid(f.id)?;
        n.seen = seen;
        if n.date <= 0 {
            n.date = now();
        }
        n.draft = f.role == "drafts";
        let id = self.db.insert(&f.account_id, f.id, &[n])?.first().copied();
        if let Some(id) = id {
            imap::store_body(&self.db, id, raw)?;
        }
        if self.remote(&f.account_id) {
            let flags = match (seen, f.role == "drafts") {
                (_, true) => "(\\Seen \\Draft)",
                (true, _) => "(\\Seen)",
                _ => "",
            };
            self.db.op_add(&f.account_id, &json!({ "op": "append", "folder": f.path, "flags": flags }), Some(raw))?;
            self.wake(&f.account_id, Some(f.id), false);
        }
        Ok(id)
    }

    fn delete(&self, rows: &[MsgRow]) -> AppResult<()> {
        self.op(rows, json!({ "op": "delete" }))?;
        self.db.remove(&rows.iter().map(|m| m.id).collect::<Vec<_>>())
    }

    fn role_folder(&self, m: &MsgRow, role: &str) -> AppResult<Folder> {
        if let Some(f) = self.db.folder_role(&m.account_id, role)? {
            return Ok(f);
        }
        // Gmail archives into "All mail"
        if role == "archive"
            && let Some(f) = self.db.folder_role(&m.account_id, "all")?
        {
            return Ok(f);
        }
        let a = self.db.account(&m.account_id)?;
        Err(AppError::NotFound(match role {
            "archive" => tr!("dossier d'archives de {} : créez un dossier « Archives »", "archive folder of {}: create an “Archive” folder", a.label),
            "trash" => tr!("corbeille de {}", "trash of {}", a.label),
            _ => tr!("dossier {role} de {}", "{role} folder of {}", a.label),
        }))
    }

    /// Boxed: a rule can forward, which comes back here.
    pub fn act<'a>(&'a self, ids: &'a [i64], x: &'a Action) -> std::pin::Pin<Box<dyn Future<Output = AppResult<()>> + Send + 'a>> {
        Box::pin(async move {
            let rows = self.db.msgs(ids)?;
            let flag = |col: &'static str, f: &str, on: bool| -> AppResult<()> {
                self.db.set_flag(ids, col, on)?;
                self.op(&rows, json!({ "op": "flag", "flag": f, "on": on }))
            };
            let meta = |col: &'static str, v: Sql| -> AppResult<()> { rows.iter().try_for_each(|m| self.db.set_meta(m, col, v.clone())) };
            let until = if x.relative { now() + x.until * 60 } else { x.until };
            match x.kind.as_str() {
                "read" => flag("seen", "\\Seen", true)?,
                "unread" => flag("seen", "\\Seen", false)?,
                "star" => flag("flagged", "\\Flagged", true)?,
                "unstar" => flag("flagged", "\\Flagged", false)?,
                "pin" | "unpin" => meta("pinned", Sql::Integer((x.kind == "pin") as i64))?,
                "mute" | "unmute" => meta("muted", Sql::Integer((x.kind == "mute") as i64))?,
                "note" => meta("note", Sql::Text(x.text.clone()))?,
                "watch" => meta("watch_until", Sql::Integer(until))?,
                "snooze" => meta("snooze_until", Sql::Integer(until))?,
                "unsnooze" => meta("snooze_until", Sql::Integer(0))?,
                "tag" | "untag" => {
                    let kw = self.db.tags()?.into_iter().find(|t| t.0 == x.tag).ok_or_else(|| AppError::NotFound(tr!("étiquette", "tag")))?.3;
                    for m in &rows {
                        self.db.tag_set(m, x.tag, x.kind == "tag")?;
                    }
                    self.op(&rows, json!({ "op": "flag", "flag": kw, "on": x.kind == "tag" }))?;
                }
                "archive" => self.move_to(&rows, |m| self.role_folder(m, "archive")).await?,
                "junk" => self.move_to(&rows, |m| self.role_folder(m, "junk")).await?,
                "notjunk" => self.move_to(&rows, |m| self.role_folder(m, "inbox")).await?,
                "trash" => {
                    // from the trash, or without a trash, "delete" is final
                    let (gone, rest): (Vec<_>, Vec<_>) = rows.into_iter().partition(|m| self.role_folder(m, "trash").map_or(true, |t| t.id == m.folder_id));
                    self.delete(&gone)?;
                    self.move_to(&rest, |m| self.role_folder(m, "trash")).await?;
                }
                "delete" => self.delete(&rows)?,
                "move" => {
                    let f = self.db.folder(x.folder_id)?;
                    self.move_to(&rows, |_| Ok(f.clone())).await?;
                }
                "copy" => {
                    let f = self.db.folder(x.folder_id)?;
                    for m in &rows {
                        let raw = self.raw(m.id).await?;
                        self.add_raw(&f, &raw, m.seen)?;
                    }
                }
                "forward" => {
                    for m in &rows {
                        let raw = self.raw(m.id).await?;
                        use base64::Engine as _;
                        let d = Draft {
                            account_id: m.account_id.clone(),
                            to: vec![x.text.clone()],
                            subject: format!("Fwd: {}", m.subject),
                            html: format!("<p>{}</p>", tr!("Message transféré automatiquement, en pièce jointe.", "Message forwarded automatically, attached.")),
                            attachments: vec![DraftFile {
                                name: format!("{}.eml", mime::safe_name(&m.subject)),
                                // not message/rfc822: it must not be encoded in base64
                                mime: "application/octet-stream".into(),
                                data: base64::engine::general_purpose::STANDARD.encode(raw),
                                ..Default::default()
                            }],
                            ..Default::default()
                        };
                        self.queue(&d, 0)?;
                    }
                }
                k => return Err(AppError::Config(tr!("action inconnue : {k}", "unknown action: {k}"))),
            }
            self.changed();
            Ok(())
        })
    }

    // ---- reading

    /// Raw message, downloaded when it is not here yet.
    pub async fn raw(&self, id: i64) -> AppResult<Vec<u8>> {
        if let Some(r) = self.db.raw(id)? {
            return Ok(r);
        }
        let m = self.db.msg(id)?;
        let a = self.db.account(&m.account_id)?;
        if a.kind != "imap" {
            return Err(AppError::NotFound(tr!("contenu du message", "message content")));
        }
        let f = self.db.folder(m.folder_id)?;
        let slot = self.readers.lock().unwrap_or_else(|e| e.into_inner()).entry(a.id.clone()).or_default().clone();
        let mut guard = slot.lock().await;
        for attempt in 0..2 {
            if guard.is_none() {
                *guard = Some(imap::connect(&a).await?);
            }
            let Some(s) = guard.as_mut() else { break };
            let r: AppResult<()> = async {
                s.select(&f.path).await?;
                let uid = imap::resolve(s, &[m.uid], std::slice::from_ref(&m.mid)).await?.first().copied().ok_or_else(|| AppError::NotFound(tr!("message sur le serveur", "message on the server")))?;
                imap::fetch_bodies(s, &self.db, &[(id, uid)]).await?;
                Ok(())
            }
            .await;
            match r {
                Ok(()) => break,
                Err(e @ AppError::NotFound(_)) => return Err(e),
                // the idle session was closed by the server: once more with a new one
                Err(e) => {
                    *guard = None;
                    if attempt == 1 {
                        return Err(e);
                    }
                }
            }
        }
        self.db.raw(id)?.ok_or_else(|| AppError::NotFound(tr!("contenu du message", "message content")))
    }

    // ---- sending

    fn envelope(d: &Draft) -> Vec<String> {
        let mut v = vec![];
        for a in d.to.iter().chain(&d.cc).chain(&d.bcc) {
            if let Ok(m) = mime::mailbox(a) {
                v.push(m.email.to_string());
            }
        }
        v.dedup();
        v
    }

    /// Puts a message in the outbox; gives its group. `delay`: seconds left to undo.
    pub fn queue(&self, d: &Draft, delay: i64) -> AppResult<String> {
        let a = self.db.account(&d.account_id)?;
        if a.smtp_host.is_empty() {
            return Err(AppError::Config(tr!("Le compte {} ne peut pas envoyer de messages.", "The account {} cannot send messages.", a.label)));
        }
        for x in d.to.iter().chain(&d.cc).chain(&d.bcc) {
            mime::mailbox(x)?;
        }
        if Self::envelope(d).is_empty() {
            return Err(AppError::Config(tr!("Aucun destinataire", "No recipient")));
        }
        let group = uuid::Uuid::new_v4().to_string();
        let at = if d.send_at > 0 { d.send_at } else { now() + delay };
        let list: Vec<Draft> = if d.mass {
            // the model with its {{fields}}, to give it back if the sending is undone
            self.db.kv_set(&format!("mass-{group}"), &serde_json::to_string(d)?)?;
            let names = self.names(d)?;
            d.to.iter().map(|t| personal(d, t, &names)).collect()
        } else {
            vec![d.clone()]
        };
        for (i, m) in list.iter().enumerate() {
            let to = Self::envelope(m);
            let with = if m.smime { smime::wrap } else { pgp::wrap };
            let wrap = |b: Vec<u8>| with(&self.db, mime::mailbox(if m.from.is_empty() { &a.email } else { &m.from })?.email.as_ref(), &to, m.encrypt, m.sign, b);
            let (raw, mid) = mime::build(m, &a, false, (m.encrypt || m.sign).then_some(&wrap as &mime::Wrap))?;
            let mut keep = m.clone();
            keep.id = mid;
            self.db.c().execute(
                "INSERT INTO outbox(account_id,subject,rcpt,raw,send_at,draft,grp) VALUES(?,?,?,?,?,?,?)",
                // mass mail: two seconds apart, servers refuse bursts
                params![a.id, m.subject, to.join(", "), raw, at + if d.mass { i as i64 * 2 } else { 0 }, serde_json::to_string(&keep)?, group],
            )?;
        }
        self.sink.emit("outbox-changed", Value::Null);
        Ok(group)
    }

    /// Names of the recipients of a mass mail, completed from the contacts.
    fn names(&self, d: &Draft) -> AppResult<HashMap<String, ical::Contact>> {
        let mut out = HashMap::new();
        let want: HashSet<String> = d.to.iter().filter_map(|t| mime::mailbox(t).ok()).map(|m| m.email.to_string().to_lowercase()).collect();
        for o in dav::objs(&self.db, "VCARD")? {
            let Some(k) = ical::parse(&o.raw).first().map(ical::contact) else { continue };
            for e in &k.emails {
                let e = e.value.to_lowercase();
                if want.contains(&e) {
                    out.insert(e, k.clone());
                }
            }
        }
        Ok(out)
    }

    /// Takes a group back before it leaves; gives the message to edit again.
    pub fn unsend(&self, group: &str) -> AppResult<Option<Draft>> {
        let c = self.db.c();
        let d: Option<String> = c.query_row("SELECT draft FROM outbox WHERE grp=? AND state<>'sending' ORDER BY id LIMIT 1", [group], |r| r.get(0)).ok();
        if d.is_some() {
            c.execute("DELETE FROM outbox WHERE grp=? AND state<>'sending'", [group])?;
        }
        let model: Option<String> = c.query_row("SELECT value FROM kv WHERE key=?", [format!("mass-{group}")], |r| r.get(0)).ok();
        c.execute("DELETE FROM kv WHERE key=?", [format!("mass-{group}")])?;
        drop(c);
        self.sink.emit("outbox-changed", Value::Null);
        let d = d.map(|d| model.unwrap_or(d));
        Ok(d.and_then(|d| serde_json::from_str(&d).ok()))
    }

    pub fn outbox(&self) -> AppResult<Vec<OutItem>> {
        let c = self.db.c();
        let mut st = c.prepare("SELECT id,account_id,subject,rcpt,send_at,state,error,grp FROM outbox ORDER BY send_at")?;
        let v = st
            .query_map([], |r| Ok(OutItem { id: r.get(0)?, account_id: r.get(1)?, subject: r.get(2)?, to: r.get(3)?, send_at: r.get(4)?, state: r.get(5)?, error: r.get(6)?, group: r.get(7)? }))?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    async fn transport(a: &Account) -> AppResult<lettre::AsyncSmtpTransport<lettre::Tokio1Executor>> {
        use lettre::transport::smtp::authentication::{Credentials, Mechanism};
        use lettre::transport::smtp::client::{Tls, TlsParameters};
        let tls = TlsParameters::builder(a.smtp_host.clone())
            .dangerous_accept_invalid_certs(a.insecure_tls)
            .dangerous_accept_invalid_hostnames(a.insecure_tls)
            .build()
            .map_err(|e| AppError::Net(e.to_string()))?;
        let b = lettre::AsyncSmtpTransport::<lettre::Tokio1Executor>::builder_dangerous(a.smtp_host.clone()).port(a.smtp_port).timeout(Some(Duration::from_secs(60))).tls(match a.smtp_security.as_str() {
            "tls" => Tls::Wrapper(tls),
            "starttls" => Tls::Required(tls),
            _ => Tls::None,
        });
        let login = [&a.smtp_login, &a.login, &a.email].into_iter().find(|l| !l.is_empty()).cloned().unwrap_or_default();
        Ok(match net::credential(a, true).await {
            Ok(net::Cred::Password(p)) => b.credentials(Credentials::new(login, p)).build(),
            Ok(net::Cred::Token(t)) => b.credentials(Credentials::new(login, t)).authentication(vec![Mechanism::Xoauth2]).build(),
            // a relay of the local network, without login
            Err(_) if a.smtp_security == "none" => b.build(),
            Err(e) => return Err(e),
        })
    }

    pub async fn check_smtp(a: &Account) -> AppResult<()> {
        let ok = Self::transport(a).await?.test_connection().await.map_err(|e| if e.is_permanent() { AppError::Auth(format!("SMTP : {e}")) } else { AppError::Net(format!("SMTP : {e}")) })?;
        if ok { Ok(()) } else { Err(AppError::Net("SMTP".into())) }
    }

    pub async fn send_due(&self) -> AppResult<()> {
        use lettre::AsyncTransport;
        let _one = self.sending.lock().await;
        loop {
            let next = self
                .db
                .c()
                .query_row("SELECT id,account_id,raw,draft,tries FROM outbox WHERE state='waiting' AND send_at<=? ORDER BY send_at LIMIT 1", [now()], |r| {
                    Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Vec<u8>>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))
                })
                .ok();
            let Some((id, acc, raw, draft, tries)) = next else { return Ok(()) };
            // only if nobody took it back meanwhile
            if self.db.c().execute("UPDATE outbox SET state='sending' WHERE id=? AND state='waiting'", [id])? == 0 {
                continue;
            }
            self.sink.emit("outbox-changed", Value::Null);
            let d: Draft = serde_json::from_str(&draft).unwrap_or_default();
            log::debug!("sending {id}");
            let r: AppResult<Account> = async {
                let a = self.db.account(&acc)?;
                let from = mime::mailbox(if d.from.is_empty() { &a.email } else { &d.from })?.email;
                let to = Self::envelope(&d).iter().map(|t| t.parse()).collect::<Result<Vec<lettre::Address>, _>>()?;
                let env = lettre::address::Envelope::new(Some(from), to)?;
                Self::transport(&a).await?.send_raw(&env, &raw).await.map_err(|e| if e.is_permanent() { AppError::Other(format!("SMTP : {e}")) } else { AppError::Net(format!("SMTP : {e}")) })?;
                Ok(a)
            }
            .await;
            match r {
                Ok(a) => {
                    self.db.c().execute("DELETE FROM outbox WHERE id=?", [id])?;
                    log::debug!("sent {id}");
                    if let Err(e) = self.sent(&a, &d, &raw).await {
                        log::warn!("after sending: {e}");
                    }
                }
                Err(e) if e.kind() == "net" && tries < 10 => {
                    let wait = 30 << tries.min(6);
                    self.db.c().execute("UPDATE outbox SET state='waiting',tries=tries+1,error=?,send_at=? WHERE id=?", params![e.to_string(), now() + wait, id])?;
                }
                Err(e) => {
                    self.db.c().execute("UPDATE outbox SET state='error',error=? WHERE id=?", params![e.to_string(), id])?;
                    self.sink.notify(&tr!("Message non envoyé", "Message not sent"), &format!("{} — {e}", d.subject));
                }
            }
            self.sink.emit("outbox-changed", Value::Null);
        }
    }

    /// Copy in "Sent", original marked as answered, follow-up started, addresses learnt.
    async fn sent(&self, a: &Account, d: &Draft, raw: &[u8]) -> AppResult<()> {
        if let Some(f) = self.db.folder_role(&a.id, "sent")? {
            if a.save_sent || a.kind != "imap" {
                self.add_raw(&f, raw, true)?;
            } else {
                // the server keeps the copy itself: shown at once, confirmed by the synchronisation
                let mut n = mime::summary(raw);
                n.uid = self.db.local_uid(f.id)?;
                n.seen = true;
                if let Some(id) = self.db.insert(&a.id, f.id, &[n])?.first() {
                    imap::store_body(&self.db, *id, raw)?;
                }
                self.wake(&a.id, Some(f.id), false);
            }
        }
        if let Some(id) = d.reply_id
            && let Ok(m) = self.db.msg(id)
        {
            let (col, flag) = if d.forward { ("forwarded", "$Forwarded") } else { ("answered", "\\Answered") };
            self.db.set_flag(&[id], col, true)?;
            self.op(&[m], json!({ "op": "flag", "flag": flag, "on": true }))?;
        }
        if let Some(id) = d.server_draft
            && let Ok(m) = self.db.msg(id)
        {
            self.delete(&[m])?;
        }
        if d.watch_days > 0 {
            let m = MsgRow { account_id: a.id.clone(), mid: d.id.clone(), ..Default::default() };
            self.db.set_meta(&m, "watch_until", Sql::Integer(now() + d.watch_days * 86400))?;
        }
        for t in d.to.iter().chain(&d.cc).chain(&d.bcc) {
            if let Ok(m) = mime::mailbox(t) {
                self.db.addr_seen(&Addr { name: m.name.clone().unwrap_or_default(), addr: m.email.to_string() }, true)?;
            }
        }
        self.changed();
        Ok(())
    }

    // ---- clock

    async fn tick(self: &Arc<Self>) -> AppResult<()> {
        self.send_due().await?;
        let t = now();
        let last: i64 = self.db.kv("last_tick").and_then(|v| v.parse().ok()).unwrap_or(t);
        if t - last < 10 && last != t {
            return Ok(());
        }
        self.db.kv_set("last_tick", &t.to_string())?;
        let due = |col: &str| -> AppResult<Vec<i64>> {
            let c = self.db.c();
            let mut st = c.prepare(&format!(
                "SELECT max(m.id) FROM messages m JOIN msg_meta x ON x.account_id=m.account_id AND x.mid=m.mid WHERE x.{col}>? AND x.{col}<=? GROUP BY m.account_id,m.mid"
            ))?;
            let v = st.query_map([last, t], |r| r.get(0))?.collect::<Result<_, _>>()?;
            Ok(v)
        };
        for id in due("snooze_until")? {
            let m = self.db.msg(id)?;
            self.act(&[id], &Action { kind: "unread".into(), ..Default::default() }).await?;
            self.sink.notify(&tr!("De retour : {}", "Back: {}", m.from.display()), &m.subject);
        }
        for id in due("watch_until")? {
            let m = self.db.msg(id)?;
            let to = m.to.iter().map(Addr::display).collect::<Vec<_>>().join(", ");
            self.sink.notify(&tr!("Pas de réponse à « {} »", "No answer to “{}”", m.subject), &to);
            self.sink.emit("watch-due", json!({ "id": id, "subject": m.subject, "to": to }));
        }
        self.remind(t)?;
        self.auto_backup(t)?;
        Ok(())
    }

    /// Reminders of the events (and of the dated tasks) of the next 24 hours and more.
    fn remind(&self, t: i64) -> AppResult<()> {
        let hidden: HashSet<i64> = dav::cals(&self.db)?.iter().filter(|c| !c.visible).map(|c| c.id).collect();
        for comp in ["VEVENT", "VTODO"] {
            for o in dav::objs(&self.db, comp)? {
                if hidden.contains(&o.cal_id) || !o.raw.contains("VALARM") {
                    continue;
                }
                let list = if comp == "VEVENT" {
                    ical::occurrences(&o.raw, t - 3600, t + 8 * 86400)
                } else {
                    ical::main_comp(&o.raw).as_ref().map(ical::event).into_iter().filter(|e| e.completed == 0).map(|mut e| { e.start = if e.end > 0 { e.end } else { e.start }; e }).collect()
                };
                for e in list {
                    // whole days are stored at midnight UTC, reminded from the local midnight
                    let start = if e.allday { e.start - i64::from(chrono::Local::now().offset().local_minus_utc()) } else { e.start };
                    for m in &e.reminders {
                        let at = start - m * 60;
                        if at > t || at < t - 3600 {
                            continue;
                        }
                        let key = format!("{}:{}:{m}", e.uid, e.start);
                        if self.db.c().execute("INSERT OR IGNORE INTO reminded(key,at) VALUES(?,?)", params![key, t])? == 1 {
                            let when = chrono::DateTime::from_timestamp(start, 0).map(|d| d.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string()).unwrap_or_default();
                            self.sink.notify(&e.title, &format!("{when} {}", e.location));
                            self.sink.emit("reminder", json!({ "id": o.id, "title": e.title, "start": start, "location": e.location }));
                        }
                    }
                }
            }
        }
        self.db.c().execute("DELETE FROM reminded WHERE at<?", [t - 30 * 86400])?;
        Ok(())
    }

    /// Daily copy of the data when asked: prefs.backup_days > 0, seven kept.
    fn auto_backup(&self, t: i64) -> AppResult<()> {
        let days = self.db.pref("backup_days").as_i64().unwrap_or(0);
        let last: i64 = self.db.kv("last_backup").and_then(|v| v.parse().ok()).unwrap_or(0);
        if days <= 0 || t - last < days * 86400 {
            return Ok(());
        }
        self.db.kv_set("last_backup", &t.to_string())?;
        let dir = self.db.dir.join("sauvegardes");
        std::fs::create_dir_all(&dir)?;
        let name = chrono::Local::now().format("orbimail-%Y-%m-%d-%H%M.zip").to_string();
        let db = self.db.clone();
        std::thread::spawn(move || {
            if let Err(e) = crate::transfer::backup(&db, &dir.join(name)) {
                log::warn!("backup: {e}");
            }
            let mut old: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|x| x == "zip")).collect();
            old.sort();
            for p in old.iter().rev().skip(7) {
                let _ = std::fs::remove_file(p);
            }
        });
        Ok(())
    }

    pub async fn sync_dav(&self, only: Option<&str>) {
        let _one = self.dav_lock.lock().await;
        match dav::sync_all(&self.db, only).await {
            Ok(true) => self.sink.emit("cal-changed", Value::Null),
            Ok(false) => {}
            Err(e) => log::warn!("calendars: {e}"),
        }
    }

    pub async fn sync_feeds(&self) {
        match feeds::sync(&self.db).await {
            Ok(0) => {}
            Ok(_) => self.changed(),
            Err(e) => log::warn!("feeds: {e}"),
        }
    }
}

/// Message of a mass mail for one recipient: {{prénom}}, {{nom}}, {{email}}, {{société}}.
fn personal(d: &Draft, to: &str, names: &HashMap<String, ical::Contact>) -> Draft {
    let mut m = d.clone();
    m.to = vec![to.to_string()];
    m.cc.clear();
    m.bcc.clear();
    m.mass = false;
    let mb = mime::mailbox(to).ok();
    let email = mb.as_ref().map(|b| b.email.to_string()).unwrap_or_default();
    let shown = mb.and_then(|b| b.name).unwrap_or_default();
    let k = names.get(&email.to_lowercase());
    let (f, l) = match k {
        Some(k) if !k.first.is_empty() || !k.last.is_empty() => (k.first.clone(), k.last.clone()),
        _ => shown.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((shown.clone(), String::new())),
    };
    let org = k.map(|k| k.org.clone()).unwrap_or_default();
    let put = |s: &str, html: bool| {
        let v = |x: &str| if html { crate::clean::ammonia_escape(x) } else { x.to_string() };
        let re = regex::Regex::new(r"\{\{\s*([^{}]+?)\s*\}\}").expect("constant");
        re.replace_all(s, |c: &regex::Captures| match c[1].to_lowercase().as_str() {
            "prénom" | "prenom" | "firstname" | "first" => v(&f),
            "nom" | "lastname" | "last" => v(&l),
            "nomcomplet" | "name" => v(&format!("{f} {l}")).trim().to_string(),
            "email" | "adresse" => v(&email),
            "société" | "societe" | "company" => v(&org),
            _ => c[0].to_string(),
        })
        .to_string()
    };
    m.subject = put(&d.subject, false);
    m.html = put(&d.html, true);
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_match() {
        let m = MsgRow { subject: "Facture n° 12".into(), from: Addr { name: "EDF".into(), addr: "no-reply@edf.fr".into() }, has_attach: true, ..Default::default() };
        let c = |f: &str, o: &str, v: &str| Cond { field: f.into(), op: o.into(), value: v.into() };
        let r = |all: bool, conds: Vec<Cond>| Rule { all, conds, ..Default::default() };
        assert!(matches(&r(true, vec![c("from", "ends", "@edf.fr"), c("subject", "contains", "FACTURE"), c("attachment", "", "yes")]), &m, ""));
        assert!(!matches(&r(true, vec![c("from", "is", "edf.fr"), c("subject", "contains", "facture")]), &m, ""));
        assert!(matches(&r(false, vec![c("from", "is", "x"), c("subject", "regex", r"n° \d+")]), &m, ""));
        // nothing to compare: the rule catches nothing
        assert!(!matches(&r(true, vec![]), &m, ""));
        assert!(!matches(&r(true, vec![c("subject", "contains", " ")]), &m, ""));
    }

    #[test]
    fn mass_mail_is_personal_and_escaped() {
        let d = Draft { to: vec!["Marie Curie <m@x.fr>".into(), "p@x.fr".into()], subject: "Pour {{Prénom}}".into(), html: "Bonjour {{prénom}} {{nom}} ({{société}}) {{autre}}".into(), mass: true, ..Default::default() };
        let mut names = HashMap::new();
        names.insert("p@x.fr".to_string(), ical::Contact { first: "Paul".into(), last: "<b>".into(), org: "A&B".into(), ..Default::default() });
        let a = personal(&d, &d.to[0], &names);
        assert_eq!((a.subject.as_str(), a.html.as_str(), a.to.len()), ("Pour Marie", "Bonjour Marie Curie () {{autre}}", 1));
        assert_eq!(personal(&d, &d.to[1], &names).html, "Bonjour Paul &lt;b&gt; (A&amp;B) {{autre}}");
    }
}
