//! Reading of Outlook data files (.pst): messages rebuilt as standard MIME, contacts, calendars,
//! tasks. Nothing is ever written to the file.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use lettre::message::header::ContentType;
use lettre::message::{Attachment as Part, MultiPart, SinglePart};

use crate::error::{AppError, AppResult};
use crate::ical::{self, Attendee, Contact, Event, Field};
use crate::migrate::{Flags, FolderInfo, Found, Scan, Want};
use crate::model::Addr;
use crate::pst::{Node, Props, Pst, Table, Val as V, utf16};
use crate::rtf::{decode, from_rtf};

/// Property sets of the named properties read here (first part of their GUID).
const ADDRESS: u32 = 0x0006_2004;
const APPOINTMENT: u32 = 0x0006_2002;
const TASK: u32 = 0x0006_2003;
const COMMON: u32 = 0x0006_2008;
const MEETING: u32 = 0x6ED8_DA90;

/// Nodes every file or message has.
const STORE: u32 = 0x21;
const NAMES: u32 = 0x61;
const RECIPIENTS: u32 = 0x692;
const ATTACHMENTS: u32 = 0x671;

struct Msg {
    nid: u32,
    p: Props,
    pst: Rc<Pst>,
}

impl Msg {
    fn new(pst: &Rc<Pst>, n: Node, nid: u32) -> std::io::Result<Msg> {
        Ok(Msg { nid, p: Props::new(pst, n)?, pst: pst.clone() })
    }

    fn get(&self, id: u16) -> Option<V> {
        self.p.get(id)
    }

    fn table(&self, nid: u32) -> Option<Table> {
        Table::new(&self.pst, self.p.sub(nid)?).ok()
    }

    fn int(&self, id: u16) -> i64 {
        self.get(id).as_ref().map(int).unwrap_or_default()
    }

    fn str(&self, id: u16) -> String {
        self.get(id).map(|v| text(&v, self.page())).unwrap_or_default()
    }

    fn time(&self, id: u16) -> i64 {
        match self.get(id) {
            Some(V::Time(t)) => unix(t),
            _ => 0,
        }
    }

    /// Code page of the strings that are not Unicode.
    fn page(&self) -> i64 {
        match self.get(0x3FFD).as_ref().map(int) {
            Some(p) if p > 0 => p,
            _ => 1252,
        }
    }
}

struct Data {
    pst: Rc<Pst>,
    /// (property set, number) → property of this file
    names: HashMap<(u32, u32), u16>,
}

struct Dir {
    path: String,
    /// "IPF.Note", "IPF.Contact", "IPF.Appointment", "IPF.Task"
    class: String,
    table: Option<Table>,
}

impl Dir {
    fn count(&self) -> usize {
        self.table.as_ref().map_or(0, Table::count)
    }
}

fn bad(e: impl std::fmt::Display) -> AppError {
    AppError::Config(tr!("Fichier Outlook illisible : {e}", "Unreadable Outlook file: {e}"))
}

fn int(v: &V) -> i64 {
    match v {
        V::Int(x) => *x,
        // only used for a progress (0.0 to 1.0)
        V::Float(x) => (*x * 100.0) as i64,
        _ => 0,
    }
}

/// Date of Windows (100 ns since 1601) → unix time.
fn unix(t: i64) -> i64 {
    if t <= 0 { 0 } else { t / 10_000_000 - 11_644_473_600 }
}

fn text(v: &V, page: i64) -> String {
    let s = match v {
        V::Text(s) => s.clone(),
        V::Ansi(b) | V::Bytes(b) => decode(b, page),
        _ => return String::new(),
    };
    s.trim_end_matches('\0').to_string()
}

