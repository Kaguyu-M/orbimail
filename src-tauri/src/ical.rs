//! iCalendar (events, tasks) and vCard (contacts): reading, changing without losing what
//! Orbimail does not know, repeated events.

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::db::now;
use crate::model::Addr;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Prop {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Comp {
    pub name: String,
    pub props: Vec<Prop>,
    pub comps: Vec<Comp>,
}

impl Prop {
    fn new(name: &str, value: String) -> Prop {
        Prop { name: name.into(), params: vec![], value }
    }
    fn with(mut self, k: &str, v: &str) -> Prop {
        self.params.push((k.into(), v.into()));
        self
    }
    pub fn param(&self, k: &str) -> &str {
        self.params.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str()).unwrap_or_default()
    }
    pub fn text(&self) -> String {
        unescape(&self.value)
    }
}

impl Comp {
    pub fn get(&self, n: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == n)
    }
    pub fn text(&self, n: &str) -> String {
        self.get(n).map(Prop::text).unwrap_or_default()
    }
    fn all<'a>(&'a self, n: &'a str) -> impl Iterator<Item = &'a Prop> {
        self.props.iter().filter(move |p| p.name == n)
    }
    /// Replaces every property of this name (none when `p` is empty).
    fn set(&mut self, n: &str, p: Vec<Prop>) {
        let at = self.props.iter().position(|x| x.name == n).unwrap_or(self.props.len());
        self.props.retain(|x| x.name != n);
        let at = at.min(self.props.len());
        self.props.splice(at..at, p);
    }
    fn set_text(&mut self, n: &str, v: &str) {
        self.set(n, if v.is_empty() { vec![] } else { vec![Prop::new(n, escape(v))] });
    }
}

pub fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace(['\n', '\r'], "\\n")
}
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}
/// Splits on a separator that is not escaped.
fn split(s: &str, sep: char) -> Vec<String> {
    let mut v = vec![String::new()];
    let mut esc = false;
    for c in s.chars() {
        if c == sep && !esc {
            v.push(String::new());
            continue;
        }
        esc = c == '\\' && !esc;
        if let Some(l) = v.last_mut() {
            l.push(c);
        }
    }
    v.iter().map(|x| unescape(x)).collect()
}

fn line(l: &str) -> Option<Prop> {
    let mut quoted = false;
    let mut cut = None;
    let mut parts = vec![0];
    for (i, c) in l.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => parts.push(i + 1),
            ':' if !quoted => {
                cut = Some(i);
                break;
            }
            _ => {}
        }
    }
    let cut = cut?;
    let mut p = Prop { value: l[cut + 1..].to_string(), ..Default::default() };
    for (n, &a) in parts.iter().enumerate() {
        let b = parts.get(n + 1).map(|x| x - 1).unwrap_or(cut);
        let s = &l[a..b];
        if n == 0 {
            // "item1.EMAIL" (Apple): the group is dropped
            p.name = s.rsplit('.').next().unwrap_or(s).to_uppercase();
        } else {
            let (k, v) = s.split_once('=').unwrap_or(("TYPE", s));
            p.params.push((k.to_uppercase(), v.trim_matches('"').to_string()));
        }
    }
    Some(p)
}

/// Components of a file (VCALENDAR, VCARD…).
pub fn parse(s: &str) -> Vec<Comp> {
    let mut lines: Vec<String> = vec![];
    for l in s.split('\n') {
        let l = l.trim_end_matches('\r');
        match (l.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(r), Some(prev)) => prev.push_str(r),
            _ => lines.push(l.to_string()),
        }
    }
    let mut stack = vec![Comp::default()];
    for l in lines {
        let Some(p) = line(&l) else { continue };
        match p.name.as_str() {
            "BEGIN" if stack.len() < 50 => stack.push(Comp { name: p.value.trim().to_uppercase(), ..Default::default() }),
            "END" if stack.len() > 1 => {
                if let Some(c) = stack.pop()
                    && let Some(top) = stack.last_mut()
                {
                    top.comps.push(c);
                }
            }
            _ => {
                if let Some(top) = stack.last_mut() {
                    top.props.push(p);
                }
            }
        }
    }
    stack.swap_remove(0).comps
}

