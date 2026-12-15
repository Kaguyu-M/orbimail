//! IMAP: login, folder list, synchronisation with the local store, waiting operations.

use std::collections::HashSet;
use std::time::Duration;

use async_imap::imap_proto::NameAttribute;
use async_imap::types::Flag;
use futures_util::TryStreamExt;
use mail_parser::MessageParser;
use serde_json::Value;

use crate::db::{Db, NewMsg, now};
use crate::error::{AppError, AppResult};
use crate::mime;
use crate::model::*;
use crate::net::{self, Cred, Stream};

pub type Session = async_imap::Session<Stream>;

struct XOAuth2(String);
impl async_imap::Authenticator for XOAuth2 {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> String {
        std::mem::take(&mut self.0)
    }
}

pub async fn connect(a: &Account) -> AppResult<Session> {
    let cred = net::credential(a, false).await?;
    connect_with(a, cred).await
}

pub async fn connect_with(a: &Account, cred: Cred) -> AppResult<Session> {
    tokio::time::timeout(Duration::from_secs(60), async {
        let mut s: Stream = Box::new(net::tcp(&a.in_host, a.in_port).await?);
        if a.in_security == "tls" {
            s = net::tls(&a.in_host, s, a.insecure_tls).await?;
        }
        let mut c = async_imap::Client::new(s);
        c.read_response().await?.ok_or_else(|| AppError::Net(tr!("le serveur a fermé la connexion", "the server closed the connection")))?;
        if a.in_security == "starttls" {
            c.run_command_and_check_ok("STARTTLS", None).await?;
            c = async_imap::Client::new(net::tls(&a.in_host, c.into_inner(), a.insecure_tls).await?);
        }
        let login = if a.login.is_empty() { &a.email } else { &a.login };
        let r = match cred {
            Cred::Password(p) => c.login(login, &p).await,
            Cred::Token(t) => c.authenticate("XOAUTH2", XOAuth2(net::xoauth2(login, &t))).await,
        };
        r.map_err(|(e, _)| match e {
            async_imap::error::Error::No(m) | async_imap::error::Error::Bad(m) => AppError::Auth(m),
            e => e.into(),
        })
    })
    .await?
}

/// Role of a folder, from its attributes, then from its usual names.
fn role(attrs: &[NameAttribute], path: &str, name: &str) -> &'static str {
    if path.eq_ignore_ascii_case("INBOX") {
        return "inbox";
    }
    for a in attrs {
        match a {
            NameAttribute::Sent => return "sent",
            NameAttribute::Drafts => return "drafts",
            NameAttribute::Junk => return "junk",
            NameAttribute::Trash => return "trash",
            NameAttribute::Archive => return "archive",
            NameAttribute::All => return "all",
            NameAttribute::Flagged => return "starred",
            _ => {}
        }
    }
    match name.to_lowercase().as_str() {
        "sent" | "sent items" | "sent messages" | "envoyés" | "éléments envoyés" | "messages envoyés" => "sent",
        "drafts" | "brouillons" => "drafts",
        "junk" | "spam" | "junk e-mail" | "indésirables" | "courrier indésirable" | "pourriel" => "junk",
        "trash" | "corbeille" | "deleted items" | "deleted messages" | "éléments supprimés" => "trash",
        "archive" | "archives" => "archive",
        _ => "",
    }
}

pub async fn sync_folders(s: &mut Session, db: &Db, a: &Account) -> AppResult<()> {
    let names: Vec<_> = s.list(Some(""), Some("*")).await?.try_collect().await?;
    let mut seen = HashSet::new();
    let mut roles = HashSet::new();
    for n in &names {
        let path = n.name().to_string();
        let delim = n.delimiter().unwrap_or("/").to_string();
        let shown = utf7_imap::decode_utf7_imap(path.clone());
        let last = shown.rsplit(delim.as_str()).next().unwrap_or(&shown).to_string();
        let mut r = role(n.attributes(), &path, &last);
        // one folder only per role
        if !r.is_empty() && !roles.insert(r) {
            r = "";
        }
        let selectable = !n.attributes().contains(&NameAttribute::NoSelect);
        db.folder_upsert(&a.id, &path, &shown, r, &delim, selectable)?;
        seen.insert(path);
    }
    if !seen.is_empty() {
        for f in db.folders(Some(&a.id))? {
            if !seen.contains(&f.path) {
                db.folder_remove(f.id)?;
            }
        }
    }
    Ok(())
}

