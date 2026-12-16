//! Orbimail backend entry point.

// first: its tr! macro is used by every module declared after it
#[macro_use]
pub mod i18n;
pub mod browser;
pub mod clean;
pub mod commands;
pub mod dav;
pub mod db;
pub mod discover;
pub mod engine;
pub mod error;
pub mod feeds;
pub mod ical;
pub mod imap;
pub mod migrate;
pub mod mime;
pub mod model;
pub mod net;
pub mod oauth;
pub mod outlook;
pub mod pgp;
pub mod pim;
pub mod pop3;
pub mod reader;
pub mod pst;
pub mod rtf;
pub mod search;
pub mod secrets;
pub mod smime;
pub mod spam;
pub mod system;
pub mod transfer;
pub mod translate;
pub mod updater;
pub mod vault;
pub mod xml;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_notification::NotificationExt;

/// Folder of the data. ORBIMAIL_CONFIG_DIR replaces it (tests, portable use).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("ORBIMAIL_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return d.into();
    }
    directories::ProjectDirs::from("com", "Orbimail", "Orbimail").map(|d| d.data_local_dir().to_path_buf()).unwrap_or_else(|| PathBuf::from("orbimail"))
}

struct Ui(AppHandle);
impl engine::Sink for Ui {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        let _ = self.0.emit(event, payload);
    }
    fn notify(&self, title: &str, body: &str) {
        if let Err(e) = self.0.notification().builder().title(title).body(body).show() {
            log::warn!("notification: {e}");
        }
    }
}

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Unread count on the notification-area icon.
pub fn set_unread(app: &AppHandle, n: i64) {
    if let Some(t) = app.tray_by_id("main") {
        let _ = t.set_tooltip(Some(if n > 0 { tr!("Orbimail — {n} non lu(s)", "Orbimail — {n} unread") } else { "Orbimail".into() }));
    }
}

