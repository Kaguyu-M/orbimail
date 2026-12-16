//! New versions: looks at the last publication on GitHub; the Windows installer is downloaded,
//! checked and started from here, the other kinds of installation are told what to do.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter};

use crate::commands::Eng;
use crate::error::{AppError, AppResult};

const LATEST: &str = "https://api.github.com/repos/Kaguyu-M/orbimail/releases/latest";
const RELEASES: &str = "https://github.com/Kaguyu-M/orbimail/releases";

/// Ed25519 public key (base64) of the publications, whose private half is a secret of the
/// repository (see scripts/cle-de-signature.mjs). Empty: nothing can be verified, so nothing is
/// installed from here and the user is sent to the page of the publication.
const SIGNING_KEY: &str = "BYUcbOUjcwNDHgbIezxOxV7skANv85QybT7ioFnrmlw=";

const CAN_VERIFY: bool = SIGNING_KEY.len() == 44;

const MAX: u64 = 400 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct Info {
    latest: String,
    newer: bool,
    url: String,
    /// "installer" (updated from here), "portable", "deb", "rpm", "other"
    kind: &'static str,
    /// file to download by hand ("" = the page of the publication)
    file: String,
    /// command that installs this file ("" = none)
    hint: String,
}

/// "0.8.4": digits and dots only (the version goes into a download address).
fn valid_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    (2..=4).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Numeric comparison: "0.10.0" is newer than "0.9.3".
fn is_newer(candidate: &str, current: &str) -> bool {
    let p = |v: &str| {
        let mut l: Vec<u32> = v.split('.').map(|x| x.parse().unwrap_or(0)).collect();
        l.resize(4, 0);
        l
    };
    p(candidate) > p(current)
}

fn installer_name(version: &str) -> String {
    format!("Orbimail_{version}_x64-setup.exe")
}

fn kind(exe: &Path, exists: impl Fn(&Path) -> bool) -> &'static str {
    if cfg!(windows) {
        // the installer writes its uninstaller next to the program
        return match exists(&exe.with_file_name("uninstall.exe")) {
            true if CAN_VERIFY => "installer",
            true => "other",
            false => "portable",
        };
    }
    if exists(Path::new("/var/lib/dpkg/info/orbimail.list")) {
        "deb"
    } else if exe.starts_with("/usr") && exists(Path::new("/usr/bin/rpm")) {
        "rpm"
    } else {
        "other"
    }
}

fn info(latest: &str, current: &str, kind: &'static str) -> Info {
    let (name, hint) = match kind {
        "portable" => (format!("Orbimail_{latest}_x64_portable.zip"), String::new()),
        "deb" => {
            let f = format!("Orbimail_{latest}_amd64.deb");
            (f.clone(), format!("sudo apt install ./{f}"))
        }
        "rpm" => {
            let f = format!("Orbimail-{latest}-1.x86_64.rpm");
            (f.clone(), format!("sudo dnf install ./{f}"))
        }
        "other" if cfg!(windows) => (installer_name(latest), String::new()),
        _ => (String::new(), String::new()),
    };
    Info {
        latest: latest.into(),
        newer: is_newer(latest, current),
        url: format!("{RELEASES}/tag/v{latest}"),
        kind,
        file: if name.is_empty() { name } else { format!("{RELEASES}/download/v{latest}/{name}") },
        hint,
    }
}

fn client(https: bool) -> AppResult<reqwest::Client> {
    Ok(reqwest::Client::builder().user_agent("orbimail-updater").https_only(https).connect_timeout(Duration::from_secs(15)).build()?)
}

/// SHA-256 (lower-case hexadecimal) of `name` in a `sha256sum` listing.
fn expected_sum(listing: &str, name: &str) -> Option<String> {
    listing.lines().find_map(|l| {
        let (sum, file) = l.trim().split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| sum.to_lowercase())
    })
}

/// True when `data` was signed by the private half of `key` (both in base64).
fn signed_by(data: &[u8], sig: &str, key: &str) -> bool {
    let b64 = base64::engine::general_purpose::STANDARD;
    let check = || {
        let key: [u8; 32] = b64.decode(key).ok()?.try_into().ok()?;
        let sig: [u8; 64] = b64.decode(sig.trim()).ok()?.try_into().ok()?;
        ed25519_dalek::VerifyingKey::from_bytes(&key).ok()?.verify_strict(data, &ed25519_dalek::Signature::from_bytes(&sig)).ok()
    };
    check().is_some()
}

