//! RSS / Atom feeds, read like mail: one folder per feed in a "Flux RSS" account.

use std::time::Duration;

use serde_json::{Value, json};

use crate::clean::ammonia_escape as esc;
use crate::db::{Db, NewMsg, now};
use crate::error::{AppError, AppResult};
use crate::model::*;

pub const ACCOUNT: &str = "rss";

fn account(db: &Db) -> AppResult<()> {
    if db.account(ACCOUNT).is_err() {
        db.account_save(&Account { id: ACCOUNT.into(), kind: "rss".into(), label: tr!("Flux RSS", "RSS feeds"), enabled: true, color: "#c48a2c".into(), pos: 1000, ..Default::default() })?;
    }
    Ok(())
}

async fn get(url: &str) -> AppResult<(String, feed_rs::model::Feed)> {
    let c = reqwest::Client::builder().timeout(Duration::from_secs(30)).user_agent("Orbimail").build()?;
    let mut u = url::Url::parse(url)?;
    let link = regex::Regex::new(r#"(?i)<link\b[^>]*application/(?:rss|atom)\+xml[^>]*>"#).expect("constant");
    let href = regex::Regex::new(r#"(?i)href\s*=\s*["']([^"']+)"#).expect("constant");
    for _ in 0..2 {
        let r = c.get(u.clone()).send().await?.error_for_status()?;
        u = r.url().clone();
        let b = r.bytes().await?;
        if b.len() > 20 << 20 {
            break;
        }
        if let Ok(f) = feed_rs::parser::parse(&b[..]) {
            return Ok((u.to_string(), f));
        }
        // a web page: its feed is announced in a <link>
        let html = String::from_utf8_lossy(&b).into_owned();
        match link.find(&html).and_then(|l| href.captures(l.as_str())) {
            Some(h) => u = u.join(&h[1].replace("&amp;", "&"))?,
            None => break,
        }
    }
    Err(AppError::Other(tr!("Aucun flux RSS à cette adresse", "No RSS feed at this address")))
}

pub async fn add(db: &Db, url: &str) -> AppResult<i64> {
    let full = if url.contains("://") { url.trim().to_string() } else { format!("https://{}", url.trim()) };
    let (u, f) = get(&full).await?;
    account(db)?;
    let name = f.title.as_ref().map(|t| t.content.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| u.clone());
    let id = db.folder_upsert(ACCOUNT, &u, &name.replace('/', "-"), "", "/", true)?;
    db.lib_save("feed", &json!({ "id": u, "name": name, "folder": id }))?;
    store(db, id, &f)?;
    Ok(id)
}

pub fn remove(db: &Db, folder: i64) -> AppResult<()> {
    let f = db.folder(folder)?;
    db.lib_delete("feed", &f.path)?;
    db.folder_remove(folder)
}

fn store(db: &Db, folder: i64, f: &feed_rs::model::Feed) -> AppResult<usize> {
    let source = f.title.as_ref().map(|t| t.content.clone()).unwrap_or_default();
    let mut n = 0;
    for e in &f.entries {
        // keyed by folder too: the same article may be in two feeds
        let mid = format!("rss-{folder}-{}", e.id);
        let known: i64 = db.c().query_row("SELECT count(*) FROM thread_ids WHERE account_id=? AND mid=?", [ACCOUNT, &mid], |r| r.get(0))?;
        if known > 0 {
            continue; // also when it was deleted: it must not come back
        }
        let title = e.title.as_ref().map(|t| t.content.clone()).unwrap_or_default();
        let link = e.links.first().map(|l| l.href.clone()).unwrap_or_default();
        let body = e.content.as_ref().and_then(|c| c.body.clone()).or_else(|| e.summary.as_ref().map(|s| s.content.clone())).unwrap_or_default();
        let author = e.authors.first().map(|a| a.name.clone()).filter(|a| !a.is_empty()).unwrap_or_else(|| source.clone());
        let html = format!("<h2><a href=\"{}\">{}</a></h2>{body}", esc(&link), esc(&title));
        let raw = format!("Subject: =?utf-8?B?{}?=\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n{html}", {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode(&title)
        });
        let m = NewMsg {
            uid: db.local_uid(folder)?,
            mid,
            subject: title,
            from: Addr { name: author, addr: String::new() },
            date: e.published.or(e.updated).map(|d| d.timestamp()).unwrap_or_else(now),
            size: raw.len() as i64,
            ..Default::default()
        };
        if let Some(id) = db.insert(ACCOUNT, folder, &[m])?.first() {
            crate::imap::store_body(db, *id, raw.as_bytes())?;
            n += 1;
        }
    }
    Ok(n)
}

pub async fn sync(db: &Db) -> AppResult<usize> {
    let mut n = 0;
    for f in db.lib_list("feed")? {
        let (Some(u), Some(folder)) = (f["id"].as_str(), f["folder"].as_i64()) else { continue };
        match get(u).await {
            Ok((_, x)) => n += store(db, folder, &x)?,
            Err(e) => log::info!("feed {u}: {e}"),
        }
    }
    Ok(n)
}

pub fn list(db: &Db) -> AppResult<Vec<Value>> {
    db.lib_list("feed")
}

#[test]
fn articles_are_stored_once() {
    let (_d, db) = crate::db::tests::tmp();
    account(&db).unwrap();
    let f = db.folder_upsert(ACCOUNT, "u", "x", "", "/", true).unwrap();
    let x = feed_rs::parser::parse(&b"<rss version='2.0'><channel><title>Le Flux</title><item><title>Un &amp; deux</title><link>https://x.fr/1</link><guid>1</guid><description>&lt;p&gt;Texte&lt;/p&gt;</description></item></channel></rss>"[..]).unwrap();
    assert_eq!(store(&db, f, &x).unwrap(), 1);
    let l = db.list(&ListQuery { folder_id: Some(f), ..Default::default() }).unwrap();
    assert_eq!((l.rows[0].subject.as_str(), l.rows[0].from.name.as_str()), ("Un & deux", "Le Flux"));
    db.remove(&[l.rows[0].id]).unwrap();
    assert_eq!(store(&db, f, &x).unwrap(), 0);
}
