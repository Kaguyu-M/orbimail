//! Commands of the calendars, tasks and contacts.

use std::collections::HashMap;

use serde_json::Value;

use crate::commands::Eng;
use crate::dav::{self, Cal, Obj};
use crate::db::now;
use crate::engine::Engine;
use crate::error::{AppError, AppResult};
use crate::ical::{self, Attendee, Contact, Event};
use crate::model::*;
use crate::{mime, reader};

fn put(e: &Engine, o: &Obj) -> AppResult<i64> {
    let c = dav::cal(&e.db, o.cal_id)?;
    if c.readonly {
        return Err(AppError::Config(tr!("L'agenda « {} » est en lecture seule.", "The calendar “{}” is read-only.", c.name)));
    }
    dav::obj_put(&e.db, o, c.kind.ends_with("dav"))
}

/// Tells the interface, and sends the change to the server without waiting 10 minutes.
fn changed(e: &Eng<'_>, cal: i64) {
    e.sink.emit("cal-changed", Value::Null);
    if let Ok(c) = dav::cal(&e.db, cal)
        && c.kind.ends_with("dav")
    {
        let x = e.inner().clone();
        tokio::spawn(async move { x.sync_dav(Some(&c.account_id)).await });
    }
}

// ---- calendars

#[tauri::command]
pub async fn cals_list(e: Eng<'_>) -> AppResult<Vec<Cal>> {
    dav::cals(&e.db)
}

#[tauri::command]
pub async fn cal_save(e: Eng<'_>, cal: Cal) -> AppResult<i64> {
    let id = dav::cal_save(&e.db, &cal)?;
    if cal.kind == "ics" && cal.id == 0 {
        let c = dav::cal(&e.db, id)?;
        if let Err(x) = dav::sync_ics(&e.db, &c).await {
            dav::cal_delete(&e.db, id)?;
            return Err(x);
        }
    }
    e.sink.emit("cal-changed", Value::Null);
    Ok(id)
}

/// Removes a calendar from Orbimail (nothing is deleted on the server).
#[tauri::command]
pub async fn cal_delete(e: Eng<'_>, id: i64) -> AppResult<()> {
    dav::cal_delete(&e.db, id)?;
    e.sink.emit("cal-changed", Value::Null);
    Ok(())
}

/// Searches the calendars and address books of an account and adds the new ones.
#[tauri::command]
pub async fn dav_discover(e: Eng<'_>, account: String, url: String) -> AppResult<usize> {
    let mut a = e.db.account(&account)?;
    a.dav_url = url.trim().to_string();
    let d = dav::Dav::new(&a).await?;
    let found = d.discover(&a.dav_url, &a.id).await?;
    if found.is_empty() {
        return Err(AppError::NotFound(tr!("agenda ou carnet d'adresses à cette adresse", "calendar or address book at this address")));
    }
    let have = dav::cals(&e.db)?;
    let mut n = 0;
    for c in found.iter().filter(|c| !have.iter().any(|h| h.account_id == c.account_id && h.url == c.url)) {
        dav::cal_save(&e.db, c)?;
        n += 1;
    }
    e.db.account_save(&a)?;
    let x = e.inner().clone();
    tokio::spawn(async move { x.sync_dav(Some(&account)).await });
    e.sink.emit("cal-changed", Value::Null);
    Ok(n)
}

// ---- events and tasks

#[tauri::command]
pub async fn events(e: Eng<'_>, from: i64, to: i64) -> AppResult<Vec<Event>> {
    let vis: HashMap<i64, bool> = dav::cals(&e.db)?.into_iter().map(|c| (c.id, c.visible)).collect();
    let mut out = vec![];
    for o in dav::objs(&e.db, "VEVENT")?.iter().filter(|o| vis.get(&o.cal_id) == Some(&true)) {
        for mut x in ical::occurrences(&o.raw, from, to) {
            x.id = o.id;
            x.cal_id = o.cal_id;
            out.push(x);
        }
    }
    out.sort_by_key(|x| (x.start, !x.allday));
    Ok(out)
}