fn fold(out: &mut String, l: &str) {
    let mut n = 0;
    for c in l.chars() {
        if n + c.len_utf8() > 73 {
            out.push_str("\r\n ");
            n = 1;
        }
        // a raw line break would add a property
        if c != '\r' && c != '\n' {
            out.push(c);
            n += c.len_utf8();
        }
    }
    out.push_str("\r\n");
}

pub fn write(c: &Comp) -> String {
    let mut o = String::new();
    put(c, &mut o);
    o
}
fn put(c: &Comp, o: &mut String) {
    fold(o, &format!("BEGIN:{}", c.name));
    for p in &c.props {
        let mut l = p.name.clone();
        for (k, v) in &p.params {
            let v = v.replace('"', "'");
            l.push_str(&if v.contains([':', ';', ',']) { format!(";{k}=\"{v}\"") } else { format!(";{k}={v}") });
        }
        fold(o, &format!("{l}:{}", p.value));
    }
    c.comps.iter().for_each(|x| put(x, o));
    fold(o, &format!("END:{}", c.name));
}

// ---- dates

/// Time zones named the Windows way by Outlook / Exchange.
fn zone(id: &str) -> Option<chrono_tz::Tz> {
    if let Ok(z) = id.trim_start_matches('/').parse() {
        return Some(z);
    }
    let z = match id {
        "Romance Standard Time" => "Europe/Paris",
        "W. Europe Standard Time" => "Europe/Berlin",
        "Central Europe Standard Time" => "Europe/Budapest",
        "Central European Standard Time" => "Europe/Warsaw",
        "GMT Standard Time" | "Greenwich Standard Time" => "Europe/London",
        "E. Europe Standard Time" | "FLE Standard Time" | "GTB Standard Time" => "Europe/Bucharest",
        "Russian Standard Time" => "Europe/Moscow",
        "Eastern Standard Time" => "America/New_York",
        "Central Standard Time" => "America/Chicago",
        "Mountain Standard Time" => "America/Denver",
        "Pacific Standard Time" => "America/Los_Angeles",
        "India Standard Time" => "Asia/Kolkata",
        "China Standard Time" => "Asia/Shanghai",
        "Tokyo Standard Time" => "Asia/Tokyo",
        "AUS Eastern Standard Time" => "Australia/Sydney",
        "UTC" => "UTC",
        _ => return None,
    };
    z.parse().ok()
}

pub fn local_zone() -> chrono_tz::Tz {
    iana_time_zone::get_timezone().ok().and_then(|z| z.parse().ok()).unwrap_or(chrono_tz::Europe::Paris)
}

/// (unix time, whole day). Whole days are given at midnight UTC.
fn when(p: &Prop, v: &str) -> Option<(i64, bool)> {
    let v = v.trim();
    if p.param("VALUE") == "DATE" || v.len() == 8 {
        let d = NaiveDate::parse_from_str(v.get(..8)?, "%Y%m%d").ok()?;
        return Some((d.and_hms_opt(0, 0, 0)?.and_utc().timestamp(), true));
    }
    let n = NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    if v.ends_with('Z') {
        return Some((n.and_utc().timestamp(), false));
    }
    let z = zone(p.param("TZID")).unwrap_or_else(local_zone);
    Some((z.from_local_datetime(&n).earliest().map(|d| d.timestamp()).unwrap_or_else(|| n.and_utc().timestamp()), false))
}

fn stamp(name: &str, t: i64, allday: bool, zoned: bool) -> Prop {
    let d = DateTime::<Utc>::from_timestamp(t, 0).unwrap_or_default();
    if allday {
        Prop::new(name, d.format("%Y%m%d").to_string()).with("VALUE", "DATE")
    } else if zoned {
        let z = local_zone();
        Prop::new(name, d.with_timezone(&z).format("%Y%m%dT%H%M%S").to_string()).with("TZID", z.name())
    } else {
        Prop::new(name, d.format("%Y%m%dT%H%M%SZ").to_string())
    }
}

/// "PT1H30M", "-P1D" → seconds.
fn duration(s: &str) -> i64 {
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.trim_start_matches('+')),
    };
    let (mut n, mut t) = (0i64, 0i64);
    for c in s.chars() {
        match c {
            '0'..='9' => n = n.saturating_mul(10).saturating_add(c as i64 - 48).min(1 << 30),
            'W' | 'D' | 'H' | 'M' | 'S' => {
                t += n * match c { 'W' => 604800, 'D' => 86400, 'H' => 3600, 'M' => 60, _ => 1 };
                n = 0;
            }
            _ => {}
        }
    }
    if neg { -t } else { t }
}

