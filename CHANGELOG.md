# Changelog

All notable changes to AgentFlight will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.0] - 2026-12-08

### Added
- Rust core library (`agentflight-core`) with portable SQLite storage (`data/agentflight.db`), secret redaction, SHA-256 workspace snapshots, line-by-line diffs, and conflict-checked safe rollback.
- CLI wrapper (`agentflight-cli`) supporting `run`, `list`, and `rollback` with built-in profiles (`claude`, `codex`, `opencode`, `custom`).
- Tauri v2 desktop application with React + TypeScript + Tailwind CSS dark black-box UI.
- System tray icon and frameless bottom-right popover (`420 x 620`) with Pin and Expand (`1140 x 740`) modes.
- Portable Windows packaging with zero installation requirements.
