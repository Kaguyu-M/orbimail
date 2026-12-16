//! Servers of an address. Only the domain is sent to the outside, never the address.

use std::time::Duration;

use futures_util::future::join_all;
use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::{RData, RecordType};

use crate::error::{AppError, AppResult};
use crate::imap;
use crate::model::Account;
use crate::net::{self, Cred};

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

/// Hosts of other people's domains, recognised by the end of their mail exchanger (MX):
/// the domain itself says nothing, or has names whose certificate is the one of the host.
const HOSTED: &[Known] = &[
    (&["google.com", "googlemail.com"], "imap.gmail.com", "smtp.gmail.com", 465, "tls", "", "google"),
    (&["protection.outlook.com", "mx.microsoft"], "outlook.office365.com", "smtp.office365.com", 587, "starttls", "", "microsoft"),
    (&["ovh.net"], OVH, OVH, 465, "tls", "", ""),
    (&["ovh.ca"], "imap.mail.ovh.ca", "smtp.mail.ovh.ca", 465, "tls", "", ""),
    (&["icloud.com"], "imap.mail.me.com", "smtp.mail.me.com", 587, "starttls", "https://caldav.icloud.com", ""),
    (&["gandi.net"], "mail.gandi.net", "mail.gandi.net", 465, "tls", "", ""),
    (&["infomaniak.ch", "infomaniak.com"], "mail.infomaniak.com", "mail.infomaniak.com", 465, "tls", "https://sync.infomaniak.com", ""),
    (&["messagingengine.com"], "imap.fastmail.com", "smtp.fastmail.com", 465, "tls", "https://caldav.fastmail.com", ""),
    (&["mailbox.org"], "imap.mailbox.org", "smtp.mailbox.org", 465, "tls", "https://dav.mailbox.org", ""),
];

const OVH: &str = "ssl0.ovh.net";
/// Servers of OVH's "Email Pro" and "Exchange" offers: nothing public says which one holds an
/// address (only the customer's panel does).
const OVH_PRO: &[&str] = &["pro1.mail.ovh.net", "pro2.mail.ovh.net", "pro3.mail.ovh.net", "ex.mail.ovh.net", "ex2.mail.ovh.net", "ex3.mail.ovh.net", "ex4.mail.ovh.net", "ex5.mail.ovh.net"];

fn under(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|h| h.ends_with('.'))
}

fn hosted(mx: &str) -> Option<&'static Known> {
    HOSTED.iter().find(|k| k.0.iter().any(|d| under(mx, d)))
}

fn apply(a: &mut Account, k: &Known) {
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
}

/// Settings of an account signed in with Google or Microsoft: no search needed.
pub fn signed_in(a: &mut Account) {
    let domain = a.email.rsplit('@').next().unwrap_or_default().to_lowercase();
    let mine = |k: &&Known| k.6 == a.provider;
    if let Some(k) = KNOWN.iter().filter(mine).find(|k| k.0.contains(&domain.as_str())).or_else(|| HOSTED.iter().find(mine)) {
        apply(a, k);
        (a.in_port, a.in_security) = (993, "tls".into());
    }
    if a.provider == "google" {
        // two services, each with its own address
        a.dav_url = format!("https://apidata.googleusercontent.com/caldav/v2/{0}/user https://www.googleapis.com/carddav/v1/principals/{0}/", a.email);
    }
}

/// Names and ports of the MX or SRV records of a name, preferred first.
async fn records(dns: &TokioResolver, name: &str, kind: RecordType) -> Vec<(String, u16)> {
    let Ok(Ok(l)) = tokio::time::timeout(Duration::from_secs(8), dns.lookup(format!("{name}."), kind)).await else { return vec![] };
    let clean = |n: String| n.trim_end_matches('.').to_lowercase();
    let mut v: Vec<(u16, String, u16)> = l
        .answers()
        .iter()
        .filter_map(|r| match &r.data {
            RData::MX(m) => Some((m.preference, clean(m.exchange.to_string()), 25)),
            RData::SRV(s) => Some((s.priority, clean(s.target.to_string()), s.port)),
            _ => None,
        })
        .filter(|r| !r.1.is_empty())
        .collect();
    v.sort();
    v.into_iter().map(|r| (r.1, r.2)).collect()
}

