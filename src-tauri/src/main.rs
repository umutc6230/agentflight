#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use agentflight_core::{
    compute_line_diff, default_db_path, rollback_file_change, rollback_session,
    run_wrapped_command, AgentProfile, BuiltinProfile, Database, DiffLine, EventRecord,
    FileChangeRecord, RunOptions, RunResult, SessionSummary,
};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
struct SessionDetail {
    summary: SessionSummary,
    events: Vec<EventRecord>,
    file_changes: Vec<FileChangeRecord>,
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
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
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
