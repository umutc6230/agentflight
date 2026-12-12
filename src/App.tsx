import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Activity,
  AlertOctagon,
  ArrowLeft,
  Ban,
  CheckCircle2,
  Clock,
  Download,
  FileCode2,
  FileDiff,
  FolderOpen,
  Info,
  Maximize2,
  Minimize2,
  Pin,
  Play,
  Power,
  RefreshCw,
  RotateCcw,
  Search,
  Settings,
  ShieldAlert,
  Square,
  ShieldCheck,
  Terminal,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import {
  deleteSession,
  exportSessionFile,
  getDbPath,
  getFileDiff,
  getSessionDetail,
  getSettings,
  getWatcherStatus,
  hideWindow,
  killAndRollback,
  listProfiles,
  listSessions,
  onFlightEvent,
  onFlightFinished,
  quitApp,
  rollbackEntireSession,
  rollbackSingleFile,
  getEventPage,
  runningFlights,
  saveSettings,
  setWatcherEnabled,
  startFlight,
  stopFlight,
  toggleExpandWindow,
  togglePinWindow,
  verifySessionIntegrity,
  type ChainVerification,
  type WatcherStatus,
} from "./api";
import {
  AboutModal,
  ConfirmModal,
  ConfirmRollbackModal,
  NewFlightModal,
  SettingsModal,
} from "./components/Modals";
import {
  DEFAULT_SETTINGS,
  getDict,
  resolveLanguage,
  resolveTheme,
  type AppSettings,
  type ResolvedLanguage,
} from "./i18n";
import type {
  AgentProfile,
  DiffLine,
  FileChangeRecord,
  SessionDetail,
  SessionSummary,
} from "./types";

type ActiveTab = "logs" | "diff" | "errors";

interface Toast {
  id: number;
  kind: "success" | "error" | "info";
  message: string;
}

function formatTime(iso: string, lang: ResolvedLanguage): string {
  try {
    const d = new Date(iso);
    return d.toLocaleTimeString(lang === "tr" ? "tr-TR" : "en-US", {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    });
  } catch {
    return iso;
  }
}

function profileBadgeStyle(profile: string): string {
  switch (profile) {
    case "claude":
      return "bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30";
    case "codex":
      return "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 border-emerald-500/30";
    case "opencode":
      return "bg-indigo-500/15 text-indigo-700 dark:text-indigo-300 border-indigo-500/30";
    default:
      return "bg-slate-200 dark:bg-slate-700/40 text-slate-700 dark:text-slate-300 border-slate-300 dark:border-slate-600/40";
  }
}

function StatusIcon({ status, label }: { status: string; label: string }) {
  switch (status) {
    case "completed":
      return <CheckCircle2 aria-label={label} className="h-3.5 w-3.5 text-emerald-500 dark:text-emerald-400" />;
    case "failed":
      return <XCircle aria-label={label} className="h-3.5 w-3.5 text-rose-500 dark:text-rose-400" />;
    case "interrupted":
      return <Square aria-label={label} className="h-3 w-3 text-amber-500 dark:text-amber-400" />;
    case "aborted":
      return <Ban aria-label={label} className="h-3.5 w-3.5 text-slate-400" />;
    case "incomplete":
      return <AlertOctagon aria-label={label} className="h-3.5 w-3.5 text-amber-500 dark:text-amber-400" />;
    case "killed":
      return <Power aria-label={label} className="h-3.5 w-3.5 text-rose-500 dark:text-rose-400" />;
    default:
      return <Activity aria-label={label} className="h-3.5 w-3.5 animate-pulse text-sky-500 dark:text-sky-400" />;
  }
}

function statusText(t: ReturnType<typeof getDict>, status: string): string {
  const labels: Record<string, string> = {
    running: t.statusRunning,
    completed: t.statusCompleted,
    failed: t.statusFailed,
    interrupted: t.statusInterrupted,
    aborted: t.statusAborted,
    incomplete: t.statusIncomplete,
    killed: t.statusKilled,
  };
  return labels[status] ?? status;
}

function renderMaskedContent(text: string): React.ReactNode {
  const parts = text.split(/(\[MASKED:[A-Z0-9_]+\])/g);
  return parts.map((part, idx) =>
    part.startsWith("[MASKED:") && part.endsWith("]") ? (
      <span
        key={idx}
        className="mx-0.5 inline-flex items-center rounded bg-amber-500/20 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-amber-800 dark:text-amber-300 border border-amber-500/30"
      >
        {part}
      </span>
    ) : (
      <React.Fragment key={idx}>{part}</React.Fragment>
    )
  );
}