/// "3,7:9" from a list of UIDs.
pub fn uid_set(uids: &[i64]) -> String {
    let mut v = uids.to_vec();
    v.sort_unstable();
    v.dedup();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
            j += 1;
        }
        out.push(if i == j { v[i].to_string() } else { format!("{}:{}", v[i], v[j]) });
        i = j + 1;
    }
    out.join(",")
}

fn flags_of(f: &async_imap::types::Fetch, m: &mut NewMsg, kw: &mut Vec<String>) {
    for fl in f.flags() {
        match fl {
            Flag::Seen => m.seen = true,
            Flag::Flagged => m.flagged = true,
            Flag::Answered => m.answered = true,
            Flag::Draft => m.draft = true,
            Flag::Custom(c) if c.eq_ignore_ascii_case("$Forwarded") => m.forwarded = true,
            Flag::Custom(c) => kw.push(c.to_string()),
            _ => {}
        }
    }
}

/// UIDs of a folder that a waiting operation moves or deletes: not to be added back.
fn leaving(db: &Db, account: &str, path: &str) -> AppResult<HashSet<i64>> {
    let mut out = HashSet::new();
    let mut at = 0;
    while let Some((id, j, _, _)) = db.op_next(account, at)? {
        at = id;
        if matches!(j["op"].as_str(), Some("move" | "delete")) && j["folder"].as_str() == Some(path) {
            out.extend(j["uids"].as_array().into_iter().flatten().filter_map(Value::as_i64));
        }
    }
    Ok(out)
}

fn apply_keywords(db: &Db, tags: &[(i64, String, String, String)], id: i64, kw: &[String]) -> AppResult<()> {
    let m = db.msg(id)?;
    for (t, _, _, k) in tags {
        let on = kw.iter().any(|x| x.eq_ignore_ascii_case(k));
        if on != m.tags.contains(t) {
            db.tag_set(&m, *t, on)?;
        }
    }
    Ok(())
}

#[derive(Default, Debug)]
pub struct Synced {
    /// messages that arrived since the last synchronisation (not the first one)
    pub new: Vec<i64>,
    pub changed: bool,
}