/// Does this server answer, with a certificate of its own name?
async fn answers(host: &str, port: u16) -> bool {
    let go = async { net::tls(host, Box::new(net::tcp(host, port).await?), false).await };
    tokio::time::timeout(Duration::from_secs(6), go).await.is_ok_and(|r| r.is_ok())
}

async fn logs_in(a: &Account, password: &str) -> bool {
    let go = async {
        let mut s = imap::connect_with(a, Cred::Password(password.into())).await?;
        let _ = s.logout().await;
        Ok::<_, AppError>(())
    };
    tokio::time::timeout(Duration::from_secs(15), go).await.is_ok_and(|r| r.is_ok())
}

/// OVH: the usual offer (MX Plan, Zimbra) first, then, when the password is refused there,
/// the servers of the other two. The password only goes to OVH, over a verified connection.
async fn ovh(a: &Account, announced: Option<String>, password: &str) -> Account {
    let on = |h: &str| Account { in_host: h.into(), smtp_host: h.into(), smtp_port: 587, smtp_security: "starttls".into(), ..a.clone() };
    let mut first: Vec<Account> = announced.iter().map(|h| on(h)).collect();
    first.push(a.clone());
    if !password.is_empty() {
        for c in &first {
            if logs_in(c, password).await {
                return c.clone();
            }
        }
        let others: Vec<Account> = OVH_PRO.iter().filter(|h| announced.as_deref() != Some(**h)).map(|h| on(h)).collect();
        let ok = join_all(others.iter().map(|c| logs_in(c, password))).await;
        if let Some(i) = ok.iter().position(|x| *x) {
            return others[i].clone();
        }
    }
    first.swap_remove(0)
}