#[tauri::command]
pub async fn events_find(e: Eng<'_>, text: String) -> AppResult<Vec<Event>> {
    let q = text.to_lowercase();
    let mut out: Vec<Event> = dav::objs(&e.db, "VEVENT")?
        .iter()
        .filter_map(|o| {
            let mut x = ical::main_comp(&o.raw).as_ref().map(ical::event)?;
            (x.id, x.cal_id) = (o.id, o.cal_id);
            format!("{} {} {}", x.title, x.location, x.description).to_lowercase().contains(&q).then_some(x)
        })
        .collect();
    out.sort_by_key(|x| -x.start);
    out.truncate(100);
    Ok(out)
}

/// The event (or the whole series) as it is stored.
#[tauri::command]
pub async fn event_get(e: Eng<'_>, id: i64) -> AppResult<Event> {
    let o = dav::obj(&e.db, id)?;
    let mut x = ical::main_comp(&o.raw).as_ref().map(ical::event).unwrap_or_default();
    (x.id, x.cal_id) = (id, o.cal_id);
    Ok(x)
}

#[tauri::command]
pub async fn tasks(e: Eng<'_>) -> AppResult<Vec<Event>> {
    let vis: HashMap<i64, bool> = dav::cals(&e.db)?.into_iter().map(|c| (c.id, c.visible)).collect();
    Ok(dav::objs(&e.db, "VTODO")?
        .iter()
        .filter(|o| vis.get(&o.cal_id) == Some(&true))
        .filter_map(|o| {
            let mut x = ical::main_comp(&o.raw).as_ref().map(ical::event)?;
            (x.id, x.cal_id) = (o.id, o.cal_id);
            Some(x)
        })
        .collect())
}

/// Account that sends the invitations of an event: the organizer's, else the first one.
fn sender(e: &Engine, organizer: &str) -> AppResult<Account> {
    let all: Vec<Account> = e.db.accounts()?.into_iter().filter(|a| !a.smtp_host.is_empty()).collect();
    all.iter()
        .find(|a| a.email.eq_ignore_ascii_case(organizer))
        .or(all.first())
        .cloned()
        .ok_or_else(|| AppError::Config(tr!("Aucun compte pour envoyer les invitations", "No account to send the invitations")))
}

fn invite(e: &Engine, a: &Account, ev: &Event, raw: &str, method: &str, to: &[Attendee]) -> AppResult<()> {
    let to: Vec<String> = to.iter().filter(|t| !t.email.eq_ignore_ascii_case(&a.email)).map(|t| Addr { name: t.name.clone(), addr: t.email.clone() }.display()).collect();
    let Some(ics) = ical::itip(raw, method, None).filter(|_| !to.is_empty()) else { return Ok(()) };
    let esc = crate::clean::ammonia_escape;
    let when = chrono::DateTime::from_timestamp(ev.start, 0)
        .map(|d| if ev.allday { d.format("%d/%m/%Y").to_string() } else { d.with_timezone(&chrono::Local).format("%d/%m/%Y %H:%M").to_string() })
        .unwrap_or_default();
    let subject = if method == "CANCEL" { tr!("Annulé : {} ({when})", "Cancelled: {} ({when})", ev.title) } else { tr!("Invitation : {} ({when})", "Invitation: {} ({when})", ev.title) };
    let html = format!("<p><b>{}</b></p><p>{when}<br>{}</p><p>{}</p>", esc(&ev.title), esc(&ev.location), esc(&ev.description).replace('\n', "<br>"));
    e.queue(&Draft { account_id: a.id.clone(), to, subject, html, ics, ics_method: method.into(), ..Default::default() }, 0)?;
    Ok(())
}

