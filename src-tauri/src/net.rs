//! Connections to mail servers: TCP, TLS of the system, logins, server search for an address.

use std::fmt::Debug;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

use crate::error::{AppError, AppResult};
use crate::model::Account;
use crate::secrets;

pub trait Io: AsyncRead + AsyncWrite + Unpin + Send + Debug {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + Debug> Io for T {}
pub type Stream = Box<dyn Io>;

pub const TIMEOUT: Duration = Duration::from_secs(30);

pub async fn tcp(host: &str, port: u16) -> AppResult<TcpStream> {
    let s = tokio::time::timeout(TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| AppError::Net(tr!("{host}:{port} ne répond pas", "{host}:{port} does not answer")))?
        .map_err(|e| AppError::Net(format!("{host}:{port} : {e}")))?;
    let _ = s.set_nodelay(true);
    Ok(s)
}

pub async fn tls(host: &str, s: Stream, insecure: bool) -> AppResult<Stream> {
    let c = native_tls::TlsConnector::builder()
        .min_protocol_version(Some(native_tls::Protocol::Tlsv12))
        .danger_accept_invalid_certs(insecure)
        .danger_accept_invalid_hostnames(insecure)
        .build()?;
    let s = tokio::time::timeout(TIMEOUT, tokio_native_tls::TlsConnector::from(c).connect(host, s))
        .await?
        .map_err(|e| AppError::Net(tr!("certificat ou TLS refusé par {host} : {e}", "certificate or TLS refused by {host}: {e}")))?;
    Ok(Box::new(s))
}

/// Password or access token of an account.
pub enum Cred {
    Password(String),
    Token(String),
}

pub async fn credential(a: &Account, smtp: bool) -> AppResult<Cred> {
    if a.auth == "oauth" {
        return Ok(Cred::Token(crate::oauth::access_token(&a.id, &a.provider).await?));
    }
    let own = format!("{}#smtp", a.id);
    let pw = if smtp && !a.smtp_login.is_empty() { secrets::get_password(&own)? } else { None };
    match pw {
        Some(p) => Ok(Cred::Password(p)),
        None => secrets::get_password(&a.id)?
            .map(Cred::Password)
            .ok_or_else(|| AppError::Auth(tr!("mot de passe de {} absent du trousseau", "no password for {} in the keyring", a.email))),
    }
}

/// SASL XOAUTH2 (Google, Microsoft).
pub fn xoauth2(login: &str, token: &str) -> String {
    format!("user={login}\x01auth=Bearer {token}\x01\x01")
}

// ---- settings of the server from the address

/// Known providers: domain end → (IMAP, SMTP, SMTP port, SMTP security, DAV, sign-in).
type Known = (&'static [&'static str], &'static str, &'static str, u16, &'static str, &'static str, &'static str);
const KNOWN: &[Known] = &[
    (&["gmail.com", "googlemail.com"], "imap.gmail.com", "smtp.gmail.com", 465, "tls", "", "google"),
    (&["outlook.com", "outlook.fr", "hotmail.com", "hotmail.fr", "live.com", "live.fr", "msn.com"], "outlook.office365.com", "smtp-mail.outlook.com", 587, "starttls", "", "microsoft"),
    (&["icloud.com", "me.com", "mac.com"], "imap.mail.me.com", "smtp.mail.me.com", 587, "starttls", "https://caldav.icloud.com", ""),
    (&["yahoo.com", "yahoo.fr", "ymail.com"], "imap.mail.yahoo.com", "smtp.mail.yahoo.com", 465, "tls", "https://caldav.calendar.yahoo.com", ""),
    (&["orange.fr", "wanadoo.fr"], "imap.orange.fr", "smtp.orange.fr", 465, "tls", "", ""),
    (&["free.fr"], "imap.free.fr", "smtp.free.fr", 465, "tls", "", ""),
    (&["sfr.fr", "neuf.fr"], "imap.sfr.fr", "smtp.sfr.fr", 465, "tls", "", ""),
    (&["laposte.net"], "imap.laposte.net", "smtp.laposte.net", 465, "tls", "", ""),
    (&["bbox.fr"], "imap4.bbox.fr", "smtp.bbox.fr", 465, "tls", "", ""),
    (&["gmx.fr", "gmx.com", "gmx.net"], "imap.gmx.com", "mail.gmx.com", 465, "tls", "", ""),
    (&["fastmail.com", "fastmail.fm"], "imap.fastmail.com", "smtp.fastmail.com", 465, "tls", "https://caldav.fastmail.com", ""),
    (&["mailo.com", "netc.fr"], "mail.mailo.com", "mail.mailo.com", 465, "tls", "https://dav.mailo.com", ""),
    (&["posteo.net", "posteo.de"], "posteo.de", "posteo.de", 465, "tls", "https://posteo.de:8443", ""),
    (&["mailbox.org"], "imap.mailbox.org", "smtp.mailbox.org", 465, "tls", "https://dav.mailbox.org", ""),
    (&["ik.me", "infomaniak.com"], "mail.infomaniak.com", "mail.infomaniak.com", 465, "tls", "https://sync.infomaniak.com", ""),
    (&["zoho.com", "zohomail.eu"], "imap.zoho.com", "smtp.zoho.com", 465, "tls", "", ""),
];

/// Servers of an address: built-in list, then the configuration published by the domain
/// (autoconfig), then Thunderbird's public list, then the usual names. Only the domain is sent.
pub async fn discover(email: &str) -> AppResult<Account> {
    let domain = email.rsplit('@').next().unwrap_or_default().trim().to_lowercase();
    if domain.is_empty() || !email.contains('@') {
        return Err(AppError::Config(tr!("Adresse e-mail invalide", "Invalid e-mail address")));
    }
    let mut a = Account {
        kind: "imap".into(),
        email: email.trim().into(),
        login: email.trim().into(),
        auth: "password".into(),
        in_port: 993,
        in_security: "tls".into(),
        enabled: true,
        save_sent: true,
        notify: true,
        offline_days: 90,
        poll_minutes: 5,
        ..Default::default()
    };
    if let Some(k) = KNOWN.iter().find(|k| k.0.contains(&domain.as_str())) {
        a.in_host = k.1.into();
        a.smtp_host = k.2.into();
        a.smtp_port = k.3;
        a.smtp_security = k.4.into();
        a.dav_url = k.5.into();
        a.provider = k.6.into();
        // both keep a copy of what is sent by themselves
        a.save_sent = !matches!(k.6, "google" | "microsoft");
        if k.6 == "microsoft" {
            a.auth = "oauth".into();
        }
        return Ok(a);
    }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(6)).build()?;
    for u in [
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
        format!("https://autoconfig.thunderbird.net/v1.1/{domain}"),
    ] {
        if let Ok(r) = client.get(&u).send().await
            && r.status().is_success()
            && let Ok(t) = r.text().await
            && autoconfig(&t, email, &mut a)
        {
            return Ok(a);
        }
    }
    // usual names: the first one that answers
    for h in [format!("imap.{domain}"), format!("mail.{domain}")] {
        if tokio::time::timeout(Duration::from_secs(4), TcpStream::connect((h.as_str(), 993))).await.is_ok_and(|r| r.is_ok()) {
            a.in_host = h.clone();
            a.smtp_host = if h.starts_with("imap.") { format!("smtp.{domain}") } else { h };
            a.smtp_port = 465;
            a.smtp_security = "tls".into();
            return Ok(a);
        }
    }
    a.in_host = format!("imap.{domain}");
    a.smtp_host = format!("smtp.{domain}");
    a.smtp_port = 465;
    a.smtp_security = "tls".into();
    Ok(a)
}

