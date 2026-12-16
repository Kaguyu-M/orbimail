//! Reading messages (headers, body, attachments) and building the ones to send.

use base64::Engine as _;
use lettre::message::header::{ContentType, HeaderName, HeaderValue};
use lettre::message::{Attachment as Att, Mailbox, MultiPart, SinglePart};
use mail_parser::{HeaderValue as HV, Message, MessageParser, MimeHeaders, PartType};
use sha2::{Digest, Sha256};

use crate::db::NewMsg;
use crate::error::{AppError, AppResult};
use crate::model::*;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

pub fn addrs(a: Option<&mail_parser::Address>) -> Vec<Addr> {
    a.map(|a| {
        a.iter()
            .filter_map(|x| {
                let addr = x.address().unwrap_or_default().trim().to_string();
                let name = x.name().unwrap_or_default().trim().to_string();
                (!addr.is_empty() || !name.is_empty()).then_some(Addr { name, addr })
            })
            .collect()
    })
    .unwrap_or_default()
}

fn texts(v: &HV) -> Vec<String> {
    match v {
        HV::Text(t) => vec![t.to_string()],
        HV::TextList(l) => l.iter().map(|t| t.to_string()).collect(),
        _ => vec![],
    }
}

/// Text of a header, unfolded.
pub fn header(m: &Message, name: &str) -> String {
    m.headers_raw()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

/// Summary of a message from its headers (or the whole of it).
pub fn summary(raw: &[u8]) -> NewMsg {
    let Some(m) = MessageParser::default().parse(raw) else {
        return NewMsg { mid: hash_id(raw), ..Default::default() };
    };
    let mut refs = texts(m.references());
    refs.extend(texts(m.in_reply_to()));
    let prio = header(&m, "X-Priority");
    let importance = header(&m, "Importance").to_lowercase();
    let ctype = header(&m, "Content-Type").to_lowercase();
    NewMsg {
        uid: 0,
        mid: m.message_id().map(str::to_string).unwrap_or_else(|| hash_id(raw)),
        refs,
        subject: m.subject().unwrap_or_default().to_string(),
        from: addrs(m.from()).into_iter().next().unwrap_or_default(),
        to: addrs(m.to()),
        cc: addrs(m.cc()),
        date: m.date().map(|d| d.to_timestamp()).unwrap_or(0),
        has_attach: ctype.starts_with("multipart/mixed"),
        newsletter: !header(&m, "List-Unsubscribe").is_empty() || !header(&m, "List-Id").is_empty(),
        priority: if prio.starts_with(['1', '2']) || importance == "high" {
            1
        } else if prio.starts_with(['4', '5']) || importance == "low" {
            -1
        } else {
            0
        },
        size: raw.len() as i64,
        ..Default::default()
    }
}

/// Stable identifier of a message that has no Message-ID.
fn hash_id(raw: &[u8]) -> String {
    let h = Sha256::digest(raw);
    format!("sans-id-{}", h.iter().take(12).map(|b| format!("{b:02x}")).collect::<String>())
}

fn mime_of(p: &mail_parser::MessagePart) -> String {
    match p.content_type() {
        Some(c) => format!("{}/{}", c.ctype(), c.subtype().unwrap_or("octet-stream")).to_lowercase(),
        None => "application/octet-stream".into(),
    }
}

/// Attachments with their index; calendar parts and nested messages included.
pub fn attachments(m: &Message) -> Vec<Attachment> {
    m.attachments()
        .enumerate()
        .map(|(idx, p)| {
            let mime = mime_of(p);
            let cid = p.content_id().unwrap_or_default().trim_matches(['<', '>']).to_string();
            let name = p.attachment_name().map(str::to_string).unwrap_or_else(|| match (&p.body, mime.as_str()) {
                (PartType::Message(inner), _) => format!("{}.eml", safe_name(inner.subject().unwrap_or("message"))),
                (_, "text/calendar") => "invitation.ics".into(),
                (_, "application/pgp-signature") => "signature.asc".into(),
                _ => format!("piece-{}.{}", idx + 1, mime.rsplit('/').next().unwrap_or("bin")),
            });
            let attached = p.content_disposition().is_some_and(|d| d.ctype().eq_ignore_ascii_case("attachment"));
            let inline = !attached && (!cid.is_empty() && mime.starts_with("image/"))
                || matches!(mime.as_str(), "application/pgp-signature" | "application/pgp-encrypted" | "text/calendar" | "application/pkcs7-signature" | "application/x-pkcs7-signature");
            Attachment { idx, name: safe_name(&name), mime, size: p.len(), cid, inline }
        })
        .collect()
}

pub fn attachment_data(raw: &[u8], idx: usize) -> AppResult<(Attachment, Vec<u8>)> {
    let m = MessageParser::default().parse(raw).ok_or_else(|| AppError::Other(tr!("message illisible", "unreadable message")))?;
    let info = attachments(&m).into_iter().nth(idx).ok_or_else(|| AppError::NotFound(tr!("pièce jointe", "attachment")))?;
    let p = m.attachment(idx as u32).ok_or_else(|| AppError::NotFound(tr!("pièce jointe", "attachment")))?;
    let data = match &p.body {
        PartType::Message(inner) => inner.raw_message().to_vec(),
        _ => p.contents().to_vec(),
    };
    Ok((info, data))
}

/// File name without path, control or reserved characters.
pub fn safe_name(n: &str) -> String {
    let base = n.rsplit(['/', '\\']).next().unwrap_or(n);
    let s: String = base.chars().map(|c| if c.is_control() || r#"<>:"|?*"#.contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_matches('.').to_string();
    let stem = s.split('.').next().unwrap_or_default().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
    let s = if reserved { format!("_{s}") } else { s };
    if s.is_empty() { "fichier".into() } else { s.chars().take(150).collect() }
}

/// (text for the search, start of the text shown in the lists)
pub fn text_of(m: &Message) -> (String, String) {
    let text = m.body_text(0).map(|t| t.to_string()).unwrap_or_default();
    let mut snip = String::new();
    for line in text.lines() {
        let l = line.trim();
        // quoted lines and separators say nothing about the message
        if l.starts_with('>') || l.chars().all(|c| !c.is_alphanumeric()) {
            continue;
        }
        let l: String = l.chars().filter(|c| !matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}' | '\u{034f}' | '\u{ad}')).collect();
        snip.push_str(l.trim());
        snip.push(' ');
        if snip.chars().count() > 180 {
            break;
        }
    }
    (text.chars().take(200_000).collect(), snip.trim().chars().take(180).collect())
}

pub fn unsubscribe(m: &Message) -> Option<Unsubscribe> {
    let h = header(m, "List-Unsubscribe");
    let mut u = Unsubscribe::default();
    for part in h.split(',') {
        let p = part.trim().trim_start_matches('<').trim_end_matches('>').to_string();
        if p.to_lowercase().starts_with("https://") && u.url.is_empty() {
            u.url = p;
        } else if p.to_lowercase().starts_with("mailto:") && u.mailto.is_empty() {
            u.mailto = p;
        }
    }
    u.one_click = !u.url.is_empty() && header(m, "List-Unsubscribe-Post").to_lowercase().contains("one-click");
    (!u.url.is_empty() || !u.mailto.is_empty()).then_some(u)
}

/// What the receiving server found (SPF, DKIM, DMARC), and what looks like a fraud.
pub fn checks(m: &Message) -> (String, Vec<String>) {
    let auth = header(m, "Authentication-Results").to_lowercase();
    let mut res = vec![];
    for k in ["spf", "dkim", "dmarc"] {
        if let Some(i) = auth.find(&format!("{k}=")) {
            let v: String = auth[i + k.len() + 1..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            res.push(format!("{}={v}", k.to_uppercase()));
        }
    }
    let mut warn = vec![];
    let from = addrs(m.from()).into_iter().next().unwrap_or_default();
    let dom = |a: &str| a.rsplit('@').next().unwrap_or_default().to_lowercase();
    if auth.contains("dmarc=fail") {
        warn.push(tr!("L'expéditeur n'est pas authentifié (DMARC en échec) : l'adresse peut être usurpée.", "The sender is not authenticated (DMARC failed): the address may be forged."));
    }
    if from.name.contains('@') && !from.name.to_lowercase().contains(&from.addr.to_lowercase()) {
        warn.push(tr!("Le nom affiché contient une autre adresse que celle de l'expéditeur ({}).", "The displayed name contains another address than the sender's ({}).", from.addr));
    }
    if let Some(r) = addrs(m.reply_to()).first()
        && header(m, "List-Id").is_empty()
        && !from.addr.is_empty()
        && base_domain(&dom(&r.addr)) != base_domain(&dom(&from.addr))
    {
        warn.push(tr!("Les réponses partiront vers un autre domaine : {}.", "Answers will go to another domain: {}.", r.addr));
    }
    (res.join(" · "), warn)
}

pub fn base_domain(d: &str) -> String {
    let p: Vec<&str> = d.split('.').collect();
    p[p.len().saturating_sub(2)..].join(".")
}

// ---- building

pub fn mailbox(s: &str) -> AppResult<Mailbox> {
    let s = s.trim();
    if let Ok(m) = s.parse::<Mailbox>() {
        return Ok(m);
    }
    // "Dupont, Marie <a@b>": a name lettre wants quoted
    if let Some((name, rest)) = s.rsplit_once('<') {
        let addr = rest.trim_end_matches('>').trim();
        return Ok(Mailbox::new(Some(name.trim().trim_matches('"').to_string()), addr.parse().map_err(|_| bad(s))?));
    }
    Err(bad(s))
}

fn bad(s: &str) -> AppError {
    AppError::Config(tr!("Adresse invalide : {s}", "Invalid address: {s}"))
}

fn ctype(m: &str) -> ContentType {
    ContentType::parse(m).unwrap_or_else(|_| ContentType::parse("application/octet-stream").expect("constant"))
}

fn raw_header(name: &str, v: &str) -> AppResult<HeaderValue> {
    let n = HeaderName::new_from_ascii(name.to_string()).map_err(|e| AppError::Other(e.to_string()))?;
    // no line break: a header cannot add another one
    Ok(HeaderValue::new(n, v.replace(['\r', '\n'], " ")))
}

/// Plain text of an HTML body, for the text part of the message.
pub fn html_to_text(html: &str) -> String {
    let re = |p: &str| regex::RegexBuilder::new(p).case_insensitive(true).dot_matches_new_line(true).build().expect("constant");
    let s = re(r"<(style|script|head)\b.*?</(style|script|head)>").replace_all(html, "");
    let s = re(r"\s+").replace_all(&s, " ");
    let s = re(r#"<a\b[^>]*href="(https?://[^"]+)"[^>]*>(.*?)</a>"#).replace_all(&s, |c: &regex::Captures| {
        let t = re("<[^>]+>").replace_all(&c[2], "").to_string();
        if t.trim().is_empty() || c[1].contains(t.trim()) { c[1].to_string() } else { format!("{t} ({})", &c[1]) }
    });
    let s = re(r"<li\b[^>]*>").replace_all(&s, "\n- ");
    let s = re(r"<(br|/p|/div|/h\d|/tr|/ul|/ol|/blockquote)\b[^>]*>").replace_all(&s, "\n");
    let s = re(r"<[^>]+>").replace_all(&s, "");
    let s = s
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
        .replace('\u{a0}', " ");
    let lines: Vec<&str> = s.lines().map(str::trim).collect();
    re(r"\n{3,}").replace_all(lines.join("\n").trim(), "\n\n").to_string()
}

/// What turns the body of the message into its signed / encrypted form.
pub type Wrap<'a> = dyn Fn(Vec<u8>) -> AppResult<Part> + 'a;

pub enum Part {
    One(SinglePart),
    Many(MultiPart),
}

/// Builds the message. `wrap`: OpenPGP or S/MIME envelope, when asked. Returns (raw message, Message-ID).
pub fn build(d: &Draft, acc: &Account, draft: bool, wrap: Option<&Wrap>) -> AppResult<(Vec<u8>, String)> {
    let me = if d.from.trim().is_empty() { Addr { name: acc.name.clone(), addr: acc.email.clone() }.display() } else { d.from.clone() };
    let from = mailbox(&me)?;
    let domain = acc.email.rsplit('@').next().filter(|d| !d.is_empty()).unwrap_or("orbimail.local");
    let mid = format!("{}@{domain}", uuid::Uuid::new_v4());
    let mut b = lettre::Message::builder().from(from.clone()).subject(d.subject.replace(['\r', '\n'], " ")).date_now().message_id(Some(format!("<{mid}>")));
    for a in &d.to {
        b = b.to(mailbox(a)?);
    }
    for a in &d.cc {
        b = b.cc(mailbox(a)?);
    }
    if draft {
        for a in &d.bcc {
            b = b.bcc(mailbox(a)?);
        }
        b = b.keep_bcc();
    }
    // the real envelope is given to the SMTP transport; this one only satisfies the builder
    b = b.envelope(lettre::address::Envelope::new(Some(from.email.clone()), vec![from.email.clone()])?);
    let ids = |v: &[String]| v.iter().map(|r| format!("<{}>", r.trim_matches(['<', '>']))).collect::<Vec<_>>().join(" ");
    if !d.in_reply_to.is_empty() {
        b = b.in_reply_to(ids(std::slice::from_ref(&d.in_reply_to)));
    }
    if !d.references.is_empty() {
        b = b.references(ids(&d.references));
    }
    b = b.raw_header(raw_header("X-Mailer", concat!("Orbimail ", env!("CARGO_PKG_VERSION")))?);
    if d.priority != 0 {
        b = b.raw_header(raw_header("X-Priority", if d.priority > 0 { "1 (Highest)" } else { "5 (Lowest)" })?);
        b = b.raw_header(raw_header("Importance", if d.priority > 0 { "high" } else { "low" })?);
    }
    if d.receipt {
        b = b.raw_header(raw_header("Disposition-Notification-To", from.email.as_ref())?);
    }

    // images pasted in the text become parts of the message
    let mut inline: Vec<(String, String, Vec<u8>)> = vec![];
    let re = regex::Regex::new(r#"src="data:(image/[a-z+.-]+);base64,([^"]+)""#).expect("constant");
    let html = re
        .replace_all(&d.html, |c: &regex::Captures| match B64.decode(c[2].trim()) {
            Ok(data) => {
                let cid = format!("{}@{domain}", uuid::Uuid::new_v4());
                inline.push((cid.clone(), c[1].to_string(), data));
                format!("src=\"cid:{cid}\"")
            }
            Err(_) => "src=\"\"".into(),
        })
        .to_string();

    let text = SinglePart::builder().header(ctype("text/plain; charset=utf-8")).body(html_to_text(&html));
    let cal = (!d.ics.is_empty()).then(|| {
        let m = if d.ics_method.is_empty() { "REQUEST" } else { &d.ics_method };
        SinglePart::builder().header(ctype(&format!("text/calendar; charset=utf-8; method={m}"))).body(d.ics.clone())
    });
    let body = if d.plain {
        match cal {
            Some(c) => Part::Many(MultiPart::alternative().singlepart(text).singlepart(c)),
            None => Part::One(text),
        }
    } else {
        let full = format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"></head><body>{html}</body></html>");
        let h = SinglePart::builder().header(ctype("text/html; charset=utf-8")).body(full);
        let alt = MultiPart::alternative().singlepart(text);
        let alt = if inline.is_empty() {
            alt.singlepart(h)
        } else {
            let mut rel = MultiPart::related().singlepart(h);
            for (cid, mime, data) in inline {
                rel = rel.singlepart(Att::new_inline(cid).body(data, ctype(&mime)));
            }
            alt.multipart(rel)
        };
        Part::Many(match cal {
            Some(c) => alt.singlepart(c),
            None => alt,
        })
    };
    let body = if d.attachments.is_empty() {
        body
    } else {
        let mut mixed = match body {
            Part::One(p) => MultiPart::mixed().singlepart(p),
            Part::Many(p) => MultiPart::mixed().multipart(p),
        };
        for a in &d.attachments {
            let data = B64.decode(a.data.trim()).map_err(|_| AppError::Other(tr!("pièce jointe illisible : {}", "unreadable attachment: {}", a.name)))?;
            mixed = mixed.singlepart(Att::new(a.name.clone()).body(data, ctype(&a.mime)));
        }
        Part::Many(mixed)
    };
    let body = match (wrap, body) {
        (Some(w), Part::One(p)) => w(p.formatted())?,
        (Some(w), Part::Many(p)) => w(p.formatted())?,
        (None, p) => p,
    };
    let msg = match body {
        Part::One(p) => b.singlepart(p)?,
        Part::Many(p) => b.multipart(p)?,
    };
    Ok((msg.formatted(), mid))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acc() -> Account {
        Account { name: "Jean Élan".into(), email: "jean@exemple.fr".into(), ..Default::default() }
    }

    #[test]
    fn round_trip_with_inline_image_and_attachment() {
        let d = Draft {
            to: vec!["Marie Curie <marie@exemple.fr>".into(), "\"Dupont, Paul\" <p@x.org>".into()],
            subject: "Été à Évian".into(),
            html: "<p>Bonjour <b>Marie</b></p><img src=\"data:image/png;base64,iVBORw0KGgo=\">".into(),
            attachments: vec![DraftFile { name: "note été.txt".into(), mime: "text/plain".into(), data: B64.encode("salut"), ..Default::default() }],
            in_reply_to: "abc@x".into(),
            references: vec!["abc@x".into()],
            priority: 1,
            ..Default::default()
        };
        let (raw, mid) = build(&d, &acc(), false, None).unwrap();
        let s = summary(&raw);
        assert_eq!((s.subject.as_str(), s.mid.as_str(), s.priority, s.to.len()), ("Été à Évian", mid.as_str(), 1, 2));
        assert_eq!(s.refs, ["abc@x", "abc@x"]);
        assert_eq!(s.to[1].name, "Dupont, Paul");
        let m = MessageParser::default().parse(&raw).unwrap();
        let a = attachments(&m);
        let names: Vec<_> = a.iter().filter(|a| !a.inline).map(|a| a.name.clone()).collect();
        assert_eq!(names, ["note été.txt"]);
        let idx = a.iter().find(|a| !a.inline).unwrap().idx;
        assert_eq!(attachment_data(&raw, idx).unwrap().1, b"salut");
        assert!(m.body_html(0).unwrap().contains("cid:"));
        assert!(text_of(&m).1.starts_with("Bonjour Marie"));
    }

    #[test]
    fn bcc_never_leaves_in_the_sent_message() {
        let d = Draft { to: vec!["a@b.fr".into()], bcc: vec!["secret@b.fr".into()], html: "x".into(), ..Default::default() };
        let (raw, _) = build(&d, &acc(), false, None).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("secret@"));
        let (raw, _) = build(&d, &acc(), true, None).unwrap();
        assert!(String::from_utf8_lossy(&raw).contains("secret@"));
    }

    #[test]
    fn headers_cannot_be_injected() {
        let d = Draft { to: vec!["a@b.fr".into()], subject: "x\r\nBcc: z@z.fr".into(), html: "x".into(), ..Default::default() };
        let (raw, _) = build(&d, &acc(), false, None).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("\nBcc:"));
    }

    #[test]
    fn names_of_files() {
        assert_eq!(safe_name("..\\..\\Windows\\a:b.exe"), "a_b.exe");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("../"), "fichier");
    }

    #[test]
    fn suspicious_senders() {
        let raw = b"From: \"service@banque.fr\" <x@pirate.ru>\r\nReply-To: y@autre.com\r\nAuthentication-Results: mx; spf=pass; dmarc=fail\r\nSubject: a\r\n\r\nb";
        let m = MessageParser::default().parse(&raw[..]).unwrap();
        let (res, warn) = checks(&m);
        assert_eq!(res, "SPF=pass · DMARC=fail");
        assert_eq!(warn.len(), 3);
    }
}