// ---- events and tasks

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Attendee {
    pub name: String,
    pub email: String,
    /// NEEDS-ACTION | ACCEPTED | DECLINED | TENTATIVE
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    /// local id of the object, 0 for a new one
    pub id: i64,
    pub cal_id: i64,
    pub uid: String,
    pub title: String,
    pub start: i64,
    pub end: i64,
    pub allday: bool,
    pub location: String,
    pub description: String,
    pub url: String,
    pub rrule: String,
    pub status: String,
    pub organizer: Addr,
    pub attendees: Vec<Attendee>,
    /// minutes before the start
    pub reminders: Vec<i64>,
    pub categories: Vec<String>,
    pub sequence: i64,
    /// task: date of completion (0: to do), percentage, priority 1 (high) … 9 (low)
    pub todo: bool,
    pub completed: i64,
    pub percent: i64,
    pub priority: i64,
    /// start of the original occurrence, for one date of a series
    pub recurrence: i64,
}

fn mailto(v: &str) -> String {
    let v = v.trim();
    if v.len() > 7 && v[..7.min(v.len())].eq_ignore_ascii_case("mailto:") { v[7..].to_string() } else { v.to_string() }
}

pub fn event(c: &Comp) -> Event {
    let todo = c.name == "VTODO";
    let (start, allday) = c.get("DTSTART").and_then(|p| when(p, &p.value)).unwrap_or((0, false));
    let due = c.get(if todo { "DUE" } else { "DTEND" }).and_then(|p| when(p, &p.value));
    let end = match (due, c.get("DURATION")) {
        (Some((e, _)), _) => e,
        (None, Some(d)) if start > 0 => start + duration(&d.value),
        _ if todo => 0,
        _ if allday => start + 86400,
        _ => start,
    };
    Event {
        uid: c.text("UID"),
        title: c.text("SUMMARY"),
        start,
        end: if todo { end } else { end.max(start) },
        allday: allday || todo && start == 0 && due.is_some_and(|d| d.1),
        location: c.text("LOCATION"),
        description: c.text("DESCRIPTION"),
        url: c.get("URL").map(|p| p.value.clone()).unwrap_or_default(),
        rrule: c.get("RRULE").map(|p| p.value.clone()).unwrap_or_default(),
        status: c.text("STATUS"),
        organizer: c.get("ORGANIZER").map(|p| Addr { name: p.param("CN").into(), addr: mailto(&p.value) }).unwrap_or_default(),
        attendees: c
            .all("ATTENDEE")
            .map(|p| Attendee { name: p.param("CN").into(), email: mailto(&p.value), status: if p.param("PARTSTAT").is_empty() { "NEEDS-ACTION".into() } else { p.param("PARTSTAT").to_uppercase() } })
            .collect(),
        reminders: c
            .comps
            .iter()
            .filter(|a| a.name == "VALARM")
            .filter_map(|a| a.get("TRIGGER"))
            .filter(|t| t.value.contains('P'))
            .map(|t| -duration(&t.value) / 60)
            .collect(),
        categories: c.all("CATEGORIES").flat_map(|p| split(&p.value, ',')).filter(|s| !s.is_empty()).collect(),
        sequence: c.text("SEQUENCE").parse().unwrap_or(0),
        todo,
        completed: if c.text("STATUS") == "COMPLETED" { c.get("COMPLETED").and_then(|p| when(p, &p.value)).map(|w| w.0).unwrap_or(1) } else { 0 },
        percent: c.text("PERCENT-COMPLETE").parse().unwrap_or(0),
        priority: c.text("PRIORITY").parse().unwrap_or(0),
        recurrence: c.get("RECURRENCE-ID").and_then(|p| when(p, &p.value)).map(|w| w.0).unwrap_or(0),
        ..Default::default()
    }
}

fn is_entry(c: &Comp) -> bool {
    matches!(c.name.as_str(), "VEVENT" | "VTODO")
}