/// Reads a Mozilla "clientConfig" file into the account.
fn autoconfig(xml: &str, email: &str, a: &mut Account) -> bool {
    let Ok(root) = crate::xml::parse(xml) else { return false };
    let local = email.split('@').next().unwrap_or_default();
    let fill = |s: &str| s.replace("%EMAILADDRESS%", email).replace("%EMAILLOCALPART%", local).replace("%EMAILDOMAIN%", email.rsplit('@').next().unwrap_or_default());
    let sec = |s: &str| match s {
        "SSL" => "tls",
        "STARTTLS" => "starttls",
        _ => "none",
    };
    let inc = root.all("incomingServer");
    let Some(i) = inc.iter().find(|n| n.attr("type") == "imap").or_else(|| inc.iter().find(|n| n.attr("type") == "pop3")) else { return false };
    let out = root.all("outgoingServer");
    let Some(o) = out.first() else { return false };
    a.kind = i.attr("type").into();
    a.in_host = fill(&i.child_text("hostname"));
    a.in_port = i.child_text("port").parse().unwrap_or(993);
    a.in_security = sec(&i.child_text("socketType")).into();
    a.login = fill(&i.child_text("username"));
    a.smtp_host = fill(&o.child_text("hostname"));
    a.smtp_port = o.child_text("port").parse().unwrap_or(465);
    a.smtp_security = sec(&o.child_text("socketType")).into();
    !a.in_host.is_empty() && !a.smtp_host.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_autoconfig() {
        let mut a = Account::default();
        assert!(autoconfig(
            r#"<?xml version="1.0"?><clientConfig version="1.1"><emailProvider id="x.fr">
              <incomingServer type="pop3"><hostname>pop.x.fr</hostname><port>995</port><socketType>SSL</socketType><username>%EMAILADDRESS%</username></incomingServer>
              <incomingServer type="imap"><hostname>imap.%EMAILDOMAIN%</hostname><port>143</port><socketType>STARTTLS</socketType><username>%EMAILLOCALPART%</username></incomingServer>
              <outgoingServer type="smtp"><hostname>smtp.x.fr</hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer></emailProvider></clientConfig>"#,
            "jean@x.fr",
            &mut a
        ));
        assert_eq!((a.kind.as_str(), a.in_host.as_str(), a.in_port, a.login.as_str(), a.smtp_security.as_str()), ("imap", "imap.x.fr", 143, "jean", "starttls"));
    }

    #[tokio::test]
    async fn known_providers() {
        let a = discover("Jean@Orange.fr").await.unwrap();
        assert_eq!((a.in_host.as_str(), a.smtp_port), ("imap.orange.fr", 465));
        assert_eq!(discover("x@outlook.com").await.unwrap().auth, "oauth");
        assert!(discover("rien").await.is_err());
    }
}