/// Built-in list, then who hosts the mail of the domain (MX), then the configuration it
/// publishes (autoconfig, SRV), Thunderbird's public list, and at last the usual names.
/// `password`, when already typed, tells apart the offers of a host that has several.
pub async fn discover(email: &str, password: &str) -> AppResult<Account> {
    let email = email.trim();
    let domain = email.rsplit('@').next().unwrap_or_default().to_lowercase();
    if domain.is_empty() || !email.contains('@') {
        return Err(AppError::Config(tr!("Adresse e-mail invalide", "Invalid e-mail address")));
    }
    let mut a = Account {
        kind: "imap".into(),
        email: email.into(),
        login: email.into(),
        auth: "password".into(),
        in_port: 993,
        in_security: "tls".into(),
        smtp_port: 465,
        smtp_security: "tls".into(),
        enabled: true,
        save_sent: true,
        notify: true,
        offline_days: 90,
        poll_minutes: 5,
        ..Default::default()
    };
    if let Some(k) = KNOWN.iter().find(|k| k.0.contains(&domain.as_str())) {
        apply(&mut a, k);
        return Ok(a);
    }
    let dns = TokioResolver::builder_tokio().and_then(|b| b.build()).map_err(|e| AppError::Net(format!("DNS : {e}")))?;
    let mx = records(&dns, &domain, RecordType::MX).await;
    if let Some(k) = mx.iter().find_map(|m| hosted(&m.0)) {
        apply(&mut a, k);
        if a.in_host == OVH {
            let srv = records(&dns, &format!("_autodiscover._tcp.{domain}"), RecordType::SRV).await;
            let announced = srv.into_iter().map(|s| s.0).find(|h| OVH_PRO.contains(&h.as_str()));
            a = ovh(&a, announced, password).await;
        }
        return Ok(a);
    }

    let mut urls = vec![
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
        format!("https://autoconfig.thunderbird.net/v1.1/{domain}"),
    ];
    // the public list also knows the hosts, by the domain of their mail exchanger
    if let Some((m, _)) = mx.first() {
        let p: Vec<&str> = m.split('.').collect();
        urls.extend([3, 2].into_iter().filter(|n| p.len() >= *n).map(|n| format!("https://autoconfig.thunderbird.net/v1.1/{}", p[p.len() - n..].join("."))));
    }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(6)).build()?;
    let client = &client;
    let texts = join_all(urls.iter().map(|u| async move {
        let r = client.get(u).send().await.ok().filter(|r| r.status().is_success())?;
        r.text().await.ok()
    }))
    .await;
    for t in texts.iter().flatten() {
        let mut b = a.clone();
        if autoconfig(t, email, &mut b) {
            return Ok(b);
        }
    }

    // DNS is not signed: from here on, only names inside the domain
    let inside = |v: Vec<(String, u16)>| v.into_iter().find(|x| under(&x.0, &domain));
    let (i, s) = (format!("_imaps._tcp.{domain}"), format!("_submissions._tcp.{domain}"));
    if let (Some(i), Some(s)) = (inside(records(&dns, &i, RecordType::SRV).await), inside(records(&dns, &s, RecordType::SRV).await)) {
        (a.in_host, a.in_port) = i;
        (a.smtp_host, a.smtp_port) = s;
        return Ok(a);
    }
    // usual names: the first one that answers with a certificate of that name
    let mut names = vec![format!("imap.{domain}"), format!("mail.{domain}")];
    names.extend(inside(mx).map(|m| m.0));
    let ok = join_all(names.iter().map(|h| answers(h, 993))).await;
    let Some(i) = ok.iter().position(|x| *x) else {
        return Err(AppError::Net(tr!("aucun serveur de courrier trouvé pour {domain}", "no mail server found for {domain}")));
    };
    a.in_host = names[i].clone();
    let smtp = format!("smtp.{domain}");
    if answers(&smtp, 465).await {
        a.smtp_host = smtp;
    } else {
        a.smtp_host = a.in_host.clone();
        if !answers(&a.smtp_host, 465).await {
            a.smtp_port = 587;
            a.smtp_security = "starttls".into();
        }
    }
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
    // a password never travels in clear because a published file says so
    !a.in_host.is_empty() && !a.smtp_host.is_empty() && a.in_security != "none" && a.smtp_security != "none"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_in_accounts() {
        let of = |provider: &str, email: &str| {
            let mut a = Account { provider: provider.into(), email: email.into(), ..Default::default() };
            signed_in(&mut a);
            a
        };
        assert_eq!(of("microsoft", "x@hotmail.fr").smtp_host, "smtp-mail.outlook.com");
        assert_eq!(of("microsoft", "x@societe.fr").smtp_host, "smtp.office365.com");
        let g = of("google", "x@societe.fr");
        assert_eq!((g.in_host.as_str(), g.in_port, g.save_sent), ("imap.gmail.com", 993, false));
        assert_eq!(g.dav_url.split(' ').count(), 2);
    }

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
        let a = discover("Jean@Orange.fr", "").await.unwrap();
        assert_eq!((a.in_host.as_str(), a.smtp_port), ("imap.orange.fr", 465));
        assert_eq!(discover("x@outlook.com", "").await.unwrap().auth, "oauth");
        assert!(discover("rien", "").await.is_err());
    }

    #[test]
    fn hosts_by_exchanger() {
        let host = |mx: &str| hosted(mx).map(|k| k.1);
        assert_eq!(host("mx1.mail.ovh.net"), Some(OVH));
        assert_eq!(host("mx2.ovh.net"), Some(OVH));
        assert_eq!(host("exemple-fr.mail.protection.outlook.com"), Some("outlook.office365.com"));
        assert_eq!(host("aspmx.l.google.com"), Some("imap.gmail.com"));
        assert_eq!(host("mx.pas-ovh.net"), None);
    }

    /// Real records and servers: `cargo test --lib hosted_at_ovh -- --ignored`.
    #[tokio::test]
    #[ignore]
    async fn hosted_at_ovh() {
        let a = discover("personne@soyoustart.com", "").await.unwrap();
        assert_eq!((a.in_host.as_str(), a.in_port, a.smtp_host.as_str(), a.smtp_port), (OVH, 993, OVH, 465));
        assert!(answers(&a.in_host, a.in_port).await && answers(&a.smtp_host, a.smtp_port).await);
        assert!(!answers("smtp.soyoustart.com", 465).await, "its certificate is the one of ssl0.ovh.net");
        assert!(discover("personne@domaine-qui-n-existe-pas-orbimail.fr", "").await.is_err());
    }
}
