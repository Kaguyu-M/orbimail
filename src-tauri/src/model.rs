//! Data exchanged with the interface.

use serde::{Deserialize, Serialize};
use serde_json::Value;

fn yes() -> bool {
    true
}
fn days() -> u32 {
    90
}
fn poll() -> u32 {
    5
}

/// Mail account. Passwords are never here: they live in the system keyring.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub id: String,
    /// "imap" | "pop3" | "local" | "rss"
    pub kind: String,
    /// name shown in the folder tree
    pub label: String,
    /// name shown to the recipients
    pub name: String,
    pub email: String,
    /// "pro" | "perso" | any profile name
    pub profile: String,
    pub color: String,
    pub login: String,
    /// "password" | "oauth"
    pub auth: String,
    /// "google" | "microsoft" when auth is "oauth"
    pub provider: String,
    pub in_host: String,
    pub in_port: u16,
    /// "tls" | "starttls" | "none"
    pub in_security: String,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: String,
    /// separate SMTP login (empty: same as the incoming one)
    pub smtp_login: String,
    /// self-signed certificate accepted (explicit choice of the user)
    pub insecure_tls: bool,
    /// other sender addresses: "Name <a@b>"
    pub aliases: Vec<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// copy to "Sent" (off for servers that do it themselves, like Gmail)
    #[serde(default = "yes")]
    pub save_sent: bool,
    /// bodies kept offline, in days (0: all)
    #[serde(default = "days")]
    pub offline_days: u32,
    #[serde(default = "poll")]
    pub poll_minutes: u32,
    #[serde(default = "yes")]
    pub notify: bool,
    /// default signature (id in the library), for new messages / for replies
    pub signature: String,
    pub signature_reply: String,
    /// POP3: delete from the server after download
    pub pop_delete: bool,
    /// CalDAV / CardDAV base address (empty: none)
    pub dav_url: String,
    pub pos: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Folder {
    pub id: i64,
    pub account_id: String,
    pub path: String,
    pub name: String,
    pub role: String,
    pub delim: String,
    pub unread: i64,
    pub total: i64,
    pub fav: bool,
    pub selectable: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Addr {
    pub name: String,
    pub addr: String,
}

impl Addr {
    pub fn display(&self) -> String {
        if self.name.is_empty() { self.addr.clone() } else { format!("{} <{}>", self.name, self.addr) }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MsgRow {
    pub id: i64,
    pub account_id: String,
    pub folder_id: i64,
    pub uid: i64,
    pub mid: String,
    pub thread: String,
    pub subject: String,
    pub from: Addr,
    pub to: Vec<Addr>,
    pub date: i64,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub forwarded: bool,
    pub draft: bool,
    pub has_attach: bool,
    pub size: i64,
    pub snippet: String,
    pub newsletter: bool,
    pub priority: i64,
    pub snooze_until: i64,
    pub pinned: bool,
    pub muted: bool,
    pub note: String,
    pub watch_until: i64,
    pub tags: Vec<i64>,
    /// messages in the conversation, and unread ones (threaded lists)
    pub count: i64,
    pub unread: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ListQuery {
    pub folder_id: Option<i64>,
    /// unified view: inbox, sent, drafts, archive, trash, junk, unread, flagged, snoozed,
    /// watching, newsletters, pinned, all
    pub view: Option<String>,
    pub tag: Option<i64>,
    pub account_id: Option<String>,
    pub profile: Option<String>,
    /// search text with operators (see search.rs)
    pub search: String,
    /// date | from | subject | size
    pub sort: String,
    pub asc: bool,
    pub threaded: bool,
    pub unread_only: bool,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListPage {
    pub rows: Vec<MsgRow>,
    pub total: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Attachment {
    pub idx: usize,
    pub name: String,
    pub mime: String,
    pub size: usize,
    pub cid: String,
    pub inline: bool,
}

/// A message ready to be shown.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Reading {
    pub row: MsgRow,
    pub cc: Vec<Addr>,
    pub bcc: Vec<Addr>,
    pub reply_to: Vec<Addr>,
    pub html: String,
    pub text: String,
    pub attachments: Vec<Attachment>,
    /// remote images not loaded
    pub remote: usize,
    /// tracking pixels removed (hosts)
    pub trackers: Vec<String>,
    pub unsubscribe: Option<Unsubscribe>,
    pub invite: Option<Value>,
    pub receipt_to: String,
    /// "" | "encrypted" | "signed" | "both", then the check of the signature
    pub crypto: String,
    pub crypto_info: String,
    pub crypto_ok: bool,
    pub smime: bool,
    /// SPF / DKIM / DMARC results of the receiving server, and warnings
    pub auth_results: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Unsubscribe {
    pub url: String,
    pub mailto: String,
    pub one_click: bool,
}

/// Message being written.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub id: String,
    pub account_id: String,
    /// sender ("Name <address>"), empty: the account's
    pub from: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub subject: String,
    pub html: String,
    pub plain: bool,
    pub attachments: Vec<DraftFile>,
    pub in_reply_to: String,
    pub references: Vec<String>,
    /// local id of the message answered / forwarded
    pub reply_id: Option<i64>,
    pub forward: bool,
    pub priority: i64,
    pub receipt: bool,
    pub encrypt: bool,
    pub sign: bool,
    /// with certificates (S/MIME) instead of OpenPGP
    pub smime: bool,
    /// send at this time (0: now)
    pub send_at: i64,
    /// warn when nobody answered within N days (0: no)
    pub watch_days: i64,
    /// one personal message per recipient, {{prénom}} {{nom}} {{email}} replaced
    pub mass: bool,
    /// calendar part (invitation or answer) and its method
    pub ics: String,
    pub ics_method: String,
    /// server copy of the draft, removed once sent
    pub server_draft: Option<i64>,
    pub saved_at: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DraftFile {
    pub name: String,
    pub mime: String,
    pub size: usize,
    /// base64
    pub data: String,
    pub cid: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutItem {
    pub id: i64,
    pub account_id: String,
    pub subject: String,
    pub to: String,
    pub send_at: i64,
    /// waiting | sending | error
    pub state: String,
    pub error: String,
    pub group: String,
}
