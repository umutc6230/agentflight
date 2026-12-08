<div align="center">

# AgentFlight

**AI kodlama ajanlari icin yerel kara kutu (black-box flight recorder)**

[![Rust](https://img.shields.io/badge/Rust-1.90+-orange.svg?logo=rust)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB.svg?logo=tauri)](https://tauri.app/)
[![SQLite](https://img.shields.io/badge/SQLite-Portable-003B57.svg?logo=sqlite)](https://www.sqlite.org/)
[![React](https://img.shields.io/badge/React-18-61DAFB.svg?logo=react)](https://react.dev/)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](#lisans)

Claude Code, Codex, OpenCode ve genel CLI kodlama ajanlarinin calistirdigi komutlari, ciktilarini ve dosya degisikliklerini yerel SQLite veritabaninda kaydeder; sirlari otomatik maskeler, once/sonra farkini gosterir ve guvenli geri alma (rollback) saglar.

</div>

---

## Ozellikler

- **Genel CLI Sarmalayici + Hazir Profiller:** `claude`, `codex`, `opencode` ve `custom` profilleri ile herhangi bir CLI ajanini tek komutla sarmalar.
- **Kayit Sirasinda Otomatik Sir Maskeleme:** API anahtarlari (`sk-ant-...`, `sk-or-v1-...`, `sk-proj-...`, `ghp_...`, `AIza...`, `AKIA...`), Bearer tokenlar, JWT, `.env` satirlari, URL parolalari ve PEM ozel anahtarlari SQLite'a yazilmadan once `[MASKED:...]` olarak gizlenir.
- **Once / Sonra Dosya Farki (Diff):** Oturum oncesi ve sonrasi calisma dizini anlik goruntusu (SHA-256) karsilastirilir; olusturulan, degistirilen ve silinen dosyalar satir bazli renkli farkla goruntulenir.
- **Hata Zaman Cizelgesi:** `stderr` ciktilari ve hata iceren satirlar kronolojik zaman cizelgesinde toplanir.
- **Guvenli Geri Alma (Safe Rollback):** Tek bir dosyayi veya tum oturumu atomik olarak onceki haline dondurur. Dosya oturum sonrasinda baska bir islemle degistirildiyse SHA-256 cakisma korumasi devreye girer.
- **%100 Portable:** Kurulum gerektirmez, registry veya AppData yazmaz. Tum veriler uygulama yanindaki `data/agentflight.db` dosyasinda tutulur.

## Ekran Goruntusu

![AgentFlight Arayuzu](docs/screenshots/agentflight-ui.png)

## Hizli Baslangic

### CLI Kullanimi

```bash
# Bir ajani veya komutu kara kutu icinde calistir
agentflight run --profile claude -- claude -p "Auth testlerini duzelt"

# Kayitli ucus oturumlarini listele
agentflight list

# Bir oturumdaki tum dosya degisikliklerini guvenle geri al
agentflight rollback <session_id>
```

### Gelistirme Ortamindan Calistirma

```bash
# 1. Frontend bagimliliklarini kur
npm install

# 2. Rust cekirdek ve entegrasyon testlerini calistir
cargo test -p agentflight-core -p agentflight-cli

# 3. Masaustu uygulamasini gelistirme modunda baslat
npm run tauri dev
```

## Mimari

```text
agentflight/
├── crates/
│   ├── agentflight-core/   # SQLite, sir maskeleme, snapshot/diff, guvenli rollback, runner
│   └── agentflight-cli/    # Terminal sarmalayici (agentflight run/list/rollback)
├── src-tauri/              # Tauri v2 masaustu backend'i
├── src/                    # React + TypeScript + Tailwind CSS kara kutu arayuzu
└── data/                   # Portable SQLite veritabani (agentflight.db)
```

## Urun Sahibi

**Urun sahibi: Umut Celik**
- X: [https://x.com/umutc6230](https://x.com/umutc6230)
- GitHub: [https://github.com/umutc6230](https://github.com/umutc6230)

## Lisans

MIT
