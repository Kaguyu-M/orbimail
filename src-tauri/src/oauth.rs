//! "Sign in with Google / Microsoft" (OAuth 2, PKCE, answer received on 127.0.0.1).
//! Both require an application identifier registered by the owner of the program: it is read
//! from the settings (`oauth_<provider>_id`), the optional secret from the system keyring.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::secrets;

struct Provider {
    auth: String,
    token: String,
    scope: &'static str,
    /// name of this computer in the return address: Microsoft only ignores the port for
    /// "localhost", Google asks for the numeric address
    back: &'static str,
}

/// Identifiers registered for Orbimail: (provider, identifier, secret). Google gives a "secret" to
/// installed applications too, which it does not treat as one. Empty: the user gives their own,
/// and theirs always comes first.
const BUILT_IN: [(&str, &str, &str); 2] = [("google", "", ""), ("microsoft", "", "")];

fn built_in(p: &str) -> Option<(&'static str, &'static str)> {
    BUILT_IN.iter().find(|b| b.0 == p && !b.1.is_empty()).map(|b| (b.1, b.2))
}

/// Providers usable without any setting.
pub fn ready() -> Vec<&'static str> {
    BUILT_IN.iter().filter(|b| !b.1.is_empty()).map(|b| b.0).collect()
}

fn provider(p: &str) -> AppResult<Provider> {
    match p {
        "google" => Ok(Provider {
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            back: "127.0.0.1",
            scope: "openid email profile https://mail.google.com/ https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/carddav",
        }),
        "microsoft" => Ok(Provider {
            auth: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
            token: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
            back: "localhost",
            scope: "openid email profile https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access",
        }),
        _ => Err(AppError::Config(tr!("fournisseur inconnu : {p}", "unknown provider: {p}"))),
    }
}

/// Application identifiers, loaded from the settings at start-up and when they change.
static CLIENTS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);
static TOKENS: LazyLock<Mutex<HashMap<String, (String, Instant)>>> = LazyLock::new(Default::default);

pub fn load_clients(db: &Db) {
    let mut c = CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
    for p in ["google", "microsoft"] {
        c.insert(p.into(), db.pref(&format!("oauth_{p}_id")).as_str().unwrap_or_default().trim().to_string());
    }
}

/// Identifier and secret (empty: none) the program presents itself with.
fn client(p: &str) -> AppResult<(String, String)> {
    let own = CLIENTS.lock().unwrap_or_else(|e| e.into_inner()).get(p).filter(|c| !c.is_empty()).cloned();
    if let Some(id) = own {
        return Ok((id, secrets::saved_password(&format!("oauth-secret-{p}")).unwrap_or_default()));
    }
    built_in(p).map(|(i, s)| (i.into(), s.into())).ok_or_else(|| {
        AppError::Config(tr!(
            "La connexion {p} demande un identifiant d'application : Paramètres → Avancé → Connexion par navigateur.",
            "Signing in with {p} needs an application identifier: Settings → Advanced → Browser sign-in."
        ))
    })
}

#[derive(Deserialize)]
struct Token {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    expires_in: u64,
    #[serde(default)]
    id_token: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_description: String,
}

async fn ask(p: &Provider, form: &[(&str, &str)]) -> AppResult<Token> {
    let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
    let r = reqwest::Client::new()
        .post(&p.token)
        .header("content-type", "application/x-www-form-urlencoded")
        .timeout(Duration::from_secs(30))
        .body(body)
        .send()
        .await?;
    let t: Token = r.json().await?;
    if !t.error.is_empty() || t.access_token.is_empty() {
        return Err(AppError::Auth(format!("{} {}", t.error, t.error_description.lines().next().unwrap_or_default())));
    }
    Ok(t)
}

fn remember(id: &str, t: &Token) {
    let until = Instant::now() + Duration::from_secs(t.expires_in.saturating_sub(120));
    TOKENS.lock().unwrap_or_else(|e| e.into_inner()).insert(id.into(), (t.access_token.clone(), until));
}

