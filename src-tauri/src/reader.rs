//! A stored message made ready to be shown: opened when encrypted, cleaned, checked.

use std::collections::HashMap;

use base64::Engine as _;
use mail_parser::{MessageParser, MimeHeaders, PartType};
use serde_json::json;

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::model::*;
use crate::{clean, ical, mime, pgp, smime};

/// The message in clear, with what OpenPGP or S/MIME said of it.
pub struct Clear {
    pub raw: Vec<u8>,
    /// "" | encrypted | signed | both
    pub kind: String,
    pub smime: bool,
    pub ok: bool,
    pub info: String,
}

/// Headers of the outer message put in front of a decrypted part.
fn rejoin(outer: &mail_parser::Message, inner: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    for (n, v) in outer.headers_raw() {
        if !n.to_lowercase().starts_with("content-") && !n.eq_ignore_ascii_case("mime-version") {
            out.extend_from_slice(format!("{n}:{}\r\n", v.trim_end_matches(['\r', '\n'])).as_bytes());
        }
    }
    out.extend_from_slice(b"MIME-Version: 1.0\r\n");
    out.extend_from_slice(inner);
    out
}

pub fn open(db: &Db, raw: &[u8]) -> AppResult<Clear> {
    open_at(db, raw, 0)
}

/// `depth`: a message may hold another one, signed then encrypted.
fn open_at(db: &Db, raw: &[u8], depth: u8) -> AppResult<Clear> {
    let plain = |raw: &[u8]| Clear { raw: raw.to_vec(), kind: String::new(), smime: false, ok: false, info: String::new() };
    let Some(m) = MessageParser::default().parse(raw) else { return Ok(plain(raw)) };
    let ct = mime::header(&m, "Content-Type").to_lowercase();
    let from = m.from().and_then(|a| a.first()).and_then(|a| a.address()).unwrap_or_default();
    if ct.contains("pkcs7-mime") || (ct.starts_with("application/octet-stream") && ct.contains("smime.p7m")) {
        let part = m.parts.first().map(|p| p.contents()).unwrap_or_default();
        return Ok(match smime::open(db, part, from) {
            Ok(smime::Inside::Clear(inner)) => {
                // the signature is inside
                let c = if depth < 3 { open_at(db, &rejoin(&m, &inner), depth + 1)? } else { plain(&rejoin(&m, &inner)) };
                let kind = if c.kind.is_empty() { "encrypted" } else { "both" };
                Clear { kind: kind.into(), smime: true, ..c }
            }
            Ok(smime::Inside::Signed(inner, ok, info)) => {
                // encrypted then signed: the contents still have to be opened
                let c = if depth < 3 { open_at(db, &rejoin(&m, &inner), depth + 1)? } else { plain(&rejoin(&m, &inner)) };
                let kind = if c.kind.contains("enc") || c.kind == "both" { "both" } else { "signed" };
                Clear { raw: c.raw, kind: kind.into(), smime: true, ok, info }
            }
            Err(e) => Clear { kind: "encrypted".into(), smime: true, info: e.to_string(), ..plain(raw) },
        });
    }
    if ct.starts_with("multipart/encrypted") {
        let armor = m.parts.iter().find_map(|p| {
            let t = String::from_utf8_lossy(p.contents());
            t.contains("-----BEGIN PGP MESSAGE-----").then(|| t.into_owned())
        });
        let Some(armor) = armor else { return Ok(plain(raw)) };
        return Ok(match pgp::open(db, armor.trim()) {
            Ok(o) => {
                let mut c = Clear { raw: rejoin(&m, &o.data), kind: if o.signed { "both" } else { "encrypted" }.into(), smime: false, ok: o.ok, info: o.info };
                // signed first, then encrypted: the signature is inside
                if !o.signed && String::from_utf8_lossy(&o.data[..o.data.len().min(2000)]).to_lowercase().contains("multipart/signed") {
                    let i = open_at(db, &c.raw, depth + 1)?;
                    c = Clear { kind: "both".into(), ..i };
                }
                c
            }
            Err(e) => Clear { kind: "encrypted".into(), info: e.to_string(), ..plain(raw) },
        });
    }
    if ct.starts_with("multipart/signed") {
        let PartType::Multipart(sub) = &m.parts[0].body else { return Ok(plain(raw)) };
        if let (Some(a), Some(b)) = (sub.first().and_then(|i| m.part(*i)), sub.get(1).and_then(|i| m.part(*i))) {
            let data = raw.get(a.raw_header_offset() as usize..a.raw_end_offset() as usize).unwrap_or_default();
            let smime = b.content_type().is_some_and(|t| t.subtype().is_some_and(|s| s.to_lowercase().contains("pkcs7-signature")));
            let (ok, info) = if smime { smime::verify(db, b.contents(), data, from) } else { pgp::verify(db, String::from_utf8_lossy(b.contents()).trim(), data) };
            return Ok(Clear { kind: "signed".into(), smime, ok, info, ..plain(raw) });
        }
    }
    // text pasted in the body ("inline PGP")
    if let Some(t) = m.body_text(0) {
        let wrap = |text: &str| {
            let mut inner = b"Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 8bit\r\n\r\n".to_vec();
            inner.extend_from_slice(text.as_bytes());
            rejoin(&m, &inner)
        };
        if let Some(i) = t.find("-----BEGIN PGP MESSAGE-----") {
            let end = t.find("-----END PGP MESSAGE-----").map(|e| e + 25).unwrap_or(t.len());
            if end > i {
                return Ok(match pgp::open(db, &t[i..end]) {
                    Ok(o) => Clear { raw: wrap(&String::from_utf8_lossy(&o.data)), kind: if o.signed { "both" } else { "encrypted" }.into(), smime: false, ok: o.ok, info: o.info },
                    Err(e) => Clear { kind: "encrypted".into(), info: e.to_string(), ..plain(raw) },
                });
            }
        }
        if t.trim_start().starts_with("-----BEGIN PGP SIGNED MESSAGE-----")
            && let Some((text, ok, info)) = pgp::verify_clear(db, t.trim_start())
        {
            return Ok(Clear { raw: wrap(&text), kind: "signed".into(), smime: false, ok, info });
        }
    }
    Ok(plain(raw))
}

