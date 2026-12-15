//! POP3: downloads the messages not seen yet into the local INBOX of the account.

use std::collections::HashSet;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::db::{Db, now};
use crate::error::{AppError, AppResult};
use crate::model::*;
use crate::net::{self, Cred, Stream};

struct Pop(BufReader<Stream>);

impl Pop {
    async fn line(&mut self) -> AppResult<Vec<u8>> {
        let mut b = vec![];
        let n = tokio::time::timeout(net::TIMEOUT, self.0.read_until(b'\n', &mut b)).await??;
        if n == 0 {
            return Err(AppError::Net(tr!("le serveur a fermé la connexion", "the server closed the connection")));
        }
        Ok(b)
    }

    async fn cmd(&mut self, c: &str) -> AppResult<String> {
        if !c.is_empty() {
            self.0.get_mut().write_all(format!("{c}\r\n").as_bytes()).await?;
            self.0.get_mut().flush().await?;
        }
        let l = String::from_utf8_lossy(&self.line().await?).trim().to_string();
        match l.strip_prefix("+OK") {
            Some(r) => Ok(r.trim().to_string()),
            None => Err(AppError::Net(format!("POP3: {l}"))),
        }
    }

    /// Lines up to the final ".", leading dots removed.
    async fn multi(&mut self) -> AppResult<Vec<u8>> {
        let mut out = vec![];
        loop {
            let l = self.line().await?;
            if l == b".\r\n" || l == b".\n" {
                return Ok(out);
            }
            out.extend_from_slice(if l.starts_with(b"..") { &l[1..] } else { &l });
            if out.len() > 200 << 20 {
                return Err(AppError::Net(tr!("message trop gros", "message too large")));
            }
        }
    }
}

async fn open(a: &Account) -> AppResult<Pop> {
    let cred = net::credential(a, false).await?;
    let mut s: Stream = Box::new(net::tcp(&a.in_host, a.in_port).await?);
    if a.in_security == "tls" {
        s = net::tls(&a.in_host, s, a.insecure_tls).await?;
    }
    let mut p = Pop(BufReader::new(s));
    p.cmd("").await?;
    if a.in_security == "starttls" {
        p.cmd("STLS").await?;
        p = Pop(BufReader::new(net::tls(&a.in_host, p.0.into_inner(), a.insecure_tls).await?));
    }
    let login = if a.login.is_empty() { &a.email } else { &a.login };
    let auth = |e: AppError| AppError::Auth(e.to_string());
    match cred {
        Cred::Password(pw) => {
            if login.contains(['\r', '\n']) || pw.contains(['\r', '\n']) {
                return Err(AppError::Auth(tr!("caractère interdit", "forbidden character")));
            }
            p.cmd(&format!("USER {login}")).await.map_err(auth)?;
            p.cmd(&format!("PASS {pw}")).await.map_err(auth)?;
        }
        Cred::Token(t) => {
            use base64::Engine as _;
            let b = base64::engine::general_purpose::STANDARD.encode(net::xoauth2(login, &t));
            p.cmd(&format!("AUTH XOAUTH2 {b}")).await.map_err(auth)?;
        }
    }
    Ok(p)
}

pub async fn check(a: &Account) -> AppResult<()> {
    open(a).await?.cmd("QUIT").await?;
    Ok(())
}

/// Gives the local ids of the messages just received.
pub async fn sync(db: &Db, a: &Account) -> AppResult<Vec<i64>> {
    let inbox = local_folders(db, a)?;
    let mut p = open(a).await?;
    p.cmd("UIDL").await?;
    let list: Vec<(u32, String)> = String::from_utf8_lossy(&p.multi().await?)
        .lines()
        .filter_map(|l| l.split_once(' ').and_then(|(n, u)| Some((n.parse().ok()?, u.trim().to_string()))))
        .collect();
    let key = format!("pop:{}", a.id);
    let mut seen: HashSet<String> = db.kv(&key).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    let first = seen.is_empty();
    let mut new = vec![];
    for (n, uidl) in &list {
        if seen.contains(uidl) {
            continue;
        }
        p.cmd(&format!("RETR {n}")).await?;
        let raw = p.multi().await?;
        let mut m = crate::mime::summary(&raw);
        m.uid = db.local_uid(inbox)?;
        if m.date <= 0 || m.date > now() + 86400 {
            m.date = now();
        }
        if let Some(id) = db.insert(&a.id, inbox, &[m])?.first() {
            crate::imap::store_body(db, *id, &raw)?;
            if !first {
                new.push(*id);
            }
        }
        seen.insert(uidl.clone());
        // written at each message: a cut connection does not download everything again
        db.kv_set(&key, &serde_json::to_string(&seen)?)?;
        if a.pop_delete {
            p.cmd(&format!("DELE {n}")).await?;
        }
    }
    // forget the identifiers the server no longer has
    let there: HashSet<&String> = list.iter().map(|l| &l.1).collect();
    seen.retain(|s| there.contains(s));
    db.kv_set(&key, &serde_json::to_string(&seen)?)?;
    p.cmd("QUIT").await?;
    db.folder_synced(inbox, 1)?;
    Ok(new)
}

/// Folders of an account without folders on the server (POP3, local). Gives the INBOX.
pub fn local_folders(db: &Db, a: &Account) -> AppResult<i64> {
    let have = db.folders(Some(&a.id))?;
    if let Some(f) = have.iter().find(|f| f.role == "inbox") {
        return Ok(f.id);
    }
    let id = db.folder_upsert(&a.id, "INBOX", "INBOX", "inbox", "/", true)?;
    for (p, r) in [
        (tr!("Brouillons", "Drafts"), "drafts"),
        (tr!("Envoyés", "Sent"), "sent"),
        (tr!("Archives", "Archive"), "archive"),
        (tr!("Indésirables", "Junk"), "junk"),
        (tr!("Corbeille", "Trash"), "trash"),
    ] {
        db.folder_upsert(&a.id, &p, &p, r, "/", true)?;
    }
    Ok(id)
}