/// Downloads the installer found at `base` into `dir`. It is only trusted through its SHA-256,
/// taken from a listing signed with `key`; a file that fails the check is deleted.
async fn download(http: &reqwest::Client, base: &str, key: &str, version: &str, dir: &Path, progress: impl Fn(u64, Option<u64>)) -> AppResult<PathBuf> {
    use std::io::Write;
    let name = installer_name(version);
    let get = async |file: &str| -> AppResult<reqwest::Response> { Ok(http.get(format!("{base}/{file}")).send().await?.error_for_status()?) };
    let sums = get("SHA256SUMS.txt").await?.bytes().await?;
    let sig = get("SHA256SUMS.txt.sig").await?.text().await?;
    if !signed_by(&sums, &sig, key) {
        return Err(AppError::Config(tr!(
            "La liste des empreintes de la publication n'est pas signée par Orbimail : installation annulée.",
            "The hash list of the release is not signed by Orbimail: installation cancelled."
        )));
    }
    let want = expected_sum(&String::from_utf8_lossy(&sums), &name)
        .ok_or_else(|| AppError::Config(tr!("Empreinte de l'installateur absente de la publication.", "Installer hash missing from the release.")))?;
    let mut resp = get(&name).await?;
    let total = resp.content_length();
    std::fs::create_dir_all(dir)?;
    let path = dir.join(&name);
    let mut file = std::fs::File::create(&path)?;
    let res: AppResult<()> = async {
        let (mut hash, mut got) = (Sha256::new(), 0u64);
        while let Some(chunk) = resp.chunk().await? {
            got += chunk.len() as u64;
            if got > MAX {
                break; // cannot match: refused below
            }
            hash.update(&chunk);
            file.write_all(&chunk)?;
            progress(got, total);
        }
        file.sync_all()?;
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if sum == want {
            return Ok(());
        }
        Err(AppError::Config(tr!(
            "L'empreinte SHA-256 du fichier téléchargé ne correspond pas à celle de la publication : installation annulée.",
            "The SHA-256 hash of the downloaded file does not match the release's: installation cancelled."
        )))
    }
    .await;
    drop(file);
    if res.is_err() {
        let _ = std::fs::remove_file(&path);
    }
    res.map(|()| path)
}

// ---- commands

/// Installer verified during this session: the only one `update_install` agrees to start.
static VERIFIED: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Version proposed by the last publication.
#[tauri::command]
pub async fn update_check() -> AppResult<Info> {
    #[derive(serde::Deserialize)]
    struct Release {
        tag_name: String,
    }
    let r: Release = client(true)?.get(LATEST).timeout(Duration::from_secs(20)).header("Accept", "application/vnd.github+json").send().await?.error_for_status()?.json().await?;
    let latest = r.tag_name.trim_start_matches('v');
    if !valid_version(latest) {
        return Err(AppError::Other(tr!("Numéro de version inattendu.", "Unexpected version number.")));
    }
    Ok(info(latest, env!("CARGO_PKG_VERSION"), kind(&std::env::current_exe()?, Path::exists)))
}

/// Downloads and checks the installer of `version`; "update-progress" = { received, total }.
#[tauri::command]
pub async fn update_download(app: AppHandle, version: String) -> AppResult<()> {
    *VERIFIED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if !valid_version(&version) || !is_newer(&version, env!("CARGO_PKG_VERSION")) {
        return Err(AppError::Config(tr!("Cette version n'est pas plus récente que celle installée.", "This version is not newer than the installed one.")));
    }
    let seen = AtomicU64::new(0);
    let progress = |received: u64, total: Option<u64>| {
        // one event per 256 KiB is plenty for a progress bar
        if received - seen.load(Ordering::Relaxed) >= 256 * 1024 || Some(received) == total {
            seen.store(received, Ordering::Relaxed);
            let _ = app.emit("update-progress", serde_json::json!({ "received": received, "total": total }));
        }
    };
    let base = format!("{RELEASES}/download/v{version}");
    let path = download(&client(true)?, &base, SIGNING_KEY, &version, &std::env::temp_dir().join("orbimail-maj"), progress).await?;
    *VERIFIED.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    Ok(())
}