/// Saves an event or a task. `at` > 0: only this date of a series is changed (it becomes an
/// event of its own). `notify`: the attendees receive the invitation.
#[tauri::command]
pub async fn event_save(e: Eng<'_>, event: Event, at: i64, notify: bool) -> AppResult<i64> {
    let mut ev = event;
    if !ev.todo && ev.end <= ev.start {
        ev.end = ev.start + if ev.allday { 86400 } else { 3600 };
    }
    let mut old = if ev.id > 0 { Some(dav::obj(&e.db, ev.id)?) } else { None };
    let before: Vec<Attendee> = old.as_ref().and_then(|o| ical::main_comp(&o.raw)).as_ref().map(ical::event).map(|x| x.attendees).unwrap_or_default();
    if at > 0
        && let Some(mut o) = old.take()
    {
        o.raw = ical::exclude(&o.raw, at);
        put(&e, &o)?;
        ev.id = 0;
        ev.uid.clear();
        ev.rrule.clear();
    }
    // moved to another calendar: created there, deleted here
    let moved = old.as_ref().filter(|o| o.cal_id != ev.cal_id).map(|o| o.id);
    if moved.is_some() {
        ev.id = 0;
    }
    if ev.uid.is_empty() {
        ev.uid = uuid::Uuid::new_v4().to_string();
    }
    if !ev.attendees.is_empty() && ev.organizer.addr.is_empty() {
        let a = sender(&e, "")?;
        ev.organizer = Addr { name: a.name.clone(), addr: a.email.clone() };
    }
    ev.sequence += 1;
    let raw = ical::merge(old.as_ref().map(|o| o.raw.as_str()).unwrap_or_default(), &ev);
    let mut o = if moved.is_some() { Obj::default() } else { old.unwrap_or_default() };
    (o.cal_id, o.uid, o.comp, o.raw) = (ev.cal_id, ev.uid.clone(), if ev.todo { "VTODO" } else { "VEVENT" }.into(), raw);
    let id = put(&e, &o)?;
    if let Some(m) = moved {
        let c = dav::obj(&e.db, m)?.cal_id;
        dav::obj_delete(&e.db, m)?;
        changed(&e, c);
    }
    if notify && !ev.attendees.is_empty() {
        let a = sender(&e, &ev.organizer.addr)?;
        invite(&e, &a, &ev, &o.raw, "REQUEST", &ev.attendees)?;
        let gone: Vec<Attendee> = before.into_iter().filter(|b| !ev.attendees.iter().any(|x| x.email.eq_ignore_ascii_case(&b.email))).collect();
        invite(&e, &a, &ev, &o.raw, "CANCEL", &gone)?;
    }
    changed(&e, ev.cal_id);
    Ok(id)
}

#[tauri::command]
pub async fn event_delete(e: Eng<'_>, id: i64, at: i64, notify: bool) -> AppResult<()> {
    let mut o = dav::obj(&e.db, id)?;
    let ev = ical::main_comp(&o.raw).as_ref().map(ical::event).unwrap_or_default();
    if dav::cal(&e.db, o.cal_id)?.readonly {
        return Err(AppError::Config(tr!("Cet agenda est en lecture seule.", "This calendar is read-only.")));
    }
    if at > 0 {
        o.raw = ical::exclude(&o.raw, at);
        put(&e, &o)?;
    } else {
        dav::obj_delete(&e.db, id)?;
        let mine = e.db.accounts()?.iter().any(|a| a.email.eq_ignore_ascii_case(&ev.organizer.addr));
        if notify && mine {
            invite(&e, &sender(&e, &ev.organizer.addr)?, &ev, &o.raw, "CANCEL", &ev.attendees)?;
        }
    }
    changed(&e, o.cal_id);
    Ok(())
}

