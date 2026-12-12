import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { DEFAULT_SETTINGS, type AppSettings } from "./i18n";
import type {
  AgentProfile,
  DiffLine,
  EventRecord,
  FileChangeRecord,
  FlightFinished,
  SessionDetail,
  SessionSummary,
} from "./types";

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function openExternalUrl(url: string): Promise<void> {
  if (isTauriRuntime()) {
    await openUrl(url);
  } else {
    window.open(url, "_blank", "noopener,noreferrer");
  }
}

const DEMO_PROFILES: AgentProfile[] = [
  {
    id: "claude",
    name: "Claude Code",
    default_binary: "claude",
    description: "Anthropic Claude Code CLI ajani",
    badge_color: "#f59e0b",
  },
  {
    id: "codex",
    name: "Codex",
    default_binary: "codex",
    description: "OpenAI Codex CLI ajani",
    badge_color: "#10b981",
  },
  {
    id: "opencode",
    name: "OpenCode",
    default_binary: "opencode",
    description: "OpenCode CLI kodlama ajani",
    badge_color: "#6366f1",
  },
  {
    id: "custom",
    name: "Genel CLI",
    default_binary: "",
    description: "Herhangi bir CLI komutu veya ozel ajan",
    badge_color: "#64748b",
  },
];

const DEMO_SESSIONS: SessionSummary[] = [
  {
    session: {
      id: "af-demo-9f3a2c10",
      agent_profile: "claude",
      command: "claude -p \"Auth middleware'e rate limit ekle ve testleri calistir\"",
      cwd: "C:\\Projeler\\sample-api",
      started_at: "2026-12-08T08:42:10Z",
      ended_at: "2026-12-08T08:42:34Z",
      exit_code: 0,
      status: "completed",
      masked_secret_count: 2,
    },
    event_count: 7,
    error_count: 1,
    file_change_count: 2,
  },
  {
    session: {
      id: "af-demo-4b1e8d22",
      agent_profile: "codex",
      command: "codex exec \"Dockerfile build katmanini optimize et\"",
      cwd: "C:\\Projeler\\sample-api",
      started_at: "2026-12-08T08:15:02Z",
      ended_at: "2026-12-08T08:15:19Z",
      exit_code: 1,
      status: "failed",
      masked_secret_count: 0,
    },
    event_count: 4,
    error_count: 2,
    file_change_count: 1,
  },
];

const DEMO_DETAIL: SessionDetail = {
  summary: DEMO_SESSIONS[0],
  events: [
    {
      id: 1,
      session_id: "af-demo-9f3a2c10",
      seq: 1,
      timestamp: "2026-12-08T08:42:10Z",
      kind: "command",
      content: "claude -p \"Auth middleware'e rate limit ekle ve testleri calistir\"",
      is_error: false,
    },
    {
      id: 2,
      session_id: "af-demo-9f3a2c10",
      seq: 2,
      timestamp: "2026-12-08T08:42:14Z",
      kind: "stdout",
      content: "Analiz ediliyor: src/middleware/auth.ts ...",
      is_error: false,
    },
    {
      id: 3,
      session_id: "af-demo-9f3a2c10",
      seq: 3,
      timestamp: "2026-12-08T08:42:18Z",
      kind: "stdout",
      content: "Ortam degiskeni okundu: OPENROUTER_API_KEY=[MASKED:OPENROUTER_KEY]",
      is_error: false,
    },
    {
      id: 4,
      session_id: "af-demo-9f3a2c10",
      seq: 4,
      timestamp: "2026-12-08T08:42:22Z",
      kind: "stderr",
      content: "Warning: rateLimitWindowMs varsayilan 60000ms olarak ayarlandi (error: env eksik)",
      is_error: true,
    },
    {
      id: 5,
      session_id: "af-demo-9f3a2c10",
      seq: 5,
      timestamp: "2026-12-08T08:42:31Z",
      kind: "stdout",
      content: "Testler gecti: 14 passed, 0 failed.",
      is_error: false,
    },
    {
      id: 6,
      session_id: "af-demo-9f3a2c10",
      seq: 6,
      timestamp: "2026-12-08T08:42:34Z",
      kind: "file_change",
      content: "[MODIFIED] src/middleware/auth.ts",
      is_error: false,
    },
    {
      id: 7,
      session_id: "af-demo-9f3a2c10",
      seq: 7,
      timestamp: "2026-12-08T08:42:34Z",
      kind: "file_change",
      content: "[CREATED] src/middleware/rateLimit.ts",
      is_error: false,
    },
  ],
  file_changes: [
    {
      id: 101,
      session_id: "af-demo-9f3a2c10",
      timestamp: "2026-12-08T08:42:34Z",
      rel_path: "src/middleware/auth.ts",
      change_type: "modified",
      before_content: "export function authMiddleware(req, res, next) {\n  const token = req.headers.authorization;\n  if (!token) return res.status(401).end();\n  return next();\n}\n",
      after_content: "import { checkRateLimit } from './rateLimit';\n\nexport function authMiddleware(req, res, next) {\n  if (!checkRateLimit(req.ip)) return res.status(429).json({ error: 'Cok fazla istek' });\n  const token = req.headers.authorization;\n  if (!token) return res.status(401).end();\n  return next();\n}\n",
      before_hash: "a1",
      after_hash: "b2",
      is_binary: false,
      has_masked_secrets: false,
      size_bytes: 312,
      rolled_back: false,
      restorable: true,
    },
    {
      id: 102,
      session_id: "af-demo-9f3a2c10",
      timestamp: "2026-12-08T08:42:34Z",
      rel_path: "src/middleware/rateLimit.ts",
      change_type: "created",
      before_content: null,
      after_content: "const hits = new Map<string, number>();\nexport function checkRateLimit(ip: string): boolean {\n  const n = (hits.get(ip) ?? 0) + 1;\n  hits.set(ip, n);\n  return n <= 60;\n}\n",
      before_hash: null,
      after_hash: "c3",
      is_binary: false,
      has_masked_secrets: false,
      size_bytes: 194,
      rolled_back: false,
      restorable: true,
    },
  ],
};

