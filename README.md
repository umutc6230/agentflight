<div align="center">

<img src="src-tauri/icons/icon.png" alt="AgentFlight Logo" width="88" height="88" />

# AgentFlight

**A local black-box flight recorder for AI coding agents**

[![Rust](https://img.shields.io/badge/Rust-1.90+-orange.svg?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB.svg?logo=tauri&logoColor=white)](https://tauri.app/)
[![SQLite](https://img.shields.io/badge/SQLite-Portable-003B57.svg?logo=sqlite&logoColor=white)](https://www.sqlite.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB.svg?logo=react&logoColor=black)](https://react.dev/)
[![Platform](https://img.shields.io/badge/Platform-Windows-0078D6.svg?logo=windows&logoColor=white)](#installation--usage)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)

[Features](#features) - [Screenshots](#screenshots) - [Architecture](#architecture) - [Installation & Usage](#installation--usage) - [Security](#security--data-protection)

</div>

---

## Overview

**AgentFlight** wraps CLI coding agents such as **Claude Code**, **Codex**, **OpenCode**, and custom shell commands in a local black-box recorder. Every command, output line, error, and workspace file change is stored in a portable SQLite database with automatic secret redaction, line-by-line before/after diffs, and conflict-checked safe rollback.

## Features

- **Zero-Setup Auto-Watch (opt-in, off by default):** Detects running `claude`, `codex`, and `opencode` CLI processes every 3 seconds, snapshots their workspace, and records file changes with raw backups when the agent exits. Agents started from an AgentFlight flight are not recorded twice. A **Kill + Rollback** button (with confirmation) stops a tracked agent's whole process tree, records what it changed, and restores the files.
- **Claude Code Transcript Harvesting:** While Auto-Watch is on, reads only the transcript of the tracked agent's own workspace (`~/.claude/projects/<workspace>/*.jsonl`), incrementally, to surface tool calls and errors in the live timeline. Output is masked like any other event.
- **Universal CLI Wrapper & Built-in Profiles:** Wrap `claude`, `codex`, `opencode`, or any custom CLI command via `agentflight-cli` or directly from the desktop UI (when Auto-Watch is paused).
- **Automatic Secret Redaction:** Masks API keys (`sk-ant-...`, `sk-or-v1-...`, `sk-proj-...`, `ghp_...`, `AIza...`, `AKIA...`), Bearer tokens, JWTs, `.env`/JSON/YAML credentials (`API_KEY=`, `"apiKey":`, `password:`), URL passwords, and PEM private keys (including keys printed across several output lines) into `[MASKED:...]` before writing to SQLite.
- **Live Log Streaming:** Output appears in the desktop app while the agent runs, with a **Stop** button. Non-UTF-8 output (for example Turkish `cmd` output) is decoded instead of being dropped.
- **Before/After Workspace Diffs:** Captures SHA-256 workspace snapshots before and after each run and renders color-coded line diffs for created, modified, and deleted files.
- **Error Timeline:** Isolates `stderr` and error-flagged events into a dedicated chronological timeline for rapid debugging.
- **Safe Rollback with Conflict Protection:** Restores a single file or an entire session byte for byte from a local backup store (`data/blobs/`), including binary and non-UTF-8 files. Every file is checked first (SHA-256 against the post-run hash, deleted files re-created later, missing backups); preflight conflicts stop the operation before writes begin.
- **Export & Retention:** Export a session as Markdown or JSON (masked content only) and prune old sessions.
- **System Tray Popover + Themes & i18n:** Lives quietly in the Windows system tray (`420 x 620` frameless bottom-right popover) with Pin and Expand (`1140 x 740`) controls, **Light / Dark / System** themes, and **English / Turkish / System** language support.
- **Startup Settings:** Optional *Start with the computer* switch (opens hidden in the tray at sign-in; Windows `HKCU\...\Run`, macOS LaunchAgent, Linux `~/.config/autostart`), Auto-Watch on launch (*last state* / *on* / *off*), and the window size and pin are restored on every launch.
- **100% Portable:** Zero installation, no AppData pollution. Everything lives alongside the executable in `data/agentflight.db` and `data/settings.json`. The only system entry is the startup entry, and only if you turn it on.

## Screenshots

<table>
  <tr>
    <td align="center" width="66%">
      <img src="docs/screenshots/agentflight-ui.png" alt="AgentFlight Expanded View" />
      <br />
      <sub><strong>Expanded View</strong> - Session list, searchable logs with masked secrets, diffs, and error timeline</sub>
    </td>
    <td align="center" width="34%">
      <img src="docs/screenshots/agentflight-compact.png" alt="AgentFlight Tray Popover" />
      <br />
      <sub><strong>Tray Popover (420 x 620)</strong> - Compact bottom-right bar mode</sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/agentflight-live.jpg" alt="AgentFlight live log streaming" width="320" />
      <br />
      <sub><strong>Live Streaming</strong> - Output arrives while the agent runs, with a Stop button</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/agentflight-stopped.jpg" alt="AgentFlight stopped flight" width="320" />
      <br />
      <sub><strong>Stopped Flight</strong> - File changes are still recorded and can be rolled back or exported</sub>
    </td>
  </tr>
</table>

## Architecture

```mermaid
flowchart LR
    A["CLI Agent (Claude / Codex / OpenCode / Custom)"] --> B["agentflight-cli / Tauri Runner"]
    B --> C["Secret Redactor ([MASKED:...])"]
    B --> D["SHA-256 Workspace Snapshot & Diff"]
    C --> E[("Portable SQLite (data/agentflight.db)")]
    D --> E
    E --> F["Tauri v2 Tray Popover & Diff Viewer"]
    F --> G["Safe Atomic Rollback"]
```

## Project Structure

```text
agentflight/
├── crates/
│   ├── agentflight-core/   # SQLite store, secret redaction, snapshot/diff, safe rollback, runner
│   └── agentflight-cli/    # CLI wrapper (run, list, rollback, export, prune)
├── src-tauri/              # Tauri v2 backend, system tray icon, popover window management
├── src/                    # React + TypeScript + Tailwind CSS UI
├── docs/screenshots/       # Live UI screenshots
└── data/                   # Portable SQLite database, rollback backups (blobs/), exports/
```

## Installation & Usage

### CLI Usage

```powershell
# Wrap any coding agent or command (output is recorded; Ctrl+C stops it and still records file changes)
agentflight-cli.exe run --profile claude -- claude -p "Fix auth middleware tests"

# Interactive (TUI) agents: the terminal goes to the agent, file changes are recorded
agentflight-cli.exe run -i --profile claude -- claude

# List recorded flight sessions
agentflight-cli.exe list

# Safely roll back all file changes from a session (an ID prefix is enough)
agentflight-cli.exe rollback <session_id>

# Overwrite even if a file changed after the session (masked content is never written)
agentflight-cli.exe rollback <session_id> --force

# Export a session and delete sessions older than 30 days
agentflight-cli.exe export <session_id> --format md --output flight.md
agentflight-cli.exe prune --older-than-days 30
```

### Build from Source

```powershell
# 1. Install frontend dependencies
npm install

# 2. Run Rust unit and end-to-end integration tests
cargo test -p agentflight-core -p agentflight-cli

# 3. Build frontend assets
npm run build

# 4. Build release binaries (desktop app + CLI)
cargo build --release -p agentflight-app -p agentflight-cli
```

### System Tray Controls

- **Left-click tray icon:** Toggle the bottom-right popover (`420 x 620`).
- **Right-click tray icon:** Open menu (`Ac / Gizle`, `Genislet / Kompakt`, `Cikis`).
- **Pin button:** Keep the popover open when clicking outside.
- **Expand button:** Switch between compact popover and full `1140 x 740` diff workspace.

## Security & Data Protection

- All logs and snapshots remain strictly local in `data/agentflight.db`.
- Secret patterns are redacted in memory before database persistence; exports contain masked content only.
- New rollback backups in `data/blobs/` use AES-256-GCM with a fresh nonce per file and the content hash as authenticated data. Keep `data/backup.key` with your data. Windows protects the default key with DPAPI for the current account. Linux and macOS use a private key file (0600). Someone who can read both the Unix key and backups can decrypt them.
- For portability across accounts, configure `AGENTFLIGHT_BACKUP_KEY_FILE` **before first use** for both the app and CLI. Point it to a separate, protected file containing exactly 32 cryptographically random bytes. Use the same key for the lifetime of the store. Losing the key prevents restoration. Legacy plaintext backups remain readable after hash verification and are encrypted when stored again. SQLite logs and masked diffs remain unencrypted.
- Keep the portable folder private. Deleting sessions and running `prune` removes unreferenced backups.
- The desktop webview runs with a restrictive Content Security Policy.
- See [SECURITY.md](SECURITY.md) for vulnerability reporting.

## Product Owner

**Product Owner: Umut Çelik**
- X: [https://x.com/umutc6230](https://x.com/umutc6230)
- GitHub: [https://github.com/umutc6230](https://github.com/umutc6230)

## License

This project is licensed under the MIT License. See [LICENSE](LICENSE) for details.

### Recording controls

Place a JSON array of regular expressions in `masking-rules.json` beside the SQLite database. For example, `["ACME-[A-Z0-9]{12}"]` adds an organization-specific mask for new command records, captured output and text diffs. Invalid rules stop wrapped commands before launch and pause new Auto-Watch recordings with a visible warning. Existing recordings keep their original rules. Output lines larger than 1 MiB are omitted and the recorder logs a warning.

Use `agentflight-cli rollback SESSION --dry-run` to inspect conflicts without changing files. Add `--change ID` for a single change. Actual rollback repeats the checks. Status flags and log entries share one SQLite transaction. During rollback, AgentFlight stages originals beside their targets and reverses completed writes if a later operation fails. A crash, power loss or additional edits during recovery can still require manual recovery from `.agentflight-*.undo` files. If scanning is incomplete or ignore rules change, uncertain creations and deletions are excluded. Kill Switch checks process identity and waits for the observed process tree to exit before rollback.

The desktop log viewer loads 300 entries per page. Search and error filtering run on the whole session before pagination. JSON and Markdown export still include the entire session.