/// Brings the local copy of a folder up to date: new messages (newest first), deletions, flags.
/// `full`: flags of every message, not only of the most recent ones.
pub async fn sync_folder(s: &mut Session, db: &Db, a: &Account, f: &Folder, full: bool, progress: &(dyn Fn(usize, usize) + Sync)) -> AppResult<Synced> {
    let mbox = s.select(&f.path).await?;
    let validity = mbox.uid_validity.unwrap_or(0);
    let (known_validity, last_sync) = db.folder_state(f.id)?;
    if known_validity != validity && known_validity != 0 {
        db.folder_clear(f.id)?;
    }
    let mut out = Synced::default();
    let server: HashSet<i64> = if mbox.exists == 0 { HashSet::new() } else { s.uid_search("ALL").await?.into_iter().map(i64::from).collect() };
    let mut local = db.uids(f.id)?;
    let gone: Vec<i64> = local.iter().filter(|(u, _)| !server.contains(u)).map(|(_, v)| v.0).collect();
    if !gone.is_empty() {
        db.remove(&gone)?;
        local.retain(|u, _| server.contains(u));
        out.changed = true;
    }
    let tags = db.tags()?;

    let skip = leaving(db, &a.id, &f.path)?;
    let mut missing: Vec<i64> = server.iter().copied().filter(|u| !local.contains_key(u) && !skip.contains(u)).collect();
    missing.sort_unstable_by(|a, b| b.cmp(a));
    let total = missing.len();
    let mut done = 0;
    for chunk in missing.chunks(200) {
        let mut list = vec![];
        let mut kws = vec![];
        {
            let mut st = s.uid_fetch(uid_set(chunk), "(UID FLAGS INTERNALDATE RFC822.SIZE BODY.PEEK[HEADER])").await?;
            while let Some(x) = st.try_next().await? {
                let (Some(uid), Some(h)) = (x.uid, x.header()) else { continue };
                let mut m = mime::summary(h);
                let mut kw = vec![];
                flags_of(&x, &mut m, &mut kw);
                m.uid = uid.into();
                m.size = x.size.unwrap_or(0).into();
                let received = x.internal_date().map(|d| d.timestamp()).unwrap_or(0);
                // a missing or future date would put the message at the top for ever
                if m.date <= 0 || m.date > now() + 86400 {
                    m.date = received;
                }
                list.push(m);
                kws.push(kw);
            }
        }
        // oldest first: conversations are then linked in their natural order
        let mut both: Vec<_> = list.into_iter().zip(kws).collect();
        both.sort_by_key(|(m, _)| m.uid);
        for (m, kw) in both {
            let seen = m.seen;
            let ids = db.insert(&a.id, f.id, &[m])?;
            if let Some(id) = ids.first() {
                if !kw.is_empty() {
                    apply_keywords(db, &tags, *id, &kw)?;
                }
                if last_sync > 0 && !seen {
                    out.new.push(*id);
                }
            }
        }
        out.changed = true;
        done += chunk.len();
        progress(done, total);
    }

    // flags changed elsewhere (phone, webmail)
    let mut known: Vec<i64> = local.keys().copied().collect();
    known.sort_unstable_by(|a, b| b.cmp(a));
    if !full {
        known.truncate(1000);
    }
    let busy = db.op_next(&a.id, 0)?.is_some();
    if !busy {
        for chunk in known.chunks(1000) {
            let mut got = vec![];
            {
                let mut st = s.uid_fetch(uid_set(chunk), "(UID FLAGS)").await?;
                while let Some(x) = st.try_next().await? {
                    let mut m = NewMsg::default();
                    let mut kw = vec![];
                    flags_of(&x, &mut m, &mut kw);
                    if let Some(u) = x.uid {
                        got.push((i64::from(u), m, kw));
                    }
                }
            }
            // an action of the user during the request wins
            if db.op_next(&a.id, 0)?.is_some() {
                break;
            }
            for (uid, m, kw) in got {
                let Some(&(id, seen, flagged, answered)) = local.get(&uid) else { continue };
                for (col, old, new) in [("seen", seen, m.seen), ("flagged", flagged, m.flagged), ("answered", answered, m.answered)] {
                    if old != new {
                        db.set_flag(&[id], col, new)?;
                        out.changed = true;
                    }
                }
                if !kw.is_empty() || full {
                    apply_keywords(db, &tags, id, &kw)?;
                }
            }
        }
    }
    db.folder_synced(f.id, validity)?;
    Ok(out)
}

/// Keeps a body: search text, start of the text, attachments.
pub fn store_body(db: &Db, id: i64, raw: &[u8]) -> AppResult<()> {
    match MessageParser::default().parse(raw) {
        Some(m) => {
            let (text, snip) = mime::text_of(&m);
            db.set_body(id, raw, &text, &snip, &mime::attachments(&m))
        }
        None => db.set_body(id, raw, "", "", &[]),
    }
}

/// Downloads bodies of the selected folder: (local id, UID).
pub async fn fetch_bodies(s: &mut Session, db: &Db, list: &[(i64, i64)]) -> AppResult<usize> {
    let mut n = 0;
    let mut st = s.uid_fetch(uid_set(&list.iter().map(|l| l.1).collect::<Vec<_>>()), "(UID BODY.PEEK[])").await?;
    while let Some(x) = st.try_next().await? {
        if let (Some(u), Some(b)) = (x.uid, x.body())
            && let Some((id, _)) = list.iter().find(|l| l.1 == i64::from(u))
        {
            store_body(db, *id, b)?;
            n += 1;
        }
    }
    Ok(n)
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace(['\r', '\n'], "").replace('\\', "\\\\").replace('"', "\\\""))
}

