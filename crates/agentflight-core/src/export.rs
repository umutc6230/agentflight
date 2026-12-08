use crate::db::{Database, EventRecord, FileChangeRecord, SessionSummary};
use crate::diff::{compute_line_diff, DiffLineKind};
use crate::error::{AgentFlightError, Result};
use serde::Serialize;
use std::fmt::Write;

#[derive(Debug, Serialize)]
pub struct SessionExport {
    pub summary: SessionSummary,
    pub events: Vec<EventRecord>,
    pub file_changes: Vec<FileChangeRecord>,
}

/// Oturumu paylasilabilir bicimde disari aktarir. Icerik DB'deki gibi maskelidir.
pub fn export_session(db: &Database, session_id: &str, format: &str) -> Result<String> {
    let data = SessionExport {
        summary: db.get_session_summary(session_id)?,
        events: db.list_events(session_id)?,
        file_changes: db.list_file_changes(session_id)?,
    };
    match format.to_ascii_lowercase().as_str() {
        "json" => Ok(serde_json::to_string_pretty(&data)?),
        "md" | "markdown" => Ok(to_markdown(&data)),
        other => Err(AgentFlightError::InvalidInput(format!(
            "Bilinmeyen disari aktarma bicimi: {other} (md veya json)"
        ))),
    }
}

fn fence_for(text: &str) -> String {
    // Icerikte ``` varsa daha uzun bir cit kullan ki Markdown bozulmasin
    let mut fence = "```".to_string();
    while text.contains(&fence) {
        fence.push('`');
    }
    fence
}

fn to_markdown(d: &SessionExport) -> String {
    let s = &d.summary.session;
    let mut out = String::new();
    let _ = writeln!(out, "# AgentFlight oturumu `{}`\n", s.id);
    let _ = writeln!(out, "| Alan | Deger |\n|---|---|");
    let _ = writeln!(out, "| Profil | {} |", s.agent_profile);
    let _ = writeln!(out, "| Durum | {} |", s.status);
    let _ = writeln!(
        out,
        "| Cikis kodu | {} |",
        s.exit_code.map(|c| c.to_string()).unwrap_or_else(|| "-".into())
    );
    let _ = writeln!(out, "| Calisma dizini | `{}` |", s.cwd);
    let _ = writeln!(out, "| Basladi | {} |", s.started_at);
    let _ = writeln!(out, "| Bitti | {} |", s.ended_at.as_deref().unwrap_or("-"));
    let _ = writeln!(
        out,
        "| Olay / hata / dosya / maskelenen sir | {} / {} / {} / {} |\n",
        d.summary.event_count, d.summary.error_count, d.summary.file_change_count, s.masked_secret_count
    );

    let _ = writeln!(out, "## Komut\n");
    let f = fence_for(&s.command);
    let _ = writeln!(out, "{f}\n{}\n{f}\n", s.command);

    let log: String = d
        .events
        .iter()
        .map(|e| {
            format!(
                "[{}] {:<11}{} {}\n",
                e.timestamp,
                e.kind,
                if e.is_error { " !" } else { "  " },
                e.content
            )
        })
        .collect();
    let f = fence_for(&log);
    let _ = writeln!(out, "## Olay gunlugu\n\n{f}text\n{log}{f}\n");

    let _ = writeln!(out, "## Dosya degisiklikleri\n");
    if d.file_changes.is_empty() {
        let _ = writeln!(out, "_Degisiklik yok._");
    }
    for fc in &d.file_changes {
        let _ = writeln!(
            out,
            "### `{}` ({}{}{})\n",
            fc.rel_path,
            fc.change_type,
            if fc.rolled_back { ", geri alindi" } else { "" },
            if fc.has_masked_secrets { ", maskeli sir" } else { "" }
        );
        if fc.is_binary {
            let _ = writeln!(out, "_Ikili veya buyuk dosya ({} bayt)._\n", fc.size_bytes);
            continue;
        }
        let diff: String = compute_line_diff(
            fc.before_content.as_deref().unwrap_or(""),
            fc.after_content.as_deref().unwrap_or(""),
        )
        .into_iter()
        .map(|l| {
            let sign = match l.kind {
                DiffLineKind::Insert => '+',
                DiffLineKind::Delete => '-',
                DiffLineKind::Equal => ' ',
            };
            format!("{sign}{}\n", l.content)
        })
        .collect();
        let f = fence_for(&diff);
        let _ = writeln!(out, "{f}diff\n{diff}{f}\n");
    }

    let _ = writeln!(
        out,
        "\n---\nAgentFlight ile olusturuldu. Urun sahibi: Umut Celik (https://x.com/umutc6230, https://github.com/umutc6230)"
    );
    out
}