export default function App() {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [systemDark, setSystemDark] = useState(() => resolveTheme("system") === "dark");

  const resolvedTheme: "dark" | "light" =
    settings.theme === "system" ? (systemDark ? "dark" : "light") : settings.theme;
  const resolvedLang: ResolvedLanguage = resolveLanguage(settings.language);
  const t = getDict(resolvedLang);
  const statusLabel = (status: string) => statusText(t, status);
  // Bir kez kurulan olay dinleyicileri guncel dili buradan okur
  const tRef = useRef(t);
  tRef.current = t;

  const [profiles, setProfiles] = useState<AgentProfile[]>([]);
  const [sessions, setSessions] = useState<SessionSummary[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detail, setDetail] = useState<SessionDetail | null>(null);
  const [selectedFile, setSelectedFile] = useState<FileChangeRecord | null>(null);
  const [diffLines, setDiffLines] = useState<DiffLine[]>([]);
  const [activeTab, setActiveTab] = useState<ActiveTab>("logs");
  const [searchQuery, setSearchQuery] = useState("");
  const [onlyErrors, setOnlyErrors] = useState(false);
  const [dbPath, setDbPath] = useState("");
  const [watcherStatus, setWatcherStatus] = useState<WatcherStatus>({
    enabled: true,
    active_agents: [],
    last_scan_at: null,
  });
  const [integrity, setIntegrity] = useState<ChainVerification | null>(null);

  const [isExpanded, setIsExpanded] = useState(false);
  const [isPinned, setIsPinned] = useState(false);
  const [compactView, setCompactView] = useState<"list" | "detail">("list");
  const [windowWidth, setWindowWidth] = useState(
    typeof window !== "undefined" ? window.innerWidth : 420
  );

  const [loading, setLoading] = useState(false);
  const [busyAction, setBusyAction] = useState(false);
  const [newFlightOpen, setNewFlightOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [rollbackTarget, setRollbackTarget] = useState<
    | { mode: "file"; change: FileChangeRecord }
    | { mode: "session"; sessionId: string }
    | null
  >(null);
  const [toast, setToast] = useState<Toast | null>(null);
  const [running, setRunning] = useState<Set<string>>(new Set());
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null);
  const [killTarget, setKillTarget] = useState<string | null>(null);

  // Olay dinleyicileri bir kez kurulur; guncel secimi ref'ten okurlar
  const selectedIdRef = useRef<string | null>(null);
  selectedIdRef.current = selectedId;
  const logEndRef = useRef<HTMLDivElement | null>(null);

  const isCompactLayout = !isExpanded && windowWidth < 720;

  // Sistem temasini canli dinle
  useEffect(() => {
    if (typeof window === "undefined" || !window.matchMedia) return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = (e: MediaQueryListEvent) => setSystemDark(e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // HTML sinifina .dark uygula
  useEffect(() => {
    const root = document.documentElement;
    if (resolvedTheme === "dark") {
      root.classList.add("dark");
    } else {
      root.classList.remove("dark");
    }
    root.lang = resolvedLang;
  }, [resolvedTheme, resolvedLang]);

  // Ayarlari yukle
  useEffect(() => {
    getSettings()
      .then((s) => {
        setSettings(s);
        setIsExpanded(!!s.expanded);
        setIsPinned(!!s.pinned);
      })
      .catch(() => {});
  }, []);

  useEffect(() => {
    const onResize = () => setWindowWidth(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const showToast = useCallback((kind: Toast["kind"], message: string) => {
    const id = Date.now();
    setToast({ id, kind, message });
    setTimeout(() => {
      setToast((prev) => (prev?.id === id ? null : prev));
    }, 4500);
  }, []);

  const handleSettingsChange = async (next: AppSettings) => {
    const prev = settings;
    setSettings(next);
    try {
      await saveSettings(next);
    } catch (err) {
      setSettings(prev);
      showToast("error", `${t.settingsSaveError}: ${String(err)}`);
    }
  };

  const refreshSessions = useCallback(
    async (keepSelection = true) => {
      setLoading(true);
      try {
        const [profs, list, path] = await Promise.all([
          listProfiles(),
          listSessions(50),
          getDbPath(),
        ]);
        setProfiles(profs);
        setSessions(list);
        setDbPath(path);

        if (list.length > 0) {
          if (!keepSelection || !selectedIdRef.current || !list.some((s) => s.session.id === selectedIdRef.current)) {
            setSelectedId(list[0].session.id);
          }
        } else {
          setSelectedId(null);
          setDetail(null);
        }
      } catch (err) {
        showToast("error", String(err));
      } finally {
        setLoading(false);
      }
    },
    [selectedId, showToast]
  );

  useEffect(() => {
    refreshSessions(false);
    getWatcherStatus().then(setWatcherStatus).catch(() => {});
    const timer = window.setInterval(() => {
      getWatcherStatus()
        .then((st) => {
          setWatcherStatus(st);
          if (st.enabled) {
            refreshSessions(true);
          }
        })
        .catch(() => {});
    }, 5000);
    return () => window.clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (watcherStatus.masking_error) showToast("error",
      (resolvedLang === "tr" ? "Auto-Watch yeni kayıtları durdurdu. " : "Auto-Watch paused new recordings. ") + watcherStatus.masking_error);
  }, [watcherStatus.masking_error, showToast, resolvedLang]);

  const detailRequest = useRef(0);

  const loadDetail = useCallback(
    async (sessionId: string) => {
      try {
        const request = ++detailRequest.current;
        const d = await getSessionDetail(sessionId);
        if (request !== detailRequest.current || selectedIdRef.current !== sessionId) return;
        setDetail(d);
        if (d.file_changes.length > 0) {
          // Yenilemede kullanicinin sectigi dosya korunur
          setSelectedFile(
            (prev) => d.file_changes.find((f) => f.id === prev?.id) ?? d.file_changes[0]
          );
        } else {
          setSelectedFile(null);
          setDiffLines([]);
        }
      } catch (err) {
        showToast("error", String(err));
      }
    },
    [showToast]
  );

  useEffect(() => {
    if (selectedId) {

      loadDetail(selectedId);
    }
  }, [selectedId, loadDetail]);

  // Canli ucus olaylari: secili oturuma aninda eklenir
  useEffect(() => {
    runningFlights().then((ids) => setRunning(new Set(ids)));
    let pending: SessionDetail["events"] = [];
    const offEvent = onFlightEvent(ev => {
      if (ev.session_id === selectedIdRef.current) pending.push(ev);
    });
    const flush = setInterval(() => {
      if (!pending.length) return;
      const batch = pending;
      pending = [];
      setDetail(prev => {
        if (!prev) return prev;
        const seen = new Set(prev.events.map(ev => ev.id));
        const added = batch.filter(ev => ev.session_id === prev.summary.session.id && !seen.has(ev.id));
        return added.length ? {
          ...prev,
          summary: {
            ...prev.summary,
            event_count: prev.summary.event_count + added.length,
            error_count: prev.summary.error_count + added.filter(e => e.is_error).length,
          },
          events: [...prev.events, ...added].sort((a, b) => a.seq - b.seq || a.id - b.id).slice(-301),
        } : prev;
      });
    }, 120);
    const offFinished = onFlightFinished((f) => {
      setRunning((prev) => {
        const next = new Set(prev);
        next.delete(f.session_id);
        return next;
      });
      const tt = tRef.current;
      if (f.error) {
        showToast("error", `${tt.flightError}: ${f.error}`);
      } else if (f.result) {
        const r = f.result;
        showToast(
          r.status === "completed" ? "success" : "info",
          `${tt.flightDonePrefix} (${statusText(tt, r.status)}). ${r.file_change_count} ${tt.fileChangesWord}, ${r.masked_secret_count} ${tt.secretsMaskedWord}.`
        );
      }
      refreshSessions(true);
      if (selectedIdRef.current === f.session_id) loadDetail(f.session_id);
    });
    return () => {
      clearInterval(flush);
      offEvent.then((off) => off());
      offFinished.then((off) => off());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Zincir yalniz biten ucusta bir kez dogrulanir; canli ucusta her olayda bastan hash'lenmez
  const integrityStatus = detail?.summary.session.id === selectedId ? detail?.summary.session.status : undefined;
  useEffect(() => {
    setIntegrity(null);
    if (!selectedId || !integrityStatus || integrityStatus === "running") return;
    let stale = false;
    verifySessionIntegrity(selectedId)
      .then((v) => !stale && setIntegrity(v))
      .catch(() => {});
    return () => {
      stale = true;
    };
  }, [selectedId, integrityStatus]);

  // CLI'dan baslatilan ve hala calisan oturumlar icin hafif yoklama
  const hasExternalRunning = sessions.some(
    (s) => s.session.status === "running" && !running.has(s.session.id)
  );
  useEffect(() => {
    if (!hasExternalRunning) return;
    const timer = setInterval(() => {
      refreshSessions(true);
      const sel = selectedIdRef.current;
      if (sel && sessions.some((s) => s.session.id === sel && s.session.status === "running")) {
        loadDetail(sel);
      }
    }, 4000);
    return () => clearInterval(timer);
  }, [hasExternalRunning, sessions, refreshSessions, loadDetail]);

  const selectedIsRunning =
    !!detail &&
    (running.has(detail.summary.session.id) || detail.summary.session.status === "running");
  const selectedStatus = selectedIsRunning ? "running" : detail?.summary.session.status ?? "";

  useEffect(() => {
    if (!selectedFile || selectedFile.is_binary) {
      setDiffLines([]);
      return;
    }
    let active = true;
    setDiffLines([]);
    getFileDiff(selectedFile.id)
      .then(lines => { if (active) setDiffLines(lines); })
      .catch(err => { if (active) showToast("error", String(err)); });
    return () => { active = false; };
  }, [selectedFile]);

  const query = activeTab === "logs" ? searchQuery.trim() : "";
  const errors = activeTab === "errors" || (activeTab === "logs" && onlyErrors);
  const pageKey = JSON.stringify([selectedId, query, errors]);
  type Cursor = [number, number];
  const [history, setHistory] = useState<Cursor[]>([]);
  const [page, setPage] = useState<SessionDetail["events"] | null>(null);
  const cursor = history[history.length - 1] ?? null;
  const remote = !!(cursor || query || errors);
  const latest = detail?.events[detail.events.length - 1]?.id;
  useEffect(() => { setHistory([]); }, [pageKey]);
  useEffect(() => {
    setPage(null);
    if (!selectedId || !remote) return;
    let active = true;
    let pending = false;
    const fetchPage = async () => {
      if (pending) return;
      pending = true;
      try {
        const rows = await getEventPage(selectedId, cursor, query, errors);
        if (active) setPage(rows);
      } catch (err) {
        if (active) showToast("error", String(err));
      } finally { pending = false; }
    };
    const debounce = window.setTimeout(fetchPage, query ? 180 : 0);
    const poll = selectedIsRunning && !cursor ? window.setInterval(fetchPage, 1500) : undefined;
    return () => {
      active = false;
      window.clearTimeout(debounce);
      window.clearInterval(poll);
    };
  }, [selectedId, cursor, query, errors, remote, selectedIsRunning, showToast, integrityStatus, detail?.summary.session.ended_at]);
  const rows = remote ? page : detail?.events;
  const filteredEvents = rows?.slice(-300) ?? [];
  const errorEvents = filteredEvents.filter(e => e.is_error);
  const pagination = (
    <div className="flex gap-3 text-xs text-sky-700 dark:text-sky-300">
      {rows && rows.length > 300 && <button onClick={() => {
        const first = filteredEvents[0];
        setHistory(h => [...h, [first.seq, first.id]]);
      }}>{t.showEarlier}</button>}
      {cursor && <button onClick={() => setHistory(h => h.slice(0, -1))}>
        {resolvedLang === "tr" ? "Daha yeni kayıtlar" : "Newer entries"}
      </button>}
      {remote && !page && <span role="status">…</span>}
    </div>
  );
  useEffect(() => {
    if (selectedIsRunning && !remote) logEndRef.current?.scrollIntoView({ block: "end" });
  }, [latest, selectedIsRunning, remote]);

  const handleToggleExpand = async () => {
    const next = await toggleExpandWindow();
    setIsExpanded(next);
  };

  const handleTogglePin = async () => {
    const next = await togglePinWindow();
    setIsPinned(next);
    showToast("info", next ? t.pinnedToast : t.unpinnedToast);
  };

  const handleSelectSession = (sessionId: string) => {
    setSelectedId(sessionId);
    if (isCompactLayout) {
      setCompactView("detail");
    }
  };

  const handleStartFlight = async (profile: string, command: string, cwd: string) => {
    setBusyAction(true);
    try {
      const sessionId = await startFlight(profile, command, cwd);
      setRunning((prev) => new Set(prev).add(sessionId));
      setNewFlightOpen(false);
      showToast("info", t.flightStarted);
      await refreshSessions(true);
      setActiveTab("logs");
      setSelectedId(sessionId);
      if (isCompactLayout) {
        setCompactView("detail");
      }
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyAction(false);
    }
  };

  const handleStopFlight = async (sessionId: string) => {
    try {
      const stopped = await stopFlight(sessionId);
      showToast("info", stopped ? t.stopSent : t.stopNotOwned);
    } catch (err) {
      showToast("error", String(err));
    }
  };

  const handleExport = async (sessionId: string, format: "md" | "json") => {
    try {
      const path = await exportSessionFile(sessionId, format);
      showToast("success", `${t.exportedTo}: ${path}`);
    } catch (err) {
      showToast("error", String(err));
    }
  };

  const handleConfirmRollback = async (force: boolean) => {
    if (!rollbackTarget) return;
    setBusyAction(true);
    try {
      if (rollbackTarget.mode === "file") {
        await rollbackSingleFile(rollbackTarget.change.id, force);
        showToast("success", `${t.fileRolledBackToast}: ${rollbackTarget.change.rel_path}`);
      } else {
        const count = await rollbackEntireSession(rollbackTarget.sessionId, force);
        showToast("success", `${count} ${t.sessionRolledBackToast}`);
      }
      setRollbackTarget(null);
      if (selectedId) {
        await loadDetail(selectedId);
      }
      await refreshSessions(true);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyAction(false);
    }
  };

  const handleDeleteSession = async (sessionId: string) => {
    setBusyAction(true);
    try {
      await deleteSession(sessionId);
      showToast("info", t.sessionDeleted);
      setDeleteTarget(null);
      await refreshSessions(false);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyAction(false);
    }
  };

  const handleKill = async (sessionId: string) => {
    setBusyAction(true);
    try {
      const rolled = await killAndRollback(sessionId, false);
      showToast("info", `${t.killDone}: ${rolled}`);
      setWatcherStatus(await getWatcherStatus());
      await refreshSessions(true);
      await loadDetail(sessionId);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setKillTarget(null);
      setBusyAction(false);
    }
  };

  const showListPane = !isCompactLayout || compactView === "list";
  const showDetailPane = !isCompactLayout || compactView === "detail";

  return (
    <div className="flex h-screen flex-col overflow-hidden rounded-xl border border-slate-300 dark:border-slate-700/80 bg-slate-50 dark:bg-[#090d14] text-slate-900 dark:text-slate-100 shadow-2xl">
      {/* Ust Bar (Suruklenebilir) */}
      <header
        data-tauri-drag-region
        className="flex h-12 shrink-0 select-none items-center justify-between border-b border-slate-200 dark:border-slate-800/90 bg-white dark:bg-[#0c111b] px-3"
      >
        <div data-tauri-drag-region className="flex items-center gap-2 min-w-0">
          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-gradient-to-br from-amber-400 to-orange-600 text-slate-950 shadow-md shadow-amber-500/20">
            <Activity className="h-4 w-4 stroke-[2.5]" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-1.5">
              <h1 className="text-xs font-bold tracking-tight text-slate-900 dark:text-slate-100">
                AgentFlight
              </h1>
              <span className="rounded border border-amber-500/30 bg-amber-500/10 px-1 py-0.5 text-[9px] font-semibold uppercase tracking-wider text-amber-700 dark:text-amber-300">
                {t.badgeBlackBox}
              </span>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-0.5">
          <button
            onClick={() => setNewFlightOpen(true)}
            title={t.newFlight}
            className="inline-flex items-center gap-1 rounded-lg bg-amber-500 px-2 py-1 text-[11px] font-semibold text-slate-950 hover:bg-amber-400"
          >
            <Play className="h-3 w-3" />
            {!isCompactLayout && <span>{t.newFlight}</span>}
          </button>
          <button
            onClick={() => refreshSessions(true)}
            disabled={loading}
            title={t.refresh}
            className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
          <button
            onClick={handleTogglePin}
            title={isPinned ? t.unpin : t.pin}
            className={`rounded-lg p-1.5 transition ${
              isPinned
                ? "bg-amber-500/15 text-amber-600 dark:text-amber-300"
                : "text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
            }`}
          >
            <Pin className="h-3.5 w-3.5" />
          </button>
          <button
            onClick={handleToggleExpand}
            title={isExpanded ? t.compact : t.expand}
            className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
          >
            {isExpanded ? <Minimize2 className="h-3.5 w-3.5" /> : <Maximize2 className="h-3.5 w-3.5" />}
          </button>
          <button
            onClick={() => setSettingsOpen(true)}
            title={t.settings}
            className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
          >
            <Settings className="h-3.5 w-3.5" />
          </button>
          <button
            onClick={() => setAboutOpen(true)}
            title={t.about}
            className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
          >
            <Info className="h-3.5 w-3.5" />
          </button>
          <button
            onClick={() => hideWindow()}
            title={t.hideToTray}
            className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-rose-600 dark:hover:text-rose-300"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </header>

      {/* Ana Govde */}
      <div className="flex min-h-0 flex-1">
        {/* Sol Panel: Oturum Listesi */}
        {showListPane && (
          <aside
            className={`flex flex-col bg-slate-100/70 dark:bg-[#0b1019] ${
              isCompactLayout ? "w-full" : "w-80 shrink-0 border-r border-slate-200 dark:border-slate-800/90"
            }`}
          >
            <div className="flex items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800/80 px-3 py-2">
              <span className="text-[10px] font-semibold uppercase tracking-wider text-slate-500 dark:text-slate-400">
                {t.flightsCount} ({sessions.length})
              </span>
              <button
                onClick={async () => {
                  const next = await setWatcherEnabled(!watcherStatus.enabled);
                  setWatcherStatus(next);
                  showToast("info", next.enabled ? t.autoWatchOn : t.autoWatchOff);
                }}
                title={watcherStatus.masking_error ?? t.autoWatchHint}
                aria-pressed={watcherStatus.enabled}
                className={`inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10px] font-medium transition ${
                  watcherStatus.enabled
                    ? watcherStatus.active_agents.length > 0
                      ? "border-amber-500/40 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                      : "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400"
                    : "border-slate-300 dark:border-slate-700 bg-slate-200/60 dark:bg-slate-800/60 text-slate-500 dark:text-slate-400"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    watcherStatus.enabled
                      ? watcherStatus.active_agents.length > 0
                        ? "animate-pulse bg-amber-500"
                        : "bg-emerald-500"
                      : "bg-slate-400"
                  }`}
                />
                {watcherStatus.masking_error ? (resolvedLang === "tr" ? "Kural hatası" : "Rule error") : watcherStatus.enabled
                  ? watcherStatus.active_agents.length > 0
                    ? `Auto: ${watcherStatus.active_agents.length} ${t.autoActive}`
                    : `Auto-Watch`
                  : `Auto: ${t.autoOff}`}
              </button>
            </div>

            <div className="flex-1 overflow-y-auto p-2 space-y-1.5">
              {sessions.length === 0 ? (
                <div className="rounded-xl border border-dashed border-slate-300 dark:border-slate-800 p-5 text-center text-xs text-slate-500 dark:text-slate-400">
                  <Terminal className="mx-auto mb-2 h-6 w-6 text-slate-400 dark:text-slate-600" />
                  {t.noFlightsLine1}
                  <br />
                  {t.noFlightsLine2}
                </div>
              ) : (
                sessions.map((item) => {
                  const s = item.session;
                  const active = s.id === selectedId;
                  return (
                    <div
                      key={s.id}
                      onClick={() => handleSelectSession(s.id)}
                      className={`group cursor-pointer rounded-xl border p-2.5 transition ${
                        active
                          ? "border-amber-500/60 bg-amber-500/10"
                          : "border-slate-200 dark:border-slate-800/80 bg-white dark:bg-slate-900/40 hover:border-slate-300 dark:hover:border-slate-700"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span
                          className={`rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${profileBadgeStyle(
                            s.agent_profile
                          )}`}
                        >
                          {s.agent_profile}
                        </span>
                        <div className="flex items-center gap-1.5 text-[10px] text-slate-500 dark:text-slate-400">
                          <Clock className="h-3 w-3" />
                          {formatTime(s.started_at, resolvedLang)}
                          <span title={statusLabel(s.status)}>
                            <StatusIcon
                              status={running.has(s.id) ? "running" : s.status}
                              label={statusLabel(running.has(s.id) ? "running" : s.status)}
                            />
                          </span>
                        </div>
                      </div>

                      <p className="mt-1.5 line-clamp-2 font-mono text-[11px] text-slate-800 dark:text-slate-200">
                        {s.command}
                      </p>

                      <div className="mt-2 flex items-center justify-between text-[10px] text-slate-500 dark:text-slate-400">
                        <div className="flex items-center gap-2.5">
                          <span className="inline-flex items-center gap-1">
                            <FileDiff className="h-3 w-3 text-sky-600 dark:text-sky-400" />
                            {item.file_change_count}
                          </span>
                          <span
                            className={`inline-flex items-center gap-1 ${
                              item.error_count > 0 ? "text-rose-600 dark:text-rose-400 font-medium" : ""
                            }`}
                          >
                            <AlertOctagon className="h-3 w-3" />
                            {item.error_count}
                          </span>
                          {s.masked_secret_count > 0 && (
                            <span className="inline-flex items-center gap-1 text-amber-700 dark:text-amber-300">
                              <ShieldAlert className="h-3 w-3" />
                              {s.masked_secret_count}
                            </span>
                          )}
                        </div>
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            setDeleteTarget(s.id);
                          }}
                          disabled={running.has(s.id)}
                          title={t.deleteRecord}
                          aria-label={t.deleteRecord}
                          className="opacity-0 group-hover:opacity-100 focus:opacity-100 rounded p-1 text-slate-400 hover:bg-slate-200 dark:hover:bg-slate-800 hover:text-rose-600 dark:hover:text-rose-400 transition disabled:hidden"
                        >
                          <Trash2 className="h-3 w-3" />
                        </button>
                      </div>
                    </div>
                  );
                })
              )}
            </div>
          </aside>
        )}

        {/* Sag Panel: Oturum Detayi */}
        {showDetailPane && (
          <main className="flex min-w-0 flex-1 flex-col bg-slate-50 dark:bg-[#090d14]">
            {!detail ? (
              <div className="flex flex-1 flex-col items-center justify-center p-6 text-center text-slate-500 dark:text-slate-400">
                <Activity className="mb-3 h-9 w-9 text-slate-300 dark:text-slate-700" />
                <p className="text-xs font-medium">{t.selectFlight}</p>
              </div>
            ) : (
              <>
                <div className="border-b border-slate-200 dark:border-slate-800/90 bg-white dark:bg-[#0c111b]/80 px-3.5 py-2.5">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 min-w-0">
                      {isCompactLayout && (
                        <button
                          onClick={() => setCompactView("list")}
                          className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-100 dark:bg-slate-900 px-2 py-1 text-[11px] text-slate-700 dark:text-slate-300"
                        >
                          <ArrowLeft className="h-3 w-3" />
                          {t.backToFlights}
                        </button>
                      )}
                      <span
                        className={`rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${profileBadgeStyle(
                          detail.summary.session.agent_profile
                        )}`}
                      >
                        {detail.summary.session.agent_profile}
                      </span>
                      <span className="font-mono text-[11px] text-slate-500 dark:text-slate-400">
                        #{detail.summary.session.id.slice(0, 8)}
                      </span>
                      {integrity && integrity.checked_count > 0 && (
                        <span
                          title={
                            integrity.valid
                              ? `${t.chainOkTitle} (${integrity.checked_count})`
                              : `${t.chainBrokenTitle} (seq #${integrity.broken_at_seq})`
                          }
                          className={`inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[9px] font-semibold ${
                            integrity.valid
                              ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                              : "border-rose-500/40 bg-rose-500/15 text-rose-700 dark:text-rose-300"
                          }`}
                        >
                          <ShieldCheck className="h-3 w-3" />
                          {integrity.valid ? t.chainOk : t.chainBroken}
                        </span>
                      )}
                      {watcherStatus.active_agents.some(
                        (a) => a.session_id === detail.summary.session.id
                      ) && (
                        <button
                          onClick={() => setKillTarget(detail.summary.session.id)}
                          className="inline-flex items-center gap-1 rounded-lg bg-rose-600 px-2 py-0.5 text-[10px] font-semibold text-white hover:bg-rose-500"
                        >
                          <Ban className="h-3 w-3" />
                          {t.killButton}
                        </button>
                      )}
                    </div>

                    <div className="flex items-center gap-1.5">
                    {selectedIsRunning ? (
                      <button
                        onClick={() => handleStopFlight(detail.summary.session.id)}
                        className="inline-flex items-center gap-1 rounded-lg border border-amber-500/40 bg-amber-500/10 px-2.5 py-1 text-[11px] font-medium text-amber-700 dark:text-amber-300 hover:bg-amber-500/20"
                      >
                        <Square className="h-3 w-3" />
                        {t.stop}
                      </button>
                    ) : (
                      <>
                        <button
                          onClick={() => handleExport(detail.summary.session.id, "md")}
                          title={t.exportMd}
                          className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-2 py-1 text-[11px] text-slate-700 dark:text-slate-300 hover:border-slate-400 dark:hover:border-slate-600"
                        >
                          <Download className="h-3 w-3" />
                          MD
                        </button>
                        <button
                          onClick={() => handleExport(detail.summary.session.id, "json")}
                          title={t.exportJson}
                          className="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-2 py-1 text-[11px] text-slate-700 dark:text-slate-300 hover:border-slate-400 dark:hover:border-slate-600"
                        >
                          <Download className="h-3 w-3" />
                          JSON
                        </button>
                      </>
                    )}
                    {!selectedIsRunning && detail.file_changes.some((f) => !f.rolled_back) && (
                      <button
                        onClick={() =>
                          setRollbackTarget({
                            mode: "session",
                            sessionId: detail.summary.session.id,
                          })
                        }
                        className="inline-flex items-center gap-1 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1 text-[11px] font-medium text-rose-700 dark:text-rose-300 hover:bg-rose-500/20"
                      >
                        <RotateCcw className="h-3 w-3" />
                        {isCompactLayout ? t.rollback : t.rollbackAll}
                      </button>
                    )}
                    </div>
                  </div>

                  <div className="mt-1.5 flex items-center gap-2 text-[10px] text-slate-500 dark:text-slate-400">
                    <StatusIcon status={selectedStatus} label={statusLabel(selectedStatus)} />
                    <span>
                      {statusLabel(selectedStatus)}
                      {detail.summary.session.exit_code !== null && !selectedIsRunning
                        ? ` - ${t.exitCode} ${detail.summary.session.exit_code}`
                        : ""}
                    </span>
                  </div>

                  <div className="mt-1 truncate font-mono text-[11px] text-slate-900 dark:text-slate-100">
                    $ {detail.summary.session.command}
                  </div>
                  {!isCompactLayout && (
                    <div className="mt-1 flex items-center gap-1 truncate text-[11px] text-slate-500 dark:text-slate-400">
                      <FolderOpen className="h-3 w-3 shrink-0" />
                      {detail.summary.session.cwd}
                    </div>
                  )}

                  {/* Sekmeler */}
                  <div className="mt-2.5 flex items-center gap-1">
                    <button
                      onClick={() => setActiveTab("logs")}
                      className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium transition ${
                        activeTab === "logs"
                          ? "bg-slate-200 dark:bg-slate-800 text-amber-800 dark:text-amber-300"
                          : "text-slate-600 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-900"
                      }`}
                    >
                      <Terminal className="h-3 w-3" />
                      {t.tabLogs} ({detail.summary.event_count})
                    </button>
                    <button
                      onClick={() => setActiveTab("diff")}
                      className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium transition ${
                        activeTab === "diff"
                          ? "bg-slate-200 dark:bg-slate-800 text-amber-800 dark:text-amber-300"
                          : "text-slate-600 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-900"
                      }`}
                    >
                      <FileDiff className="h-3 w-3" />
                      {t.tabDiff} ({detail.file_changes.length})
                    </button>
                    <button
                      onClick={() => setActiveTab("errors")}
                      className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 text-[11px] font-medium transition ${
                        activeTab === "errors"
                          ? "bg-slate-200 dark:bg-slate-800 text-rose-700 dark:text-rose-300"
                          : "text-slate-600 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-900"
                      }`}
                    >
                      <AlertOctagon className="h-3 w-3" />
                      {t.tabErrors} ({detail.summary.error_count})
                    </button>
                  </div>
                </div>

                {/* Sekme Icerigi */}
                <div className="min-h-0 flex-1 overflow-hidden">
                  {activeTab === "logs" && (
                    <div className="flex h-full flex-col">
                      <div className="flex items-center gap-2 border-b border-slate-200 dark:border-slate-800/70 px-3 py-2">
                        <div className="relative flex-1">
                          <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-400" />
                          <input
                            type="text"
                            value={searchQuery}
                            onChange={(e) => setSearchQuery(e.target.value)}
                            placeholder={t.searchLogs}
                            className="w-full rounded-lg border border-slate-300 dark:border-slate-800 bg-white dark:bg-slate-950/80 py-1 pl-8 pr-2.5 text-[11px] text-slate-800 dark:text-slate-200 outline-none focus:border-amber-500/60"
                          />
                        </div>
                        <label className="flex shrink-0 cursor-pointer items-center gap-1 text-[11px] text-slate-600 dark:text-slate-400">
                          <input
                            type="checkbox"
                            checked={onlyErrors}
                            onChange={(e) => setOnlyErrors(e.target.checked)}
                            className="accent-rose-500"
                          />
                          {t.onlyErrors}
                        </label>
                      </div>

                      <div className="flex-1 overflow-y-auto p-2.5 font-mono text-[11px] space-y-1">
                        {pagination}
                        {filteredEvents.map((ev) => (
                          <div
                            key={ev.id}
                            className={`flex items-start gap-2 rounded-lg px-2 py-1.5 ${
                              ev.is_error
                                ? "bg-rose-500/10 text-rose-800 dark:text-rose-200 border border-rose-500/25"
                                : ev.kind === "file_change"
                                ? "bg-sky-500/10 text-sky-800 dark:text-sky-200 border border-sky-500/25"
                                : ev.kind === "command"
                                ? "bg-amber-500/10 text-amber-900 dark:text-amber-200 border border-amber-500/25"
                                : "hover:bg-slate-200/60 dark:hover:bg-slate-900/70 text-slate-700 dark:text-slate-300"
                            }`}
                          >
                            <span className="shrink-0 text-[10px] text-slate-400 dark:text-slate-500 pt-0.5">
                              {formatTime(ev.timestamp, resolvedLang)}
                            </span>
                            <span className="min-w-0 flex-1 whitespace-pre-wrap break-words">
                              {renderMaskedContent(ev.content)}
                            </span>
                          </div>
                        ))}
                        <div ref={logEndRef} />
                      </div>
                    </div>
                  )}

                  {activeTab === "diff" && (
                    <div className={`flex h-full ${isCompactLayout ? "flex-col" : "flex-row"}`}>
                      <div
                        className={`overflow-y-auto p-2 space-y-1 ${
                          isCompactLayout
                            ? "max-h-36 shrink-0 border-b border-slate-200 dark:border-slate-800/80"
                            : "w-64 shrink-0 border-r border-slate-200 dark:border-slate-800/80"
                        }`}
                      >
                        {detail.file_changes.length === 0 ? (
                          <div className="p-3 text-center text-xs text-slate-500">
                            {t.noFileChanges}
                          </div>
                        ) : (
                          detail.file_changes.map((fc) => {
                            const active = selectedFile?.id === fc.id;
                            return (
                              <button
                                key={fc.id}
                                onClick={() => setSelectedFile(fc)}
                                className={`w-full rounded-lg border p-2 text-left transition ${
                                  active
                                    ? "border-amber-500/60 bg-amber-500/10"
                                    : "border-slate-200 dark:border-slate-800/70 bg-white dark:bg-slate-900/40 hover:border-slate-300 dark:hover:border-slate-700"
                                }`}
                              >
                                <div className="flex items-center justify-between gap-2">
                                  <span
                                    className={`rounded px-1.5 py-0.5 text-[9px] font-semibold uppercase ${
                                      fc.change_type === "created"
                                        ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                                        : fc.change_type === "deleted"
                                        ? "bg-rose-500/15 text-rose-700 dark:text-rose-300"
                                        : "bg-sky-500/15 text-sky-700 dark:text-sky-300"
                                    }`}
                                  >
                                    {fc.change_type}
                                  </span>
                                  {fc.rolled_back && (
                                    <span className="rounded bg-slate-200 dark:bg-slate-800 px-1.5 py-0.5 text-[9px] text-slate-600 dark:text-slate-400">
                                      {t.rolledBackBadge}
                                    </span>
                                  )}
                                </div>
                                <div className="mt-1 flex items-center gap-1 truncate font-mono text-[11px] text-slate-800 dark:text-slate-200">
                                  <FileCode2 className="h-3 w-3 shrink-0 text-slate-400" />
                                  <span className="truncate">{fc.rel_path}</span>
                                </div>
                              </button>
                            );
                          })
                        )}
                      </div>

                      <div className="flex min-w-0 flex-1 flex-col">
                        {!selectedFile ? (
                          <div className="flex flex-1 items-center justify-center text-xs text-slate-500">
                            {t.selectFileForDiff}
                          </div>
                        ) : (
                          <>
                            <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-800/80 px-3 py-2">
                              <span className="truncate font-mono text-[11px] text-slate-800 dark:text-slate-200">
                                {selectedFile.rel_path}
                              </span>
                              {!selectedFile.rolled_back && selectedFile.restorable && !selectedIsRunning && (
                                <button
                                  onClick={() =>
                                    setRollbackTarget({ mode: "file", change: selectedFile })
                                  }
                                  className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2 py-1 text-[10px] font-medium text-rose-700 dark:text-rose-300 hover:bg-rose-500/20"
                                >
                                  <RotateCcw className="h-3 w-3" />
                                  {t.rollback}
                                </button>
                              )}
                            </div>

                            <div className="flex-1 overflow-auto bg-white dark:bg-[#070a10] p-2.5 font-mono text-[11px]">
                              {!selectedFile.restorable && !selectedFile.rolled_back && (
                                <div className="mb-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 font-sans text-[11px] text-amber-800 dark:text-amber-200">
                                  {t.noBackupWarning}
                                </div>
                              )}
                              {selectedFile.is_binary ? (
                                <div className="p-4 text-center text-slate-500 dark:text-slate-400">
                                  {t.binaryFile} ({selectedFile.size_bytes.toLocaleString(resolvedLang === "tr" ? "tr-TR" : "en-US")} {t.bytes}); {t.noDiffShown}.
                                </div>
                              ) : (
                                diffLines.map((line, idx) => (
                                  <div
                                    key={idx}
                                    className={`flex whitespace-pre ${
                                      line.kind === "insert"
                                        ? "bg-emerald-500/15 text-emerald-900 dark:text-emerald-200"
                                        : line.kind === "delete"
                                        ? "bg-rose-500/15 text-rose-900 dark:text-rose-200"
                                        : "text-slate-600 dark:text-slate-400"
                                    }`}
                                  >
                                    <span className="w-7 shrink-0 select-none pr-1.5 text-right text-[10px] text-slate-400 dark:text-slate-600">
                                      {line.old_line ?? ""}
                                    </span>
                                    <span className="w-7 shrink-0 select-none pr-1.5 text-right text-[10px] text-slate-400 dark:text-slate-600">
                                      {line.new_line ?? ""}
                                    </span>
                                    <span className="w-4 shrink-0 select-none text-center font-bold">
                                      {line.kind === "insert"
                                        ? "+"
                                        : line.kind === "delete"
                                        ? "-"
                                        : " "}
                                    </span>
                                    <span className="flex-1">
                                      {renderMaskedContent(line.content)}
                                    </span>
                                  </div>
                                ))
                              )}
                            </div>
                          </>
                        )}
                      </div>
                    </div>
                  )}

                  {activeTab === "errors" && (
                    <div className="h-full overflow-y-auto p-3.5">
                      {pagination}
                      {page && errorEvents.length === 0 ? (
                        <div className="flex h-full flex-col items-center justify-center text-center text-slate-500 dark:text-slate-400">
                          <CheckCircle2 className="mb-2 h-7 w-7 text-emerald-500/80" />
                          <p className="text-xs font-medium text-slate-700 dark:text-slate-200">
                            {t.noErrorsFound}
                          </p>
                        </div>
                      ) : (
                        <div className="relative border-l-2 border-rose-500/30 pl-4 space-y-3">
                          {errorEvents.map((ev) => (
                            <div
                              key={ev.id}
                              className="relative rounded-xl border border-rose-500/25 bg-rose-500/5 p-2.5"
                            >
                              <span className="absolute -left-[23px] top-3.5 h-2.5 w-2.5 rounded-full border-2 border-slate-50 dark:border-[#090d14] bg-rose-500" />
                              <div className="flex items-center justify-between text-[10px] text-rose-700 dark:text-rose-300/80">
                                <span className="font-semibold uppercase">
                                  #{ev.seq} - {ev.kind}
                                </span>
                                <span>{formatTime(ev.timestamp, resolvedLang)}</span>
                              </div>
                              <pre className="mt-1.5 whitespace-pre-wrap break-words font-mono text-[11px] text-rose-900 dark:text-rose-100">
                                {renderMaskedContent(ev.content)}
                              </pre>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              </>
            )}
          </main>
        )}
      </div>

      {/* Alt Durum Cubugu */}
      <footer className="flex h-8 shrink-0 items-center justify-between border-t border-slate-200 dark:border-slate-800/90 bg-white dark:bg-[#0c111b] px-3 text-[10px] text-slate-500 dark:text-slate-400">
        <span className="truncate">{t.footerStatus}</span>
        <button
          onClick={() => quitApp()}
          className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-rose-600 dark:hover:text-rose-300"
        >
          <Power className="h-3 w-3" />
          {t.quit}
        </button>
      </footer>

      {/* Toast */}
      {toast && (
        <div
          className={`fixed bottom-10 right-3 z-50 max-w-xs rounded-xl border px-3 py-2 text-[11px] font-medium shadow-2xl ${
            toast.kind === "success"
              ? "border-emerald-500/40 bg-emerald-50 dark:bg-emerald-950/95 text-emerald-800 dark:text-emerald-200"
              : toast.kind === "error"
              ? "border-rose-500/40 bg-rose-50 dark:bg-rose-950/95 text-rose-800 dark:text-rose-200"
              : "border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900/95 text-slate-800 dark:text-slate-200"
          }`}
        >
          {toast.message}
        </div>
      )}

      {/* Modallar */}
      <NewFlightModal
        open={newFlightOpen}
        profiles={profiles}
        lang={resolvedLang}
        busy={busyAction}
        onClose={() => setNewFlightOpen(false)}
        onSubmit={handleStartFlight}
      />

      {/* Kosullu render: kapaninca state (zorla secimi) tamamen sifirlanir */}
      {rollbackTarget && (
      <ConfirmRollbackModal
        open
        lang={resolvedLang}
        title={
          rollbackTarget?.mode === "file"
            ? `${t.rollbackFileTitle}: ${rollbackTarget.change.rel_path}`
            : t.rollbackSessionTitle
        }
        description={rollbackTarget.mode === "file" ? t.rollbackFileDesc : t.rollbackSessionDesc}
        sessionId={rollbackTarget.mode === "file" ? rollbackTarget.change.session_id : rollbackTarget.sessionId}
        changeId={rollbackTarget.mode === "file" ? rollbackTarget.change.id : undefined}
        busy={busyAction}
        onClose={() => setRollbackTarget(null)}
        onConfirm={handleConfirmRollback}
      />
      )}

      <ConfirmModal
        open={killTarget !== null}
        lang={resolvedLang}
        title={t.killTitle}
        description={t.killDesc}
        confirmLabel={busyAction ? t.killing : t.killButton}
        busy={busyAction}
        onClose={() => setKillTarget(null)}
        onConfirm={() => killTarget && handleKill(killTarget)}
      />

      <ConfirmModal
        open={deleteTarget !== null}
        lang={resolvedLang}
        title={t.deleteConfirmTitle}
        description={t.deleteConfirmDesc}
        confirmLabel={busyAction ? t.deleting : t.deletePermanent}
        busy={busyAction}
        onClose={() => setDeleteTarget(null)}
        onConfirm={() => deleteTarget && handleDeleteSession(deleteTarget)}
      />

      <SettingsModal
        open={settingsOpen}
        lang={resolvedLang}
        settings={settings}
        onChange={handleSettingsChange}
        onClose={() => setSettingsOpen(false)}
      />

      <AboutModal
        open={aboutOpen}
        lang={resolvedLang}
        dbPath={dbPath}
        onClose={() => setAboutOpen(false)}
      />
    </div>
  );
}