impl Data {
    fn open(path: &Path, password: &str) -> AppResult<Data> {
        let pst = Rc::new(Pst::open(path).map_err(bad)?);
        let props = |nid| pst.node(nid).and_then(|n| Props::new(&pst, n));
        if let Some(V::Int(want)) = props(STORE).map_err(bad)?.get(0x67FF)
            && want != 0
            && crc(&encoding_rs::WINDOWS_1252.encode(password).0) != want as u32
        {
            return Err(AppError::Auth(tr!("ce fichier est protégé par un mot de passe", "this file is protected by a password")));
        }
        let mut names = HashMap::new();
        if let Ok(m) = props(NAMES)
            && let (Some(V::Bytes(sets)), Some(V::Bytes(list))) = (m.get(2), m.get(3))
        {
            for e in list.as_chunks::<8>().0 {
                let half = |i: usize| u16::from_le_bytes([e[i], e[i + 1]]);
                // odd: a name instead of a number
                if half(4) & 1 == 0
                    && let Some(i) = usize::from(half(4) >> 1).checked_sub(3)
                    && let Some(g) = sets.get(16 * i..16 * i + 4)
                {
                    let set = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
                    names.insert((set, u32::from(half(0)) | u32::from(half(2)) << 16), 0x8000 + half(6));
                }
            }
        }
        Ok(Data { pst, names })
    }

    fn message(&self, nid: u32) -> std::io::Result<Msg> {
        Msg::new(&self.pst, self.pst.node(nid)?, nid)
    }

    /// Every folder of the user, parents first.
    fn dirs(&self) -> AppResult<Vec<Dir>> {
        let root = match self.message(STORE).map_err(bad)?.get(0x35E0) {
            Some(V::Bytes(b)) if b.len() >= 24 => u32::from_le_bytes([b[20], b[21], b[22], b[23]]),
            _ => return Err(bad("no folder")),
        };
        let mut out = vec![];
        self.walk(root, "", 0, &mut out);
        Ok(out)
    }

    fn walk(&self, nid: u32, path: &str, depth: usize, out: &mut Vec<Dir>) {
        // a damaged file may loop
        if depth > 30 || out.len() > 20_000 {
            return;
        }
        let Ok(p) = self.message(nid) else { return };
        // the lists of a folder have its number, with another kind
        let table = |kind: u32| self.pst.node(nid & !0x1F | kind).and_then(|n| Table::new(&self.pst, n)).ok();
        let class = p.str(0x3613);
        let dir = |path: &str| Dir { path: path.into(), class, table: table(0x0E) };
        let name = p.str(0x3001).replace('/', "-");
        let name = if name.trim().is_empty() { "?" } else { name.trim() };
        let mut here = String::new();
        if depth > 0 {
            here = if path.is_empty() { name.into() } else { format!("{path}/{name}") };
            out.push(dir(&here));
        } else {
            // the root holds messages too in some files; its name is then kept for them only
            out.extend(Some(dir(name)).filter(|d| d.count() > 0));
        }
        for id in table(0x0D).iter().flat_map(|t| t.ids()) {
            self.walk(id, &here, depth + 1, out);
        }
    }

    fn named(&self, m: &Msg, set: u32, id: u32) -> Option<V> {
        m.get(*self.names.get(&(set, id))?)
    }
    fn nstr(&self, m: &Msg, set: u32, id: u32) -> String {
        self.named(m, set, id).map(|v| text(&v, m.page())).unwrap_or_default()
    }
    fn nint(&self, m: &Msg, set: u32, id: u32) -> i64 {
        self.named(m, set, id).map(|v| int(&v)).unwrap_or_default()
    }
    fn ntime(&self, m: &Msg, set: u32, id: u32) -> i64 {
        match self.named(m, set, id) {
            Some(V::Time(t)) => unix(t),
            _ => 0,
        }
    }
}

/// Checksum Outlook keeps instead of the password.
fn crc(data: &[u8]) -> u32 {
    data.iter().fold(0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }))
}

#[derive(PartialEq, Clone, Copy)]
enum Kind {
    Mail,
    Contacts,
    Events,
    Other,
}

/// Contacts, events and tasks live in folders of their own kind.
fn kind(class: &str) -> Kind {
    match class {
        c if c.starts_with("IPF.Contact") => Kind::Contacts,
        c if c.starts_with("IPF.Appointment") || c.starts_with("IPF.Task") => Kind::Events,
        c if c.is_empty() || c.starts_with("IPF.Note") || c.starts_with("IPF.Imap") => Kind::Mail,
        _ => Kind::Other,
    }
}

