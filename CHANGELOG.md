# Changelog

All notable changes to AgentFlight will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.2.0] - 2026-12-08

### Fixed
- Forced rollback no longer writes `[MASKED:...]` placeholders over real secrets. Rollback now restores the exact original bytes from a local content-addressed backup store (`data/blobs/`), so binary files, files over the diff limit and non-UTF-8 text (for example Windows-1254) restore byte for byte.
- Session rollback is all-or-nothing: every file is checked first and nothing is written if any file conflicts. Deleted files are now conflict-checked too.
- Multi-line PEM private keys printed to stdout/stderr and JSON/YAML secrets such as `"apiKey": "..."` or `password: ...` are now masked.
- Output is read as bytes: an invalid UTF-8 line no longer stops logging, and Turkish `cmd` output is decoded with the console (OEM) code page.
- The desktop app no longer freezes while a flight runs; flights run in the background.
- Ctrl+C in the CLI stops the agent gracefully and still records file changes (`interrupted`). Sessions whose wrapper was killed are marked `aborted` via a heartbeat instead of staying `running` forever.
- Concurrent GUI + CLI writes wait on the SQLite lock (`busy_timeout`) and failed writes are reported instead of silently dropped.
- The rollback "force" checkbox no longer stays checked between dialogs; deleting a session now asks for confirmation.
- Sessions older than the latest 200 can be opened again; the error counter no longer flags "0 failed" or treats every stderr line as an error.
- Windows commands are resolved via `PATH`/`PATHEXT` and started directly (no `cmd /C` quoting issues); child processes no longer open a console window from the GUI.
- Snapshots honour `.gitignore` (while always tracking `.env*`), never record AgentFlight's own database, and cap memory use on very large folders.
- A bare program name (for example `claude`) is resolved only through `PATH`, never from the workspace folder, so an agent cannot plant a fake `claude.exe` there.
- A non-zero agent exit code never maps to a successful CLI exit code.

### Added
- Live log streaming and a **Stop** button in the desktop app.
- `agentflight-cli run --interactive` for TUI agents (terminal handed to the agent; command, file changes and exit code recorded).
- Session export to Markdown or JSON (`agentflight-cli export`, MD/JSON buttons in the app). Exports contain masked content only.
- `agentflight-cli prune --older-than-days N` to delete old sessions and unused backups.
- `rollback --change <id>` for a single file, session ID prefixes in the CLI.
- Content Security Policy for the desktop webview, GitHub Actions CI.

## [0.1.0] - 2026-12-08

### Added
- Rust core library (`agentflight-core`) with portable SQLite storage (`data/agentflight.db`), secret redaction, SHA-256 workspace snapshots, line-by-line diffs, and conflict-checked safe rollback.
- CLI wrapper (`agentflight-cli`) supporting `run`, `list`, and `rollback` with built-in profiles (`claude`, `codex`, `opencode`, `custom`).
- Tauri v2 desktop application with React + TypeScript + Tailwind CSS dark black-box UI.
- System tray icon and frameless bottom-right popover (`420 x 620`) with Pin and Expand (`1140 x 740`) modes.
- Portable Windows packaging with zero installation requirements.