/// Real UIDs of messages in the selected folder; a message without UID yet (just moved or
/// sent) is found by its Message-ID.
pub async fn resolve(s: &mut Session, uids: &[i64], mids: &[String]) -> AppResult<Vec<i64>> {
    let mut out = vec![];
    for (i, u) in uids.iter().enumerate() {
        if *u > 0 {
            out.push(*u);
        } else if let Some(m) = mids.get(i) {
            out.extend(s.uid_search(format!("HEADER MESSAGE-ID {}", quote(m))).await?.into_iter().map(i64::from));
        }
    }
    Ok(out)
}

async fn remove(s: &mut Session, set: &str, uidplus: bool) -> AppResult<()> {
    s.uid_store(set, "+FLAGS.SILENT (\\Deleted)").await?.try_collect::<Vec<_>>().await?;
    if uidplus {
        s.uid_expunge(set).await?.try_collect::<Vec<_>>().await?;
    } else {
        s.expunge().await?.try_collect::<Vec<_>>().await?;
    }
    Ok(())
}

/// Runs one waiting operation on the server.
pub async fn run_op(s: &mut Session, op: &Value, data: Option<&[u8]>) -> AppResult<()> {
    let str = |k: &str| op[k].as_str().unwrap_or_default();
    let kind = str("op");
    if kind == "append" {
        let flags = str("flags");
        s.append(str("folder"), (!flags.is_empty()).then_some(flags), None, data.unwrap_or_default()).await?;
        return Ok(());
    }
    s.select(str("folder")).await?;
    let uids: Vec<i64> = op["uids"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
    let mids: Vec<String> = op["mids"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(str::to_string)).collect();
    let uids = resolve(s, &uids, &mids).await?;
    if uids.is_empty() {
        return Ok(()); // already gone
    }
    let set = uid_set(&uids);
    match kind {
        "flag" => {
            let sign = if op["on"].as_bool().unwrap_or(true) { "+" } else { "-" };
            s.uid_store(&set, format!("{sign}FLAGS.SILENT ({})", str("flag"))).await?.try_collect::<Vec<_>>().await?;
        }
        "copy" => s.uid_copy(&set, str("to")).await?,
        "move" => {
            let caps = s.capabilities().await?;
            if caps.has_str("MOVE") {
                s.uid_mv(&set, str("to")).await?;
            } else {
                s.uid_copy(&set, str("to")).await?;
                remove(s, &set, caps.has_str("UIDPLUS")).await?;
            }
        }
        "delete" => {
            let plus = s.capabilities().await?.has_str("UIDPLUS");
            remove(s, &set, plus).await?;
        }
        _ => {}
    }
    Ok(())
}

/// What the INBOX looked like (messages, next id) the last time it was watched.
pub type Seen = Option<(u32, Option<u32>)>;

/// Waits for news of the INBOX (IDLE), at most 25 minutes. Gives the session back.
/// IDLE only tells what happens while it runs: a change since `seen` is news too.
pub async fn idle(mut s: Session, seen: &mut Seen) -> AppResult<(Session, bool)> {
    let m = s.select("INBOX").await?;
    let now = Some((m.exists, m.uid_next));
    if std::mem::replace(seen, now) != now {
        return Ok((s, true));
    }
    let mut h = s.idle();
    h.init().await?;
    let (fut, _stop) = h.wait_with_timeout(Duration::from_secs(25 * 60));
    let news = matches!(fut.await?, async_imap::extensions::idle::IdleResponse::NewData(_));
    let s = tokio::time::timeout(net::TIMEOUT, h.done()).await??;
    Ok((s, news))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets() {
        assert_eq!(uid_set(&[9, 3, 7, 8, 3]), "3,7:9");
        assert_eq!(uid_set(&[]), "");
    }

    #[test]
    fn roles() {
        assert_eq!(role(&[], "inbox", "inbox"), "inbox");
        assert_eq!(role(&[NameAttribute::Trash], "X", "X"), "trash");
        assert_eq!(role(&[], "INBOX/Éléments envoyés", "Éléments envoyés"), "sent");
        assert_eq!(role(&[], "Clients", "Clients"), "");
    }
}