pub fn scan(path: &Path, password: &str) -> AppResult<Scan> {
    let p = Data::open(path, password)?;
    let mut s = Scan::default();
    for d in p.dirs()? {
        let n = d.count() as i64;
        match kind(&d.class) {
            Kind::Contacts => s.contacts += n,
            Kind::Events => s.events += n,
            Kind::Mail if n > 0 => s.folders.push(FolderInfo { id: d.path.clone(), name: d.path, count: n, ..Default::default() }),
            _ => {}
        }
    }
    Ok(s)
}

/// Gives every wanted item to `each`; `tick(done, total)` before each of them. An unreadable item
/// is counted and skipped, never the whole file.
pub fn read(path: &Path, password: &str, want: &Want, each: &mut dyn FnMut(Found) -> AppResult<()>, tick: &mut dyn FnMut(u64, u64) -> AppResult<()>) -> AppResult<usize> {
    let p = Data::open(path, password)?;
    let mut dirs = p.dirs()?;
    dirs.retain(|d| match kind(&d.class) {
        Kind::Contacts => want.contacts,
        Kind::Events => want.events,
        Kind::Mail => want.folders.contains(&d.path),
        Kind::Other => false,
    });
    let total = dirs.iter().map(Dir::count).sum::<usize>() as u64;
    let (mut done, mut lost) = (0u64, 0usize);
    for d in &dirs {
        let leaf = d.path.rsplit('/').next().unwrap_or(&d.path);
        for id in d.table.iter().flat_map(|t| t.ids()) {
            tick(done, total)?;
            done += 1;
            let Ok(m) = p.message(id) else {
                lost += 1;
                continue;
            };
            let class = m.str(0x001A);
            let book = || leaf.to_string();
            each(match class.to_uppercase().as_str() {
                c if c.starts_with("IPM.DISTLIST") => Found::Card { book: book(), raw: ical::merge_contact("", &list(&p, &m)) },
                c if c.starts_with("IPM.CONTACT") => Found::Card { book: book(), raw: ical::merge_contact("", &contact(&p, &m)) },
                "IPM.TASK" => Found::Event { cal: book(), raw: ical::merge("", &task(&p, &m)) },
                c if c.starts_with("IPM.APPOINTMENT") => Found::Event { cal: book(), raw: event(&p, &m) },
                _ if kind(&d.class) != Kind::Mail => {
                    lost += 1;
                    continue;
                }
                _ => Found::Mail { folder: d.path.clone(), raw: eml(&m, 0), flags: flags(&m) },
            })?;
        }
    }
    Ok(lost)
}

fn flags(m: &Msg) -> Flags {
    let (f, verb) = (m.int(0x0E07), m.int(0x1081));
    Flags { seen: f & 1 != 0, flagged: m.int(0x1090) == 2, answered: verb == 102 || verb == 103, forwarded: verb == 104, draft: f & 8 != 0 }
}

// ---- messages