/// Main component (the series, not one of its changed dates) of a calendar object.
pub fn main_comp(raw: &str) -> Option<Comp> {
    let cal = parse(raw).into_iter().find(|c| c.name == "VCALENDAR")?;
    let i = cal.comps.iter().position(|c| is_entry(c) && c.get("RECURRENCE-ID").is_none()).or_else(|| cal.comps.iter().position(is_entry))?;
    cal.comps.into_iter().nth(i)
}

fn calendar(comp: Vec<Comp>, method: &str) -> Comp {
    let mut props = vec![Prop::new("VERSION", "2.0".into()), Prop::new("PRODID", "-//Orbimail//FR".into()), Prop::new("CALSCALE", "GREGORIAN".into())];
    if !method.is_empty() {
        props.push(Prop::new("METHOD", method.into()));
    }
    Comp { name: "VCALENDAR".into(), props, comps: comp }
}

/// Writes an event over its previous form: what Orbimail does not know is kept.
pub fn merge(raw: &str, e: &Event) -> String {
    let mut cal = parse(raw).into_iter().find(|c| c.name == "VCALENDAR").unwrap_or_else(|| calendar(vec![], ""));
    let name = if e.todo { "VTODO" } else { "VEVENT" };
    let at = match cal.comps.iter().position(|c| c.name == name && c.get("RECURRENCE-ID").is_none()) {
        Some(i) => i,
        None => {
            cal.comps.push(Comp { name: name.into(), ..Default::default() });
            cal.comps.len() - 1
        }
    };
    fill(&mut cal.comps[at], e);
    write(&cal)
}

fn fill(c: &mut Comp, e: &Event) {
    let old = event(c);
    c.set_text("UID", &e.uid);
    c.set("DTSTAMP", vec![stamp("DTSTAMP", now(), false, false)]);
    c.set("LAST-MODIFIED", vec![stamp("LAST-MODIFIED", now(), false, false)]);
    c.set_text("SUMMARY", &e.title);
    c.set_text("LOCATION", &e.location);
    c.set_text("DESCRIPTION", &e.description);
    if old.url != e.url {
        c.set("URL", if e.url.is_empty() { vec![] } else { vec![Prop::new("URL", e.url.clone())] });
    }
    let zoned = !e.rrule.is_empty();
    // dates left alone keep their own time zone
    if (old.start, old.allday) != (e.start, e.allday) || old.rrule.is_empty() == zoned {
        c.set("DTSTART", if e.start == 0 { vec![] } else { vec![stamp("DTSTART", e.start, e.allday, zoned)] });
        if old.start != e.start {
            c.set("EXDATE", vec![]);
        }
    }
    let end = if e.todo { "DUE" } else { "DTEND" };
    if (old.end, old.allday) != (e.end, e.allday) || c.get(end).is_none() || old.rrule.is_empty() == zoned {
        c.set("DURATION", vec![]);
        c.set(end, if e.end == 0 { vec![] } else { vec![stamp(end, e.end, e.allday, zoned)] });
    }
    c.set("RRULE", if e.rrule.is_empty() { vec![] } else { vec![Prop::new("RRULE", e.rrule.replace(['\r', '\n'], ""))] });
    c.set("SEQUENCE", vec![Prop::new("SEQUENCE", e.sequence.to_string())]);
    if !e.categories.is_empty() || !old.categories.is_empty() {
        c.set("CATEGORIES", if e.categories.is_empty() { vec![] } else { vec![Prop::new("CATEGORIES", e.categories.iter().map(|x| escape(x)).collect::<Vec<_>>().join(","))] });
    }
    if old.attendees != e.attendees {
        let list = e.attendees.iter().map(|a| {
            let p = Prop::new("ATTENDEE", format!("mailto:{}", a.email));
            let p = if a.name.is_empty() { p } else { p.with("CN", &a.name) };
            p.with("PARTSTAT", if a.status.is_empty() { "NEEDS-ACTION" } else { &a.status }).with("ROLE", "REQ-PARTICIPANT").with("RSVP", "TRUE")
        });
        c.set("ATTENDEE", list.collect());
    }
    if !e.organizer.addr.is_empty() && old.organizer.addr != e.organizer.addr {
        c.set("ORGANIZER", vec![Prop::new("ORGANIZER", format!("mailto:{}", e.organizer.addr)).with("CN", &e.organizer.name)]);
    }
    if e.todo {
        c.set("STATUS", vec![Prop::new("STATUS", if e.completed > 0 { "COMPLETED" } else if e.percent > 0 { "IN-PROCESS" } else { "NEEDS-ACTION" }.into())]);
        c.set("COMPLETED", if e.completed > 0 { vec![stamp("COMPLETED", e.completed, false, false)] } else { vec![] });
        c.set("PERCENT-COMPLETE", vec![Prop::new("PERCENT-COMPLETE", if e.completed > 0 { 100 } else { e.percent.min(99) }.to_string())]);
        c.set("PRIORITY", if e.priority > 0 { vec![Prop::new("PRIORITY", e.priority.to_string())] } else { vec![] });
    } else if !e.status.is_empty() {
        c.set("STATUS", vec![Prop::new("STATUS", escape(&e.status))]);
    }
    if old.reminders != e.reminders {
        c.comps.retain(|a| a.name != "VALARM");
        for m in &e.reminders {
            c.comps.push(Comp {
                name: "VALARM".into(),
                props: vec![Prop::new("ACTION", "DISPLAY".into()), Prop::new("DESCRIPTION", escape(&e.title)), Prop::new("TRIGGER", format!("-PT{m}M"))],
                comps: vec![],
            });
        }
    }
}

