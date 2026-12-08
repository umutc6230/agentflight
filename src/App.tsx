import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Activity,
  AlertOctagon,
  CheckCircle2,
  Clock,
  FileCode2,
  FileDiff,
  FolderOpen,
  Info,
  Play,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Terminal,
  Trash2,
  XCircle,
} from "lucide-react";
import {
  deleteSession,
  getDbPath,
  getFileDiff,
  getSessionDetail,
  listProfiles,
  listSessions,
  rollbackEntireSession,
  rollbackSingleFile,
  startFlight,
} from "./api";
import { AboutModal, ConfirmRollbackModal, NewFlightModal } from "./components/Modals";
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

function formatTime(iso: string): string {
  try {
    const d = new Date(iso);
    return d.toLocaleTimeString("tr-TR", {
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
      return "bg-amber-500/15 text-amber-300 border-amber-500/30";
    case "codex":
      return "bg-emerald-500/15 text-emerald-300 border-emerald-500/30";
    case "opencode":
      return "bg-indigo-500/15 text-indigo-300 border-indigo-500/30";
    default:
      return "bg-slate-700/40 text-slate-300 border-slate-600/40";
  }
}

function renderMaskedContent(text: string): React.ReactNode {
  const parts = text.split(/(\[MASKED:[A-Z0-9_]+\])/g);
  return parts.map((part, idx) =>
    part.startsWith("[MASKED:") && part.endsWith("]") ? (
      <span
        key={idx}
        className="mx-0.5 inline-flex items-center rounded bg-amber-500/20 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-amber-300 border border-amber-500/30"
      >
        {part}
      </span>
    ) : (
      <React.Fragment key={idx}>{part}</React.Fragment>
    )
  );
}

export default function App() {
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

  const [loading, setLoading] = useState(false);
  const [busyAction, setBusyAction] = useState(false);
  const [newFlightOpen, setNewFlightOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [rollbackTarget, setRollbackTarget] = useState<
    | { mode: "file"; change: FileChangeRecord }
    | { mode: "session"; sessionId: string }
    | null
  >(null);
  const [toast, setToast] = useState<Toast | null>(null);

  const showToast = useCallback((kind: Toast["kind"], message: string) => {
    const id = Date.now();
    setToast({ id, kind, message });
    setTimeout(() => {
      setToast((prev) => (prev?.id === id ? null : prev));
    }, 4500);
  }, []);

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
          if (!keepSelection || !selectedId || !list.some((s) => s.session.id === selectedId)) {
            setSelectedId(list[0].session.id);
          }
        } else {
          setSelectedId(null);
          setDetail(null);
        }
      } catch (err) {
        showToast("error", `Oturumlar yuklenemedi: ${String(err)}`);
      } finally {
        setLoading(false);
      }
    },
    [selectedId, showToast]
  );

  useEffect(() => {
    refreshSessions(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const loadDetail = useCallback(
    async (sessionId: string) => {
      try {
        const d = await getSessionDetail(sessionId);
        setDetail(d);
        if (d.file_changes.length > 0) {
          setSelectedFile(d.file_changes[0]);
        } else {
          setSelectedFile(null);
          setDiffLines([]);
        }
      } catch (err) {
        showToast("error", `Oturum detayi okunamadi: ${String(err)}`);
      }
    },
    [showToast]
  );

  useEffect(() => {
    if (selectedId) {
      loadDetail(selectedId);
    }
  }, [selectedId, loadDetail]);

  useEffect(() => {
    if (!selectedFile || selectedFile.is_binary) {
      setDiffLines([]);
      return;
    }
    getFileDiff(selectedFile.id)
      .then(setDiffLines)
      .catch(() => setDiffLines([]));
  }, [selectedFile]);

  const filteredEvents = useMemo(() => {
    if (!detail) return [];
    const q = searchQuery.trim().toLowerCase();
    return detail.events.filter((ev) => {
      if (onlyErrors && !ev.is_error) return false;
      if (q && !ev.content.toLowerCase().includes(q) && !ev.kind.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
  }, [detail, searchQuery, onlyErrors]);

  const errorEvents = useMemo(() => {
    if (!detail) return [];
    return detail.events.filter((ev) => ev.is_error || ev.kind === "stderr" || ev.kind === "error");
  }, [detail]);

  const handleStartFlight = async (profile: string, command: string, cwd: string) => {
    setBusyAction(true);
    try {
      const res = await startFlight(profile, command, cwd);
      setNewFlightOpen(false);
      showToast(
        "success",
        `Ucus tamamlandi (${res.status}). ${res.file_change_count} dosya degisikligi, ${res.masked_secret_count} sir maskelendi.`
      );
      await refreshSessions(false);
      setSelectedId(res.session_id);
    } catch (err) {
      showToast("error", String(err));
    } finally {
      setBusyAction(false);
    }
  };

  const handleConfirmRollback = async (force: boolean) => {
    if (!rollbackTarget) return;
    setBusyAction(true);
    try {
      if (rollbackTarget.mode === "file") {
        await rollbackSingleFile(rollbackTarget.change.id, force);
        showToast("success", `Dosya guvenle geri alindi: ${rollbackTarget.change.rel_path}`);
      } else {
        const count = await rollbackEntireSession(rollbackTarget.sessionId, force);
        showToast("success", `${count} dosya degisikligi guvenle geri alindi.`);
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
    try {
      await deleteSession(sessionId);
      showToast("info", "Oturum kaydi silindi.");
      await refreshSessions(false);
    } catch (err) {
      showToast("error", String(err));
    }
  };

  return (
    <div className="flex h-screen flex-col overflow-hidden bg-[#090d14] text-slate-100">
      {/* Ust Bar */}
      <header className="flex h-14 shrink-0 items-center justify-between border-b border-slate-800/90 bg-[#0c111b] px-4">
        <div className="flex items-center gap-3">
          <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-gradient-to-br from-amber-400 to-orange-600 text-slate-950 shadow-lg shadow-amber-500/20">
            <Activity className="h-4.5 w-4.5 stroke-[2.5]" />
          </div>
          <div>
            <div className="flex items-center gap-2">
              <h1 className="text-sm font-bold tracking-tight text-slate-100">AgentFlight</h1>
              <span className="rounded-md border border-amber-500/30 bg-amber-500/10 px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wider text-amber-300">
                Kara Kutu
              </span>
            </div>
            <p className="text-[11px] text-slate-400">
              AI kodlama ajanlari icin gunluk, dosya farki ve guvenli geri alma
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <button
            onClick={() => refreshSessions(true)}
            disabled={loading}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-800 bg-slate-900/80 px-3 py-1.5 text-xs text-slate-300 hover:border-slate-700 hover:text-slate-100"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            Yenile
          </button>
          <button
            onClick={() => setNewFlightOpen(true)}
            className="inline-flex items-center gap-1.5 rounded-xl bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 shadow-md shadow-amber-500/15 hover:bg-amber-400"
          >
            <Play className="h-3.5 w-3.5" />
            Yeni Ucus
          </button>
          <button
            onClick={() => setAboutOpen(true)}
            title="Hakkinda"
            className="rounded-xl border border-slate-800 bg-slate-900/80 p-2 text-slate-400 hover:border-slate-700 hover:text-slate-200"
          >
            <Info className="h-4 w-4" />
          </button>
        </div>
      </header>

      {/* Ana Govde */}
      <div className="flex min-h-0 flex-1">
        {/* Sol Panel: Oturum Listesi */}
        <aside className="flex w-80 shrink-0 flex-col border-r border-slate-800/90 bg-[#0b1019]">
          <div className="flex items-center justify-between border-b border-slate-800/80 px-3.5 py-2.5">
            <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              Ucus Kayitlari ({sessions.length})
            </span>
            <span className="inline-flex items-center gap-1 text-[10px] text-emerald-400">
              <ShieldCheck className="h-3 w-3" />
              Maskeleme Aktif
            </span>
          </div>

          <div className="flex-1 overflow-y-auto p-2 space-y-1.5">
            {sessions.length === 0 ? (
              <div className="rounded-xl border border-dashed border-slate-800 p-5 text-center text-xs text-slate-400">
                <Terminal className="mx-auto mb-2 h-6 w-6 text-slate-600" />
                Henuz kayitli ucus yok.
                <br />
                Yukaridan <strong>Yeni Ucus</strong> baslatin veya CLI kullanin.
              </div>
            ) : (
              sessions.map((item) => {
                const s = item.session;
                const active = s.id === selectedId;
                return (
                  <div
                    key={s.id}
                    onClick={() => setSelectedId(s.id)}
                    className={`group cursor-pointer rounded-xl border p-3 transition ${
                      active
                        ? "border-amber-500/50 bg-amber-500/10"
                        : "border-slate-800/80 bg-slate-900/40 hover:border-slate-700 hover:bg-slate-900/80"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span
                        className={`rounded-md border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${profileBadgeStyle(
                          s.agent_profile
                        )}`}
                      >
                        {s.agent_profile}
                      </span>
                      <div className="flex items-center gap-1.5 text-[11px] text-slate-400">
                        <Clock className="h-3 w-3" />
                        {formatTime(s.started_at)}
                        {s.status === "completed" ? (
                          <CheckCircle2 className="h-3.5 w-3.5 text-emerald-400" />
                        ) : s.status === "failed" ? (
                          <XCircle className="h-3.5 w-3.5 text-rose-400" />
                        ) : (
                          <Activity className="h-3.5 w-3.5 animate-pulse text-amber-400" />
                        )}
                      </div>
                    </div>

                    <p className="mt-2 line-clamp-2 font-mono text-[11px] text-slate-200">
                      {s.command}
                    </p>

                    <div className="mt-2.5 flex items-center justify-between text-[10px] text-slate-400">
                      <div className="flex items-center gap-2.5">
                        <span className="inline-flex items-center gap-1">
                          <FileDiff className="h-3 w-3 text-sky-400" />
                          {item.file_change_count}
                        </span>
                        <span
                          className={`inline-flex items-center gap-1 ${
                            item.error_count > 0 ? "text-rose-400 font-medium" : ""
                          }`}
                        >
                          <AlertOctagon className="h-3 w-3" />
                          {item.error_count}
                        </span>
                        {s.masked_secret_count > 0 && (
                          <span className="inline-flex items-center gap-1 text-amber-300">
                            <ShieldAlert className="h-3 w-3" />
                            {s.masked_secret_count}
                          </span>
                        )}
                      </div>
                      <button
                        onClick={(e) => {
                          e.stopPropagation();
                          handleDeleteSession(s.id);
                        }}
                        title="Kaydi sil"
                        className="opacity-0 group-hover:opacity-100 rounded p-1 text-slate-500 hover:bg-slate-800 hover:text-rose-400 transition"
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

        {/* Sag Panel: Oturum Detayi */}
        <main className="flex min-w-0 flex-1 flex-col bg-[#090d14]">
          {!detail ? (
            <div className="flex flex-1 flex-col items-center justify-center p-8 text-center text-slate-400">
              <Activity className="mb-3 h-10 w-10 text-slate-700" />
              <p className="text-sm font-medium text-slate-300">Incelenecek bir ucus secin</p>
              <p className="mt-1 text-xs text-slate-500">
                Soldaki listeden bir oturuma tiklayarak gunluk, dosya farki ve hata zaman cizelgesini goruntuleyin.
              </p>
            </div>
          ) : (
            <>
              {/* Oturum Ozet Basligi */}
              <div className="border-b border-slate-800/90 bg-[#0c111b]/80 px-5 py-3.5">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-2">
                      <span
                        className={`rounded-md border px-2 py-0.5 text-[10px] font-semibold uppercase ${profileBadgeStyle(
                          detail.summary.session.agent_profile
                        )}`}
                      >
                        {detail.summary.session.agent_profile}
                      </span>
                      <span className="font-mono text-xs text-slate-400">
                        #{detail.summary.session.id.slice(0, 8)}
                      </span>
                      <span className="text-xs text-slate-500">|</span>
                      <span className="inline-flex items-center gap-1 truncate text-xs text-slate-400">
                        <FolderOpen className="h-3.5 w-3.5 shrink-0 text-slate-500" />
                        {detail.summary.session.cwd}
                      </span>
                    </div>
                    <div className="mt-1.5 truncate font-mono text-xs text-slate-100">
                      $ {detail.summary.session.command}
                    </div>
                  </div>

                  {detail.file_changes.some((f) => !f.rolled_back) && (
                    <button
                      onClick={() =>
                        setRollbackTarget({
                          mode: "session",
                          sessionId: detail.summary.session.id,
                        })
                      }
                      className="inline-flex items-center gap-1.5 rounded-xl border border-rose-500/40 bg-rose-500/10 px-3 py-1.5 text-xs font-medium text-rose-300 hover:bg-rose-500/20"
                    >
                      <RotateCcw className="h-3.5 w-3.5" />
                      Tum Oturumu Geri Al
                    </button>
                  )}
                </div>

                {/* Sekmeler */}
                <div className="mt-3.5 flex items-center gap-1">
                  <button
                    onClick={() => setActiveTab("logs")}
                    className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      activeTab === "logs"
                        ? "bg-slate-800 text-amber-300"
                        : "text-slate-400 hover:bg-slate-900 hover:text-slate-200"
                    }`}
                  >
                    <Terminal className="h-3.5 w-3.5" />
                    Gunluk ({detail.events.length})
                  </button>
                  <button
                    onClick={() => setActiveTab("diff")}
                    className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      activeTab === "diff"
                        ? "bg-slate-800 text-amber-300"
                        : "text-slate-400 hover:bg-slate-900 hover:text-slate-200"
                    }`}
                  >
                    <FileDiff className="h-3.5 w-3.5" />
                    Dosya Farklari ({detail.file_changes.length})
                  </button>
                  <button
                    onClick={() => setActiveTab("errors")}
                    className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      activeTab === "errors"
                        ? "bg-slate-800 text-rose-300"
                        : "text-slate-400 hover:bg-slate-900 hover:text-slate-200"
                    }`}
                  >
                    <AlertOctagon className="h-3.5 w-3.5" />
                    Hata Zaman Cizelgesi ({errorEvents.length})
                  </button>
                </div>
              </div>

              {/* Sekme Icerigi */}
              <div className="min-h-0 flex-1 overflow-hidden">
                {activeTab === "logs" && (
                  <div className="flex h-full flex-col">
                    <div className="flex items-center gap-3 border-b border-slate-800/70 px-5 py-2.5">
                      <div className="relative flex-1 max-w-md">
                        <Search className="pointer-events-none absolute left-3 top-2.5 h-3.5 w-3.5 text-slate-500" />
                        <input
                          type="text"
                          value={searchQuery}
                          onChange={(e) => setSearchQuery(e.target.value)}
                          placeholder="Gunluklerde ara..."
                          className="w-full rounded-lg border border-slate-800 bg-slate-950/80 py-1.5 pl-8 pr-3 text-xs text-slate-200 outline-none focus:border-amber-500/60"
                        />
                      </div>
                      <label className="flex cursor-pointer items-center gap-1.5 text-xs text-slate-400">
                        <input
                          type="checkbox"
                          checked={onlyErrors}
                          onChange={(e) => setOnlyErrors(e.target.checked)}
                          className="accent-rose-500"
                        />
                        Sadece hatalar
                      </label>
                    </div>

                    <div className="flex-1 overflow-y-auto p-4 font-mono text-xs space-y-1">
                      {filteredEvents.map((ev) => (
                        <div
                          key={ev.id}
                          className={`flex items-start gap-3 rounded-lg px-2.5 py-1.5 ${
                            ev.is_error
                              ? "bg-rose-500/10 text-rose-200 border border-rose-500/20"
                              : ev.kind === "file_change"
                              ? "bg-sky-500/10 text-sky-200 border border-sky-500/20"
                              : ev.kind === "command"
                              ? "bg-amber-500/10 text-amber-200 border border-amber-500/20"
                              : "hover:bg-slate-900/70 text-slate-300"
                          }`}
                        >
                          <span className="shrink-0 text-[10px] text-slate-500 pt-0.5">
                            {formatTime(ev.timestamp)}
                          </span>
                          <span className="w-20 shrink-0 text-[10px] font-semibold uppercase text-slate-400 pt-0.5">
                            {ev.kind}
                          </span>
                          <span className="min-w-0 flex-1 whitespace-pre-wrap break-words">
                            {renderMaskedContent(ev.content)}
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {activeTab === "diff" && (
                  <div className="flex h-full">
                    {/* Sol: Degisen Dosyalar */}
                    <div className="w-72 shrink-0 overflow-y-auto border-r border-slate-800/80 p-3 space-y-1.5">
                      {detail.file_changes.length === 0 ? (
                        <div className="p-4 text-center text-xs text-slate-500">
                          Bu oturumda dosya degisikligi kaydedilmedi.
                        </div>
                      ) : (
                        detail.file_changes.map((fc) => {
                          const active = selectedFile?.id === fc.id;
                          return (
                            <button
                              key={fc.id}
                              onClick={() => setSelectedFile(fc)}
                              className={`w-full rounded-xl border p-2.5 text-left transition ${
                                active
                                  ? "border-amber-500/50 bg-amber-500/10"
                                  : "border-slate-800/70 bg-slate-900/40 hover:border-slate-700"
                              }`}
                            >
                              <div className="flex items-center justify-between gap-2">
                                <span
                                  className={`rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase ${
                                    fc.change_type === "created"
                                      ? "bg-emerald-500/15 text-emerald-300"
                                      : fc.change_type === "deleted"
                                      ? "bg-rose-500/15 text-rose-300"
                                      : "bg-sky-500/15 text-sky-300"
                                  }`}
                                >
                                  {fc.change_type}
                                </span>
                                {fc.rolled_back && (
                                  <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[10px] text-slate-400">
                                    Geri Alindi
                                  </span>
                                )}
                              </div>
                              <div className="mt-1.5 flex items-center gap-1.5 truncate font-mono text-[11px] text-slate-200">
                                <FileCode2 className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                                <span className="truncate">{fc.rel_path}</span>
                              </div>
                            </button>
                          );
                        })
                      )}
                    </div>

                    {/* Sag: Satir Bazli Diff */}
                    <div className="flex min-w-0 flex-1 flex-col">
                      {!selectedFile ? (
                        <div className="flex flex-1 items-center justify-center text-xs text-slate-500">
                          Farki gormek icin soldan bir dosya secin.
                        </div>
                      ) : (
                        <>
                          <div className="flex items-center justify-between border-b border-slate-800/80 px-4 py-2.5">
                            <div className="flex items-center gap-2 font-mono text-xs text-slate-200">
                              <span>{selectedFile.rel_path}</span>
                              {selectedFile.has_masked_secrets && (
                                <span className="inline-flex items-center gap-1 rounded bg-amber-500/15 px-2 py-0.5 text-[10px] text-amber-300">
                                  <ShieldAlert className="h-3 w-3" />
                                  Sir Maskelendi
                                </span>
                              )}
                            </div>
                            {!selectedFile.rolled_back && !selectedFile.is_binary && (
                              <button
                                onClick={() =>
                                  setRollbackTarget({ mode: "file", change: selectedFile })
                                }
                                className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1 text-xs font-medium text-rose-300 hover:bg-rose-500/20"
                              >
                                <RotateCcw className="h-3 w-3" />
                                Bu Dosyayi Geri Al
                              </button>
                            )}
                          </div>

                          <div className="flex-1 overflow-auto bg-[#070a10] p-3 font-mono text-xs">
                            {selectedFile.is_binary ? (
                              <div className="p-6 text-center text-slate-400">
                                Ikili (binary) dosya icin metin farki gosterilemiyor ({selectedFile.size_bytes} bayt).
                              </div>
                            ) : (
                              diffLines.map((line, idx) => (
                                <div
                                  key={idx}
                                  className={`flex whitespace-pre ${
                                    line.kind === "insert"
                                      ? "bg-emerald-500/15 text-emerald-200"
                                      : line.kind === "delete"
                                      ? "bg-rose-500/15 text-rose-200"
                                      : "text-slate-400"
                                  }`}
                                >
                                  <span className="w-10 shrink-0 select-none pr-2 text-right text-[11px] text-slate-600">
                                    {line.old_line ?? ""}
                                  </span>
                                  <span className="w-10 shrink-0 select-none pr-2 text-right text-[11px] text-slate-600">
                                    {line.new_line ?? ""}
                                  </span>
                                  <span className="w-5 shrink-0 select-none text-center font-bold">
                                    {line.kind === "insert"
                                      ? "+"
                                      : line.kind === "delete"
                                      ? "-"
                                      : " "}
                                  </span>
                                  <span className="flex-1">{renderMaskedContent(line.content)}</span>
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
                  <div className="h-full overflow-y-auto p-5">
                    {errorEvents.length === 0 ? (
                      <div className="flex h-full flex-col items-center justify-center text-center text-slate-400">
                        <CheckCircle2 className="mb-2 h-8 w-8 text-emerald-500/80" />
                        <p className="text-sm font-medium text-slate-200">
                          Bu oturumda hata tespit edilmedi
                        </p>
                        <p className="mt-1 text-xs text-slate-500">
                          Komut temiz bir sekilde tamamlandi.
                        </p>
                      </div>
                    ) : (
                      <div className="relative border-l-2 border-rose-500/30 pl-6 space-y-4">
                        {errorEvents.map((ev) => (
                          <div
                            key={ev.id}
                            className="relative rounded-xl border border-rose-500/25 bg-rose-500/5 p-3.5"
                          >
                            <span className="absolute -left-[31px] top-4 h-3 w-3 rounded-full border-2 border-[#090d14] bg-rose-500" />
                            <div className="flex items-center justify-between text-[11px] text-rose-300/80">
                              <span className="font-semibold uppercase">
                                #{ev.seq} - {ev.kind}
                              </span>
                              <span>{formatTime(ev.timestamp)}</span>
                            </div>
                            <pre className="mt-2 whitespace-pre-wrap break-words font-mono text-xs text-rose-100">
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
      </div>

      {/* Toast */}
      {toast && (
        <div
          className={`fixed bottom-4 right-4 z-50 max-w-md rounded-xl border px-4 py-3 text-xs font-medium shadow-2xl ${
            toast.kind === "success"
              ? "border-emerald-500/40 bg-emerald-950/90 text-emerald-200"
              : toast.kind === "error"
              ? "border-rose-500/40 bg-rose-950/90 text-rose-200"
              : "border-slate-700 bg-slate-900/95 text-slate-200"
          }`}
        >
          {toast.message}
        </div>
      )}

      {/* Modallar */}
      <NewFlightModal
        open={newFlightOpen}
        profiles={profiles}
        busy={busyAction}
        onClose={() => setNewFlightOpen(false)}
        onSubmit={handleStartFlight}
      />

      <ConfirmRollbackModal
        open={rollbackTarget !== null}
        title={
          rollbackTarget?.mode === "file"
            ? `Dosyayi Geri Al: ${rollbackTarget.change.rel_path}`
            : "Tum Oturumu Geri Al"
        }
        description={
          rollbackTarget?.mode === "file"
            ? "Bu dosya oturum baslamadan onceki haline dondurulecek. Sonradan baska bir islemle degistirildiyse cakisma korumasi devreye girer."
            : "Bu oturumda degistirilen, olusturulan veya silinen tum dosyalar onceki haline dondurulecek."
        }
        hasWarning={
          rollbackTarget?.mode === "file" && rollbackTarget.change.has_masked_secrets
        }
        busy={busyAction}
        onClose={() => setRollbackTarget(null)}
        onConfirm={handleConfirmRollback}
      />

      <AboutModal open={aboutOpen} dbPath={dbPath} onClose={() => setAboutOpen(false)} />
    </div>
  );
}