export async function getDbPath(): Promise<string> {
  if (!isTauriRuntime()) return "data/agentflight.db (Onizleme)";
  return invoke<string>("get_db_path");
}

export async function listProfiles(): Promise<AgentProfile[]> {
  if (!isTauriRuntime()) return DEMO_PROFILES;
  return invoke<AgentProfile[]>("list_profiles");
}

export async function listSessions(limit = 50): Promise<SessionSummary[]> {
  if (!isTauriRuntime()) return DEMO_SESSIONS;
  return invoke<SessionSummary[]>("list_sessions", { limit });
}

export async function getEventPage(sessionId: string, before: [number, number] | null, query: string, errors: boolean): Promise<EventRecord[]> {
  if (!isTauriRuntime()) return DEMO_DETAIL.events.filter(e => (!errors || e.is_error)
    && [e.content, e.kind].some(v => v.toLowerCase().includes(query.toLowerCase())));
  return invoke("event_page", { sessionId, before, query, errors });
}

export async function getSessionDetail(sessionId: string): Promise<SessionDetail> {
  if (!isTauriRuntime()) return DEMO_DETAIL;
  return invoke<SessionDetail>("get_session_detail", { sessionId });
}

export async function getFileDiff(changeId: number): Promise<DiffLine[]> {
  if (!isTauriRuntime()) {
    const fc = DEMO_DETAIL.file_changes.find((c) => c.id === changeId);
    const lines: DiffLine[] = [];
    if (fc?.change_type === "modified") {
      lines.push(
        { kind: "insert", old_line: null, new_line: 1, content: "import { checkRateLimit } from './rateLimit';" },
        { kind: "insert", old_line: null, new_line: 2, content: "" },
        { kind: "equal", old_line: 1, new_line: 3, content: "export function authMiddleware(req, res, next) {" },
        { kind: "insert", old_line: null, new_line: 4, content: "  if (!checkRateLimit(req.ip)) return res.status(429).json({ error: 'Cok fazla istek' });" },
        { kind: "equal", old_line: 2, new_line: 5, content: "  const token = req.headers.authorization;" },
        { kind: "equal", old_line: 3, new_line: 6, content: "  if (!token) return res.status(401).end();" },
        { kind: "equal", old_line: 4, new_line: 7, content: "  return next();" },
        { kind: "equal", old_line: 5, new_line: 8, content: "}" }
      );
    } else if (fc?.after_content) {
      fc.after_content.split("\n").forEach((content, idx) => {
        lines.push({ kind: "insert", old_line: null, new_line: idx + 1, content });
      });
    }
    return lines;
  }
  return invoke<DiffLine[]>("get_file_diff", { changeId });
}