/// Invitation, cancellation or answer to send by mail.
pub fn itip(raw: &str, method: &str, only: Option<&Attendee>) -> Option<String> {
    let mut c = main_comp(raw)?;
    c.comps.clear(); // the reminders are personal
    if let Some(a) = only {
        let p = Prop::new("ATTENDEE", format!("mailto:{}", a.email)).with("PARTSTAT", &a.status);
        c.set("ATTENDEE", vec![if a.name.is_empty() { p } else { p.with("CN", &a.name) }]);
        c.set("DTSTAMP", vec![stamp("DTSTAMP", now(), false, false)]);
    }
    if method == "CANCEL" {
        c.set("STATUS", vec![Prop::new("STATUS", "CANCELLED".into())]);
    }
    Some(write(&calendar(vec![c], method)))
}

/// Method and event of an invitation received by mail.
pub fn invitation(raw: &str) -> Option<(String, Event)> {
    let cal = parse(raw).into_iter().find(|c| c.name == "VCALENDAR")?;
    let e = cal.comps.iter().find(|c| is_entry(c))?;
    Some((cal.text("METHOD").to_uppercase(), event(e)))
}

/// Without its METHOD, as a calendar server wants it.
pub fn without_method(raw: &str) -> String {
    match parse(raw).into_iter().find(|c| c.name == "VCALENDAR") {
        Some(mut c) => {
            c.set("METHOD", vec![]);
            write(&c)
        }
        None => raw.to_string(),
    }
}

/// Takes one date out of a series.
pub fn exclude(raw: &str, at: i64) -> String {
    let Some(mut cal) = parse(raw).into_iter().find(|c| c.name == "VCALENDAR") else { return raw.into() };
    cal.comps.retain(|c| !(is_entry(c) && c.get("RECURRENCE-ID").and_then(|p| when(p, &p.value)).is_some_and(|w| w.0 == at)));
    if let Some(c) = cal.comps.iter_mut().find(|c| is_entry(c)) {
        let start = c.get("DTSTART").cloned().unwrap_or_default();
        let z = zone(start.param("TZID"));
        let allday = when(&start, &start.value).is_some_and(|w| w.1);
        let p = match z {
            Some(z) if !allday => {
                Prop::new("EXDATE", z.timestamp_opt(at, 0).earliest().map(|d| d.format("%Y%m%dT%H%M%S").to_string()).unwrap_or_default()).with("TZID", start.param("TZID"))
            }
            _ => stamp("EXDATE", at, allday, false),
        };
        c.props.push(p);
    }
    write(&cal)
}