/// Token to log in with, renewed when it is about to expire.
pub async fn access_token(id: &str, prov: &str) -> AppResult<String> {
    if let Some((t, until)) = TOKENS.lock().unwrap_or_else(|e| e.into_inner()).get(id)
        && *until > Instant::now()
    {
        return Ok(t.clone());
    }
    let p = provider(prov)?;
    let refresh = secrets::get_password(&format!("{id}#oauth"))?.ok_or_else(|| AppError::Auth(tr!("connexion {prov} à refaire", "sign in with {prov} again")))?;
    let (cid, secret) = client(prov)?;
    let mut form = vec![("grant_type", "refresh_token"), ("refresh_token", refresh.as_str()), ("client_id", cid.as_str())];
    if !secret.is_empty() {
        form.push(("client_secret", &secret));
    }
    let t = ask(&p, &form).await?;
    if !t.refresh_token.is_empty() && t.refresh_token != refresh {
        secrets::set_password(&format!("{id}#oauth"), &t.refresh_token)?;
    }
    remember(id, &t);
    Ok(t.access_token)
}

fn random() -> String {
    use rand::RngCore;
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

/// Who signed in, as said by the provider.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Who {
    pub email: String,
    pub name: String,
    /// Microsoft: the name to log in with, when it is not the address
    preferred_username: String,
}

impl Who {
    /// Read without checking the signature: it comes straight from the provider, over TLS.
    fn of(id_token: &str) -> Who {
        let b = id_token.split('.').nth(1).and_then(|p| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(p.trim_end_matches('=')).ok());
        let mut w: Who = b.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if !w.email.contains('@') {
            w.email = if w.preferred_username.contains('@') { w.preferred_username.clone() } else { String::new() };
        }
        w
    }

    pub fn login(&self) -> &str {
        if self.preferred_username.contains('@') { &self.preferred_username } else { &self.email }
    }
}

/// Full sign-in: `open` shows the page in the browser, the answer comes back on this computer.
pub async fn sign_in(id: &str, prov: &str, email: &str, open: impl FnOnce(&str) -> AppResult<()>) -> AppResult<Who> {
    let t = authorize(&provider(prov)?, &client(prov)?, email, open).await?;
    if t.refresh_token.is_empty() {
        return Err(AppError::Auth(tr!("aucun accès durable accordé", "no lasting access granted")));
    }
    secrets::set_password(&format!("{id}#oauth"), &t.refresh_token)?;
    remember(id, &t);
    Ok(Who::of(&t.id_token))
}