/// Starts the verified installer, then closes Orbimail so that its files can be replaced.
#[tauri::command]
pub async fn update_install(app: AppHandle, e: Eng<'_>) -> AppResult<()> {
    let Some(path) = VERIFIED.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return Err(AppError::Config(tr!("Aucune mise à jour vérifiée à installer.", "No verified update to install.")));
    };
    // closing now would leave nobody knowing whether the message left
    let busy: i64 = e.db.c().query_row("SELECT count(*) FROM outbox WHERE state='sending'", [], |r| r.get(0))?;
    if busy > 0 {
        return Err(AppError::Config(tr!("Un message est en cours d'envoi : réessayez dans un instant.", "A message is being sent: try again in a moment.")));
    }
    // /P: progress bar only; /UPDATE: keeps the choices of the first installation; /R: starts again
    std::process::Command::new(path).args(["/P", "/R", "/UPDATE"]).spawn()?;
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(600)).await;
        app.exit(0);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn versions() {
        assert!(valid_version("0.8.4") && valid_version("1.0") && valid_version("10.20.30"));
        for bad in ["", "0.8.4/../x", "v0.8.4", "0.8.4-beta", "0..1", "1", "0.8.4 ", "1.2.3.4.5"] {
            assert!(!valid_version(bad), "{bad}");
        }
        assert!(is_newer("0.8.4", "0.8.3") && is_newer("0.10.0", "0.9.9") && is_newer("1.0", "0.99.99"));
        assert!(!is_newer("0.8.3", "0.8.3") && !is_newer("0.8.2", "0.8.3") && !is_newer("0.8", "0.8.0"));
    }

    #[test]
    fn what_to_do() {
        let i = info("0.2.0", "0.1.9", "deb");
        assert!(i.newer && i.hint == "sudo apt install ./Orbimail_0.2.0_amd64.deb");
        assert_eq!(i.file, "https://github.com/Kaguyu-M/orbimail/releases/download/v0.2.0/Orbimail_0.2.0_amd64.deb");
        assert!(info("0.2.0", "0.1.9", "rpm").file.ends_with("/Orbimail-0.2.0-1.x86_64.rpm"));
        assert!(!info("0.2.0", "0.2.0", "portable").newer);
        if cfg!(windows) {
            assert_eq!(kind(Path::new("C:/x/orbimail.exe"), |_| false), "portable");
            assert_eq!(kind(Path::new("C:/x/orbimail.exe"), |p| p.ends_with("uninstall.exe")), if CAN_VERIFY { "installer" } else { "other" });
        } else {
            assert_eq!(kind(Path::new("/usr/bin/orbimail"), |p| p.ends_with("orbimail.list")), "deb");
            assert_eq!(kind(Path::new("/usr/bin/orbimail"), |p| p.ends_with("rpm")), "rpm");
            assert_eq!(kind(Path::new("/home/x/orbimail"), |p| p.ends_with("rpm")), "other");
        }
    }

    #[test]
    fn built_in_key_is_valid() {
        if !CAN_VERIFY {
            return;
        }
        let k = base64::engine::general_purpose::STANDARD.decode(SIGNING_KEY).unwrap();
        assert!(ed25519_dalek::VerifyingKey::from_bytes(&k.try_into().unwrap()).is_ok());
    }

    /// Small web server: the files of a publication.
    async fn publication(files: HashMap<String, Vec<u8>>) -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let path = String::from_utf8_lossy(&buf[..n]).split(' ').nth(1).unwrap_or("/").trim_start_matches('/').to_string();
                let (code, body) = files.get(&path).map_or(("404 Not Found", vec![]), |b| ("200 OK", b.clone()));
                let _ = s.write_all(format!("HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).await;
                let _ = s.write_all(&body).await;
            }
        });
        base
    }

    #[tokio::test]
    async fn only_a_signed_and_intact_installer_is_kept() {
        use ed25519_dalek::Signer;
        let b64 = base64::engine::general_purpose::STANDARD;
        let pair = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let key = b64.encode(pair.verifying_key().to_bytes());
        let exe = vec![42u8; 300_000];
        let sum: String = Sha256::digest(&exe).iter().map(|b| format!("{b:02x}")).collect();
        let sums = format!("{}  autre.deb\n{sum}  Orbimail_9.9.9_x64-setup.exe\n", "a".repeat(64));
        let sig = b64.encode(pair.sign(sums.as_bytes()).to_bytes()) + "\n";
        let files = |sums: &str, sig: &str, exe: &[u8]| {
            HashMap::from([("SHA256SUMS.txt".to_string(), sums.as_bytes().to_vec()), ("SHA256SUMS.txt.sig".into(), sig.into()), ("Orbimail_9.9.9_x64-setup.exe".into(), exe.to_vec())])
        };
        let d = tempfile::tempdir().unwrap();
        let http = client(false).unwrap();
        let run = async |f, key: &str| download(&http, &publication(f).await, key, "9.9.9", d.path(), |_, _| {}).await;

        let ok = run(files(&sums, &sig, &exe), &key).await.unwrap();
        assert_eq!(std::fs::read(&ok).unwrap(), exe);
        // another content, another list, another key, no signature
        let mut bad = exe.clone();
        bad[1000] = 0;
        assert!(run(files(&sums, &sig, &bad), &key).await.unwrap_err().to_string().contains("SHA-256"));
        assert!(!ok.exists(), "a refused file must not stay on the disk");
        assert!(run(files(&sums.replace("autre", "Autre"), &sig, &exe), &key).await.is_err());
        assert!(run(files(&sums, &sig, &exe), &b64.encode([9u8; 32])).await.is_err());
        assert!(run(files(&sums, "", &exe), &key).await.is_err());
        assert!(run(files(&sums, &sig, &exe), "").await.is_err(), "no key: nothing is installed");
        let mut f = files(&sums, &sig, &exe);
        f.remove("SHA256SUMS.txt.sig");
        assert!(run(f, &key).await.is_err());
    }
}
