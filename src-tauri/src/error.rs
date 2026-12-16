//! Error type shared by every backend module, sent to the interface as `{ kind, message }`.

use serde::{Serialize, Serializer};

#[derive(Debug, Clone)]
pub enum AppError {
    /// refused login: the interface asks for the password again
    Auth(String),
    NotFound(String),
    Config(String),
    Keyring(String),
    /// network or server failure (worth retrying)
    Net(String),
    Db(String),
    Crypto(String),
    Other(String),
}

impl AppError {
    pub fn kind(&self) -> &'static str {
        match self {
            AppError::Auth(_) => "auth",
            AppError::NotFound(_) => "not_found",
            AppError::Config(_) => "config",
            AppError::Keyring(_) => "keyring",
            AppError::Net(_) => "net",
            AppError::Db(_) => "db",
            AppError::Crypto(_) => "crypto",
            AppError::Other(_) => "other",
        }
    }

    pub fn message(&self) -> String {
        match self {
            AppError::Auth(v) => tr!("Connexion refusée : {v}", "Login refused: {v}"),
            AppError::NotFound(v) => tr!("Introuvable : {v}", "Not found: {v}"),
            AppError::Keyring(v) => tr!("Trousseau système : {v}", "System keyring: {v}"),
            AppError::Db(v) => tr!("Base locale : {v}", "Local store: {v}"),
            AppError::Net(v) => tr!("Réseau : {v}", "Network: {v}"),
            AppError::Crypto(v) => tr!("Chiffrement : {v}", "Encryption: {v}"),
            AppError::Config(v) | AppError::Other(v) => v.clone(),
        }
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}
impl std::error::Error for AppError {}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("AppError", 2)?;
        st.serialize_field("kind", self.kind())?;
        st.serialize_field("message", &self.message())?;
        st.end()
    }
}

macro_rules! from {
    ($t:ty, $v:ident) => {
        impl From<$t> for AppError {
            fn from(e: $t) -> Self {
                AppError::$v(e.to_string())
            }
        }
    };
}
from!(std::io::Error, Net);
from!(rusqlite::Error, Db);
from!(serde_json::Error, Other);
from!(native_tls::Error, Net);
from!(tokio::time::error::Elapsed, Net);
from!(lettre::error::Error, Other);
from!(lettre::address::AddressError, Other);
from!(zip::result::ZipError, Other);
from!(tauri::Error, Other);
from!(url::ParseError, Config);
from!(pgp::errors::Error, Crypto);
from!(der::Error, Crypto);

impl From<async_imap::error::Error> for AppError {
    fn from(e: async_imap::error::Error) -> Self {
        AppError::Net(format!("IMAP: {e}"))
    }
}
impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        // never the full URL: it may carry a private address or a token
        let e = e.without_url();
        // the useful part ("connection refused", "certificate…") is at the end of the chain
        let mut last: &dyn std::error::Error = &e;
        while let Some(n) = last.source() {
            last = n;
        }
        let (a, b) = (e.to_string(), last.to_string());
        AppError::Net(if a == b { a } else { format!("{a} ({b})") })
    }
}

pub type AppResult<T> = Result<T, AppError>;