async fn authorize(p: &Provider, (cid, secret): &(String, String), email: &str, open: impl FnOnce(&str) -> AppResult<()>) -> AppResult<Token> {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let redirect = format!("http://{}:{}", p.back, l.local_addr()?.port());
    let (verifier, state) = (random(), random());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let u = url::Url::parse_with_params(
        &p.auth,
        &[
            ("client_id", cid.as_str()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", p.scope),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
            ("login_hint", email),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ],
    )?;
    open(u.as_str())?;
    let code = tokio::time::timeout(Duration::from_secs(300), async {
        loop {
            let (mut s, _) = l.accept().await?;
            let mut buf = vec![0u8; 8192];
            let n = s.read(&mut buf).await?;
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            let path = req.split_whitespace().nth(1).unwrap_or("/");
            let Ok(u) = url::Url::parse(&format!("http://127.0.0.1{path}")) else { continue };
            let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
            let ok = q.get("state") == Some(&state) && q.contains_key("code");
            let msg = if ok { tr!("Connexion réussie. Vous pouvez fermer cette page et revenir dans Orbimail.", "Signed in. You can close this page and go back to Orbimail.") } else { tr!("Connexion refusée.", "Sign-in refused.") };
            let html = format!("<!DOCTYPE html><meta charset=utf-8><title>Orbimail</title><body style='font:16px sans-serif;background:#f3ede0;color:#28251f;padding:40px'>{msg}");
            let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len()).as_bytes()).await;
            if ok {
                return Ok::<_, AppError>(q["code"].clone());
            }
            if q.get("state") == Some(&state) {
                return Err(AppError::Auth(q.get("error").cloned().unwrap_or_default()));
            }
        }
    })
    .await
    .map_err(|_| AppError::Auth(tr!("connexion non terminée dans le navigateur", "sign-in not finished in the browser")))??;
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", &redirect),
        ("client_id", cid),
        ("code_verifier", &verifier),
    ];
    if !secret.is_empty() {
        form.push(("client_secret", secret));
    }
    ask(p, &form).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider made for the test: the "browser" goes straight back to the program, and the
    /// token is given only for the right code, verifier and return address.
    #[tokio::test]
    async fn whole_sign_in() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let asked: std::sync::Arc<Mutex<HashMap<String, String>>> = Default::default();
        let seen = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut req = String::new();
                let mut buf = [0u8; 4096];
                // headers and body may come apart
                while !req.contains("client_secret=") {
                    let n = s.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    req.push_str(&String::from_utf8_lossy(&buf[..n]));
                }
                let form: HashMap<String, String> = url::form_urlencoded::parse(req.rsplit("\r\n").next().unwrap_or_default().as_bytes()).into_owned().collect();
                let want = seen.lock().unwrap().clone();
                let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(form["code_verifier"].as_bytes()));
                let ok = form["code"] == "c0de" && challenge == want["code_challenge"] && form["redirect_uri"] == want["redirect_uri"] && form["client_secret"] == "shh";
                let who = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"email":"marie@x.fr","name":"Marie","preferred_username":"mdurand@x.fr"}"#);
                let body = if ok { format!(r#"{{"access_token":"a","refresh_token":"r","expires_in":3600,"id_token":"h.{who}.s"}}"#) } else { r#"{"error":"invalid_grant"}"#.into() };
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
            }
        });
        let p = Provider { auth: format!("{base}/auth"), token: format!("{base}/token"), scope: "openid", back: "localhost" };
        let browser = |code: &'static str, state: Option<&'static str>| {
            let asked = asked.clone();
            move |u: &str| {
                let q: HashMap<String, String> = url::Url::parse(u).unwrap().query_pairs().into_owned().collect();
                assert!(q["redirect_uri"].starts_with("http://localhost:"));
                *asked.lock().unwrap() = q.clone();
                let back = format!("{}/?state={}&{code}", q["redirect_uri"].replace("localhost", "127.0.0.1"), state.unwrap_or(&q["state"]));
                tokio::spawn(async move { reqwest::get(back).await });
                Ok(())
            }
        };
        let id = ("id".to_string(), "shh".to_string());
        let t = authorize(&p, &id, "", browser("code=c0de", None)).await.unwrap();
        assert_eq!((t.access_token.as_str(), t.refresh_token.as_str()), ("a", "r"));
        let w = Who::of(&t.id_token);
        assert_eq!((w.email.as_str(), w.name.as_str(), w.login()), ("marie@x.fr", "Marie", "mdurand@x.fr"));
        assert!(authorize(&p, &id, "", browser("code=autre", None)).await.is_err());
        assert!(authorize(&p, &id, "", browser("error=access_denied", None)).await.is_err());
        // an answer that was not asked for is ignored: the sign-in keeps waiting
        let early = tokio::time::timeout(Duration::from_millis(600), authorize(&p, &id, "", browser("code=c0de", Some("autre")))).await;
        assert!(early.is_err());
    }

    #[test]
    fn identity() {
        assert_eq!(Who::of("").email, "");
        let t = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"preferred_username":"x@outlook.com"}"#);
        assert_eq!(Who::of(&format!("a.{t}.b")).email, "x@outlook.com");
    }
}
