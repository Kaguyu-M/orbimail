//! Junk filter that learns from the user: words seen in unwanted and wanted mail, combined with
//! Fisher's method (as SpamBayes and Bogofilter do). Everything stays in the local store.

use std::collections::HashSet;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::db::Db;
use crate::error::AppResult;
use crate::model::MsgRow;

/// Below this many examples of each kind, no opinion.
const ENOUGH: i64 = 20;
/// Moved to the junk folder from here on.
pub const LIMIT: f64 = 0.95;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct State {
    pub spam: i64,
    pub ham: i64,
    pub ready: bool,
}

/// What characterises a message, each once.
fn words(subject: &str, name: &str, addr: &str, body: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut add = |prefix: &str, text: &str, max: usize| {
        let mut n = 0;
        for w in text.split(|c: char| !c.is_alphanumeric() && !matches!(c, '$' | '€' | '%' | '!' | '-' | '\'')) {
            let w = w.trim_matches(['-', '\'']).to_lowercase();
            if (3..=24).contains(&w.chars().count()) && !w.chars().all(|c| c.is_ascii_digit()) && out.insert(format!("{prefix}{w}")) {
                n += 1;
                if n >= max {
                    return;
                }
            }
        }
    };
    add("s:", subject, 60);
    add("n:", name, 20);
    add("", body, 1500);
    let addr = addr.to_lowercase();
    if let Some((_, d)) = addr.split_once('@') {
        out.insert(format!("d:{d}"));
    }
    out.insert(format!("f:{addr}"));
    for u in body.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '(' | ')' | '"')).filter(|u| u.starts_with("http")).take(60) {
        if let Some(h) = url::Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_lowercase)) {
            out.insert(format!("u:{h}"));
        }
    }
    out
}

fn words_of(db: &Db, m: &MsgRow) -> HashSet<String> {
    let body: String = db.c().query_row("SELECT text_body FROM messages WHERE id=?", [m.id], |r| r.get(0)).unwrap_or_default();
    words(&m.subject, &m.from.name, &m.from.addr, &body)
}

