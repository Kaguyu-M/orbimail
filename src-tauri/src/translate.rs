//! Translation of a message by a service the user chose and set up: DeepL (own key) or a
//! LibreTranslate server, possibly their own. Nothing is sent without a click.

use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::{clean, secrets};

pub const SECRET: &str = "translate-key";
/// DeepL refuses more than 128 KB at once.
const MAX: usize = 110_000;

#[derive(Debug, Serialize)]
pub struct Translation {
    pub html: String,
    /// language found, "en"
    pub from: String,
    /// too long: only the beginning
    pub cut: bool,
}

static DATA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"data:image/[^"')\s]+"#).expect("constant"));

/// Images stay here: they are replaced by short names for the journey.
fn without_images(html: &str) -> (String, Vec<String>) {
    let mut kept = vec![];
    let s = DATA
        .replace_all(html, |c: &regex::Captures| {
            kept.push(c[0].to_string());
            format!("https://image.invalid/{}", kept.len() - 1)
        })
        .into_owned();
    (s, kept)
}

fn with_images(html: &str, kept: &[String]) -> String {
    // the longest numbers first: "1" is also the start of "12"
    kept.iter().enumerate().rev().fold(html.to_string(), |s, (i, d)| s.replace(&format!("https://image.invalid/{i}"), d))
}

struct Service {
    kind: String,
    url: String,
    key: String,
}

fn service(db: &Db) -> AppResult<Service> {
    let kind = db.pref("translate").as_str().unwrap_or_default().to_string();
    let key = secrets::get_password(SECRET)?.unwrap_or_default();
    let missing = || AppError::Config(tr!("Choisissez d'abord un service de traduction : Paramètres → Lecture.", "First choose a translation service: Settings → Reading."));
    let url = match kind.as_str() {
        // the keys of the free offer end with ":fx" and have their own address
        "deepl" if !key.is_empty() => if key.ends_with(":fx") { "https://api-free.deepl.com" } else { "https://api.deepl.com" }.to_string(),
        "libre" => db.pref("translate_url").as_str().unwrap_or_default().trim().trim_end_matches('/').to_string(),
        _ => String::new(),
    };
    if url.is_empty() {
        return Err(missing());
    }
    Ok(Service { kind, url, key })
}

/// Translates the cleaned HTML of a message.
pub async fn translate(db: &Db, html: &str, to: &str) -> AppResult<Translation> {
    let s = service(db)?;
    let u = url::Url::parse(&s.url).map_err(|_| AppError::Config(tr!("adresse du service de traduction illisible", "unreadable address of the translation service")))?;
    let here = u.host_str().is_some_and(|h| h == "localhost" || h.parse::<std::net::IpAddr>().is_ok_and(|i| i.is_loopback() || matches!(i, std::net::IpAddr::V4(v) if v.is_private())));
    if u.scheme() != "https" && !here {
        return Err(AppError::Config(tr!("hors du réseau local, le service de traduction doit être en https", "outside the local network, the translation service must use https")));
    }
    run(&s, html, to).await
}

