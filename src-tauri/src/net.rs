//! Connections to mail servers: TCP, TLS of the system, logins.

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
