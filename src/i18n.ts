export type ThemePreference = "system" | "dark" | "light";
export type LanguagePreference = "system" | "tr" | "en";
export type ResolvedLanguage = "tr" | "en";

export interface AppSettings {
  theme: ThemePreference;
  language: LanguagePreference;
}

export function resolveLanguage(pref: LanguagePreference): ResolvedLanguage {
  if (pref === "tr" || pref === "en") return pref;
  const nav = (typeof navigator !== "undefined" ? navigator.language : "en").toLowerCase();
  return nav.startsWith("tr") ? "tr" : "en";
}

export function resolveTheme(pref: ThemePreference): "dark" | "light" {
  if (pref === "dark" || pref === "light") return pref;
  if (typeof window !== "undefined" && window.matchMedia) {
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  return "dark";
}

const TR = {
  badgeBlackBox: "Kara Kutu",
  newFlight: "Yeni Ucus",
  newFlightTitle: "Yeni Ucus Kaydi Baslat",
  newFlightSub: "Komut calisirken ciktilar maskelenir ve dosya farklari kaydedilir.",
  refresh: "Yenile",
  pin: "Paneli sabitle",
  unpin: "Sabitlemeyi kaldir",
  pinnedToast: "Panel sabitlendi (disari tiklayinca kapanmaz).",
  unpinnedToast: "Sabitleme kaldirildi.",
  expand: "Tam pencereye genislet",
  compact: "Kompakt moda don",
  settings: "Ayarlar",
  about: "Hakkinda",
  hideToTray: "Tepsiye gizle",
  flightsCount: "Ucus Kayitlari",
  maskingActive: "Maskeleme Aktif",
  noFlightsLine1: "Henuz kayitli ucus yok.",
  noFlightsLine2: "Yukaridan Yeni Ucus baslatin veya CLI kullanin.",
  selectFlight: "Incelenecek bir ucus secin",
  backToFlights: "Ucuslar",
  rollback: "Geri Al",
  rollbackAll: "Tum Oturumu Geri Al",
  tabLogs: "Gunluk",
  tabDiff: "Fark",
  tabErrors: "Hata",
  searchLogs: "Gunluklerde ara...",
  onlyErrors: "Hatalar",
  noFileChanges: "Dosya degisikligi yok.",
  selectFileForDiff: "Farki gormek icin bir dosya secin.",
  rolledBackBadge: "Geri Alindi",
  binaryFile: "Ikili dosya",
  bytes: "bayt",
  noErrorsFound: "Hata tespit edilmedi",
  footerStatus: "Tepside aktif | Portable SQLite",
  quit: "Cikis",
  deleteRecord: "Kaydi sil",
  sessionDeleted: "Oturum kaydi silindi.",
  agentProfile: "Ajan Profili",
  workspaceDir: "Calisma Dizini (Workspace)",
  command: "Komut",
  cliHint: "Terminalden de kullanabilirsiniz:",
  cancel: "Vazgec",
  startFlight: "Ucusu Baslat",
  running: "Calisiyor...",
  rollbackFileTitle: "Dosyayi Geri Al",
  rollbackSessionTitle: "Tum Oturumu Geri Al",
  rollbackFileDesc: "Bu dosya oturum baslamadan onceki haline dondurulecek.",
  rollbackSessionDesc: "Bu oturumdaki tum dosya degisiklikleri onceki haline dondurulecek.",
  maskedSecretWarning:
    "Bu dosya kayit sirasinda maskelenmis sir iceriyor. Zorla geri alma secilmezse guvenlik amaciyla korunur.",
  forceRollback: "Cakisma veya maskeli icerik varsa bile zorla geri al",
  safeRollbackBtn: "Guvenle Geri Al",
  rollingBack: "Geri Aliniyor...",
  aboutTitle: "AgentFlight Hakkinda",
  aboutDesc:
    "AgentFlight, Claude Code, Codex, OpenCode ve genel CLI kodlama ajanlari icin gelistirilmis yerel bir kara kutu (flight recorder) uygulamasidir. Komut gunluklerini kaydeder, sirlari otomatik maskeler, once/sonra dosya farklarini gosterir ve guvenli geri alma saglar.",
  portableDb: "Portable SQLite Veritabani",
  ownerLabel: "Urun sahibi: Umut Celik",
  close: "Kapat",
  settingsTitle: "Ayarlar",
  themeLabel: "Tema",
  themeSystem: "Sistem",
  themeDark: "Koyu",
  themeLight: "Acik",
  languageLabel: "Dil",
  langSystem: "Sistem",
  langTr: "Turkce",
  langEn: "English",
  settingsSaved: "Ayarlar kaydedildi.",
  flightDonePrefix: "Ucus tamamlandi",
  fileChangesWord: "dosya degisikligi",
  secretsMaskedWord: "sir maskelendi",
  fileRolledBackToast: "Dosya guvenle geri alindi",
  sessionRolledBackToast: "dosya degisikligi guvenle geri alindi.",
};

const EN: typeof TR = {
  badgeBlackBox: "Black Box",
  newFlight: "New Flight",
  newFlightTitle: "Start New Flight Recording",
  newFlightSub: "Outputs are redacted and workspace file diffs are recorded automatically.",
  refresh: "Refresh",
  pin: "Pin panel",
  unpin: "Unpin panel",
  pinnedToast: "Panel pinned (stays open on blur).",
  unpinnedToast: "Panel unpinned.",
  expand: "Expand window",
  compact: "Switch to compact mode",
  settings: "Settings",
  about: "About",
  hideToTray: "Hide to tray",
  flightsCount: "Flight Sessions",
  maskingActive: "Redaction Active",
  noFlightsLine1: "No recorded flights yet.",
  noFlightsLine2: "Click New Flight above or run via CLI.",
  selectFlight: "Select a flight to inspect",
  backToFlights: "Flights",
  rollback: "Rollback",
  rollbackAll: "Rollback Session",
  tabLogs: "Logs",
  tabDiff: "Diffs",
  tabErrors: "Errors",
  searchLogs: "Search logs...",
  onlyErrors: "Errors",
  noFileChanges: "No file changes.",
  selectFileForDiff: "Select a file to view diff.",
  rolledBackBadge: "Rolled Back",
  binaryFile: "Binary file",
  bytes: "bytes",
  noErrorsFound: "No errors detected",
  footerStatus: "Tray active | Portable SQLite",
  quit: "Quit",
  deleteRecord: "Delete session",
  sessionDeleted: "Session deleted.",
  agentProfile: "Agent Profile",
  workspaceDir: "Working Directory (Workspace)",
  command: "Command",
  cliHint: "You can also run from terminal:",
  cancel: "Cancel",
  startFlight: "Start Flight",
  running: "Running...",
  rollbackFileTitle: "Rollback File",
  rollbackSessionTitle: "Rollback Entire Session",
  rollbackFileDesc: "This file will be restored to its pre-session state.",
  rollbackSessionDesc: "All file changes in this session will be restored.",
  maskedSecretWarning:
    "This file contains redacted secrets. Without force rollback it is protected to prevent data loss.",
  forceRollback: "Force rollback even on conflict or masked content",
  safeRollbackBtn: "Safe Rollback",
  rollingBack: "Rolling back...",
  aboutTitle: "About AgentFlight",
  aboutDesc:
    "AgentFlight is a local black-box flight recorder for Claude Code, Codex, OpenCode, and general CLI coding agents. It logs commands, redacts secrets automatically, shows before/after file diffs, and provides conflict-checked safe rollback.",
  portableDb: "Portable SQLite Database",
  ownerLabel: "Product Owner: Umut Celik",
  close: "Close",
  settingsTitle: "Settings",
  themeLabel: "Theme",
  themeSystem: "System",
  themeDark: "Dark",
  themeLight: "Light",
  languageLabel: "Language",
  langSystem: "System",
  langTr: "Turkce",
  langEn: "English",
  settingsSaved: "Settings saved.",
  flightDonePrefix: "Flight completed",
  fileChangesWord: "file changes",
  secretsMaskedWord: "secrets masked",
  fileRolledBackToast: "File safely rolled back",
  sessionRolledBackToast: "file changes safely rolled back.",
};

export function getDict(lang: ResolvedLanguage): typeof TR {
  return lang === "tr" ? TR : EN;
}