async fn run(s: &Service, html: &str, to: &str) -> AppResult<Translation> {
    let (mut text, kept) = without_images(html);
    let cut = text.len() > MAX;
    if cut {
        // a message this long is mostly layout: its text is enough
        text = clean::text_to_html(&crate::mime::html_to_text(&text).chars().take(30_000).collect::<String>());
    }
    let to = to.get(..2).unwrap_or("en");
    let http = reqwest::Client::builder().timeout(Duration::from_secs(60)).user_agent("Orbimail").build()?;
    let req = if s.kind == "deepl" {
        let lang = if to == "en" { "EN-GB".to_string() } else { to.to_uppercase() };
        http.post(format!("{}/v2/translate", s.url)).header("Authorization", format!("DeepL-Auth-Key {}", s.key)).json(&json!({ "text": [text], "target_lang": lang, "tag_handling": "html" }))
    } else {
        let mut b = json!({ "q": text, "source": "auto", "target": to, "format": "html" });
        if !s.key.is_empty() {
            b["api_key"] = s.key.clone().into();
        }
        http.post(format!("{}/translate", s.url)).json(&b)
    };
    let r = req.send().await?;
    let status = r.status();
    let v: Value = r.json().await.unwrap_or_default();
    if !status.is_success() {
        let why = v["message"].as_str().or(v["error"].as_str()).unwrap_or_default();
        return Err(match status.as_u16() {
            401 | 403 => AppError::Auth(tr!("clé refusée par le service de traduction", "key refused by the translation service")),
            429 | 456 => AppError::Net(tr!("le service de traduction a atteint sa limite d'utilisation", "the translation service has reached its usage limit")),
            n => AppError::Net(tr!("service de traduction : erreur {n} {why}", "translation service: error {n} {why}")),
        });
    }
    let t = &v["translations"][0];
    let (out, from) = if s.kind == "deepl" { (t["text"].as_str(), t["detected_source_language"].as_str()) } else { (v["translatedText"].as_str(), v["detectedLanguage"]["language"].as_str()) };
    let out = out.ok_or_else(|| AppError::Net(tr!("réponse inattendue du service de traduction", "unexpected answer from the translation service")))?;
    // what comes back is cleaned like any received HTML
    let own = kept.iter().enumerate().map(|(i, d)| (format!("https://image.invalid/{i}"), d.clone())).collect();
    Ok(Translation { html: with_images(&clean::clean(out, &own), &kept), from: from.unwrap_or_default().to_lowercase(), cut })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Answers one request; gives back what was received.
    async fn server(status: &'static str, answer: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let h = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut got = vec![];
            let mut b = [0u8; 4096];
            loop {
                let n = s.read(&mut b).await.unwrap();
                got.extend_from_slice(&b[..n]);
                let t = String::from_utf8_lossy(&got);
                if let Some((head, body)) = t.split_once("\r\n\r\n") {
                    let len: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
                    if body.len() >= len {
                        break;
                    }
                }
            }
            s.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).as_bytes()).await.unwrap();
            String::from_utf8_lossy(&got).into_owned()
        });
        (url, h)
    }

    #[tokio::test]
    async fn both_services() {
        let html = r#"<p>Hello</p><img src="data:image/png;base64,AAAA">"#;
        let (url, h) = server("200 OK", r#"{"translatedText":"<p onclick=\"x\">Bonjour</p><script>x</script><img src=\"https://image.invalid/0\"><img src=\"https://pisteur.example/x\">","detectedLanguage":{"language":"en"}}"#).await;
        let r = run(&Service { kind: "libre".into(), url, key: String::new() }, html, "fr").await.unwrap();
        let sent = h.await.unwrap();
        assert!(!sent.contains("AAAA") && !sent.contains("api_key") && sent.starts_with("POST /translate "));
        assert!(r.html.contains("Bonjour") && r.html.contains("data:image/png;base64,AAAA") && r.from == "en");
        assert!(!r.html.contains("onclick") && !r.html.contains("script") && !r.html.contains("pisteur"));

        let (url, h) = server("200 OK", r#"{"translations":[{"detected_source_language":"DE","text":"<p>Good day</p>"}]}"#).await;
        let r = run(&Service { kind: "deepl".into(), url, key: "essai:fx".into() }, "<p>Guten Tag</p>", "en").await.unwrap();
        let sent = h.await.unwrap();
        assert!(r.html.contains("Good day") && r.from == "de" && sent.contains("DeepL-Auth-Key essai:fx") && sent.contains("EN-GB"));

        let (url, _h) = server("403 Forbidden", "{}").await;
        assert!(matches!(run(&Service { kind: "deepl".into(), url, key: "x".into() }, "a", "fr").await, Err(AppError::Auth(_))));
    }

    #[test]
    fn images_stay_here() {
        let many: String = (0..12).map(|i| format!("<img src=\"data:image/png;base64,A{i}Z\">")).collect();
        let (s, kept) = without_images(&many);
        assert!(!s.contains("data:") && kept.len() == 12);
        assert_eq!(with_images(&s, &kept), many);
    }
}