/// Encoded word(s) of a header when it is not plain ASCII (RFC 2047).
fn word(s: &str) -> String {
    use base64::Engine as _;
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if s.is_ascii() {
        return s;
    }
    let mut parts = vec![String::new()];
    for c in s.chars() {
        if parts.last().is_some_and(|p| p.len() + c.len_utf8() > 42) {
            parts.push(String::new());
        }
        if let Some(p) = parts.last_mut() {
            p.push(c);
        }
    }
    parts.iter().map(|p| format!("=?utf-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(p))).collect::<Vec<_>>().join("\r\n ")
}

fn phrase(s: &str) -> String {
    if s.is_ascii() { format!("\"{}\"", word(s).replace(['\\', '"'], "")) } else { word(s) }
}

/// Address for a header. Without an address, the name alone is kept.
fn mailbox(a: &Addr) -> String {
    let name = a.name.trim_matches(['\'', '"', ' ']);
    if a.addr.is_empty() {
        format!("{} <>", phrase(name))
    } else if name.is_empty() || name.eq_ignore_ascii_case(&a.addr) {
        format!("<{}>", a.addr)
    } else {
        format!("{} <{}>", phrase(name), a.addr)
    }
}

/// First real address: Exchange also keeps internal names ("/O=…") that mean nothing outside.
fn smtp(candidates: &[String]) -> String {
    candidates.iter().map(|s| s.trim()).find(|s| s.contains('@') && !s.contains([' ', '<', '>']) && !s.starts_with('/')).unwrap_or_default().to_string()
}

/// (1 to, 2 cc, 3 bcc; address)
fn recipients(m: &Msg) -> Vec<(i64, Addr)> {
    let Some(t) = m.table(RECIPIENTS) else { return vec![] };
    let s = |row, id| t.cell(row, id).map(|v| text(&v, m.page())).unwrap_or_default();
    (0..t.count())
        .map(|r| {
            let addr = smtp(&[s(r, 0x39FE), s(r, 0x3003), s(r, 0x403E)]);
            (t.cell(r, 0x0C15).as_ref().map(int).unwrap_or(1), Addr { name: s(r, 0x3001), addr })
        })
        .collect()
}

fn first(l: impl IntoIterator<Item = String>) -> String {
    l.into_iter().find(|s| !s.trim().is_empty()).unwrap_or_default()
}

fn sender(m: &Msg) -> Addr {
    Addr { name: first([m.str(0x0042), m.str(0x0C1A)]), addr: smtp(&[m.str(0x5D02), m.str(0x0065), m.str(0x5D01), m.str(0x0C1F)]) }
}

fn subject(m: &Msg) -> String {
    let s = m.str(0x0037);
    // the first two characters may only say how long the "RE: " is
    if s.starts_with('\u{1}') { s.chars().skip(2).collect() } else { s }
}

fn eml(m: &Msg, depth: usize) -> Vec<u8> {
    let mut out = String::new();
    let mut have: Vec<String> = vec![];
    // the headers the message travelled with, except those that describe the body rebuilt below
    let mut keep = false;
    for l in m.str(0x007D).lines() {
        if !l.starts_with([' ', '\t']) {
            let name = l.split(':').next().unwrap_or_default().to_lowercase();
            keep = l.contains(':') && !name.is_empty() && !name.contains(' ') && !name.starts_with("content-") && name != "mime-version";
            if keep {
                have.push(name);
            }
        }
        if keep {
            out += l;
            out += "\r\n";
        }
    }
    let mut add = |name: &str, v: String| {
        if !v.trim().is_empty() && !have.contains(&name.to_lowercase()) {
            out += &format!("{name}: {v}\r\n");
        }
    };
    let rcpt = recipients(m);
    let who = |k: i64| rcpt.iter().filter(|r| r.0 == k).map(|r| mailbox(&r.1)).collect::<Vec<_>>().join(",\r\n ");
    let from = sender(m);
    if !from.name.is_empty() || !from.addr.is_empty() {
        add("From", mailbox(&from));
    }
    add("To", who(1));
    add("Cc", who(2));
    add("Bcc", who(3));
    add("Subject", word(&subject(m)));
    let date = [0x0039, 0x0E06, 0x3007].into_iter().map(|i| m.time(i)).find(|t| *t > 0).and_then(|t| chrono::DateTime::from_timestamp(t, 0));
    add("Date", date.map(|d| d.to_rfc2822()).unwrap_or_default());
    add("Message-ID", m.str(0x1035));
    // always the same one, so that a second import knows the message
    add("Message-ID", if m.get(0x1035).is_some() { String::new() } else { format!("<{}@import.invalid>", stable(m)) });
    add("In-Reply-To", m.str(0x1042));
    add("References", m.str(0x1039));
    match m.get(0x0017).as_ref().map(int) {
        Some(2) => add("Importance", "high".into()),
        Some(0) => add("Importance", "low".into()),
        _ => {}
    }
    out += "MIME-Version: 1.0\r\n";
    let mut raw = out.into_bytes();
    raw.extend(body(m, depth));
    raw
}

/// Text and HTML of a message, from whichever of its three forms Outlook kept.
fn bodies(m: &Msg) -> (String, String) {
    let mut plain = m.str(0x1000);
    let page = Some(m.int(0x3FDE)).filter(|p| *p > 0).unwrap_or_else(|| m.page());
    let mut html = m.get(0x1013).map(|v| text(&v, page)).unwrap_or_default();
    if html.trim().is_empty()
        && let Some(V::Bytes(b)) = m.get(0x1009)
        && let Ok(rtf) = compressed_rtf::decompress_rtf(&b)
    {
        let (is_html, t) = from_rtf(&rtf);
        if is_html {
            html = t;
        } else if plain.trim().is_empty() {
            plain = t;
        }
    }
    (plain.replace('\0', ""), html.replace('\0', ""))
}

fn body(m: &Msg, depth: usize) -> Vec<u8> {
    let (plain, html) = bodies(m);
    let ctype = |s: &str| ContentType::parse(s).unwrap_or_else(|_| ContentType::parse("application/octet-stream").expect("constant"));
    // an attachment that cannot be read leaves a note in its place
    let lost = |name: &str| {
        let t = tr!("Cette pièce jointe n'a pas pu être reprise du fichier Outlook : {name}", "This attachment could not be recovered from the Outlook file: {name}");
        Part::new(format!("{}.txt", crate::mime::safe_name(&tr!("non reprise - {name}", "not recovered - {name}")))).body(t, ContentType::TEXT_PLAIN)
    };
    let (mut inline, mut files) = (vec![], vec![]);
    let list = m.table(ATTACHMENTS);
    for id in list.iter().flat_map(|t| t.ids()) {
        let a = m.p.sub(id).and_then(|n| Msg::new(&m.pst, n, id).ok());
        let s = |id: u16| a.as_ref().and_then(|a| a.get(id)).map(|v| text(&v, m.page())).unwrap_or_default();
        let name = first([s(0x3707), s(0x3704), s(0x3001)]);
        match a.as_ref().and_then(|a| a.get(0x3701)) {
            Some(V::Bytes(b)) => {
                let name = crate::mime::safe_name(&name);
                // a part said to be "multipart" or a message would not be read back as one file
                let mime = Some(s(0x370E)).filter(|t| t.contains('/') && !t.starts_with("multipart/") && !t.starts_with("message/")).unwrap_or_else(|| "application/octet-stream".into());
                let cid = s(0x3712).trim_matches(['<', '>']).to_string();
                if !cid.is_empty() && html.contains(&format!("cid:{cid}")) {
                    inline.push(Part::new_inline_with_name(cid, name).body(b, ctype(&mime)));
                } else {
                    files.push(Part::new(name).body(b, ctype(&mime)));
                }
            }
            // message attached to this one: it depends on the attachment
            Some(V::Object(n)) if depth < 4 && a.as_ref().is_some_and(|a| a.int(0x3705) == 5) => {
                if let Some(x) = a.as_ref().and_then(|a| a.p.sub(n)).and_then(|x| Msg::new(&m.pst, x, n).ok()) {
                    let name = format!("{}.eml", crate::mime::safe_name(&first([subject(&x), name])));
                    files.push(Part::new(name).body(eml(&x, depth + 1), ctype("message/rfc822")));
                } else {
                    files.push(lost(&name));
                }
            }
            _ => files.push(lost(&name)),
        }
    }
    let text = SinglePart::plain(if plain.trim().is_empty() && !html.is_empty() { crate::mime::html_to_text(&html) } else { plain });
    let has_html = !html.trim().is_empty();
    if !has_html && files.is_empty() {
        return text.formatted();
    }
    let mixed = MultiPart::mixed();
    let mixed = if has_html {
        let h = SinglePart::html(html);
        let alt = MultiPart::alternative().singlepart(text);
        let alt = if inline.is_empty() { alt.singlepart(h) } else { alt.multipart(inline.into_iter().fold(MultiPart::related().singlepart(h), MultiPart::singlepart)) };
        if files.is_empty() {
            return alt.formatted();
        }
        mixed.multipart(alt)
    } else {
        mixed.singlepart(text)
    };
    files.into_iter().fold(mixed, MultiPart::singlepart).formatted()
}

// ---- contacts

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

/// Identifier that stays the same when the file is imported again.
fn stable(m: &Msg) -> String {
    match m.get(0x300B) {
        Some(V::Bytes(b)) if !b.is_empty() => format!("outlook-{}", hex(&b)),
        _ => format!("outlook-{:X}-{:X}", m.nid, m.time(0x3007)),
    }
}

fn contact(p: &Data, m: &Msg) -> Contact {
    let emails: Vec<Field> = [0x8083, 0x8093, 0x80A3]
        .iter()
        .map(|id| Field { kind: String::new(), value: smtp(&[p.nstr(m, ADDRESS, *id), p.nstr(m, ADDRESS, id + 1)]) })
        .filter(|f| !f.value.is_empty())
        .collect();
    let phones = [(0x3A08, "work"), (0x3A1B, "work"), (0x3A09, "home"), (0x3A2F, "home"), (0x3A1C, "cell"), (0x3A24, "fax"), (0x3A1F, "")]
        .iter()
        .map(|(id, kind)| Field { kind: (*kind).into(), value: m.str(*id) })
        .filter(|f| !f.value.is_empty())
        .collect();
    let birthday = match m.time(0x3A42) {
        0 => String::new(),
        // midnight of the local day, kept in UTC
        t => chrono::DateTime::from_timestamp(t + 12 * 3600, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default(),
    };
    let mut k = Contact {
        uid: stable(m),
        name: m.str(0x3001),
        first: m.str(0x3A06),
        last: m.str(0x3A11),
        org: m.str(0x3A16),
        job: m.str(0x3A17),
        emails,
        phones,
        address: first([p.nstr(m, ADDRESS, 0x801B), p.nstr(m, ADDRESS, 0x801A), p.nstr(m, ADDRESS, 0x801C), m.str(0x3A15)]).replace("\r\n", "\n"),
        birthday,
        url: p.nstr(m, ADDRESS, 0x802B),
        note: bodies(m).0.trim().to_string(),
        ..Default::default()
    };
    if k.name.is_empty() {
        k.name = first([format!("{} {}", k.first, k.last).trim().to_string(), k.org.clone(), k.emails.first().map(|e| e.value.clone()).unwrap_or_default(), subject(m)]);
    }
    k
}

/// Distribution list. Its members are "one-off" entries: flags, identifier of the kind, then
/// name, type and address.
fn list(p: &Data, m: &Msg) -> Contact {
    let mut members = vec![];
    for id in [0x8054, 0x8055] {
        let Some(V::List(l)) = p.named(m, ADDRESS, id) else { continue };
        for b in &l {
            let unicode = b.get(22..24).is_some_and(|f| f[1] & 0x80 != 0);
            let Some(rest) = b.get(24..) else { continue };
            let t = if unicode { utf16(rest) } else { decode(rest, m.page()) };
            let a = smtp(&t.split('\0').map(str::to_string).collect::<Vec<_>>());
            if !a.is_empty() && !members.contains(&a) {
                members.push(a);
            }
        }
    }
    Contact { uid: stable(m), name: first([p.nstr(m, ADDRESS, 0x8053), m.str(0x3001), subject(m)]), group: true, members, ..Default::default() }
}

// ---- calendars and tasks

/// Date of the local day of an instant, as midnight UTC: how whole days are kept here.
fn day(t: i64) -> i64 {
    use chrono::TimeZone;
    let d = ical::local_zone().timestamp_opt(t, 0).earliest();
    d.and_then(|d| d.date_naive().and_hms_opt(0, 0, 0)).map_or(t, |n| n.and_utc().timestamp())
}

fn event(p: &Data, m: &Msg) -> String {
    let allday = p.nint(m, APPOINTMENT, 0x8215) != 0;
    let (s, e) = (p.ntime(m, APPOINTMENT, 0x820D), p.ntime(m, APPOINTMENT, 0x820E));
    let uid = match p.named(m, MEETING, 0x23).or_else(|| p.named(m, MEETING, 0x3)) {
        Some(V::Bytes(b)) if !b.is_empty() => hex(&b),
        _ => stable(m),
    };
    let mut v = Event {
        uid,
        title: subject(m),
        start: if allday { day(s) } else { s },
        end: if allday { day(e) } else { e },
        allday,
        location: p.nstr(m, APPOINTMENT, 0x8208),
        description: bodies(m).0.trim().to_string(),
        ..Default::default()
    };
    let to = recipients(m);
    if to.len() > 1 {
        v.organizer = sender(m);
        v.attendees = to.into_iter().filter(|r| !r.1.addr.is_empty()).map(|r| Attendee { name: r.1.name, email: r.1.addr, status: String::new() }).collect();
    }
    if p.nint(m, COMMON, 0x8503) != 0 {
        v.reminders = vec![p.nint(m, COMMON, 0x8501).clamp(0, 40_320)];
    }
    let rec = match p.named(m, APPOINTMENT, 0x8216) {
        Some(V::Bytes(b)) => recurrence(&b),
        _ => None,
    };
    let Some((rule, gone)) = rec else { return ical::merge("", &v) };
    v.rrule = rule;
    let mut raw = ical::merge("", &v);
    // dates removed from the series: same hour as the others, that day
    for d in gone {
        let o = ical::occurrences(&raw, d - 86_400, d + 2 * 86_400).into_iter().find(|o| d == if allday { o.start } else { day(o.start) });
        if let Some(o) = o {
            raw = ical::exclude(&raw, o.start);
        }
    }
    raw
}

/// Repetition of Outlook (MS-OXOCAL 2.2.1.44) → (RRULE, removed days).
fn recurrence(b: &[u8]) -> Option<(String, Vec<i64>)> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let (freq, pattern, period) = (u16_at(4)?, u16_at(6)?, u32_at(14)?.max(1));
    let days = |bits: u32| ["SU", "MO", "TU", "WE", "TH", "FR", "SA"].iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|(_, d)| *d).collect::<Vec<_>>().join(",");
    let mut i = 22;
    let by = match pattern {
        0 => String::new(),
        1 => format!(";BYDAY={}", days(u32_at(i)?)),
        2 | 4 => format!(";BYMONTHDAY={}", Some(u32_at(i)?).filter(|d| *d < 31 && pattern == 2).map_or("-1".into(), |d| d.to_string())),
        3 => format!(";BYDAY={};BYSETPOS={}", days(u32_at(i)?), Some(u32_at(i + 4)?).filter(|n| *n < 5).map_or("-1".into(), |n| n.to_string())),
        _ => return None, // other calendars than the Gregorian one
    };
    i += match pattern {
        0 => 0,
        3 => 8,
        _ => 4,
    };
    let name = match (freq, pattern) {
        (0x200A, 1) => "WEEKLY", // "every weekday"
        (0x200A, _) => "DAILY",
        (0x200B, _) => "WEEKLY",
        (0x200C | 0x200D, _) => "MONTHLY", // "every year" = every 12 months
        _ => return None,
    };
    let step = if name == "DAILY" { (period / 1440).max(1) } else { period };
    let (end, count) = (u32_at(i)?, u32_at(i + 4)?);
    i += 12;
    let mut list = || -> Option<Vec<u32>> {
        let n = u32_at(i)? as usize;
        let v = (0..n.min(10_000)).map(|k| u32_at(i + 4 + 4 * k)).collect::<Option<Vec<_>>>()?;
        i += 4 + 4 * n;
        Some(v)
    };
    let (gone, changed) = (list()?, list()?);
    // minutes since 1601
    let at = |m: u32| i64::from(m) * 60 - 11_644_473_600;
    let mut r = format!("FREQ={name}");
    if step > 1 {
        r += &format!(";INTERVAL={step}");
    }
    r += &by;
    match end {
        0x2021 => r += &format!(";UNTIL={}", chrono::DateTime::from_timestamp(at(u32_at(i + 4)?), 0)?.format("%Y%m%dT235959Z")),
        0x2022 => r += &format!(";COUNT={count}"),
        _ => {}
    }
    // a date that was only changed is also in the list of the removed ones
    Some((r, gone.into_iter().filter(|g| !changed.contains(g)).map(at).collect()))
}

fn task(p: &Data, m: &Msg) -> Event {
    let done = p.nint(m, TASK, 0x811C) != 0;
    let (start, due) = (p.ntime(m, TASK, 0x8104), p.ntime(m, TASK, 0x8105));
    Event {
        uid: stable(m),
        title: subject(m),
        start,
        end: due,
        allday: start > 0 || due > 0,
        description: bodies(m).0.trim().to_string(),
        todo: true,
        completed: if done { p.ntime(m, TASK, 0x810F).max(1) } else { 0 },
        percent: p.nint(m, TASK, 0x8102),
        priority: match m.get(0x0017).as_ref().map(int) {
            Some(2) => 1,
            Some(0) => 9,
            _ => 0,
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repetitions() {
        let blob = |freq: u16, pattern: u16, period: u32, spec: &[u32], end: u32, count: u32, gone: &[u32], changed: &[u32], last: u32| {
            let mut b: Vec<u8> = vec![];
            for x in [0x3004u16, 0x3004, freq, pattern, 0] {
                b.extend(x.to_le_bytes());
            }
            let l = [&[0, period, 0], spec, &[end, count, 1, gone.len() as u32], gone, &[changed.len() as u32], changed, &[0, last]].concat();
            b.extend(l.iter().flat_map(|x| x.to_le_bytes()));
            b
        };
        // 3 December 2026, in minutes since 1601
        let dec3 = ((1_796_256_000i64 + 11_644_473_600) / 60) as u32;
        let (r, gone) = recurrence(&blob(0x200B, 1, 2, &[0b10], 0x2022, 8, &[dec3, dec3 + 1440], &[dec3 + 1440], 0)).unwrap();
        assert_eq!((r.as_str(), gone.as_slice()), ("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO;COUNT=8", [1_796_256_000].as_slice()));
        assert_eq!(recurrence(&blob(0x200A, 0, 1440, &[], 0x2023, 0, &[], &[], 0)).unwrap().0, "FREQ=DAILY");
        assert_eq!(recurrence(&blob(0x200C, 3, 1, &[0b100, 5], 0x2021, 0, &[], &[], dec3)).unwrap().0, "FREQ=MONTHLY;BYDAY=TU;BYSETPOS=-1;UNTIL=20261203T235959Z");
        assert_eq!(recurrence(&blob(0x200D, 2, 12, &[14], 0x2023, 0, &[], &[], 0)).unwrap().0, "FREQ=MONTHLY;INTERVAL=12;BYMONTHDAY=14");
        assert!(recurrence(&[1, 2, 3]).is_none());
    }

    #[test]
    fn headers() {
        assert_eq!(mailbox(&Addr { name: "Dupont, Marie".into(), addr: "m@x.fr".into() }), "\"Dupont, Marie\" <m@x.fr>");
        assert_eq!(smtp(&["/O=X/CN=Y".into(), "m@x.fr".into()]), "m@x.fr");
        let w = word(&"é".repeat(60));
        assert!(w.lines().all(|l| l.len() < 78));
        let m = crate::mime::summary(format!("From: {}\r\nSubject: {w}\r\n\r\n", mailbox(&Addr { name: "Zoé".into(), addr: String::new() })).as_bytes());
        assert_eq!((m.subject, m.from.name), ("é".repeat(60), "Zoé".to_string()));
        assert_eq!(crc(b"123456789"), 0x2DFD_2D88);
    }

    /// Real files: ORBIMAIL_TEST_PST = folder of .pst files.
    #[test]
    #[ignore]
    fn real_files() {
        let dir = std::env::var("ORBIMAIL_TEST_PST").unwrap();
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).filter(|f| f.extension().is_some_and(|e| e == "pst")) {
            let s = match scan(&f, "") {
                Ok(s) => s,
                Err(e) => {
                    println!("\n== {} : {e}", f.display());
                    continue;
                }
            };
            println!("\n== {} : {s:?}", f.display());
            let want = Want { folders: s.folders.iter().map(|f| f.id.clone()).collect(), contacts: true, events: true };
            let mut each = |x| {
                match x {
                    Found::Mail { folder, raw, flags } => {
                        let m = crate::mime::summary(&raw);
                        let p = mail_parser::MessageParser::default().parse(&raw).unwrap();
                        let atts = crate::mime::attachments(&p).into_iter().map(|a| format!("{} {} {}", a.name, a.mime, a.size)).collect::<Vec<_>>();
                        println!("{folder} | {} | {} | {:?} | {} | {flags:?} | {}", m.from.display(), m.subject, m.to.iter().map(Addr::display).collect::<Vec<_>>(), m.date, crate::mime::text_of(&p).1);
                        println!("    html {} {atts:?}", p.body_html(0).map_or(0, |h| h.len()));
                    }
                    Found::Card { book, raw } => println!("{book} | {raw}"),
                    Found::Known(_) => {}
                    Found::Event { cal, raw } => println!("{cal} | {raw}"),
                }
                Ok(())
            };
            println!("perdus : {}", read(&f, "", &want, &mut each, &mut |_, _| Ok(())).unwrap());
        }
    }
}
