#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use agentflight_core::{
    compute_line_diff, default_db_path, export_session, rollback_file_change, rollback_session,
    run_wrapped_command, split_command_line, AgentProfile, AutoWatcher, BuiltinProfile,
    ChainVerification, Database, DiffLine, EventRecord, FileChangeRecord, RunOptions, RunResult,
    SessionSummary, WatcherStatus,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Size, State, WebviewWindow,
    WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_opener::OpenerExt;

const COMPACT_W: f64 = 420.0;
const COMPACT_H: f64 = 620.0;
const EXPANDED_W: f64 = 1140.0;
const EXPANDED_H: f64 = 740.0;
/// Oturum acilisinda baslatilinca pencere gosterilmez, tepside bekler.
const AUTOSTART_ARG: &str = "--autostart";

struct UiState {
    expanded: AtomicBool,
    pinned: AtomicBool,
}

/// Calisan ucuslarin iptal bayraklari (oturum ID -> bayrak)
#[derive(Default)]
struct FlightState {
    running: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

#[derive(Debug, Clone, Serialize)]
struct FlightFinished {
    session_id: String,
    result: Option<RunResult>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct SessionDetail {
    summary: SessionSummary,
    events: Vec<EventRecord>,
    file_changes: Vec<FileChangeRecord>,
}

fn position_bottom_right(window: &WebviewWindow) {
    if let Ok(Some(monitor)) = window.current_monitor() {
        let work = monitor.work_area();
        let size = window.outer_size().unwrap_or_default();
        let margin = 12i32;
        let x = work.position.x + work.size.width as i32 - size.width as i32 - margin;
        let y = work.position.y + work.size.height as i32 - size.height as i32 - margin;
        let _ = window.set_position(PhysicalPosition::new(x.max(work.position.x), y.max(work.position.y)));
    }
}

fn apply_window_mode(window: &WebviewWindow, expanded: bool) {
    if expanded {
        let _ = window.set_size(Size::Logical(LogicalSize::new(EXPANDED_W, EXPANDED_H)));
        let _ = window.center();
    } else {
        let _ = window.set_size(Size::Logical(LogicalSize::new(COMPACT_W, COMPACT_H)));
        position_bottom_right(window);
    }
}

fn toggle_popover(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let visible = window.is_visible().unwrap_or(false);
        if visible {
            let _ = window.hide();
        } else {
            let state = app.state::<UiState>();
            if !state.expanded.load(Ordering::Relaxed) {
                position_bottom_right(&window);
            }
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

#[tauri::command]
fn toggle_expand_window(window: WebviewWindow, state: State<'_, UiState>) -> bool {
    let next = !state.expanded.load(Ordering::Relaxed);
    state.expanded.store(next, Ordering::Relaxed);
    apply_window_mode(&window, next);
    let _ = window.show();
    let _ = window.set_focus();
    update_settings(|s| s.expanded = next);
    next
}

#[tauri::command]
fn toggle_pin_window(state: State<'_, UiState>) -> bool {
    let next = !state.pinned.load(Ordering::Relaxed);
    state.pinned.store(next, Ordering::Relaxed);
    update_settings(|s| s.pinned = next);
    next
}

#[tauri::command]
fn hide_window(window: WebviewWindow) {
    let _ = window.hide();
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppSettings {
    theme: String,
    language: String,
    /// Auto-Watch'in son durumu (baslik cubugundaki dugme yazar).
    #[serde(default = "default_auto_watch")]
    auto_watch: bool,
    /// Acilista Auto-Watch: "last" (son durum), "on" ya da "off".
    #[serde(default = "default_auto_watch_startup")]
    auto_watch_startup: String,
    /// Bilgisayar acilinca (oturum acilisinda) tepside baslat.
    #[serde(default)]
    launch_at_login: bool,
    /// Son pencere duzeni; acilista ayni haliyle gelir.
    #[serde(default)]
    expanded: bool,
    #[serde(default)]
    pinned: bool,
}

fn default_auto_watch_startup() -> String {
    "last".to_string()
}

fn watch_on_startup(s: &AppSettings) -> bool {
    match s.auto_watch_startup.as_str() {
        "on" => true,
        "off" => false,
        _ => s.auto_watch,
    }
}

/// Arka plan izleme bilgisayardaki tum ajan sureclerini ve Claude transcript'lerini okur:
/// kullanici acikca acmadikca kapali.
fn default_auto_watch() -> bool {
    false
}

#[tauri::command]
fn get_watcher_status(watcher: State<'_, AutoWatcher>) -> WatcherStatus {
    watcher.status()
}

#[tauri::command]
fn set_watcher_enabled(enabled: bool, watcher: State<'_, AutoWatcher>) -> WatcherStatus {
    watcher.set_enabled(enabled);
    update_settings(|s| s.auto_watch = enabled);
    watcher.status()
}

#[tauri::command(async)]
fn kill_and_rollback(
    session_id: String,
    force: bool,
    watcher: State<'_, AutoWatcher>,
) -> Result<usize, String> {
    watcher
        .kill_and_rollback(&session_id, force)
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn verify_session_integrity(session_id: String) -> Result<ChainVerification, String> {
    let db = Database::open(&default_db_path()).map_err(|e| e.to_string())?;
    db.verify_session_integrity(&session_id)
        .map_err(|e| e.to_string())
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            language: "system".to_string(),
            auto_watch: default_auto_watch(),
            auto_watch_startup: default_auto_watch_startup(),
            launch_at_login: false,
            expanded: false,
            pinned: false,
        }
    }
}

fn settings_file_path() -> PathBuf {
    let db = default_db_path();
    db.parent()
        .map(|p| p.join("settings.json"))
        .unwrap_or_else(|| PathBuf::from("data/settings.json"))
}

#[tauri::command]
fn get_settings() -> AppSettings {
    let path = settings_file_path();
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str::<AppSettings>(&s).ok())
        .unwrap_or_default()
}

/// Arayuz tercihleri kaydeder; Auto-Watch durumu ve pencere duzeni kendi komutlarinda yazilir.
#[tauri::command]
fn save_settings(app: AppHandle, mut settings: AppSettings) -> Result<(), String> {
    let current = get_settings();
    settings.auto_watch = current.auto_watch;
    settings.expanded = current.expanded;
    settings.pinned = current.pinned;
    if settings.launch_at_login != current.launch_at_login {
        set_launch_at_login(&app, settings.launch_at_login)
            .map_err(|e| format!("Acilista baslatma ayarlanamadi: {e}"))?;
    }
    write_settings(&settings)
}

fn set_launch_at_login(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let autolaunch = app.autolaunch();
    if enabled {
        autolaunch.enable().map_err(|e| e.to_string())
    } else if autolaunch.is_enabled().unwrap_or(true) {
        autolaunch.disable().map_err(|e| e.to_string())
    } else {
        Ok(())
    }
}

fn update_settings(change: impl FnOnce(&mut AppSettings)) {
    let mut s = get_settings();
    change(&mut s);
    let _ = write_settings(&s);
}

fn write_settings(settings: &AppSettings) -> Result<(), String> {
    let path = settings_file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_db_path() -> String {
    default_db_path().to_string_lossy().into_owned()
}

#[tauri::command]
fn list_profiles() -> Vec<AgentProfile> {
    BuiltinProfile::all()
}

fn open_db() -> Result<Database, String> {
    Database::open(&default_db_path()).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn list_sessions(limit: Option<i64>) -> Result<Vec<SessionSummary>, String> {
    open_db()?
        .list_sessions(limit.unwrap_or(50))
        .map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn event_page(session_id: String, before: Option<(i64, i64)>, query: String, errors: bool) -> Result<Vec<EventRecord>, String> {
    open_db()?.event_page(&session_id, before, &query, errors).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn get_session_detail(session_id: String) -> Result<SessionDetail, String> {
    let db = open_db()?;
    Ok(SessionDetail {
        summary: db.get_session_summary(&session_id).map_err(|e| e.to_string())?,
        events: db.event_page(&session_id, None, "", false).map_err(|e| e.to_string())?,
        file_changes: db.list_file_changes(&session_id).map_err(|e| e.to_string())?,
    })
}

#[tauri::command(async)]
fn get_file_diff(change_id: i64) -> Result<Vec<DiffLine>, String> {
    let change = open_db()?
        .get_file_change(change_id)
        .map_err(|e| e.to_string())?;
    let before = change.before_content.as_deref().unwrap_or("");
    let after = change.after_content.as_deref().unwrap_or("");
    Ok(compute_line_diff(before, after))
}

/// Ucusu arka planda baslatir ve oturum ID'sini hemen dondurur.
/// Olaylar `flight-event`, bitis `flight-finished` ile yayinlanir.
#[tauri::command]
fn start_flight(
    app: AppHandle,
    flights: State<'_, FlightState>,
    profile: String,
    command: String,
    cwd: String,
) -> Result<String, String> {
    let parts = split_command_line(&command);
    if parts.is_empty() {
        return Err("Calistirilacak komut bos olamaz.".to_string());
    }
    let cwd = PathBuf::from(cwd.trim());
    if !cwd.is_dir() {
        return Err(format!("Calisma dizini bulunamadi: {}", cwd.display()));
    }

    let session_id = uuid::Uuid::new_v4().to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    flights
        .running
        .lock()
        .map_err(|e| e.to_string())?
        .insert(session_id.clone(), Arc::clone(&cancel));

    let sink_app = app.clone();
    let opts = RunOptions {
        profile,
        command: parts,
        cwd,
        hide_console: true,
        session_id: Some(session_id.clone()),
        cancel: Some(cancel),
        on_event: Some(Arc::new(move |ev: &EventRecord| {
            let _ = sink_app.emit("flight-event", ev);
        })),
        ..Default::default()
    };

    let sid = session_id.clone();
    std::thread::spawn(move || {
        let outcome = run_wrapped_command(&default_db_path(), opts);
        if let Ok(mut map) = app.state::<FlightState>().running.lock() {
            map.remove(&sid);
        }
        let payload = match outcome {
            Ok(result) => FlightFinished {
                session_id: sid,
                result: Some(result),
                error: None,
            },
            Err(e) => FlightFinished {
                session_id: sid,
                result: None,
                error: Some(e.to_string()),
            },
        };
        let _ = app.emit("flight-finished", payload);
    });

    Ok(session_id)
}

#[tauri::command]
fn stop_flight(flights: State<'_, FlightState>, session_id: String) -> Result<bool, String> {
    let map = flights.running.lock().map_err(|e| e.to_string())?;
    match map.get(&session_id) {
        Some(flag) => {
            flag.store(true, Ordering::SeqCst);
            Ok(true)
        }
        None => Ok(false),
    }
}

#[tauri::command]
fn running_flights(flights: State<'_, FlightState>) -> Result<Vec<String>, String> {
    Ok(flights
        .running
        .lock()
        .map_err(|e| e.to_string())?
        .keys()
        .cloned()
        .collect())
}

#[tauri::command(async)]
fn preview_rollback(session_id: String, change_id: Option<i64>, force: bool) -> Result<Vec<String>, String> {
    let db = open_db()?;
    let changes = db.list_file_changes(&session_id).map_err(|e| e.to_string())?;
    Ok(changes.iter().filter(|c| !c.rolled_back && change_id.is_none_or(|id| id == c.id))
        .map(|c| match agentflight_core::snapshot::preview_rollback(&db, c, force) {
            Ok(()) => format!("OK  {}", c.rel_path),
            Err(e) => format!("! {}: {}", c.rel_path, e),
        }).collect())
}

#[tauri::command(async)]
fn rollback_single_file(change_id: i64, force: bool) -> Result<FileChangeRecord, String> {
    rollback_file_change(&open_db()?, change_id, force).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn rollback_entire_session(session_id: String, force: bool) -> Result<usize, String> {
    rollback_session(&open_db()?, &session_id, force).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn delete_session(flights: State<'_, FlightState>, session_id: String) -> Result<(), String> {
    if flights
        .running
        .lock()
        .map_err(|e| e.to_string())?
        .contains_key(&session_id)
    {
        return Err("Calisan bir ucus silinemez; once durdurun.".to_string());
    }
    open_db()?
        .delete_session(&session_id)
        .map_err(|e| e.to_string())
}

/// Oturumu `data/exports` altina yazar ve dosyayi Gezgin'de gosterir.
#[tauri::command(async)]
fn export_session_file(app: AppHandle, session_id: String, format: String) -> Result<String, String> {
    let db_path = default_db_path();
    let db = Database::open(&db_path).map_err(|e| e.to_string())?;
    let text = export_session(&db, &session_id, &format).map_err(|e| e.to_string())?;
    let ext = if format.eq_ignore_ascii_case("json") { "json" } else { "md" };
    let dir = db_path
        .parent()
        .map(|p| p.join("exports"))
        .unwrap_or_else(|| PathBuf::from("exports"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let short: String = session_id.chars().take(8).collect();
    let path = dir.join(format!("agentflight-{short}.{ext}"));
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    let _ = app.opener().reveal_item_in_dir(&path);
    Ok(path.to_string_lossy().into_owned())
}

fn main() {
    let settings = get_settings();
    let from_autostart = std::env::args().any(|a| a == AUTOSTART_ARG);
    tauri::Builder::default()
        .manage(UiState {
            expanded: AtomicBool::new(settings.expanded),
            pinned: AtomicBool::new(settings.pinned),
        })
        .manage(FlightState::default())
        .manage(AutoWatcher::start(default_db_path(), watch_on_startup(&settings)))
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .arg(AUTOSTART_ARG) // macOS: varsayilan LaunchAgent
                .build(),
        )
        .setup(move |app| {
            // Portable klasor tasindiysa acilis kaydi yeni exe yoluna tazelenir
            if settings.launch_at_login {
                let _ = set_launch_at_login(app.handle(), true);
            }
            // Son pencere duzeniyle ac; oturum acilisinda tepside gizli bekle
            if let Some(window) = app.get_webview_window("main") {
                apply_window_mode(&window, settings.expanded);
                if !from_autostart {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }

            // Sistem tepsisi menusu ve ikonu
            let show_item = MenuItem::with_id(app, "toggle", "Ac / Gizle", true, None::<&str>)?;
            let expand_item = MenuItem::with_id(app, "expand", "Genislet / Kompakt", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Cikis", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &expand_item, &quit_item])?;

            let mut builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("AgentFlight - AI Ajan Kara Kutusu")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle" => toggle_popover(app),
                    "expand" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let state = app.state::<UiState>();
                            let next = !state.expanded.load(Ordering::Relaxed);
                            state.expanded.store(next, Ordering::Relaxed);
                            apply_window_mode(&window, next);
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_popover(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                builder = builder.icon(icon.clone());
            }
            let _tray = builder.build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::Focused(false) = event {
                let state = window.state::<UiState>();
                if !state.expanded.load(Ordering::Relaxed) && !state.pinned.load(Ordering::Relaxed) {
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            toggle_expand_window,
            toggle_pin_window,
            hide_window,
            quit_app,
            get_settings,
            save_settings,
            get_watcher_status,
            set_watcher_enabled,
            kill_and_rollback,
            verify_session_integrity,
            get_db_path,
            list_profiles,
            list_sessions,
            event_page,
            get_session_detail,
            get_file_diff,
            start_flight,
            stop_flight,
            running_flights,
            preview_rollback,
            rollback_single_file,
            rollback_entire_session,
            delete_session,
            export_session_file
        ])
        .run(tauri::generate_context!())
        .expect("AgentFlight Tauri uygulamasi baslatilamadi");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_file_gets_safe_defaults() {
        let s: AppSettings =
            serde_json::from_str(r#"{"theme":"dark","language":"tr","auto_watch":true}"#).unwrap();
        assert_eq!(s.auto_watch_startup, "last");
        assert!(!s.launch_at_login && !s.expanded && !s.pinned);
        assert!(watch_on_startup(&s));
    }

    #[test]
    fn startup_mode_overrides_last_watch_state() {
        let mut s = AppSettings::default();
        assert!(!watch_on_startup(&s));
        s.auto_watch_startup = "on".into();
        assert!(watch_on_startup(&s));
        s.auto_watch = true;
        s.auto_watch_startup = "off".into();
        assert!(!watch_on_startup(&s));
    }
}
