//! CalDAV and CardDAV: search of the calendars of an account, synchronisation both ways;
//! calendars published as an .ics address (read only).

use std::collections::HashMap;
use std::time::Duration;

use reqwest::{Method, StatusCode};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::db::{Db, now};
use crate::error::{AppError, AppResult};
use crate::ical;
use crate::model::Account;
use crate::net::{self, Cred};
use crate::xml::{self, Node};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Cal {
    pub id: i64,
    pub account_id: String,
    /// caldav | carddav | local | localbook | ics
    pub kind: String,
    pub url: String,
    pub name: String,
    pub color: String,
    pub visible: bool,
    pub readonly: bool,
    /// "VEVENT,VTODO" or "VCARD"
    pub comps: String,
    pub last_sync: i64,
    pub error: String,
}

pub fn cals(db: &Db) -> AppResult<Vec<Cal>> {
    let c = db.c();
    let mut st = c.prepare("SELECT id,account_id,kind,url,name,color,visible,readonly,comps,last_sync,error FROM cals ORDER BY account_id,id")?;
    let v = st
        .query_map([], |r| {
            Ok(Cal {
                id: r.get(0)?, account_id: r.get(1)?, kind: r.get(2)?, url: r.get(3)?, name: r.get(4)?, color: r.get(5)?,
                visible: r.get(6)?, readonly: r.get(7)?, comps: r.get(8)?, last_sync: r.get(9)?, error: r.get(10)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

pub fn cal(db: &Db, id: i64) -> AppResult<Cal> {
    cals(db)?.into_iter().find(|c| c.id == id).ok_or_else(|| AppError::NotFound(tr!("agenda", "calendar")))
}

pub fn cal_save(db: &Db, c: &Cal) -> AppResult<i64> {
    let x = db.c();
    if c.id > 0 {
        x.execute("UPDATE cals SET name=?,color=?,visible=?,url=? WHERE id=?", params![c.name, c.color, c.visible, c.url, c.id])?;
        return Ok(c.id);
    }
    x.execute(
        "INSERT INTO cals(account_id,kind,url,name,color,visible,readonly,comps) VALUES(?,?,?,?,?,1,?,?)",
        params![c.account_id, c.kind, c.url, c.name, c.color, c.readonly, c.comps],
    )?;
    Ok(x.last_insert_rowid())
}

pub fn cal_delete(db: &Db, id: i64) -> AppResult<()> {
    let c = db.c();
    c.execute("DELETE FROM objs WHERE cal_id=?", [id])?;
    c.execute("DELETE FROM cals WHERE id=?", [id])?;
    Ok(())
}

/// Event, task or card in the store.
#[derive(Debug, Clone, Default)]
pub struct Obj {
    pub id: i64,
    pub cal_id: i64,
    pub href: String,
    pub etag: String,
    pub uid: String,
    pub comp: String,
    pub raw: String,
}

pub fn obj(db: &Db, id: i64) -> AppResult<Obj> {
    db.c()
        .query_row("SELECT id,cal_id,href,etag,uid,comp,raw FROM objs WHERE id=? AND deleted=0", [id], |r| {
            Ok(Obj { id: r.get(0)?, cal_id: r.get(1)?, href: r.get(2)?, etag: r.get(3)?, uid: r.get(4)?, comp: r.get(5)?, raw: r.get(6)? })
        })
        .optional()?
        .ok_or_else(|| AppError::NotFound(tr!("élément", "item")))
}

pub fn objs(db: &Db, comp: &str) -> AppResult<Vec<Obj>> {
    let c = db.c();
    let mut st = c.prepare("SELECT id,cal_id,href,etag,uid,comp,raw FROM objs WHERE comp=? AND deleted=0")?;
    let v = st
        .query_map([comp], |r| Ok(Obj { id: r.get(0)?, cal_id: r.get(1)?, href: r.get(2)?, etag: r.get(3)?, uid: r.get(4)?, comp: r.get(5)?, raw: r.get(6)? }))?
        .collect::<Result<_, _>>()?;
    Ok(v)
}

/// Stores an object (id 0: new). `dirty`: to be sent to the server.
pub fn obj_put(db: &Db, o: &Obj, dirty: bool) -> AppResult<i64> {
    let (title, start, json) = if o.comp == "VCARD" {
        let k = ical::parse(&o.raw).first().map(ical::contact).unwrap_or_default();
        (k.name.clone(), 0, serde_json::to_string(&k)?)
    } else {
        let e = ical::main_comp(&o.raw).as_ref().map(ical::event).unwrap_or_default();
        (e.title.clone(), e.start, String::new())
    };
    let c = db.c();
    if o.id > 0 {
        c.execute(
            "UPDATE objs SET cal_id=?,href=?,etag=?,uid=?,comp=?,raw=?,json=?,title=?,start=?,dirty=?,deleted=0 WHERE id=?",
            params![o.cal_id, o.href, o.etag, o.uid, o.comp, o.raw, json, title, start, dirty, o.id],
        )?;
        return Ok(o.id);
    }
    c.execute(
        "INSERT INTO objs(cal_id,href,etag,uid,comp,raw,json,title,start,dirty) VALUES(?,?,?,?,?,?,?,?,?,?)",
        params![o.cal_id, o.href, o.etag, o.uid, o.comp, o.raw, json, title, start, dirty],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn obj_delete(db: &Db, id: i64) -> AppResult<()> {
    let o = obj(db, id)?;
    let remote = !o.href.is_empty() && cal(db, o.cal_id).is_ok_and(|c| c.kind.ends_with("dav"));
    let q = if remote { "UPDATE objs SET deleted=1,dirty=1 WHERE id=?" } else { "DELETE FROM objs WHERE id=?" };
    db.c().execute(q, [id])?;
    Ok(())
}

fn comp_of(raw: &str) -> Option<(String, String)> {
    let top = ical::parse(raw);
    let c = top.first()?;
    if c.name == "VCARD" {
        return Some(("VCARD".into(), c.text("UID")));
    }
    let m = ical::main_comp(raw)?;
    Some((m.name.clone(), m.text("UID")))
}

/// Cuts a file into objects: one per contact, one per event with its changed dates.
pub fn split_file(raw: &str) -> Vec<Obj> {
    let mut out: Vec<Obj> = vec![];
    let mut groups: Vec<(String, String, Vec<ical::Comp>)> = vec![];
    for top in ical::parse(raw) {
        if top.name == "VCARD" {
            let uid = Some(top.text("UID")).filter(|u| !u.is_empty()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            out.push(Obj { uid, comp: "VCARD".into(), raw: ical::write(&top), ..Default::default() });
            continue;
        }
        for c in top.comps.into_iter().filter(|c| matches!(c.name.as_str(), "VEVENT" | "VTODO")) {
            let uid = Some(c.text("UID")).filter(|u| !u.is_empty()).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
            match groups.iter_mut().find(|g| g.0 == uid) {
                Some(g) => g.2.push(c),
                None => groups.push((uid, c.name.clone(), vec![c])),
            }
        }
    }
    for (uid, comp, comps) in groups {
        let mut cal = ical::parse("BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Orbimail//FR\nEND:VCALENDAR").remove(0);
        cal.comps = comps;
        out.push(Obj { uid, comp, raw: ical::write(&cal), ..Default::default() });
    }
    out
}

// ---- protocol

pub struct Dav {
    http: reqwest::Client,
    cred: Cred,
    login: String,
}

impl Dav {
    pub async fn new(a: &Account) -> AppResult<Dav> {
        let cred = net::credential(a, false).await?;
        Ok(Dav {
            http: reqwest::Client::builder().timeout(Duration::from_secs(60)).danger_accept_invalid_certs(a.insecure_tls).user_agent("Orbimail").build()?,
            cred,
            login: if a.login.is_empty() { a.email.clone() } else { a.login.clone() },
        })
    }

    async fn req(&self, method: &str, u: &Url, depth: &str, body: String, headers: &[(&str, &str)]) -> AppResult<(StatusCode, HashMap<String, String>, String)> {
        let m = Method::from_bytes(method.as_bytes()).map_err(|e| AppError::Other(e.to_string()))?;
        let mut r = self.http.request(m, u.clone());
        r = match &self.cred {
            Cred::Password(p) => r.basic_auth(&self.login, Some(p)),
            Cred::Token(t) => r.bearer_auth(t),
        };
        if !depth.is_empty() {
            r = r.header("Depth", depth).header("Content-Type", "application/xml; charset=utf-8");
        }
        for (k, v) in headers {
            r = r.header(*k, *v);
        }
        let r = r.body(body).send().await?;
        let st = r.status();
        if st == StatusCode::UNAUTHORIZED {
            return Err(AppError::Auth(u.host_str().unwrap_or_default().to_string()));
        }
        let h = r.headers().iter().map(|(k, v)| (k.as_str().to_lowercase(), v.to_str().unwrap_or_default().to_string())).collect();
        Ok((st, h, r.text().await?))
    }

    async fn propfind(&self, u: &Url, depth: &str, props: &str) -> AppResult<Vec<Node>> {
        let b = format!(
            r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:r="urn:ietf:params:xml:ns:carddav" xmlns:a="http://apple.com/ns/ical/"><d:prop>{props}</d:prop></d:propfind>"#
        );
        let (st, _, t) = self.req("PROPFIND", u, depth, b, &[]).await?;
        if st != StatusCode::MULTI_STATUS {
            return Err(AppError::Net(format!("{} : HTTP {}", u.host_str().unwrap_or_default(), st.as_u16())));
        }
        Ok(xml::parse(&t)?.all("response").into_iter().cloned().collect())
    }

    async fn href_prop(&self, u: &Url, prop: &str, xml_name: &str) -> Option<Url> {
        let r = self.propfind(u, "0", &format!("<{xml_name}/>")).await.ok()?;
        let h = r.iter().find_map(|n| n.first(prop).and_then(|p| p.first("href")).map(|h| h.text.trim().to_string()))?;
        u.join(&h).ok()
    }

    /// Calendars, task lists and address books found from a base address; several, separated by a
    /// space, when calendars and contacts are two services (Google): one may fail.
    pub async fn discover(&self, bases: &str, account: &str) -> AppResult<Vec<Cal>> {
        let mut out: Vec<Cal> = vec![];
        let mut failed = None;
        for b in bases.split_whitespace() {
            match self.discover_one(b, account).await {
                Ok(l) => out.extend(l),
                Err(e) => failed = Some(e),
            }
        }
        match failed {
            Some(e) if out.is_empty() => Err(e),
            _ => Ok(out),
        }
    }

    async fn discover_one(&self, base: &str, account: &str) -> AppResult<Vec<Cal>> {
        let base = Url::parse(base)?;
        let mut tries = vec![base.clone()];
        tries.extend(["/.well-known/caldav", "/.well-known/carddav"].iter().filter_map(|p| base.join(p).ok()));
        // a wrong password must be said, not hidden behind "nothing found"
        if let Err(e @ AppError::Auth(_)) = self.propfind(&base, "0", "<d:current-user-principal/>").await {
            return Err(e);
        }
        let mut homes: Vec<Url> = vec![];
        for t in &tries {
            let p = match self.href_prop(t, "current-user-principal", "d:current-user-principal").await {
                Some(p) => p,
                // the base address may itself be the principal (Google)
                None if *t == base => base.clone(),
                None => continue,
            };
            for (n, x) in [("calendar-home-set", "c:calendar-home-set"), ("addressbook-home-set", "r:addressbook-home-set")] {
                if let Some(h) = self.href_prop(&p, n, x).await
                    && !homes.contains(&h)
                {
                    homes.push(h);
                }
            }
        }
        if homes.is_empty() {
            homes.push(base);
        }
        let mut out: Vec<Cal> = vec![];
        for h in homes {
            let list = self.propfind(&h, "1", "<d:resourcetype/><d:displayname/><a:calendar-color/><c:supported-calendar-component-set/><d:current-user-privilege-set/>").await?;
            for n in list {
                let Some(rt) = n.first("resourcetype") else { continue };
                let (calendar, book) = (rt.child("calendar").is_some(), rt.child("addressbook").is_some());
                if !calendar && !book {
                    continue;
                }
                let Ok(u) = h.join(&n.child_text("href")) else { continue };
                let comps = match n.first("supported-calendar-component-set") {
                    _ if book => "VCARD".to_string(),
                    Some(s) if !s.all("comp").is_empty() => s.all("comp").iter().map(|c| c.attr("name")).filter(|c| matches!(*c, "VEVENT" | "VTODO")).collect::<Vec<_>>().join(","),
                    _ => "VEVENT,VTODO".to_string(),
                };
                if comps.is_empty() || out.iter().any(|c| c.url == u.as_str()) {
                    continue;
                }
                let name = n.first("displayname").map(|d| d.text.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| {
                    u.path().trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string()
                });
                let color = n.first("calendar-color").map(|c| c.text.trim().chars().take(7).collect::<String>()).filter(|c| c.len() == 7).unwrap_or_else(|| "#9c6f3e".into());
                let rights = n.first("current-user-privilege-set");
                let readonly = rights.is_some_and(|r| !r.all("privilege").is_empty() && ["write", "write-content", "all", "bind"].iter().all(|w| r.first(w).is_none()));
                out.push(Cal { account_id: account.into(), kind: if book { "carddav" } else { "caldav" }.into(), url: u.into(), name, color, visible: true, readonly, comps, ..Default::default() });
            }
        }
        Ok(out)
    }

    /// Sends the local changes, then takes those of the server.
    pub async fn sync(&self, db: &Db, c: &Cal) -> AppResult<bool> {
        let base = Url::parse(&c.url)?;
        let mut changed = false;
        let dirty: Vec<(Obj, bool)> = {
            let x = db.c();
            let mut st = x.prepare("SELECT id,cal_id,href,etag,uid,comp,raw,deleted FROM objs WHERE cal_id=? AND dirty=1")?;
            st.query_map([c.id], |r| {
                Ok((Obj { id: r.get(0)?, cal_id: r.get(1)?, href: r.get(2)?, etag: r.get(3)?, uid: r.get(4)?, comp: r.get(5)?, raw: r.get(6)? }, r.get(7)?))
            })?
            .collect::<Result<_, _>>()?
        };
        for (mut o, deleted) in dirty {
            let fresh = o.href.is_empty();
            if fresh {
                let file: String = o.uid.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(80).collect();
                o.href = base.join(&format!("{file}.{}", if o.comp == "VCARD" { "vcf" } else { "ics" }))?.path().to_string();
            }
            let u = base.join(&o.href)?;
            let cond = if fresh { vec![("If-None-Match", "*")] } else if o.etag.is_empty() { vec![] } else { vec![("If-Match", o.etag.as_str())] };
            let (st, h) = if deleted {
                let (st, h, _) = self.req("DELETE", &u, "", String::new(), &cond).await?;
                (st, h)
            } else {
                let mut hd = cond.clone();
                hd.push(("Content-Type", if o.comp == "VCARD" { "text/vcard; charset=utf-8" } else { "text/calendar; charset=utf-8" }));
                let (st, h, _) = self.req("PUT", &u, "", o.raw.clone(), &hd).await?;
                (st, h)
            };
            changed = true;
            if deleted && (st.is_success() || st == StatusCode::NOT_FOUND || st == StatusCode::PRECONDITION_FAILED) {
                // changed elsewhere meanwhile: it comes back with its new content below
                db.c().execute("DELETE FROM objs WHERE id=?", [o.id])?;
            } else if st.is_success() {
                o.etag = h.get("etag").cloned().unwrap_or_default();
                obj_put(db, &o, false)?;
            } else if st == StatusCode::PRECONDITION_FAILED {
                // the server's version wins, the local one is kept beside it
                log::warn!("calendar: conflict on {}", o.uid);
                let mut copy = Obj { id: 0, href: String::new(), etag: String::new(), uid: uuid::Uuid::new_v4().to_string(), ..o.clone() };
                copy.raw = o.raw.replace(&format!("UID:{}", o.uid), &format!("UID:{}", copy.uid));
                obj_put(db, &copy, true)?;
                o.etag = String::new();
                obj_put(db, &o, false)?;
            } else {
                return Err(AppError::Net(tr!("le serveur refuse « {} » (HTTP {})", "the server refuses “{}” (HTTP {})", c.name, st.as_u16())));
            }
        }

        let mut server: HashMap<String, String> = HashMap::new();
        for n in self.propfind(&base, "1", "<d:getetag/><d:resourcetype/>").await? {
            if n.first("collection").is_some() {
                continue;
            }
            if let (Ok(u), Some(e)) = (base.join(&n.child_text("href")), n.first("getetag")) {
                server.insert(u.path().to_string(), e.text.trim().to_string());
            }
        }
        let local: HashMap<String, (i64, String)> = {
            let x = db.c();
            let mut st = x.prepare("SELECT href,id,etag FROM objs WHERE cal_id=? AND dirty=0 AND href<>''")?;
            st.query_map([c.id], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?.collect::<Result<_, _>>()?
        };
        for (h, (id, _)) in &local {
            if !server.contains_key(h) {
                db.c().execute("DELETE FROM objs WHERE id=?", [id])?;
                changed = true;
            }
        }
        let want: Vec<&String> = server.iter().filter(|(h, e)| local.get(*h).is_none_or(|l| l.1 != **e)).map(|(h, _)| h).collect();
        let (report, data) = if c.kind == "carddav" { ("r:addressbook-multiget", "address-data") } else { ("c:calendar-multiget", "calendar-data") };
        let pfx = &report[..1];
        for chunk in want.chunks(50) {
            let hrefs: String = chunk.iter().map(|h| format!("<d:href>{}</d:href>", xml::esc(h))).collect();
            let b = format!(
                r#"<?xml version="1.0"?><{report} xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:r="urn:ietf:params:xml:ns:carddav"><d:prop><d:getetag/><{pfx}:{data}/></d:prop>{hrefs}</{report}>"#
            );
            let (st, _, t) = self.req("REPORT", &base, "1", b, &[]).await?;
            if st != StatusCode::MULTI_STATUS {
                return Err(AppError::Net(format!("REPORT : HTTP {}", st.as_u16())));
            }
            for n in xml::parse(&t)?.all("response") {
                let Ok(u) = base.join(&n.child_text("href")) else { continue };
                let raw = n.first(data).map(|d| d.text.clone()).unwrap_or_default();
                let Some((comp, uid)) = comp_of(&raw) else { continue };
                let href = u.path().to_string();
                let id = local.get(&href).map(|l| l.0).unwrap_or(0);
                let etag = n.first("getetag").map(|e| e.text.trim().to_string()).unwrap_or_default();
                // written here during the request: the local change goes first next time
                let busy: bool = id > 0 && db.c().query_row("SELECT dirty FROM objs WHERE id=?", [id], |r| r.get(0)).optional()?.unwrap_or(false);
                if !busy {
                    obj_put(db, &Obj { id, cal_id: c.id, href, etag, uid, comp, raw }, false)?;
                    changed = true;
                }
            }
        }
        db.c().execute("UPDATE cals SET last_sync=?,error='' WHERE id=?", params![now(), c.id])?;
        Ok(changed)
    }
}

/// Calendar published at an address (school holidays, shared Google or Outlook calendar…).
pub async fn sync_ics(db: &Db, c: &Cal) -> AppResult<bool> {
    let u = c.url.replacen("webcal://", "https://", 1);
    let r = reqwest::Client::builder().timeout(Duration::from_secs(60)).build()?.get(&u).send().await?.error_for_status()?;
    let list = split_file(&r.text().await?);
    db.c().execute("DELETE FROM objs WHERE cal_id=?", [c.id])?;
    for mut o in list {
        o.cal_id = c.id;
        obj_put(db, &o, false)?;
    }
    db.c().execute("UPDATE cals SET last_sync=?,error='' WHERE id=?", params![now(), c.id])?;
    Ok(true)
}

/// Synchronises every remote calendar and address book. True when something changed.
pub async fn sync_all(db: &Db, only: Option<&str>) -> AppResult<bool> {
    let mut changed = false;
    let all = cals(db)?;
    for a in db.accounts()?.into_iter().filter(|a| a.enabled && only.is_none_or(|o| o == a.id)) {
        let mine: Vec<&Cal> = all.iter().filter(|c| c.account_id == a.id && c.kind.ends_with("dav")).collect();
        if mine.is_empty() {
            continue;
        }
        let d = Dav::new(&a).await;
        for c in mine {
            let r = match &d {
                Ok(d) => d.sync(db, c).await,
                Err(e) => Err(e.clone()),
            };
            match r {
                Ok(x) => changed |= x,
                Err(e) => {
                    db.c().execute("UPDATE cals SET error=? WHERE id=?", params![e.to_string(), c.id])?;
                    changed = true;
                }
            }
        }
    }
    for c in all.iter().filter(|c| c.kind == "ics" && only.is_none()) {
        match sync_ics(db, c).await {
            Ok(x) => changed |= x,
            Err(e) => {
                db.c().execute("UPDATE cals SET error=? WHERE id=?", params![e.to_string(), c.id])?;
            }
        }
    }
    Ok(changed)
}

#[test]
fn files_are_cut_into_objects() {
    let v = split_file("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20260101T000000Z\nEND:VEVENT\nBEGIN:VTODO\nUID:b\nEND:VTODO\nEND:VCALENDAR\nBEGIN:VCARD\nFN:x\nEND:VCARD");
    assert_eq!(v.iter().map(|o| o.comp.as_str()).collect::<Vec<_>>(), ["VCARD", "VEVENT", "VTODO"]);
    assert!(v[1].raw.contains("RECURRENCE-ID"));
}