/// Dates of an object between two times: the event itself, or the dates of the series.
pub fn occurrences(raw: &str, from: i64, to: i64) -> Vec<Event> {
    let Some(cal) = parse(raw).into_iter().find(|c| c.name == "VCALENDAR") else { return vec![] };
    let Some(m) = cal.comps.iter().find(|c| c.name == "VEVENT" && c.get("RECURRENCE-ID").is_none()).or_else(|| cal.comps.iter().find(|c| c.name == "VEVENT")) else {
        return vec![];
    };
    let e = event(m);
    let hit = |e: &Event| e.start < to && (e.end > from || e.start >= from);
    if e.rrule.is_empty() {
        return if hit(&e) { vec![e] } else { vec![] };
    }
    let changed: Vec<Event> = cal.comps.iter().filter(|c| c.name == "VEVENT" && c.get("RECURRENCE-ID").is_some()).map(event).collect();
    let out_of_series: Vec<i64> = m.all("EXDATE").flat_map(|p| p.value.split(',').filter_map(|v| when(p, v)).map(|w| w.0).collect::<Vec<_>>()).collect();
    let z = m.get("DTSTART").and_then(|p| zone(p.param("TZID")));
    let start = match (z, e.allday) {
        (Some(z), false) => z.timestamp_opt(e.start, 0).earliest().map(|d| format!("DTSTART;TZID={}:{}", z.name(), d.format("%Y%m%dT%H%M%S"))),
        _ => DateTime::<Utc>::from_timestamp(e.start, 0).map(|d| format!("DTSTART:{}", d.format("%Y%m%dT%H%M%SZ"))),
    }
    .unwrap_or_default();
    let set: Option<rrule::RRuleSet> = format!("{start}\nRRULE:{}", until_utc(&e.rrule)).parse().ok();
    let len = e.end - e.start;
    let mut v = vec![];
    if let Some(set) = set {
        let t = |s: i64| rrule::Tz::UTC.timestamp_opt(s, 0).earliest().unwrap_or_else(|| rrule::Tz::UTC.timestamp_opt(0, 0).unwrap());
        for d in set.after(t(from - len - 1)).before(t(to)).all(1000).dates {
            let s = d.timestamp();
            if out_of_series.contains(&s) || changed.iter().any(|c| c.recurrence == s) {
                continue;
            }
            v.push(Event { start: s, end: s + len, recurrence: s, ..e.clone() });
        }
    } else {
        v.push(e.clone());
    }
    v.extend(changed);
    v.retain(hit);
    v.sort_by_key(|e| e.start);
    v
}

/// UNTIL as a date, refused by the library when DTSTART has a time: made a UTC time.
fn until_utc(r: &str) -> String {
    r.split(';')
        .map(|p| match p.split_once('=') {
            Some((k, v)) if k.eq_ignore_ascii_case("UNTIL") && v.len() == 8 => format!("UNTIL={v}T235959Z"),
            Some((k, v)) if k.eq_ignore_ascii_case("UNTIL") && !v.ends_with('Z') => format!("UNTIL={v}Z"),
            _ => p.to_string(),
        })
        .collect::<Vec<_>>()
        .join(";")
}

