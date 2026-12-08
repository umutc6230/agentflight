# AgentFlight - DURUM

- **guncel:** 2026-12-08
- **son arac:** Antigravity
- **dal:** main
- **konum:** `C:\Users\umuti\projects\agentflight`
- **paketleme:** Portable (`data/` icinde SQLite, teslim: `C:\Users\umuti\Desktop\Portable Programlar\AgentFlight\`)

## Ne
AI kodlama ajanlari (Claude Code, Codex, OpenCode ve genel CLI) icin kara kutu (black-box flight recorder). Komut ve dosya degisikligi gunlugu, once/sonra farki (diff), hata zaman cizelgesi, guvenli geri alma (rollback) ve kayit sirasinda sir maskeleme.

## Calistir / Test
- Rust testleri: `cargo test -p agentflight-core -p agentflight-cli`
- CLI: `agentflight-cli.exe run --profile claude -- <komut>`
- Frontend build: `npm run build`
- Release build: `cargo build --release -p agentflight-app -p agentflight-cli`
- Portable klasor: `C:\Users\umuti\Desktop\Portable Programlar\AgentFlight\` (`AgentFlight.exe`, `agentflight-cli.exe`, `AgentFlight.bat`, `data\agentflight.db`)

## Asama Checklist
- [x] Proje klasoru, git init, DURUM.md, AGENTS.md, CLAUDE.md, .gitignore
- [x] Rust cekirdek (`agentflight-core`: SQLite, sir maskeleme, snapshot/diff, guvenli rollback, runner, profiller)
- [x] CLI sarmalayici (`agentflight-cli`) ve birim/entegrasyon testleri (3/3 gecti)
- [x] Tauri v2 backend (`src-tauri`) ve React + TypeScript + Tailwind arayuzu (`src/`)
- [x] Gorsel UI dogrulama (`docs/screenshots/agentflight-ui.png`), release build ve Portable paketleme (`Desktop\Portable Programlar\AgentFlight\`, GUI+CLI calistirilarak dogrulandi)
- [x] `README.md` ve GitHub private repo push

## Son Oturum
- 2026-12-08: MVP tamamlandi. Rust cekirdek + CLI + Tauri v2 masaustu uygulamasi derlendi, portable paketi `Desktop\Portable Programlar\AgentFlight\` altina teslim edilip dogrulandi, GitHub private reposuna push edildi.

## Siradaki Adim
- Kullanici geri bildirimine gore canli log akisi (streaming UI), ozel maskeleme kurallari veya oturum disari aktarma (JSON/Markdown) eklenebilir.

## Dokunulmayacak Kararlar
- Stack: Rust + Tauri v2 + SQLite (`rusqlite` bundled) + React + TypeScript + Tailwind CSS.
- Paketleme: Portable (`data/agentflight.db`).
- Native `alert/confirm/prompt` yasak; tum onaylar in-app modal.
- Urun sahibi atfi: `Urun sahibi: Umut Celik` + X (`https://x.com/umutc6230`) + GitHub (`https://github.com/umutc6230`).
