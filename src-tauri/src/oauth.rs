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
    auth: &'static str,
    token: &'static str,
    scope: &'static str,
}

fn provider(p: &str) -> AppResult<Provider> {
    match p {
        "google" => Ok(Provider {
            auth: "https://accounts.google.com/o/oauth2/v2/auth",
            token: "https://oauth2.googleapis.com/token",
            scope: "https://mail.google.com/ https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/carddav",
        }),
        "microsoft" => Ok(Provider {
            auth: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            token: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            scope: "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access",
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

fn client(p: &str) -> AppResult<String> {
    CLIENTS.lock().unwrap_or_else(|e| e.into_inner()).get(p).filter(|c| !c.is_empty()).cloned().ok_or_else(|| {
        AppError::Config(tr!(
            "La connexion {p} demande un identifiant d'application : Paramètres → Comptes → Connexion Google / Microsoft.",
            "Signing in with {p} needs an application identifier: Settings → Accounts → Google / Microsoft sign-in."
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
    error: String,
    #[serde(default)]
    error_description: String,
}

async fn ask(p: &Provider, form: &[(&str, &str)]) -> AppResult<Token> {
    let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form).finish();
    let r = reqwest::Client::new()
        .post(p.token)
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
    let cid = client(prov)?;
    let secret = secrets::saved_password(&format!("oauth-secret-{prov}")).unwrap_or_default();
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

/// Full sign-in: `open` shows the page in the browser, the answer comes back on 127.0.0.1.
pub async fn sign_in(id: &str, prov: &str, email: &str, open: impl FnOnce(&str) -> AppResult<()>) -> AppResult<()> {
    let p = provider(prov)?;
    let cid = client(prov)?;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let redirect = format!("http://127.0.0.1:{}", l.local_addr()?.port());
    let (verifier, state) = (random(), random());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let u = url::Url::parse_with_params(
        p.auth,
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
    let secret = secrets::saved_password(&format!("oauth-secret-{prov}")).unwrap_or_default();
    let mut form = vec![
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", &redirect),
        ("client_id", &cid),
        ("code_verifier", &verifier),
    ];
    if !secret.is_empty() {
        form.push(("client_secret", &secret));
    }
    let t = ask(&p, &form).await?;
    if t.refresh_token.is_empty() {
        return Err(AppError::Auth(tr!("aucun accès durable accordé", "no lasting access granted")));
    }
    secrets::set_password(&format!("{id}#oauth"), &t.refresh_token)?;
    remember(id, &t);
    Ok(())
}
