//! Local store (SQLite): mail copy, full-text index, waiting operations, libraries, calendars.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter, types::Value};

use crate::error::{AppError, AppResult};
use crate::model::*;
use crate::{search, vault};

pub struct Db {
    conn: Mutex<Connection>,
    /// key of the store when it is encrypted
    key: Mutex<Option<vault::Key>>,
    pub dir: PathBuf,
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS accounts(id TEXT PRIMARY KEY, json TEXT NOT NULL, pos INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS folders(
  id INTEGER PRIMARY KEY, account_id TEXT NOT NULL, path TEXT NOT NULL, name TEXT NOT NULL, role TEXT DEFAULT '',
  delim TEXT DEFAULT '/', uidvalidity INTEGER DEFAULT 0, last_sync INTEGER DEFAULT 0, fav INTEGER DEFAULT 0,
  selectable INTEGER DEFAULT 1, UNIQUE(account_id, path));
CREATE TABLE IF NOT EXISTS messages(
  id INTEGER PRIMARY KEY, account_id TEXT NOT NULL, folder_id INTEGER NOT NULL, uid INTEGER NOT NULL, mid TEXT NOT NULL,
  thread TEXT NOT NULL, subject TEXT DEFAULT '', from_name TEXT DEFAULT '', from_addr TEXT DEFAULT '',
  to_json TEXT DEFAULT '[]', cc_json TEXT DEFAULT '[]', date INTEGER DEFAULT 0, seen INTEGER DEFAULT 0,
  flagged INTEGER DEFAULT 0, answered INTEGER DEFAULT 0, forwarded INTEGER DEFAULT 0, draft INTEGER DEFAULT 0,
  has_attach INTEGER DEFAULT 0, size INTEGER DEFAULT 0, snippet TEXT DEFAULT '', text_body TEXT DEFAULT '',
  newsletter INTEGER DEFAULT 0, priority INTEGER DEFAULT 0, has_body INTEGER DEFAULT 0, UNIQUE(folder_id, uid));
CREATE INDEX IF NOT EXISTS m_folder_date ON messages(folder_id, date DESC);
CREATE INDEX IF NOT EXISTS m_mid ON messages(account_id, mid);
CREATE INDEX IF NOT EXISTS m_thread ON messages(account_id, thread);
CREATE INDEX IF NOT EXISTS m_date ON messages(date DESC);
CREATE TABLE IF NOT EXISTS raws(msg_id INTEGER PRIMARY KEY, data BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS thread_ids(account_id TEXT, mid TEXT, thread TEXT, PRIMARY KEY(account_id, mid)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS ti_thread ON thread_ids(account_id, thread);
CREATE TABLE IF NOT EXISTS attachments(msg_id INTEGER, idx INTEGER, name TEXT, mime TEXT, size INTEGER, cid TEXT, inline INTEGER, PRIMARY KEY(msg_id, idx));
-- what the user adds to a message, keyed by Message-ID: survives a move to another folder
CREATE TABLE IF NOT EXISTS msg_meta(account_id TEXT, mid TEXT, snooze_until INTEGER DEFAULT 0, pinned INTEGER DEFAULT 0,
  muted INTEGER DEFAULT 0, note TEXT DEFAULT '', watch_until INTEGER DEFAULT 0, PRIMARY KEY(account_id, mid));
CREATE TABLE IF NOT EXISTS tags(id INTEGER PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL, keyword TEXT NOT NULL UNIQUE);
CREATE TABLE IF NOT EXISTS msg_tags(account_id TEXT, mid TEXT, tag_id INTEGER, PRIMARY KEY(account_id, mid, tag_id)) WITHOUT ROWID;
CREATE VIRTUAL TABLE IF NOT EXISTS fts USING fts5(subject, sender, recipients, body, tokenize="unicode61 remove_diacritics 2");
CREATE TABLE IF NOT EXISTS ops(id INTEGER PRIMARY KEY, account_id TEXT, json TEXT, data BLOB, tries INTEGER DEFAULT 0, error TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS outbox(id INTEGER PRIMARY KEY, account_id TEXT, subject TEXT, rcpt TEXT, raw BLOB, send_at INTEGER,
  state TEXT DEFAULT 'waiting', error TEXT DEFAULT '', draft TEXT, grp TEXT DEFAULT '', tries INTEGER DEFAULT 0);
CREATE TABLE IF NOT EXISTS drafts(id TEXT PRIMARY KEY, json TEXT, saved_at INTEGER);
-- libraries: signature, template, quicktext, rule, quickaction, smart (saved search), feed, chat, note, search
CREATE TABLE IF NOT EXISTS lib(kind TEXT, id TEXT, json TEXT, pos INTEGER DEFAULT 0, PRIMARY KEY(kind, id));
CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT);
-- calendars, task lists and address books: kind caldav | carddav | local | localbook | ics
CREATE TABLE IF NOT EXISTS cals(id INTEGER PRIMARY KEY, account_id TEXT DEFAULT '', kind TEXT, url TEXT DEFAULT '', name TEXT, color TEXT,
  visible INTEGER DEFAULT 1, readonly INTEGER DEFAULT 0, comps TEXT DEFAULT 'VEVENT', last_sync INTEGER DEFAULT 0, error TEXT DEFAULT '');
CREATE TABLE IF NOT EXISTS objs(id INTEGER PRIMARY KEY, cal_id INTEGER, href TEXT DEFAULT '', etag TEXT DEFAULT '', uid TEXT, comp TEXT,
  raw TEXT, json TEXT, title TEXT, start INTEGER DEFAULT 0, dirty INTEGER DEFAULT 0, deleted INTEGER DEFAULT 0);
CREATE INDEX IF NOT EXISTS o_cal ON objs(cal_id, comp);
CREATE INDEX IF NOT EXISTS o_uid ON objs(uid);
CREATE TABLE IF NOT EXISTS reminded(key TEXT PRIMARY KEY, at INTEGER);
-- addresses seen in sent and received mail, for completion
CREATE TABLE IF NOT EXISTS seen_addr(addr TEXT PRIMARY KEY, name TEXT, hits INTEGER DEFAULT 1, sent INTEGER DEFAULT 0, last INTEGER);
-- what the junk filter learnt, and from which messages
CREATE TABLE IF NOT EXISTS spam_words(word TEXT PRIMARY KEY, spam INTEGER DEFAULT 0, ham INTEGER DEFAULT 0) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS spam_seen(account_id TEXT, mid TEXT, spam INTEGER, PRIMARY KEY(account_id, mid)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS pgp_keys(fpr TEXT PRIMARY KEY, email TEXT, uid TEXT, secret INTEGER, armor TEXT, created INTEGER);
-- S/MIME certificates; chosen: imported by the user, trusted whoever delivered it
CREATE TABLE IF NOT EXISTS smime_certs(fpr TEXT PRIMARY KEY, email TEXT, name TEXT, issuer TEXT, secret INTEGER, ends INTEGER, der BLOB, chain TEXT DEFAULT '', chosen INTEGER);
"#;

/// Columns of a [`MsgRow`], from `messages m` LEFT JOIN `msg_meta x`.
const COLS: &str = "m.id,m.account_id,m.folder_id,m.uid,m.mid,m.thread,m.subject,m.from_name,m.from_addr,m.to_json,m.date,m.seen,m.flagged,\
m.answered,m.forwarded,m.draft,m.has_attach,m.size,m.snippet,m.newsletter,m.priority,IFNULL(x.snooze_until,0),IFNULL(x.pinned,0),\
IFNULL(x.muted,0),IFNULL(x.note,''),IFNULL(x.watch_until,0),\
(SELECT group_concat(tag_id) FROM msg_tags mt WHERE mt.account_id=m.account_id AND mt.mid=m.mid)";
const FROM: &str = "FROM messages m JOIN folders f ON f.id=m.folder_id LEFT JOIN msg_meta x ON x.account_id=m.account_id AND x.mid=m.mid";

fn row(r: &Row) -> rusqlite::Result<MsgRow> {
    let tags: Option<String> = r.get(26)?;
    Ok(MsgRow {
        id: r.get(0)?,
        account_id: r.get(1)?,
        folder_id: r.get(2)?,
        uid: r.get(3)?,
        mid: r.get(4)?,
        thread: r.get(5)?,
        subject: r.get(6)?,
        from: Addr { name: r.get(7)?, addr: r.get(8)? },
        to: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
        date: r.get(10)?,
        seen: r.get(11)?,
        flagged: r.get(12)?,
        answered: r.get(13)?,
        forwarded: r.get(14)?,
        draft: r.get(15)?,
        has_attach: r.get(16)?,
        size: r.get(17)?,
        snippet: r.get(18)?,
        newsletter: r.get(19)?,
        priority: r.get(20)?,
        snooze_until: r.get(21)?,
        pinned: r.get(22)?,
        muted: r.get(23)?,
        note: r.get(24)?,
        watch_until: r.get(25)?,
        tags: tags.map(|t| t.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default(),
        count: 1,
        unread: 0,
    })
}

/// New message to store (from a server, a file or a feed).
#[derive(Debug, Default, Clone)]
pub struct NewMsg {
    pub uid: i64,
    pub mid: String,
    pub refs: Vec<String>,
    pub subject: String,
    pub from: Addr,
    pub to: Vec<Addr>,
    pub cc: Vec<Addr>,
    pub date: i64,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub forwarded: bool,
    pub draft: bool,
    pub has_attach: bool,
    pub size: i64,
    pub newsletter: bool,
    pub priority: i64,
}

fn connect(dir: &Path, key: Option<&vault::Key>) -> AppResult<Connection> {
    let conn = vault::connect(&dir.join("orbimail.db"), key)?;
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(conn)
}

impl Db {
    pub fn key(&self) -> Option<vault::Key> {
        self.key.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Encrypts the store with this key, or puts it back in clear. The current file only goes away
    /// once its replacement has been checked.
    pub fn rekey(&self, key: Option<vault::Key>) -> AppResult<()> {
        let (cur, new) = (self.dir.join("orbimail.db"), self.dir.join("conversion.db"));
        let mut c = self.c();
        let mut k = self.key.lock().unwrap_or_else(|e| e.into_inner());
        vault::convert(&c, &new, key.as_ref())?;
        // closed first: Windows does not replace an open file
        drop(std::mem::replace(&mut *c, Connection::open_in_memory()?));
        let moved = if self.dir.join("orbimail.db-wal").exists() {
            Err(AppError::Db(tr!("le fichier est utilisé par un autre programme", "the file is used by another program")))
        } else {
            std::fs::rename(&new, &cur).map_err(AppError::from)
        };
        if moved.is_ok() {
            *k = key;
        } else {
            let _ = std::fs::remove_file(&new);
        }
        *c = connect(&self.dir, k.as_ref())?;
        moved
    }

    pub fn open(dir: &Path) -> AppResult<Db> {
        Db::open_with(dir, None)
    }

    pub fn open_with(dir: &Path, key: Option<vault::Key>) -> AppResult<Db> {
        std::fs::create_dir_all(dir)?;
        let conn = connect(dir, key.as_ref())?;
        conn.execute_batch(SCHEMA)?;
        let db = Db { conn: Mutex::new(conn), key: Mutex::new(key), dir: dir.to_path_buf() };
        db.defaults()?;
        Ok(db)
    }

    pub fn c(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// First start: usual tags, a local calendar, task list and address book, local folders.
    fn defaults(&self) -> AppResult<()> {
        let c = self.c();
        let n: i64 = c.query_row("SELECT count(*) FROM kv WHERE key='initialized'", [], |r| r.get(0))?;
        if n > 0 {
            return Ok(());
        }
        for (name, color, kw) in [
            (tr!("Important", "Important"), "#c0392b", "$label1"),
            (tr!("Travail", "Work"), "#c48a2c", "$label2"),
            (tr!("Personnel", "Personal"), "#6b7f3a", "$label3"),
            (tr!("À faire", "To do"), "#3d7ea6", "$label4"),
            (tr!("Plus tard", "Later"), "#8b5cf6", "$label5"),
        ] {
            c.execute("INSERT OR IGNORE INTO tags(name,color,keyword) VALUES(?,?,?)", params![name, color, kw])?;
        }
        c.execute("INSERT INTO cals(kind,name,color,comps) VALUES('local',?,'#9c6f3e','VEVENT,VTODO')", [tr!("Agenda local", "Local calendar")])?;
        c.execute("INSERT INTO cals(kind,name,color,comps) VALUES('localbook',?,'#696b4d','VCARD')", [tr!("Contacts locaux", "Local contacts")])?;
        c.execute("INSERT INTO kv(key,value) VALUES('initialized','1')", [])?;
        Ok(())
    }

    // ---- accounts and folders

    pub fn accounts(&self) -> AppResult<Vec<Account>> {
        let c = self.c();
        let mut st = c.prepare("SELECT json,pos FROM accounts ORDER BY pos,id")?;
        let v = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v.into_iter()
            .filter_map(|(j, pos)| serde_json::from_str::<Account>(&j).ok().map(|mut a| { a.pos = pos; a }))
            .collect())
    }

    pub fn account(&self, id: &str) -> AppResult<Account> {
        self.accounts()?.into_iter().find(|a| a.id == id).ok_or_else(|| AppError::NotFound(tr!("compte {id}", "account {id}")))
    }

    pub fn account_save(&self, a: &Account) -> AppResult<()> {
        self.c().execute(
            "INSERT INTO accounts(id,json,pos) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET json=?2,pos=?3",
            params![a.id, serde_json::to_string(a)?, a.pos],
        )?;
        Ok(())
    }

    pub fn account_delete(&self, id: &str) -> AppResult<()> {
        let mut c = self.c();
        let t = c.transaction()?;
        t.execute("DELETE FROM fts WHERE rowid IN (SELECT id FROM messages WHERE account_id=?)", [id])?;
        t.execute("DELETE FROM raws WHERE msg_id IN (SELECT id FROM messages WHERE account_id=?)", [id])?;
        t.execute("DELETE FROM attachments WHERE msg_id IN (SELECT id FROM messages WHERE account_id=?)", [id])?;
        t.execute("DELETE FROM objs WHERE cal_id IN (SELECT id FROM cals WHERE account_id=?)", [id])?;
        for q in ["messages", "folders", "thread_ids", "msg_meta", "msg_tags", "ops", "outbox", "cals"] {
            t.execute(&format!("DELETE FROM {q} WHERE account_id=?"), [id])?;
        }
        t.execute("DELETE FROM accounts WHERE id=?", [id])?;
        t.commit()?;
        Ok(())
    }

    pub fn folders(&self, account: Option<&str>) -> AppResult<Vec<Folder>> {
        let c = self.c();
        let t = now();
        let mut st = c.prepare(
            "SELECT f.id,f.account_id,f.path,f.name,f.role,f.delim,f.fav,f.selectable,
             (SELECT count(*) FROM messages m LEFT JOIN msg_meta x ON x.account_id=m.account_id AND x.mid=m.mid WHERE m.folder_id=f.id AND m.seen=0 AND IFNULL(x.snooze_until,0)<=?2),
             (SELECT count(*) FROM messages m WHERE m.folder_id=f.id)
             FROM folders f WHERE ?1 IS NULL OR f.account_id=?1 ORDER BY f.account_id,
             CASE f.role WHEN 'inbox' THEN 0 WHEN 'drafts' THEN 1 WHEN 'sent' THEN 2 WHEN 'archive' THEN 3 WHEN 'junk' THEN 4 WHEN 'trash' THEN 5 ELSE 9 END, f.name COLLATE NOCASE",
        )?;
        let v = st
            .query_map(params![account, t], |r| {
                Ok(Folder {
                    id: r.get(0)?,
                    account_id: r.get(1)?,
                    path: r.get(2)?,
                    name: r.get(3)?,
                    role: r.get(4)?,
                    delim: r.get(5)?,
                    fav: r.get(6)?,
                    selectable: r.get(7)?,
                    unread: r.get(8)?,
                    total: r.get(9)?,
                })
            })?
            .collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn folder(&self, id: i64) -> AppResult<Folder> {
        self.folders(None)?.into_iter().find(|f| f.id == id).ok_or_else(|| AppError::NotFound(tr!("dossier", "folder")))
    }

    pub fn folder_role(&self, account: &str, role: &str) -> AppResult<Option<Folder>> {
        Ok(self.folders(Some(account))?.into_iter().find(|f| f.role == role))
    }

    pub fn folder_upsert(&self, account: &str, path: &str, name: &str, role: &str, delim: &str, selectable: bool) -> AppResult<i64> {
        let c = self.c();
        c.execute(
            "INSERT INTO folders(account_id,path,name,role,delim,selectable) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(account_id,path) DO UPDATE SET name=?3,role=?4,delim=?5,selectable=?6",
            params![account, path, name, role, delim, selectable],
        )?;
        Ok(c.query_row("SELECT id FROM folders WHERE account_id=? AND path=?", params![account, path], |r| r.get(0))?)
    }

    /// Local folder of that path, created when missing; one already there keeps its role.
    pub fn folder_local(&self, account: &str, path: &str) -> AppResult<i64> {
        match self.folders(Some(account))?.into_iter().find(|f| f.path == path) {
            Some(f) => Ok(f.id),
            None => self.folder_upsert(account, path, path, "", "/", true),
        }
    }

    pub fn folder_remove(&self, id: i64) -> AppResult<()> {
        self.folder_clear(id)?;
        self.c().execute("DELETE FROM folders WHERE id=?", [id])?;
        Ok(())
    }

    /// Empties the local copy of a folder (its UIDs are no longer valid).
    pub fn folder_clear(&self, id: i64) -> AppResult<()> {
        let ids: Vec<i64> = {
            let c = self.c();
            let mut st = c.prepare("SELECT id FROM messages WHERE folder_id=?")?;
            st.query_map([id], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        self.remove(&ids)
    }

    pub fn folder_state(&self, id: i64) -> AppResult<(u32, i64)> {
        Ok(self.c().query_row("SELECT uidvalidity,last_sync FROM folders WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }

    pub fn folder_synced(&self, id: i64, uidvalidity: u32) -> AppResult<()> {
        self.c().execute("UPDATE folders SET uidvalidity=?,last_sync=? WHERE id=?", params![uidvalidity, now(), id])?;
        Ok(())
    }

    // ---- messages

    /// uid → (id, seen, flagged, answered) of a folder.
    pub fn uids(&self, folder: i64) -> AppResult<std::collections::HashMap<i64, (i64, bool, bool, bool)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT uid,id,seen,flagged,answered FROM messages WHERE folder_id=? AND uid>0")?;
        let v = st.query_map([folder], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Conversation of a message: the one of any message it refers to, merged when several.
    fn thread_of(t: &Connection, account: &str, mid: &str, refs: &[String]) -> rusqlite::Result<String> {
        let mut ids: Vec<&str> = refs.iter().map(String::as_str).filter(|r| !r.is_empty()).collect();
        ids.push(mid);
        let mut found: Vec<String> = vec![];
        for i in &ids {
            if let Some(th) = t
                .query_row("SELECT thread FROM thread_ids WHERE account_id=? AND mid=?", params![account, i], |r| r.get::<_, String>(0))
                .optional()?
                && !found.contains(&th)
            {
                found.push(th);
            }
        }
        let thread = found.first().cloned().unwrap_or_else(|| ids[0].to_string());
        for other in found.iter().skip(1) {
            t.execute("UPDATE thread_ids SET thread=? WHERE account_id=? AND thread=?", params![thread, account, other])?;
            t.execute("UPDATE messages SET thread=? WHERE account_id=? AND thread=?", params![thread, account, other])?;
        }
        for i in ids {
            t.execute("INSERT OR IGNORE INTO thread_ids(account_id,mid,thread) VALUES(?,?,?)", params![account, i, thread])?;
        }
        Ok(thread)
    }

    /// Stores new messages; gives their local ids. A message just moved here locally (negative
    /// UID) takes its real UID instead of being added twice.
    pub fn insert(&self, account: &str, folder: i64, list: &[NewMsg]) -> AppResult<Vec<i64>> {
        let mut c = self.c();
        let t = c.transaction()?;
        let mut out = vec![];
        for m in list {
            let pending: Option<i64> = t
                .query_row("SELECT id FROM messages WHERE folder_id=? AND uid<0 AND mid=?", params![folder, m.mid], |r| r.get(0))
                .optional()?;
            if let Some(id) = pending
                && m.uid > 0
            {
                t.execute("UPDATE OR REPLACE messages SET uid=? WHERE id=?", params![m.uid, id])?;
                continue;
            }
            let thread = Self::thread_of(&t, account, &m.mid, &m.refs)?;
            let n = t.execute(
                "INSERT OR IGNORE INTO messages(account_id,folder_id,uid,mid,thread,subject,from_name,from_addr,to_json,cc_json,date,seen,flagged,answered,forwarded,draft,has_attach,size,newsletter,priority)
                 VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    account, folder, m.uid, m.mid, thread, m.subject, m.from.name, m.from.addr, serde_json::to_string(&m.to)?,
                    serde_json::to_string(&m.cc)?, m.date, m.seen, m.flagged, m.answered, m.forwarded, m.draft, m.has_attach, m.size,
                    m.newsletter, m.priority
                ],
            )?;
            if n == 0 {
                continue;
            }
            let id = t.last_insert_rowid();
            t.execute(
                "INSERT INTO fts(rowid,subject,sender,recipients,body) VALUES(?,?,?,?,'')",
                params![id, m.subject, m.from.display(), m.to.iter().chain(&m.cc).map(Addr::display).collect::<Vec<_>>().join(", ")],
            )?;
            out.push(id);
        }
        t.commit()?;
        Ok(out)
    }

    /// Lowest free negative UID: messages that have no server UID (yet).
    pub fn local_uid(&self, folder: i64) -> AppResult<i64> {
        Ok(self.c().query_row("SELECT MIN(0,IFNULL(MIN(uid),0))-1 FROM messages WHERE folder_id=?", [folder], |r| r.get(0))?)
    }

    pub fn set_body(&self, id: i64, raw: &[u8], text: &str, snippet: &str, atts: &[Attachment]) -> AppResult<()> {
        let mut c = self.c();
        let t = c.transaction()?;
        t.execute("INSERT OR REPLACE INTO raws(msg_id,data) VALUES(?,?)", params![id, raw])?;
        let has = atts.iter().any(|a| !a.inline);
        t.execute("UPDATE messages SET has_body=1,text_body=?,snippet=?,has_attach=? WHERE id=?", params![text, snippet, has, id])?;
        t.execute("DELETE FROM attachments WHERE msg_id=?", [id])?;
        for a in atts {
            t.execute(
                "INSERT OR REPLACE INTO attachments(msg_id,idx,name,mime,size,cid,inline) VALUES(?,?,?,?,?,?,?)",
                params![id, a.idx as i64, a.name, a.mime, a.size as i64, a.cid, a.inline],
            )?;
        }
        t.execute("UPDATE fts SET body=? WHERE rowid=?", params![text, id])?;
        t.commit()?;
        Ok(())
    }

    pub fn raw(&self, id: i64) -> AppResult<Option<Vec<u8>>> {
        Ok(self.c().query_row("SELECT data FROM raws WHERE msg_id=?", [id], |r| r.get(0)).optional()?)
    }

    /// Messages of a folder whose body is not here yet, newest first: (id, uid).
    pub fn missing_bodies(&self, folder: i64, since: i64, max_size: i64, limit: i64) -> AppResult<Vec<(i64, i64)>> {
        let c = self.c();
        let mut st =
            c.prepare("SELECT id,uid FROM messages WHERE folder_id=? AND has_body=0 AND uid>0 AND date>=? AND size<=? ORDER BY date DESC LIMIT ?")?;
        let v = st.query_map(params![folder, since, max_size, limit], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn remove(&self, ids: &[i64]) -> AppResult<()> {
        let mut c = self.c();
        let t = c.transaction()?;
        for id in ids {
            for q in [
                "DELETE FROM fts WHERE rowid=?",
                "DELETE FROM raws WHERE msg_id=?",
                "DELETE FROM attachments WHERE msg_id=?",
                "DELETE FROM messages WHERE id=?",
            ] {
                t.execute(q, [id])?;
            }
        }
        t.commit()?;
        Ok(())
    }

    /// col: seen | flagged | answered | forwarded (never user text)
    pub fn set_flag(&self, ids: &[i64], col: &'static str, v: bool) -> AppResult<()> {
        let mut c = self.c();
        let t = c.transaction()?;
        for id in ids {
            t.execute(&format!("UPDATE messages SET {col}=? WHERE id=?"), params![v, id])?;
        }
        t.commit()?;
        Ok(())
    }

    pub fn move_local(&self, id: i64, folder: i64) -> AppResult<()> {
        let uid = self.local_uid(folder)?;
        self.c().execute("UPDATE messages SET folder_id=?,uid=? WHERE id=?", params![folder, uid, id])?;
        Ok(())
    }

    /// col: snooze_until | pinned | muted | note | watch_until (never user text)
    pub fn set_meta(&self, m: &MsgRow, col: &'static str, v: Value) -> AppResult<()> {
        self.c().execute(
            &format!("INSERT INTO msg_meta(account_id,mid,{col}) VALUES(?1,?2,?3) ON CONFLICT(account_id,mid) DO UPDATE SET {col}=?3"),
            params![m.account_id, m.mid, v],
        )?;
        Ok(())
    }

    pub fn msg(&self, id: i64) -> AppResult<MsgRow> {
        self.c()
            .query_row(&format!("SELECT {COLS} {FROM} WHERE m.id=?"), [id], row)
            .optional()?
            .ok_or_else(|| AppError::NotFound(tr!("message", "message")))
    }

    pub fn msgs(&self, ids: &[i64]) -> AppResult<Vec<MsgRow>> {
        ids.iter().map(|i| self.msg(*i)).collect()
    }

    /// Copies of a same message in a same folder, all but one: the one kept is the one with the
    /// most marks (answered, followed, read). `folder` 0: every folder of the account.
    pub fn dupes(&self, account: &str, folder: i64) -> AppResult<Vec<i64>> {
        let c = self.c();
        let mut st = c.prepare(
            "SELECT id FROM (SELECT m.id,ROW_NUMBER() OVER (PARTITION BY m.folder_id,m.mid,m.subject,m.from_addr,m.date
               ORDER BY m.answered+m.forwarded DESC,m.flagged DESC,m.has_body DESC,m.seen DESC,m.id) n
             FROM messages m JOIN folders f ON f.id=m.folder_id
             WHERE m.account_id=?1 AND (?2=0 OR m.folder_id=?2) AND m.mid<>'' AND f.role<>'trash') WHERE n>1",
        )?;
        let v = st.query_map(params![account, folder], |r| r.get(0))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    pub fn by_mid(&self, account: &str, mid: &str) -> AppResult<Vec<MsgRow>> {
        let c = self.c();
        let mut st = c.prepare(&format!("SELECT {COLS} {FROM} WHERE m.account_id=? AND m.mid=?"))?;
        let v = st.query_map(params![account, mid], row)?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    /// Whole conversation, oldest first, all folders but trash and junk (a copy in two folders
    /// is given once).
    pub fn thread(&self, id: i64) -> AppResult<Vec<MsgRow>> {
        let m = self.msg(id)?;
        let c = self.c();
        let mut st = c.prepare(&format!(
            "SELECT {COLS} {FROM} WHERE m.account_id=? AND m.thread=? AND (m.id=? OR f.role NOT IN ('trash','junk')) ORDER BY m.date"
        ))?;
        let rows: Vec<MsgRow> = st.query_map(params![m.account_id, m.thread, id], row)?.collect::<Result<_, _>>()?;
        let mut out: Vec<MsgRow> = vec![];
        for r in rows {
            match out.iter_mut().find(|o| o.mid == r.mid) {
                Some(o) if r.id == id => *o = r,
                Some(_) => {}
                None => out.push(r),
            }
        }
        Ok(out)
    }

    pub fn list(&self, q: &ListQuery) -> AppResult<ListPage> {
        let mut w: Vec<String> = vec![];
        let mut args: Vec<Value> = vec![];
        let t = now();
        let mut not_snoozed = true;
        if let Some(f) = q.folder_id {
            w.push("m.folder_id=?".into());
            args.push(f.into());
        }
        match q.view.as_deref() {
            Some(r @ ("inbox" | "sent" | "drafts" | "archive" | "trash" | "junk")) => {
                w.push("f.role=?".into());
                args.push(r.to_string().into());
            }
            Some("snoozed") => {
                not_snoozed = false;
                w.push(format!("IFNULL(x.snooze_until,0)>{t}"));
            }
            Some(v) => {
                w.push("f.role NOT IN ('trash','junk')".into());
                match v {
                    "unread" => w.push("m.seen=0".into()),
                    "flagged" => w.push("m.flagged=1".into()),
                    "pinned" => w.push("IFNULL(x.pinned,0)=1".into()),
                    "watching" => w.push("IFNULL(x.watch_until,0)>0".into()),
                    "newsletters" => w.push("m.newsletter=1".into()),
                    "notes" => w.push("IFNULL(x.note,'')<>''".into()),
                    _ => {}
                }
            }
            None => {}
        }
        if let Some(tag) = q.tag {
            w.push("EXISTS(SELECT 1 FROM msg_tags mt WHERE mt.account_id=m.account_id AND mt.mid=m.mid AND mt.tag_id=?)".into());
            args.push(tag.into());
        }
        if let Some(a) = q.account_id.as_ref().filter(|a| !a.is_empty()) {
            w.push("m.account_id=?".into());
            args.push(a.clone().into());
        }
        if let Some(p) = q.profile.as_ref().filter(|p| !p.is_empty()) {
            w.push("m.account_id IN (SELECT id FROM accounts WHERE json_extract(json,'$.profile')=?)".into());
            args.push(p.clone().into());
        }
        if q.unread_only {
            w.push("m.seen=0".into());
        }
        let searching = !q.search.trim().is_empty();
        let filter = search::parse(&q.search);
        w.extend(filter.sql);
        args.extend(filter.args);
        // a snoozed message is hidden until its time, except in a search
        if not_snoozed && !searching {
            w.push(format!("IFNULL(x.snooze_until,0)<={t}"));
        }
        let cond = if w.is_empty() { "1".to_string() } else { w.join(" AND ") };
        let dir = if q.asc { "ASC" } else { "DESC" };
        let sort = match q.sort.as_str() {
            "from" => format!("m.from_name COLLATE NOCASE {dir},m.from_addr {dir}"),
            "subject" => format!("m.subject COLLATE NOCASE {dir}"),
            "size" => format!("m.size {dir}"),
            // a message that comes back from snooze takes its wake-up time
            _ => format!("MAX(m.date,IFNULL(x.snooze_until,0)) {dir}"),
        };
        let limit = if q.limit <= 0 { 100 } else { q.limit.min(1000) };
        let c = self.c();
        if !filter.regex.is_empty() {
            // regular expressions: read at most 20 000 candidates, newest first
            let mut st = c.prepare(&format!("SELECT {COLS},m.text_body {FROM} WHERE {cond} ORDER BY {sort} LIMIT 20000"))?;
            let mut rows = st.query(params_from_iter(args))?;
            let mut all = vec![];
            while let Some(r) = rows.next()? {
                let m = row(r)?;
                let body: String = r.get(27)?;
                let hay = format!("{}\n{} {}\n{}", m.subject, m.from.name, m.from.addr, body);
                if filter.regex.iter().all(|(re, neg)| re.is_match(&hay) != *neg) {
                    all.push(m);
                }
            }
            let total = all.len() as i64;
            return Ok(ListPage { rows: all.into_iter().skip(q.offset as usize).take(limit as usize).collect(), total });
        }
        if q.threaded {
            // newest message of each conversation of the view
            let base = format!(
                "WITH v AS (SELECT m.id,m.account_id,m.thread,m.seen,m.date,row_number() OVER (PARTITION BY m.account_id,m.thread ORDER BY m.date DESC,m.id DESC) rn,
                 count(*) OVER (PARTITION BY m.account_id,m.thread) n, sum(1-m.seen) OVER (PARTITION BY m.account_id,m.thread) un {FROM} WHERE {cond})"
            );
            let total = c.query_row(&format!("{base} SELECT count(*) FROM v WHERE rn=1"), params_from_iter(args.iter()), |r| r.get(0))?;
            args.push(limit.into());
            args.push(q.offset.into());
            let mut st = c.prepare(&format!(
                "{base} SELECT {COLS},
                 (SELECT count(DISTINCT o.mid) FROM messages o JOIN folders g ON g.id=o.folder_id WHERE o.account_id=m.account_id AND o.thread=m.thread AND g.role NOT IN ('trash','junk')),
                 v.un {FROM} JOIN v ON v.id=m.id WHERE v.rn=1 ORDER BY IFNULL(x.pinned,0) DESC,{sort} LIMIT ? OFFSET ?"
            ))?;
            let rows = st
                .query_map(params_from_iter(args), |r| {
                    let mut m = row(r)?;
                    m.count = r.get::<_, i64>(27)?.max(1);
                    m.unread = r.get(28)?;
                    Ok(m)
                })?
                .collect::<Result<_, _>>()?;
            return Ok(ListPage { rows, total });
        }
        let total = c.query_row(&format!("SELECT count(*) {FROM} WHERE {cond}"), params_from_iter(args.iter()), |r| r.get(0))?;
        args.push(limit.into());
        args.push(q.offset.into());
        let mut st = c.prepare(&format!("SELECT {COLS} {FROM} WHERE {cond} ORDER BY IFNULL(x.pinned,0) DESC,{sort} LIMIT ? OFFSET ?"))?;
        let rows = st.query_map(params_from_iter(args), row)?.collect::<Result<_, _>>()?;
        Ok(ListPage { rows, total })
    }

    // ---- tags

    pub fn tag_set(&self, m: &MsgRow, tag: i64, on: bool) -> AppResult<()> {
        let q = if on { "INSERT OR IGNORE INTO msg_tags(account_id,mid,tag_id) VALUES(?,?,?)" } else { "DELETE FROM msg_tags WHERE account_id=? AND mid=? AND tag_id=?" };
        self.c().execute(q, params![m.account_id, m.mid, tag])?;
        Ok(())
    }

    pub fn tags(&self) -> AppResult<Vec<(i64, String, String, String)>> {
        let c = self.c();
        let mut st = c.prepare("SELECT id,name,color,keyword FROM tags ORDER BY id")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<_, _>>()?;
        Ok(v)
    }

    // ---- waiting operations

    pub fn op_add(&self, account: &str, json: &serde_json::Value, data: Option<&[u8]>) -> AppResult<()> {
        self.c().execute("INSERT INTO ops(account_id,json,data) VALUES(?,?,?)", params![account, json.to_string(), data])?;
        Ok(())
    }

    #[allow(clippy::type_complexity)]
    pub fn op_next(&self, account: &str, after: i64) -> AppResult<Option<(i64, serde_json::Value, Option<Vec<u8>>, i64)>> {
        let r = self
            .c()
            .query_row("SELECT id,json,data,tries FROM ops WHERE account_id=? AND id>? ORDER BY id LIMIT 1", params![account, after], |r| {
                Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?))
            })
            .optional()?;
        Ok(r.map(|(a, j, d, t)| (a, serde_json::from_str(&j).unwrap_or_default(), d, t)))
    }

    pub fn op_done(&self, id: i64) -> AppResult<()> {
        self.c().execute("DELETE FROM ops WHERE id=?", [id])?;
        Ok(())
    }

    pub fn op_failed(&self, id: i64, err: &str) -> AppResult<()> {
        self.c().execute("UPDATE ops SET tries=tries+1,error=? WHERE id=?", params![err, id])?;
        Ok(())
    }

    // ---- libraries, settings

    pub fn lib_list(&self, kind: &str) -> AppResult<Vec<serde_json::Value>> {
        let c = self.c();
        let mut st = c.prepare("SELECT json FROM lib WHERE kind=? ORDER BY pos,rowid")?;
        let v = st.query_map([kind], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
        Ok(v.iter().filter_map(|j| serde_json::from_str(j).ok()).collect())
    }

    pub fn lib_save(&self, kind: &str, v: &serde_json::Value) -> AppResult<()> {
        let id = v["id"].as_str().filter(|s| !s.is_empty()).ok_or_else(|| AppError::Config("id".into()))?;
        self.c().execute(
            "INSERT INTO lib(kind,id,json,pos) VALUES(?1,?2,?3,?4) ON CONFLICT(kind,id) DO UPDATE SET json=?3,pos=?4",
            params![kind, id, v.to_string(), v["pos"].as_i64().unwrap_or(0)],
        )?;
        Ok(())
    }

    pub fn lib_delete(&self, kind: &str, id: &str) -> AppResult<()> {
        self.c().execute("DELETE FROM lib WHERE kind=? AND id=?", params![kind, id])?;
        Ok(())
    }

    pub fn kv(&self, key: &str) -> Option<String> {
        self.c().query_row("SELECT value FROM kv WHERE key=?", [key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn kv_set(&self, key: &str, v: &str) -> AppResult<()> {
        self.c().execute("INSERT OR REPLACE INTO kv(key,value) VALUES(?,?)", params![key, v])?;
        Ok(())
    }

    /// Setting of the interface ("prefs" is one JSON object).
    pub fn pref(&self, key: &str) -> serde_json::Value {
        self.kv("prefs").and_then(|p| serde_json::from_str::<serde_json::Value>(&p).ok()).map(|p| p[key].clone()).unwrap_or_default()
    }

    // ---- addresses

    pub fn addr_seen(&self, a: &Addr, sent: bool) -> AppResult<()> {
        if !a.addr.contains('@') {
            return Ok(());
        }
        self.c().execute(
            "INSERT INTO seen_addr(addr,name,sent,last) VALUES(lower(?1),?2,?3,?4) ON CONFLICT(addr) DO UPDATE SET hits=hits+1,sent=sent+?3,last=?4,name=CASE WHEN ?2='' THEN name ELSE ?2 END",
            params![a.addr, a.name, sent as i64, now()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn tmp() -> (tempfile::TempDir, Db) {
        let d = tempfile::tempdir().unwrap();
        let db = Db::open(d.path()).unwrap();
        (d, db)
    }

    fn m(uid: i64, mid: &str, refs: &[&str], subject: &str) -> NewMsg {
        NewMsg {
            uid,
            mid: mid.into(),
            refs: refs.iter().map(|s| s.to_string()).collect(),
            subject: subject.into(),
            from: Addr { name: "Marie Curie".into(), addr: "marie@exemple.fr".into() },
            date: 1000 + uid,
            ..Default::default()
        }
    }

    fn q(folder: i64) -> ListQuery {
        ListQuery { folder_id: Some(folder), ..Default::default() }
    }

    #[test]
    fn threads_merge_when_the_missing_link_arrives() {
        let (_d, db) = tmp();
        let f = db.folder_upsert("a", "INBOX", "INBOX", "inbox", "/", true).unwrap();
        // the first and the third do not know each other until the second one arrives
        db.insert("a", f, &[m(1, "m1", &[], "Devis"), m(3, "m3", &["m2"], "Re: Devis")]).unwrap();
        assert_eq!(db.list(&ListQuery { threaded: true, ..q(f) }).unwrap().total, 2);
        let ids = db.insert("a", f, &[m(2, "m2", &["m1"], "Re: Devis")]).unwrap();
        let l = db.list(&ListQuery { threaded: true, ..q(f) }).unwrap();
        assert_eq!((l.total, l.rows[0].count, l.rows[0].uid), (1, 3, 3));
        assert_eq!(db.thread(ids[0]).unwrap().iter().map(|r| r.uid).collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn duplicates_of_a_folder() {
        let (_d, db) = tmp();
        let a = db.folder_upsert("a", "INBOX", "INBOX", "inbox", "/", true).unwrap();
        let b = db.folder_upsert("a", "Vieux", "Vieux", "", "/", true).unwrap();
        let one = |uid: i64, mid: &str, flagged: bool| NewMsg { date: 5, flagged, ..m(uid, mid, &[], "Facture") };
        let l = db.insert("a", a, &[one(1, "m1", false), one(2, "m1", true), one(3, "m1", false), one(4, "m2", false)]).unwrap();
        // the same message in another folder is not a duplicate, nor is another one with the same identifier
        db.insert("a", b, &[one(1, "m1", false), NewMsg { subject: "Autre".into(), ..one(2, "m1", false) }]).unwrap();
        for folder in [0, a] {
            let mut d = db.dupes("a", folder).unwrap();
            d.sort();
            assert_eq!(d, [l[0], l[2]]);
        }
        assert!(db.dupes("a", b).unwrap().is_empty() && db.dupes("x", 0).unwrap().is_empty());
    }

    #[test]
    fn moved_message_keeps_its_row_note_and_tags() {
        let (_d, db) = tmp();
        let a = db.folder_upsert("a", "INBOX", "INBOX", "inbox", "/", true).unwrap();
        let b = db.folder_upsert("a", "Archives", "Archives", "archive", "/", true).unwrap();
        let id = db.insert("a", a, &[m(7, "m1", &[], "Facture")]).unwrap()[0];
        let r = db.msg(id).unwrap();
        db.set_meta(&r, "note", Value::Text("à payer".into())).unwrap();
        db.tag_set(&r, 1, true).unwrap();
        assert!(db.dupes("a", 0).unwrap().is_empty());
        db.move_local(id, b).unwrap();
        // the server then announces it in the new folder
        assert!(db.insert("a", b, &[m(42, "m1", &[], "Facture")]).unwrap().is_empty());
        let r = db.msg(id).unwrap();
        assert_eq!((r.uid, r.folder_id, r.note.as_str(), r.tags.len()), (42, b, "à payer", 1));
        assert_eq!(db.list(&q(b)).unwrap().total, 1);
    }

    #[test]
    fn search_and_snooze() {
        let (_d, db) = tmp();
        let f = db.folder_upsert("a", "INBOX", "INBOX", "inbox", "/", true).unwrap();
        let ids = db.insert("a", f, &[m(1, "m1", &[], "Réunion budget"), m(2, "m2", &[], "Photos")]).unwrap();
        db.set_body(ids[1], b"x", "les vacances d'été 2026", "les vacances", &[]).unwrap();
        let find = |s: &str| db.list(&ListQuery { search: s.into(), ..q(f) }).unwrap().rows.iter().map(|r| r.uid).collect::<Vec<_>>();
        assert_eq!(find("reunion"), [1]); // accents are ignored
        assert_eq!(find("vacan"), [2]);
        assert_eq!(find("-vacances"), [1]);
        assert_eq!(find("/20\\d\\d/"), [2]);
        assert_eq!(find("de:curie sujet:photos"), [2]);
        db.set_meta(&db.msg(ids[0]).unwrap(), "snooze_until", Value::Integer(now() + 3600)).unwrap();
        assert_eq!(db.list(&q(f)).unwrap().total, 1);
        assert_eq!(db.list(&ListQuery { view: Some("snoozed".into()), ..Default::default() }).unwrap().total, 1);
        assert_eq!(db.folder(f).unwrap().unread, 1);
    }
}