/// Raw message in clear, for the attachments and the answers.
pub fn clear_raw(db: &Db, id: i64) -> AppResult<Vec<u8>> {
    let raw = db.raw(id)?.ok_or_else(|| AppError::NotFound(tr!("contenu du message", "message content")))?;
    Ok(open(db, &raw)?.raw)
}

/// `images`: load the remote images too.
pub async fn read(db: &Db, id: i64, images: bool) -> AppResult<Reading> {
    let row = db.msg(id)?;
    let raw = db.raw(id)?.ok_or_else(|| AppError::NotFound(tr!("contenu du message", "message content")))?;
    let c = open(db, &raw)?;
    let mut r = {
        let m = MessageParser::default().parse(&c.raw).ok_or_else(|| AppError::Other(tr!("message illisible", "unreadable message")))?;
        let (auth_results, warnings) = mime::checks(&m);
        let mut r = Reading {
            cc: mime::addrs(m.cc()),
            bcc: mime::addrs(m.bcc()),
            reply_to: mime::addrs(m.reply_to()),
            text: m.body_text(0).map(|t| t.into_owned()).unwrap_or_default(),
            attachments: mime::attachments(&m),
            unsubscribe: mime::unsubscribe(&m),
            receipt_to: mime::header(&m, "Disposition-Notification-To"),
            crypto: c.kind,
            crypto_info: c.info,
            crypto_ok: c.ok,
            smime: c.smime,
            auth_results,
            warnings,
            row,
            ..Default::default()
        };
        // images of the message itself ("cid:")
        let mut own = HashMap::new();
        for a in r.attachments.iter().filter(|a| !a.cid.is_empty() && a.mime.starts_with("image/")) {
            if let Some(p) = m.attachment(a.idx as u32) {
                own.insert(format!("cid:{}", a.cid), format!("data:{};base64,{}", a.mime, base64::engine::general_purpose::STANDARD.encode(p.contents())));
            }
        }
        // several parts (text, then image, then text: Apple Mail): all shown
        let is_html = m.html_bodies().any(|p| matches!(p.body, PartType::Html(_)));
        if is_html {
            r.html = m
                .html_bodies()
                .map(|p| match &p.body {
                    PartType::Html(h) => h.to_string(),
                    PartType::Text(t) => clean::text_to_html(t),
                    _ => String::new(),
                })
                .collect::<Vec<_>>()
                .join("\n");
        }
        r.invite = m.parts.iter().find(|p| p.is_content_type("text", "calendar")).and_then(|p| p.text_contents()).and_then(|t| {
            let (method, e) = ical::invitation(t)?;
            Some(json!({ "method": method, "event": e }))
        });
        (r, own)
    };
    let (ref mut r, ref mut own) = r;
    if r.html.is_empty() {
        r.html = clean::text_to_html(&r.text);
    } else {
        let (show, track) = clean::remote_images(&r.html);
        r.trackers = track.iter().filter_map(|u| url::Url::parse(u).ok()?.host_str().map(str::to_string)).collect();
        if images {
            own.extend(clean::fetch_images(&show).await);
        } else {
            r.remote = show.len();
        }
        r.html = clean::clean(&r.html, own);
    }
    Ok(std::mem::take(r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn newsletter_with_invitation_and_tracker() {
        let (_d, db) = crate::db::tests::tmp();
        let f = db.folder_upsert("a", "INBOX", "INBOX", "inbox", "/", true).unwrap();
        let raw = b"From: News <n@x.fr>\r\nMessage-ID: <1@x>\r\nSubject: Hi\r\nList-Unsubscribe: <mailto:u@x.fr>, <https://x.fr/u?1>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p onclick=x>Salut</p><img src=\"https://x.fr/a.png\"><img src=\"https://t.fr/o.gif\" width=1 height=1><img src=\"cid:k\">\r\n--b\r\nContent-Type: image/png\r\nContent-ID: <k>\r\nContent-Transfer-Encoding: base64\r\n\r\nAAAA\r\n--b\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:z\r\nSUMMARY:R\xc3\xa9union\r\nDTSTART:20260101T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n--b--\r\n";
        let mut m = mime::summary(raw);
        assert!(m.newsletter);
        m.uid = 1;
        let id = db.insert("a", f, &[m]).unwrap()[0];
        crate::imap::store_body(&db, id, raw).unwrap();
        let r = read(&db, id, false).await.unwrap();
        assert_eq!((r.remote, r.trackers.clone()), (1, vec!["t.fr".to_string()]));
        assert!(r.html.contains("data:image/png;base64,AAAA") && !r.html.contains("x.fr") && !r.html.contains("onclick"));
        assert!(r.unsubscribe.unwrap().one_click);
        assert_eq!(r.invite.unwrap()["event"]["title"], "Réunion");
        assert!(!db.msg(id).unwrap().has_attach);
    }
}