/// Answers the invitation of a message (ACCEPTED, TENTATIVE, DECLINED), or applies what it
/// says: the answer of a guest, a cancellation.
#[tauri::command]
pub async fn invite_answer(e: Eng<'_>, id: i64, status: String, cal: i64) -> AppResult<()> {
    e.raw(id).await?;
    let raw = reader::clear_raw(&e.db, id)?;
    let text = mail_parser::MessageParser::default()
        .parse(&raw)
        .and_then(|m| m.parts.iter().find(|p| mail_parser::MimeHeaders::is_content_type(*p, "text", "calendar")).and_then(|p| p.text_contents().map(str::to_string)))
        .ok_or_else(|| AppError::NotFound(tr!("invitation", "invitation")))?;
    let (method, ev) = ical::invitation(&text).ok_or_else(|| AppError::NotFound(tr!("invitation", "invitation")))?;
    let m = e.db.msg(id)?;
    let a = e.db.account(&m.account_id)?;
    let known = dav::objs(&e.db, "VEVENT")?.into_iter().find(|o| o.uid == ev.uid);
    match method.as_str() {
        "CANCEL" => {
            let Some(o) = known else { return Ok(()) };
            // only the organizer may cancel
            let org = ical::main_comp(&o.raw).as_ref().map(ical::event).unwrap_or_default().organizer.addr;
            if !org.is_empty() && !org.eq_ignore_ascii_case(&m.from.addr) {
                return Err(AppError::Config(tr!("Cette annulation ne vient pas de l'organisateur ({org}).", "This cancellation does not come from the organizer ({org}).")));
            }
            dav::obj_delete(&e.db, o.id)?;
            changed(&e, o.cal_id);
        }
        "REPLY" => {
            let Some(mut o) = known else { return Err(AppError::NotFound(tr!("événement", "event"))) };
            let mut mine = ical::main_comp(&o.raw).as_ref().map(ical::event).unwrap_or_default();
            // a guest answers for themselves only
            for r in ev.attendees.iter().filter(|r| r.email.eq_ignore_ascii_case(&m.from.addr)) {
                if let Some(x) = mine.attendees.iter_mut().find(|x| x.email.eq_ignore_ascii_case(&r.email)) {
                    x.status = r.status.clone();
                }
            }
            o.raw = ical::merge(&o.raw, &mine);
            put(&e, &o)?;
            changed(&e, o.cal_id);
        }
        _ => {
            if !matches!(status.as_str(), "ACCEPTED" | "TENTATIVE" | "DECLINED") {
                return Err(AppError::Config(status));
            }
            let me = ev.attendees.iter().find(|x| x.email.eq_ignore_ascii_case(&a.email) || a.aliases.iter().any(|al| mime::mailbox(al).is_ok_and(|b| b.email.to_string().eq_ignore_ascii_case(&x.email)))).cloned();
            let me = Attendee { status: status.clone(), ..me.unwrap_or(Attendee { name: a.name.clone(), email: a.email.clone(), status: String::new() }) };
            if status == "DECLINED" {
                if let Some(o) = &known {
                    dav::obj_delete(&e.db, o.id)?;
                    changed(&e, o.cal_id);
                }
            } else {
                let mut mine = ev.clone();
                match mine.attendees.iter_mut().find(|x| x.email.eq_ignore_ascii_case(&me.email)) {
                    Some(x) => x.status = status.clone(),
                    None => mine.attendees.push(me.clone()),
                }
                let raw = ical::merge(&ical::without_method(&text), &mine);
                let mut o = known.unwrap_or(Obj { cal_id: cal, uid: ev.uid.clone(), comp: "VEVENT".into(), ..Default::default() });
                o.raw = raw;
                let c = o.cal_id;
                put(&e, &o)?;
                changed(&e, c);
            }
            if let Some(ics) = ical::itip(&text, "REPLY", Some(&me)).filter(|_| !ev.organizer.addr.is_empty() && !ev.organizer.addr.eq_ignore_ascii_case(&a.email)) {
                let word = match status.as_str() {
                    "ACCEPTED" => tr!("Accepté", "Accepted"),
                    "TENTATIVE" => tr!("Peut-être", "Tentative"),
                    _ => tr!("Refusé", "Declined"),
                };
                let d = Draft {
                    account_id: a.id.clone(),
                    to: vec![ev.organizer.addr.clone()],
                    subject: format!("{word} : {}", ev.title),
                    html: format!("<p>{word} — {}</p>", crate::clean::ammonia_escape(&ev.title)),
                    ics,
                    ics_method: "REPLY".into(),
                    reply_id: Some(id),
                    in_reply_to: m.mid.clone(),
                    ..Default::default()
                };
                e.queue(&d, 0)?;
            }
        }
    }
    Ok(())
}