fn tray(app: &tauri::App) -> tauri::Result<()> {
    let item = |id: &str, fr: String| MenuItem::with_id(app, id, fr, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("open", tr!("Ouvrir Orbimail", "Open Orbimail"))?,
            &item("compose", tr!("Nouveau message", "New message"))?,
            &item("sync", tr!("Envoyer et recevoir", "Send and receive"))?,
            &item("quit", tr!("Quitter", "Quit"))?,
        ],
    )?;
    let mut b = TrayIconBuilder::with_id("main").tooltip("Orbimail").menu(&menu).show_menu_on_left_click(false);
    if let Some(i) = app.default_window_icon() {
        b = b.icon(i.clone());
    }
    b.on_menu_event(|app, e| match e.id().as_ref() {
        "quit" => app.exit(0),
        "sync" => {
            let _ = app.emit("tray", "sync");
        }
        id => {
            show(app);
            let _ = app.emit("tray", id.to_string());
        }
    })
    .on_tray_icon_event(|t, e| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            show(t.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

pub fn run() {
    if let Ok(filter) = std::env::var("ORBIMAIL_LOG") {
        let _ = env_logger::Builder::new().parse_filters(&filter).try_init();
    }
    let dir = data_dir();
    // SAFETY: before any other thread exists. WebKitGTK's DMA-BUF renderer kills the window in
    // many virtual machines and with NVIDIA's driver; the user can still set the variable.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    let mut b = tauri::Builder::default();
    // a test copy (other data folder) runs beside the installed one
    if std::env::var_os("ORBIMAIL_CONFIG_DIR").is_none() {
        b = b.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            show(app);
            let _ = app.emit("open-args", args.into_iter().skip(1).collect::<Vec<_>>());
        }));
    }
    b.plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .setup(move |app| {
            transfer::apply_restore(&dir)?;
            // opened attachments of the last run
            let _ = std::fs::remove_dir_all(std::env::temp_dir().join("orbimail"));
            // the tags and calendars of the first start take the language of the system
            i18n::set_lang(if sys_locale::get_locale().is_none_or(|l| l.to_lowercase().starts_with("fr")) { "fr" } else { "en" });
            let db = match vault::open(&dir) {
                Ok(db) => Arc::new(db),
                // encrypted and without its key: the window only asks for the recovery key
                Err(e) if vault::is_encrypted(&dir.join("orbimail.db")) => {
                    log::warn!("local copy: {e}");
                    app.manage(vault::Locked(Mutex::new(Some(e.to_string())), dir.clone()));
                    return Ok(());
                }
                Err(e) => return Err(e.into()),
            };
            app.manage(vault::Locked(Mutex::new(None), dir.clone()));
            if let Some(l) = db.pref("lang").as_str() {
                i18n::set_lang(l);
            }
            let engine = engine::Engine::new(db, Arc::new(Ui(app.handle().clone())));
            app.manage(engine.clone());
            tray(app)?;
            if std::env::args().any(|a| a == "--tray")
                && let Some(w) = app.get_window("main")
            {
                let _ = w.hide();
            }
            tauri::async_runtime::spawn(async move {
                if let Err(e) = engine.start() {
                    log::error!("start: {e}");
                }
            });
            Ok(())
        })
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e
                && w.label() == "main"
            {
                let keep = w.try_state::<Arc<engine::Engine>>().is_some_and(|e| e.db.pref("close_to_tray").as_bool().unwrap_or(false));
                if keep {
                    api.prevent_close();
                    let _ = w.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            browser::browser_open,
            browser::browser_bounds,
            browser::browser_navigate,
            browser::browser_action,
            browser::browser_close,
            system::autostart_get,
            system::autostart_set,
            system::default_mail,
            system::quit,
            migrate::migrate_sources,
            migrate::migrate_scan,
            migrate::migrate_run,
            migrate::migrate_stop,
            updater::update_check,
            updater::update_download,
            updater::update_install,
            commands::set_lang,
            commands::boot,
            commands::prefs_save,
            commands::secret_set,
            commands::secret_has,
            commands::account_discover,
            commands::account_save,
            commands::account_delete,
            commands::account_oauth,
            commands::accounts_order,
            commands::sync_now,
            commands::folders_list,
            commands::folder_open,
            commands::folder_create,
            commands::folder_rename,
            commands::folder_delete,
            commands::folder_fav,
            commands::folder_all_read,
            commands::folder_empty,
            commands::msg_list,
            commands::msg_thread,
            commands::msg_read,
            commands::msg_source,
            commands::msg_act,
            commands::msg_translate,
            commands::dupes,
            commands::spam_state,
            commands::spam_learn,
            commands::spam_forget,
            commands::msg_save,
            commands::rules_run,
            commands::att_save,
            commands::att_open,
            commands::att_data,
            commands::att_list,
            commands::unsubscribe,
            commands::receipt_send,
            commands::draft_from,
            commands::files_read,
            commands::draft_keep,
            commands::drafts_kept,
            commands::draft_close,
            commands::send,
            commands::unsend,
            commands::outbox_list,
            commands::outbox_now,
            commands::addr_complete,
            commands::tags_list,
            commands::tag_save,
            commands::tag_delete,
            commands::lib_all,
            commands::lib_save,
            commands::lib_delete,
            commands::feed_add,
            commands::pgp_list,
            commands::pgp_generate,
            commands::pgp_import,
            commands::pgp_export,
            commands::pgp_delete,
            commands::pgp_missing,
            commands::smime_list,
            commands::smime_import,
            commands::smime_export,
            commands::smime_delete,
            commands::smime_missing,
            vault::vault_locked,
            vault::vault_unlock,
            vault::vault_on,
            vault::vault_key,
            vault::vault_set,
            commands::import_files,
            commands::export_file,
            commands::backup_now,
            commands::restore,
            commands::html_clean,
            pim::cals_list,
            pim::cal_save,
            pim::cal_delete,
            pim::dav_discover,
            pim::events,
            pim::events_find,
            pim::event_get,
            pim::tasks,
            pim::event_save,
            pim::event_delete,
            pim::invite_answer,
            pim::contacts,
            pim::contact_save,
            pim::contact_delete,
            pim::person,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
