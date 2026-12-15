//! Links with the system: start with the session, default mail program.

use tauri::AppHandle;

use crate::error::{AppError, AppResult};

#[cfg(windows)]
mod win {
    use super::*;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn exe() -> AppResult<String> {
        Ok(std::env::current_exe()?.to_string_lossy().into_owned())
    }

    pub fn auto() -> bool {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN).and_then(|k| k.get_value::<String, _>("Orbimail")).is_ok()
    }

    pub fn set_auto(on: bool) -> AppResult<()> {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
        if on {
            k.set_value("Orbimail", &format!("\"{}\" --tray", exe()?))?;
        } else if auto() {
            k.delete_value("Orbimail")?;
        }
        Ok(())
    }

    /// Declares Orbimail as able to open mailto: links. Windows lets only the user choose.
    pub fn register() -> AppResult<()> {
        let u = RegKey::predef(HKEY_CURRENT_USER);
        let set = |path: &str, name: &str, v: &str| -> AppResult<()> { Ok(u.create_subkey(path)?.0.set_value(name, &v)?) };
        let exe = exe()?;
        set(r"Software\Classes\Orbimail.mailto", "", "URL:mailto")?;
        set(r"Software\Classes\Orbimail.mailto", "URL Protocol", "")?;
        set(r"Software\Classes\Orbimail.mailto\DefaultIcon", "", &format!("\"{exe}\",0"))?;
        set(r"Software\Classes\Orbimail.mailto\shell\open\command", "", &format!("\"{exe}\" \"%1\""))?;
        let cap = r"Software\Clients\Mail\Orbimail\Capabilities";
        set(r"Software\Clients\Mail\Orbimail", "", "Orbimail")?;
        set(cap, "ApplicationName", "Orbimail")?;
        set(cap, "ApplicationDescription", "Client mail, agenda et contacts")?;
        set(&format!(r"{cap}\URLAssociations"), "mailto", "Orbimail.mailto")?;
        set(r"Software\RegisteredApplications", "Orbimail", cap)
    }
}

#[tauri::command]
pub async fn autostart_get() -> bool {
    #[cfg(windows)]
    return win::auto();
    #[cfg(not(windows))]
    autostart_file().is_some_and(|f| f.exists())
}

#[cfg(not(windows))]
fn autostart_file() -> Option<std::path::PathBuf> {
    directories::BaseDirs::new().map(|d| d.config_dir().join("autostart/orbimail.desktop"))
}

#[tauri::command]
pub async fn autostart_set(on: bool) -> AppResult<()> {
    #[cfg(windows)]
    return win::set_auto(on);
    #[cfg(not(windows))]
    {
        let Some(f) = autostart_file() else { return Ok(()) };
        if on {
            if let Some(p) = f.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::write(f, "[Desktop Entry]\nType=Application\nName=Orbimail\nExec=orbimail --tray\nIcon=orbimail\n")?;
        } else if f.exists() {
            std::fs::remove_file(f)?;
        }
        Ok(())
    }
}

/// Opens the system's page where the user chooses the mail program.
#[tauri::command]
pub async fn default_mail(app: AppHandle) -> AppResult<()> {
    #[cfg(windows)]
    {
        use tauri_plugin_opener::OpenerExt;
        win::register()?;
        app.opener().open_url("ms-settings:defaultapps?registeredAppUser=Orbimail", None::<&str>).map_err(|e| AppError::Other(e.to_string()))
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        let ok = std::process::Command::new("xdg-settings").args(["set", "default-url-scheme-handler", "mailto", "Orbimail.desktop"]).status()?.success();
        if ok { Ok(()) } else { Err(AppError::Other("xdg-settings".into())) }
    }
}

#[tauri::command]
pub async fn quit(app: AppHandle) {
    app.exit(0)
}