// ---- contacts

#[tauri::command]
pub async fn contacts(e: Eng<'_>) -> AppResult<Vec<Contact>> {
    let vis: HashMap<i64, bool> = dav::cals(&e.db)?.into_iter().map(|c| (c.id, c.visible)).collect();
    let mut v: Vec<Contact> = dav::objs(&e.db, "VCARD")?
        .iter()
        .filter(|o| vis.get(&o.cal_id) == Some(&true))
        .filter_map(|o| {
            let mut k = ical::parse(&o.raw).first().map(ical::contact)?;
            (k.id, k.cal_id) = (o.id, o.cal_id);
            Some(k)
        })
        .collect();
    v.sort_by_key(|k| k.name.to_lowercase());
    Ok(v)
}

#[tauri::command]
pub async fn contact_save(e: Eng<'_>, contact: Contact) -> AppResult<i64> {
    let mut k = contact;
    if k.uid.is_empty() {
        k.uid = uuid::Uuid::new_v4().to_string();
    }
    let mut o = if k.id > 0 { dav::obj(&e.db, k.id)? } else { Obj::default() };
    let moved = (k.id > 0 && o.cal_id != k.cal_id).then_some((o.id, o.cal_id));
    let raw = ical::merge_contact(&o.raw, &k);
    if moved.is_some() {
        o = Obj::default();
    }
    (o.cal_id, o.uid, o.comp, o.raw) = (k.cal_id, k.uid.clone(), "VCARD".into(), raw);
    let id = put(&e, &o)?;
    if let Some((old, c)) = moved {
        dav::obj_delete(&e.db, old)?;
        changed(&e, c);
    }
    changed(&e, k.cal_id);
    Ok(id)
}

#[tauri::command]
pub async fn contact_delete(e: Eng<'_>, ids: Vec<i64>) -> AppResult<()> {
    for id in ids {
        let o = dav::obj(&e.db, id)?;
        if dav::cal(&e.db, o.cal_id)?.readonly {
            continue;
        }
        dav::obj_delete(&e.db, id)?;
        changed(&e, o.cal_id);
    }
    Ok(())
}

/// What is known of a person, for the side panel: card, last messages, next events.
#[tauri::command]
pub async fn person(e: Eng<'_>, addr: String) -> AppResult<Value> {
    let a = addr.to_lowercase();
    let card = dav::objs(&e.db, "VCARD")?.iter().find_map(|o| {
        let mut k = ical::parse(&o.raw).first().map(ical::contact)?;
        (k.id, k.cal_id) = (o.id, o.cal_id);
        k.emails.iter().any(|m| m.value.eq_ignore_ascii_case(&a)).then_some(k)
    });
    let last = e.db.list(&ListQuery { view: Some("all".into()), search: format!("from:\"{}\"", a.replace('"', "")), limit: 8, ..Default::default() })?;
    let t = now();
    let next: Vec<Event> = dav::objs(&e.db, "VEVENT")?
        .iter()
        .filter(|o| o.raw.to_lowercase().contains(&a))
        .flat_map(|o| {
            let id = o.id;
            ical::occurrences(&o.raw, t, t + 90 * 86400).into_iter().take(1).map(move |mut x| { x.id = id; x })
        })
        .collect();
    Ok(serde_json::json!({ "contact": card, "messages": last.rows, "total": last.total, "events": next }))
}