/** Ucusu arka planda baslatir, oturum ID'sini hemen dondurur. */
export async function startFlight(profile: string, command: string, cwd: string): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Yeni ucus baslatmak icin masaustu (Tauri) uygulamasini kullanin.");
  }
  return invoke<string>("start_flight", { profile, command, cwd });
}

export async function stopFlight(sessionId: string): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("stop_flight", { sessionId });
}

export async function runningFlights(): Promise<string[]> {
  if (!isTauriRuntime()) return [];
  return invoke<string[]>("running_flights");
}

/** Oturumu data/exports altina yazar ve dosya yolunu dondurur. */
export async function exportSessionFile(sessionId: string, format: "md" | "json"): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Disari aktarma masaustu (Tauri) uygulamasinda aktif.");
  }
  return invoke<string>("export_session_file", { sessionId, format });
}

export async function onFlightEvent(cb: (ev: EventRecord) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<EventRecord>("flight-event", (e) => cb(e.payload));
}

export async function onFlightFinished(cb: (f: FlightFinished) => void): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<FlightFinished>("flight-finished", (e) => cb(e.payload));
}

export async function rollbackSingleFile(
  changeId: number,
  force = false
): Promise<FileChangeRecord> {
  if (!isTauriRuntime()) {
    throw new Error("Geri alma islemi masaustu (Tauri) uygulamasinda aktif.");
  }
  return invoke<FileChangeRecord>("rollback_single_file", { changeId, force });
}

export async function rollbackEntireSession(
  sessionId: string,
  force = false
): Promise<number> {
  if (!isTauriRuntime()) {
    throw new Error("Geri alma islemi masaustu (Tauri) uygulamasinda aktif.");
  }
  return invoke<number>("rollback_entire_session", { sessionId, force });
}

export async function deleteSession(sessionId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("delete_session", { sessionId });
}

export async function toggleExpandWindow(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("toggle_expand_window");
}

export async function togglePinWindow(): Promise<boolean> {
  if (!isTauriRuntime()) return false;
  return invoke<boolean>("toggle_pin_window");
}

export async function hideWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("hide_window");
}

export async function quitApp(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("quit_app");
}

const SETTINGS_KEY = "agentflight_settings";

export async function getSettings(): Promise<AppSettings> {
  if (isTauriRuntime()) {
    try {
      return await invoke<AppSettings>("get_settings");
    } catch {
      // fall through
    }
  }
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    if (raw) return { ...DEFAULT_SETTINGS, ...(JSON.parse(raw) as Partial<AppSettings>) };
  } catch {
    // ignore
  }
  return DEFAULT_SETTINGS;
}

export async function saveSettings(settings: AppSettings): Promise<void> {
  try {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
  } catch {
    // ignore
  }
  if (isTauriRuntime()) {
    await invoke<void>("save_settings", { settings });
  }
}

export interface ActiveAgentInfo {
  pid: number;
  profile: string;
  cwd: string;
  session_id: string;
  started_at: string;
  child_count: number;
  alert_count: number;
}

export interface WatcherStatus {
  masking_error?: string | null;
  enabled: boolean;
  active_agents: ActiveAgentInfo[];
  last_scan_at: string | null;
}

export async function getWatcherStatus(): Promise<WatcherStatus> {
  if (!isTauriRuntime()) {
    return { enabled: false, active_agents: [], last_scan_at: null };
  }
  return invoke<WatcherStatus>("get_watcher_status");
}

export async function setWatcherEnabled(enabled: boolean): Promise<WatcherStatus> {
  if (!isTauriRuntime()) {
    return { enabled, active_agents: [], last_scan_at: null };
  }
  return invoke<WatcherStatus>("set_watcher_enabled", { enabled });
}

export interface ChainVerification {
  valid: boolean;
  checked_count: number;
  broken_at_seq: number | null;
}

export async function killAndRollback(sessionId: string, force = false): Promise<number> {
  if (!isTauriRuntime()) return 0;
  return invoke<number>("kill_and_rollback", { sessionId, force });
}

export async function verifySessionIntegrity(sessionId: string): Promise<ChainVerification> {
  if (!isTauriRuntime()) {
    return { valid: true, checked_count: 0, broken_at_seq: null };
  }
  return invoke<ChainVerification>("verify_session_integrity", { sessionId });
}

export async function previewRollback(sessionId: string, force: boolean, changeId?: number): Promise<string[]> {
  return isTauriRuntime() ? invoke("preview_rollback", { sessionId, changeId, force }) : ["OK  Demo"];
}