pub fn state(db: &Db) -> AppResult<State> {
    let (spam, ham) = db.c().query_row("SELECT IFNULL(SUM(spam=1),0),IFNULL(SUM(spam=0),0) FROM spam_seen", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(State { spam, ham, ready: spam >= ENOUGH && ham >= ENOUGH })
}

/// Remembers a message as unwanted or wanted. The same one counts once; a change of mind is followed.
pub fn learn(db: &Db, m: &MsgRow, spam: bool) -> AppResult<bool> {
    let list = words_of(db, m);
    let mut c = db.c();
    let t = c.transaction()?;
    let before: Option<bool> = t.query_row("SELECT spam FROM spam_seen WHERE account_id=? AND mid=?", params![m.account_id, m.mid], |r| r.get(0)).optional()?;
    if before == Some(spam) {
        return Ok(false);
    }
    t.execute("INSERT OR REPLACE INTO spam_seen(account_id,mid,spam) VALUES(?,?,?)", params![m.account_id, m.mid, spam])?;
    {
        let mut add = t.prepare("INSERT INTO spam_words(word,spam,ham) VALUES(?1,?2,1-?2) ON CONFLICT(word) DO UPDATE SET spam=spam+?2,ham=ham+1-?2")?;
        let mut forget = t.prepare("UPDATE spam_words SET spam=MAX(0,spam-?2),ham=MAX(0,ham-1+?2) WHERE word=?1")?;
        for w in &list {
            if let Some(b) = before {
                forget.execute(params![w, b as i64])?;
            }
            add.execute(params![w, spam as i64])?;
        }
    }
    t.commit()?;
    Ok(true)
}

/// Probability that a message is unwanted, from 0 to 1; None while too little was learnt.
pub fn score(db: &Db, m: &MsgRow) -> AppResult<Option<f64>> {
    let s = state(db)?;
    if !s.ready {
        return Ok(None);
    }
    let list = words_of(db, m);
    let c = db.c();
    let mut st = c.prepare_cached("SELECT spam,ham FROM spam_words WHERE word=?")?;
    let mut found: Vec<f64> = vec![];
    for w in &list {
        let Some((a, b)) = st.query_row([w], |r| Ok((r.get::<_, f64>(0)?, r.get::<_, f64>(1)?))).optional()? else { continue };
        let (x, y) = (a / s.spam as f64, b / s.ham as f64);
        if a + b > 0.0 {
            // a word seen once says little: pulled towards 0.5
            found.push((0.45 * 0.5 + (a + b) * (x / (x + y))) / (0.45 + a + b));
        }
    }
    Ok(Some(combine(found)))
}

fn combine(mut p: Vec<f64>) -> f64 {
    p.retain(|x| (x - 0.5).abs() >= 0.1);
    p.sort_by(|a, b| (b - 0.5).abs().total_cmp(&(a - 0.5).abs()));
    p.truncate(150);
    if p.is_empty() {
        return 0.5;
    }
    // chance of seeing such a set of words by accident, on either side
    let chi = |sum: f64| -> f64 {
        let m = -sum; // half of -2 * sum
        let mut term = (-m).exp();
        let mut total = term;
        for i in 1..p.len() {
            term *= m / i as f64;
            total += term;
        }
        total.min(1.0)
    };
    let spam = 1.0 - chi(p.iter().map(|x| (1.0 - x).ln()).sum());
    let ham = 1.0 - chi(p.iter().map(|x| x.ln()).sum());
    (spam - ham + 1.0) / 2.0
}

/// Should this new message go to the junk folder? Never from somebody already written to, or known.
pub fn unwanted(db: &Db, m: &MsgRow) -> AppResult<bool> {
    let known: bool = db.c().query_row("SELECT EXISTS(SELECT 1 FROM seen_addr WHERE addr=lower(?) AND sent>0)", [&m.from.addr], |r| r.get(0))?;
    Ok(!known && score(db, m)?.is_some_and(|p| p >= LIMIT))
}

/// Learns from what is already sorted: the junk folders on one side, the mail read and kept on the
/// other, the latest 1000 of each.
pub fn learn_from_folders(db: &Db) -> AppResult<State> {
    for (spam, filter) in [(true, "f.role='junk'"), (false, "f.role NOT IN ('junk','trash','drafts','sent') AND m.seen=1")] {
        let ids: Vec<i64> = {
            let c = db.c();
            let mut st = c.prepare(&format!(
                "SELECT m.id FROM messages m JOIN folders f ON f.id=m.folder_id JOIN accounts a ON a.id=m.account_id
                 WHERE {filter} AND m.has_body=1 AND json_extract(a.json,'$.kind')<>'rss' ORDER BY m.date DESC LIMIT 1000"
            ))?;
            st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?
        };
        for m in db.msgs(&ids)? {
            learn(db, &m, spam)?;
        }
    }
    state(db)
}

pub fn forget(db: &Db) -> AppResult<()> {
    Ok(db.c().execute_batch("DELETE FROM spam_words; DELETE FROM spam_seen;")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(db: &Db, f: i64, n: i64, from: &str, subject: &str, body: &str) -> MsgRow {
        let raw = format!("From: {from}\r\nMessage-ID: <{f}-{n}@x>\r\nSubject: {subject}\r\n\r\n{body}\r\n");
        let mut m = crate::mime::summary(raw.as_bytes());
        m.uid = n;
        m.seen = true;
        let id = db.insert("a", f, &[m]).unwrap()[0];
        crate::imap::store_body(db, id, raw.as_bytes()).unwrap();
        db.msg(id).unwrap()
    }

    #[test]
    fn learns_and_changes_its_mind() {
        let (_d, db) = crate::db::tests::tmp();
        db.account_save(&crate::model::Account { id: "a".into(), kind: "imap".into(), ..Default::default() }).unwrap();
        let (inbox, junk) = (db.folder_upsert("a", "INBOX", "INBOX", "inbox", "/", true).unwrap(), db.folder_upsert("a", "Junk", "Junk", "junk", "/", true).unwrap());
        let things = ["pilules", "montres", "casino", "loterie", "crédit"];
        let works = ["réunion", "facture", "chantier", "planning", "devis"];
        for i in 0..25 {
            let (a, b) = (things[i % 5], works[i % 5]);
            put(&db, junk, i as i64 + 1, &format!("Promo <p{i}@gagner{}.biz>", i % 4), &format!("Offre {a} exceptionnelle !!!"), &format!("Cliquez vite http://gagner.biz/{i} pour vos {a} gratuites, offre limitée, argent facile"));
            put(&db, inbox, i as i64 + 1, &format!("Paul <paul{i}@bureau.fr>"), &format!("Point {b} du lundi"), &format!("Bonjour, voici le document sur {b} dont nous avions parlé. Cordialement, Paul"));
        }
        let new_spam = put(&db, inbox, 100, "Gain <x@autre.biz>", "Offre casino limitée", "Cliquez vite http://gagner.biz/a pour votre argent facile, offre gratuite");
        let new_ham = put(&db, inbox, 101, "Zoé <zoe@client.fr>", "Devis du chantier", "Bonjour, voici la facture dont nous avions parlé lundi. Cordialement");
        assert_eq!(score(&db, &new_spam).unwrap(), None);
        db.set_flag(&[new_spam.id, new_ham.id], "seen", false).unwrap();
        assert_eq!(learn_from_folders(&db).unwrap(), State { spam: 25, ham: 25, ready: true });
        assert!(unwanted(&db, &new_spam).unwrap() && !unwanted(&db, &new_ham).unwrap());
        assert!(score(&db, &new_ham).unwrap().unwrap() < 0.1);
        // somebody I write to is never filtered
        db.addr_seen(&new_spam.from, true).unwrap();
        assert!(!unwanted(&db, &new_spam).unwrap());
        // same message: counted once; change of mind: the first count is taken back
        assert!(learn(&db, &new_spam, true).unwrap() && !learn(&db, &new_spam, true).unwrap());
        let high = score(&db, &new_spam).unwrap().unwrap();
        assert!(learn(&db, &new_spam, false).unwrap());
        assert!(score(&db, &new_spam).unwrap().unwrap() < high);
        assert_eq!(state(&db).unwrap(), State { spam: 25, ham: 26, ready: true });
        forget(&db).unwrap();
        assert_eq!(state(&db).unwrap(), State::default());
    }
}