// ---- contacts

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Field {
    pub kind: String,
    pub value: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Contact {
    pub id: i64,
    pub cal_id: i64,
    pub uid: String,
    pub name: String,
    pub first: String,
    pub last: String,
    pub org: String,
    pub job: String,
    pub emails: Vec<Field>,
    pub phones: Vec<Field>,
    pub address: String,
    pub birthday: String,
    pub url: String,
    pub note: String,
    /// data: address
    pub photo: String,
    pub categories: Vec<String>,
    /// distribution list: addresses of its members
    pub group: bool,
    pub members: Vec<String>,
}

fn fields(c: &Comp, n: &str) -> Vec<Field> {
    c.all(n)
        .map(|p| {
            let t = p.params.iter().filter(|(k, _)| k == "TYPE").flat_map(|(_, v)| v.split(',')).map(str::to_lowercase).collect::<Vec<_>>();
            let kind = ["work", "home", "cell", "mobile", "fax"].iter().find(|k| t.iter().any(|x| x == *k)).copied().unwrap_or("");
            Field { kind: if kind == "mobile" { "cell".into() } else { kind.into() }, value: p.text().trim_start_matches("tel:").to_string() }
        })
        .filter(|f| !f.value.is_empty())
        .collect()
}

pub fn contact(c: &Comp) -> Contact {
    let n = c.get("N").map(|p| split(&p.value, ';')).unwrap_or_default();
    let part = |i: usize| n.get(i).cloned().unwrap_or_default();
    let photo = c.get("PHOTO").map(|p| {
        if p.value.starts_with("data:image/") {
            p.value.clone()
        } else if p.param("ENCODING").eq_ignore_ascii_case("b") || p.param("ENCODING").eq_ignore_ascii_case("base64") {
            let t = p.param("TYPE").to_lowercase();
            format!("data:image/{};base64,{}", if t.is_empty() { "jpeg" } else { t.trim_start_matches("image/") }, p.value.replace(' ', ""))
        } else {
            String::new()
        }
    });
    let mut k = Contact {
        uid: c.text("UID"),
        name: c.text("FN"),
        last: part(0),
        first: part(1),
        org: c.get("ORG").map(|p| split(&p.value, ';').join(" ").trim().to_string()).unwrap_or_default(),
        job: c.text("TITLE"),
        emails: fields(c, "EMAIL"),
        phones: fields(c, "TEL"),
        address: c.get("ADR").map(|p| split(&p.value, ';').into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n")).unwrap_or_default(),
        birthday: c.text("BDAY"),
        url: c.text("URL"),
        note: c.text("NOTE"),
        photo: photo.unwrap_or_default(),
        categories: c.get("CATEGORIES").map(|p| split(&p.value, ',')).unwrap_or_default(),
        group: c.text("KIND").eq_ignore_ascii_case("group") || c.text("X-ADDRESSBOOKSERVER-KIND").eq_ignore_ascii_case("group"),
        members: c.all("MEMBER").map(|p| mailto(&p.value)).filter(|m| m.contains('@')).collect(),
        ..Default::default()
    };
    if k.name.is_empty() {
        k.name = format!("{} {}", k.first, k.last).trim().to_string();
    }
    if k.name.is_empty() {
        k.name = if k.org.is_empty() { k.emails.first().map(|e| e.value.clone()).unwrap_or_default() } else { k.org.clone() };
    }
    k
}

/// Writes a contact over its previous card: unknown properties are kept.
pub fn merge_contact(raw: &str, k: &Contact) -> String {
    let mut c = parse(raw).into_iter().find(|c| c.name == "VCARD").unwrap_or_else(|| Comp { name: "VCARD".into(), props: vec![Prop::new("VERSION", "3.0".into())], comps: vec![] });
    let old = contact(&c);
    c.set_text("UID", &k.uid);
    c.set_text("FN", &k.name);
    c.set("N", vec![Prop::new("N", format!("{};{};;;", escape(&k.last), escape(&k.first)))]);
    if old.org != k.org {
        c.set_text("ORG", &k.org);
    }
    c.set_text("TITLE", &k.job);
    c.set_text("NOTE", &k.note);
    c.set_text("URL", &k.url);
    c.set_text("BDAY", &k.birthday);
    if old.address != k.address {
        c.set("ADR", if k.address.is_empty() { vec![] } else { vec![Prop::new("ADR", format!(";;{};;;;", escape(&k.address)))] });
    }
    for (n, a, b) in [("EMAIL", &old.emails, &k.emails), ("TEL", &old.phones, &k.phones)] {
        if a != b {
            c.set(n, b.iter().filter(|f| !f.value.trim().is_empty()).map(|f| {
                let p = Prop::new(n, escape(f.value.trim()));
                if f.kind.is_empty() { p } else { p.with("TYPE", &f.kind.to_uppercase()) }
            }).collect());
        }
    }
    if old.categories != k.categories {
        c.set("CATEGORIES", if k.categories.is_empty() { vec![] } else { vec![Prop::new("CATEGORIES", k.categories.iter().map(|x| escape(x)).collect::<Vec<_>>().join(","))] });
    }
    if k.group {
        c.set_text("X-ADDRESSBOOKSERVER-KIND", "group");
        c.set("MEMBER", k.members.iter().map(|m| Prop::new("MEMBER", format!("mailto:{m}"))).collect());
    }
    c.set("REV", vec![Prop::new("REV", DateTime::<Utc>::from_timestamp(now(), 0).unwrap_or_default().format("%Y%m%dT%H%M%SZ").to_string())]);
    write(&c)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERIES: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:a1\r\nSUMMARY:Point \r\n hebdo\\, équipe\r\nDTSTART;TZID=Romance Standard Time:20261019T090000\r\nDTEND;TZID=Romance Standard Time:20261019T100000\r\nRRULE:FREQ=WEEKLY;UNTIL=20261130\r\nEXDATE;TZID=Romance Standard Time:20261102T090000\r\nX-PERSO:gardé\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:a1\r\nRECURRENCE-ID;TZID=Romance Standard Time:20261109T090000\r\nSUMMARY:Déplacé\r\nDTSTART:20261110T130000Z\r\nDTEND:20261110T140000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn t(s: &str) -> i64 {
        DateTime::parse_from_rfc3339(s).unwrap().timestamp()
    }

    #[test]
    fn series_across_the_clock_change() {
        let v = occurrences(SERIES, t("2026-10-01T00:00:00Z"), t("2026-12-31T00:00:00Z"));
        let d: Vec<_> = v.iter().map(|e| DateTime::<Utc>::from_timestamp(e.start, 0).unwrap().format("%m-%dT%H").to_string()).collect();
        // 9 h in Paris all along: 7 h UTC in summer time, 8 h in winter time; 2 November
        // excluded, 9 November moved to the 10th
        assert_eq!(d, ["10-19T07", "10-26T08", "11-10T13", "11-16T08", "11-23T08", "11-30T08"]);
        assert_eq!(v[0].title, "Point hebdo, équipe");
        assert_eq!(v[0].reminders, [15]);
        let less = exclude(SERIES, v[1].start);
        assert_eq!(occurrences(&less, t("2026-10-01T00:00:00Z"), t("2026-12-31T00:00:00Z")).len(), 5);
    }

    #[test]
    fn change_keeps_the_unknown() {
        let mut e = event(&main_comp(SERIES).unwrap());
        e.title = "Nouveau; titre\nBEGIN:X".into();
        let w = merge(SERIES, &e);
        assert!(w.contains("X-PERSO:gardé") && w.contains("TZID=Romance Standard Time:20261019T090000") && w.contains("RECURRENCE-ID"));
        assert_eq!(event(&main_comp(&w).unwrap()).title, e.title);
        assert!(w.lines().all(|l| l.len() <= 75));
    }

    #[test]
    fn new_event_and_answer() {
        let e = Event {
            uid: "x".into(), title: "Déjeuner".into(), start: 1_800_000_000, end: 1_800_003_600, reminders: vec![10],
            organizer: Addr { name: "Jean".into(), addr: "j@x.fr".into() },
            attendees: vec![Attendee { name: "Marie".into(), email: "m@x.fr".into(), ..Default::default() }], ..Default::default()
        };
        let raw = merge("", &e);
        let b = event(&main_comp(&raw).unwrap());
        assert_eq!((b.start, b.end, b.attendees.len(), b.reminders.clone()), (e.start, e.end, 1, vec![10]));
        let r = itip(&raw, "REPLY", Some(&Attendee { name: "Marie".into(), email: "m@x.fr".into(), status: "ACCEPTED".into() })).unwrap();
        let (m, i) = invitation(&r).unwrap();
        assert_eq!((m.as_str(), i.attendees[0].status.as_str()), ("REPLY", "ACCEPTED"));
    }

    #[test]
    fn whole_day_and_task() {
        let raw = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:b\nDTSTART;VALUE=DATE:20261224\nEND:VEVENT\nEND:VCALENDAR";
        let e = &occurrences(raw, t("2026-12-24T00:00:00Z"), t("2026-12-25T00:00:00Z"))[0];
        assert!(e.allday && e.end - e.start == 86400);
        let d = Event { uid: "t".into(), title: "Payer".into(), todo: true, completed: 1_800_000_000, ..Default::default() };
        assert_eq!(event(&main_comp(&merge("", &d)).unwrap()).completed, 1_800_000_000);
    }

    #[test]
    fn cards() {
        let raw = "BEGIN:VCARD\nVERSION:3.0\nN:Curie;Marie;;;\nFN:Marie Curie\nitem1.EMAIL;type=INTERNET;type=WORK:marie@x.fr\nTEL;TYPE=CELL:+33 6\nX-GARDE:1\nUID:c1\nEND:VCARD";
        let mut k = contact(&parse(raw)[0]);
        assert_eq!((k.name.as_str(), k.emails[0].kind.as_str(), k.phones[0].kind.as_str()), ("Marie Curie", "work", "cell"));
        k.emails.push(Field { kind: "home".into(), value: "m@perso.fr".into() });
        let w = merge_contact(raw, &k);
        assert!(w.contains("X-GARDE:1"));
        assert_eq!(contact(&parse(&w)[0]).emails.len(), 2);
    }
}
