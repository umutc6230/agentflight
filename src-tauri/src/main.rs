#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use agentflight_core::{
    compute_line_diff, default_db_path, rollback_file_change, rollback_session,
    run_wrapped_command, AgentProfile, BuiltinProfile, Database, DiffLine, EventRecord,
    FileChangeRecord, RunOptions, RunResult, SessionSummary,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, Size, State, WebviewWindow, WindowEvent};

const COMPACT_W: f64 = 420.0;
const COMPACT_H: f64 = 620.0;
const EXPANDED_W: f64 = 1140.0;
const EXPANDED_H: f64 = 740.0;

struct UiState {
    expanded: AtomicBool,
    pinned: AtomicBool,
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
    next
}

#[tauri::command]
fn toggle_pin_window(state: State<'_, UiState>) -> bool {
    let next = !state.pinned.load(Ordering::Relaxed);
    state.pinned.store(next, Ordering::Relaxed);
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
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "system".to_string(),
            language: "system".to_string(),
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

#[tauri::command]
fn save_settings(settings: AppSettings) -> Result<(), String> {
    let path = settings_file_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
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

#[tauri::command]
fn list_sessions(limit: Option<i64>) -> Result<Vec<SessionSummary>, String> {
    let db = Database::open(&default_db_path()).map_err(|e| e.to_string())?;
    db.list_sessions(limit.unwrap_or(50)).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_session_detail(session_id: String) -> Result<SessionDetail, String> {
    let db = Database::open(&default_db_path()).map_err(|e| e.to_string())?;
    let sessions = db.list_sessions(200).map_err(|e| e.to_string())?;
    let summary = sessions
        .into_iter()
        .find(|s| s.session.id == session_id)
        .ok_or_else(|| format!("Oturum bulunamadi: {}", session_id))?;
    let events = db.list_events(&session_id).map_err(|e| e.to_string())?;
    let file_changes = db.list_file_changes(&session_id).map_err(|e| e.to_string())?;
    Ok(SessionDetail {
        summary,
        events,
        file_changes,
    })
}

#[tauri::command]
fn get_file_diff(change_id: i64) -> Result<Vec<DiffLine>, String> {
    let db = Database::open(&default_db_path()).map_err(|e| e.to_string())?;
    let change = db.get_file_change(change_id).map_err(|e| e.to_string())?;
    let before = change.before_content.as_deref().unwrap_or("");
    let after = change.after_content.as_deref().unwrap_or("");
    Ok(compute_line_diff(before, after))
}

#[tauri::command]
fn start_flight(profile: String, command: String, cwd: String) -> Result<RunResult, String> {
    let parts: Vec<String> = split_command_line(&command);
    if parts.is_empty() {
        return Err("Calistirilacak komut bos olamaz.".to_string());
    }
    let db_path = default_db_path();
    let opts = RunOptions {
        profile,
        command: parts,
        cwd: PathBuf::from(cwd),
        echo_to_stdio: false,
    };
    run_wrapped_command(&db_path, opts).map_err(|e| e.to_string())
}

#[tauri::command]
fn rollback_single_file(change_id: i64, force: bool) -> Result<FileChangeRecord, String> {
    let db = Database::open(&default_db_path()).map_err(|e| e.to_string())?;
    rollback_file_change(&db, change_id, force).map_err(|e| e.to_string())
}

#[tauri::command]
fn rollback_entire_session(session_id: String, force: bool) -> Result<usize, String> {
    let db = Database::open(&default_db_path()).map_err(|e| e.to_string())?;
    rollback_session(&db, &session_id, force).map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_session(session_id: String) -> Result<(), String> {
    let db = Database::open(&default_db_path()).map_err(|e| e.to_string())?;
    db.delete_session(&session_id).map_err(|e| e.to_string())
}

/// Tirnaklari koruyarak komut satirini parcalar.
fn split_command_line(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';

    for ch in input.chars() {
        if in_quotes {
            if ch == quote_char {
                in_quotes = false;
            } else {
                current.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quotes = true;
            quote_char = ch;
        } else if ch.is_whitespace() {
            if !current.is_empty() {
                args.push(std::mem::take(&mut current));
            }
        } else {
            current.push(ch);
        }
    }

    if !current.is_empty() {
        args.push(current);
    }
    args
}

fn main() {
    tauri::Builder::default()
        .manage(UiState {
            expanded: AtomicBool::new(false),
            pinned: AtomicBool::new(false),
        })
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // Ilk acilista sag-alt koseye yerlestir
            if let Some(window) = app.get_webview_window("main") {
                position_bottom_right(&window);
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
            get_db_path,
            list_profiles,
            list_sessions,
            get_session_detail,
            get_file_diff,
            start_flight,
            rollback_single_file,
            rollback_entire_session,
            delete_session
        ])
        .run(tauri::generate_context!())
        .expect("AgentFlight Tauri uygulamasi baslatilamadi");
}
