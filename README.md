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

- **Universal CLI Wrapper & Built-in Profiles:** Wrap `claude`, `codex`, `opencode`, or any custom CLI command via `agentflight-cli` or directly from the desktop UI.
- **Automatic Secret Redaction:** Masks API keys (`sk-ant-...`, `sk-or-v1-...`, `sk-proj-...`, `ghp_...`, `AIza...`, `AKIA...`), Bearer tokens, JWTs, `.env` credentials, URL passwords, and PEM private keys into `[MASKED:...]` before writing to SQLite.
- **Before/After Workspace Diffs:** Captures SHA-256 workspace snapshots before and after each run and renders color-coded line diffs for created, modified, and deleted files.
- **Error Timeline:** Isolates `stderr` and error-flagged events into a dedicated chronological timeline for rapid debugging.
- **Safe Rollback with Conflict Protection:** Restores a single file or an entire session atomically. Verifies the current file SHA-256 hash against the post-run hash before overwriting to prevent clobbering manual edits.
- **System Tray Popover + Expandable UI:** Lives quietly in the Windows system tray (`420 x 620` frameless bottom-right popover) with Pin and Expand (`1140 x 740`) controls for deep diff inspection.
- **100% Portable:** Zero installation, zero registry writes, zero AppData pollution. Everything lives alongside the executable in `data/agentflight.db`.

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
│   └── agentflight-cli/    # CLI wrapper (run, list, rollback)
├── src-tauri/              # Tauri v2 backend, system tray icon, popover window management
├── src/                    # React + TypeScript + Tailwind CSS UI
├── docs/screenshots/       # Live UI screenshots
└── data/                   # Portable SQLite database (agentflight.db)
```

## Installation & Usage

### CLI Usage

```powershell
# Wrap any coding agent or command
agentflight-cli.exe run --profile claude -- claude -p "Fix auth middleware tests"

# List recorded flight sessions
agentflight-cli.exe list

# Safely roll back all file changes from a session
agentflight-cli.exe rollback <session_id>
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

- All telemetry, logs, and snapshots remain strictly local in `data/agentflight.db`.
- Secret patterns are redacted in memory before database persistence.
- Files containing masked secrets are flagged (`has_masked_secrets`) and protected from accidental rollback unless explicitly forced.
- See [SECURITY.md](SECURITY.md) for vulnerability reporting.

## Product Owner

**Product Owner: Umut Çelik**
- X: [https://x.com/umutc6230](https://x.com/umutc6230)
- GitHub: [https://github.com/umutc6230](https://github.com/umutc6230)

## License

This project is licensed under the MIT License. See [LICENSE](LICENSE) for details.
