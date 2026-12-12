import React, { useState } from "react";
import {
  AlertTriangle,
  ExternalLink,
  Globe,
  Info,
  Monitor,
  Moon,
  Play,
  Power,
  Radar,
  RotateCcw,
  Settings,
  ShieldCheck,
  Sun,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import type { AgentProfile } from "../types";
import type {
  AppSettings,
  LanguagePreference,
  ResolvedLanguage,
  ThemePreference,
  WatchStartup,
} from "../i18n";
import { getDict } from "../i18n";
import { openExternalUrl, previewRollback } from "../api";

interface NewFlightModalProps {
  open: boolean;
  profiles: AgentProfile[];
  lang: ResolvedLanguage;
  busy: boolean;
  onClose: () => void;
  onSubmit: (profile: string, command: string, cwd: string) => void;
}

const LAST_CWD_KEY = "agentflight.lastCwd";

/** Kara kutu ciktiyi kaydettigi icin ajanlarin etkilesimsiz (tek seferlik) modlari kullanilir. */
const PROFILE_TEMPLATES: Record<string, string> = {
  claude: 'claude -p "Testleri calistir ve hatalari duzelt"',
  codex: 'codex exec "Testleri calistir ve hatalari duzelt"',
  opencode: 'opencode run "Testleri calistir ve hatalari duzelt"',
  custom: "",
};

export const NewFlightModal: React.FC<NewFlightModalProps> = ({
  open,
  profiles,
  lang,
  busy,
  onClose,
  onSubmit,
}) => {
  const t = getDict(lang);
  const [profile, setProfile] = useState("claude");
  const [command, setCommand] = useState(PROFILE_TEMPLATES.claude);
  // Son kullanilan klasor hatirlanir; kullaniciya ozel bir yol koda gomulmez
  const [cwd, setCwd] = useState(() => localStorage.getItem(LAST_CWD_KEY) ?? "");

  if (!open) return null;

  const handleProfileChange = (id: string) => {
    setProfile(id);
    setCommand(PROFILE_TEMPLATES[id] ?? "");
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm p-3">
      <div className="w-full max-w-lg rounded-2xl border border-slate-200 dark:border-slate-700/80 bg-white dark:bg-[#0f1623] shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 px-4 py-3.5">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-amber-500/15 text-amber-600 dark:text-amber-400">
              <Play className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
                {t.newFlightTitle}
              </h2>
              <p className="text-[11px] text-slate-500 dark:text-slate-400">{t.newFlightSub}</p>
            </div>
          </div>
          <button
            onClick={onClose}
            disabled={busy}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-700 dark:hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (!command.trim() || !cwd.trim()) return;
            localStorage.setItem(LAST_CWD_KEY, cwd.trim());
            onSubmit(profile, command.trim(), cwd.trim());
          }}
          className="space-y-3.5 p-4"
        >
          <div>
            <label className="mb-1.5 block text-[11px] font-medium text-slate-700 dark:text-slate-300">
              {t.agentProfile}
            </label>
            <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-4">
              {profiles.map((p) => {
                const active = profile === p.id;
                return (
                  <button
                    type="button"
                    key={p.id}
                    onClick={() => handleProfileChange(p.id)}
                    className={`rounded-xl border px-2.5 py-2 text-left text-xs transition ${
                      active
                        ? "border-amber-500 bg-amber-500/10 text-amber-700 dark:text-amber-200"
                        : "border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 text-slate-700 dark:text-slate-300 hover:border-slate-300 dark:hover:border-slate-700"
                    }`}
                  >
                    <div className="font-semibold text-[11px]">{p.name}</div>
                    <div className="truncate text-[10px] text-slate-500 dark:text-slate-400">
                      {p.default_binary || "custom"}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          <div>
            <label className="mb-1 block text-[11px] font-medium text-slate-700 dark:text-slate-300">
              {t.workspaceDir}
            </label>
            <input
              type="text"
              value={cwd}
              onChange={(e) => setCwd(e.target.value)}
              placeholder="C:\Projeler\proje-adi"
              className="w-full rounded-xl border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950/80 px-3 py-2 font-mono text-xs text-slate-900 dark:text-slate-100 outline-none focus:border-amber-500"
              required
            />
          </div>

          <div>
            <label className="mb-1 block text-[11px] font-medium text-slate-700 dark:text-slate-300">
              {t.command}
            </label>
            <div className="relative">
              <Terminal className="pointer-events-none absolute left-3 top-2.5 h-4 w-4 text-slate-400 dark:text-slate-500" />
              <input
                type="text"
                value={command}
                onChange={(e) => setCommand(e.target.value)}
                className="w-full rounded-xl border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950/80 py-2 pl-9 pr-3 font-mono text-xs text-slate-900 dark:text-slate-100 outline-none focus:border-amber-500"
                required
              />
            </div>
            <p className="mt-1.5 text-[11px] leading-relaxed text-slate-500 dark:text-slate-400">
              {t.cliHint}{" "}
              <code className="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-amber-700 dark:text-amber-300">
                agentflight-cli run -i --profile {profile} -- {profile === "custom" ? "<cmd>" : profile}
              </code>
            </p>
          </div>

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={onClose}
              disabled={busy}
              className="rounded-xl border border-slate-300 dark:border-slate-700 px-3.5 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
            >
              {t.cancel}
            </button>
            <button
              type="submit"
              disabled={busy}
              className="inline-flex items-center gap-1.5 rounded-xl bg-amber-500 px-3.5 py-1.5 text-xs font-semibold text-slate-950 hover:bg-amber-400 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {busy ? t.running : t.startFlight}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};

interface ConfirmRollbackModalProps {
  sessionId: string;
  changeId?: number;
  open: boolean;
  lang: ResolvedLanguage;
  title: string;
  description: string;
  busy: boolean;
  onClose: () => void;
  onConfirm: (force: boolean) => void;
}

export const ConfirmRollbackModal: React.FC<ConfirmRollbackModalProps> = ({
  sessionId, changeId,
  open,
  lang,
  title,
  description,
  busy,
  onClose,
  onConfirm,
}) => {
  // Cagiran taraf modali kapaninca DOM'dan kaldirir; her acilis "zorla"=false ile baslar
  const t = getDict(lang);
  const [force, setForce] = useState(false);
  const [preview, setPreview] = useState<string[] | null>(null);
  React.useEffect(() => {
    let active = true;
    setPreview(null);
    previewRollback(sessionId, force, changeId)
      .then(rows => { if (active) setPreview(rows); })
      .catch(error => { if (active) setPreview(["! " + String(error)]); });
    return () => { active = false; };
  }, [sessionId, changeId, force]);
  const ready = !!preview?.length && preview.every(row => row.startsWith("OK  "));
  if (!open) return null;

  return (
    <div role="dialog" aria-modal="true" aria-label={title} onKeyDown={e => {
      if (e.key === "Escape" && !busy) onClose();
    }} className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm p-3">
      <div className="w-full max-w-md rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#0f1623] p-4 shadow-2xl">
        <div className="flex items-start gap-3">
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-rose-500/15 text-rose-600 dark:text-rose-400">
            <RotateCcw className="h-4 w-4" />
          </div>
          <div className="flex-1">
            <h3 className="text-xs font-semibold text-slate-900 dark:text-slate-100">{title}</h3>
            <p className="max-h-44 overflow-auto whitespace-pre-line mt-1 text-[11px] leading-relaxed text-slate-500 dark:text-slate-400">
              {description}{"\n"}<span aria-live="polite">{preview === null ? "…" : preview.join("\n") || (lang === "tr" ? "Geri alınacak değişiklik yok" : "No changes to restore")}</span>
            </p>
          </div>
        </div>

        <div className="mt-3 flex items-start gap-2 rounded-xl border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-900/60 p-2.5 text-[11px] text-slate-600 dark:text-slate-300">
          <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-emerald-500 dark:text-emerald-400" />
          <span>{t.rollbackSafeInfo}</span>
        </div>

        <label className="mt-3.5 flex cursor-pointer items-center gap-2 text-[11px] text-slate-700 dark:text-slate-300">
          <input
            type="checkbox"
            checked={force}
            disabled={busy} onChange={(e) => { setPreview(null); setForce(e.target.checked); }}
            className="h-3.5 w-3.5 rounded accent-amber-500"
          />
          {t.forceRollback}
        </label>

        <div className="mt-4 flex justify-end gap-2">
          <button
            autoFocus onClick={onClose}
            disabled={busy}
            className="rounded-xl border border-slate-300 dark:border-slate-700 px-3 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            {t.cancel}
          </button>
          <button
            onClick={() => onConfirm(force)}
            disabled={busy || !ready}
            className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-3 py-1.5 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            {busy ? t.rollingBack : force ? (lang === "tr" ? "Zorla geri al" : "Force rollback") : t.safeRollbackBtn}
          </button>
        </div>
      </div>
    </div>
  );
};

interface SettingsModalProps {
  open: boolean;
  lang: ResolvedLanguage;
  settings: AppSettings;
  onChange: (next: AppSettings) => void;
  onClose: () => void;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  open,
  lang,
  settings,
  onChange,
  onClose,
}) => {
  const t = getDict(lang);
  if (!open) return null;

  const themes: { id: ThemePreference; label: string; icon: React.ReactNode }[] = [
    { id: "system", label: t.themeSystem, icon: <Monitor className="h-3.5 w-3.5" /> },
    { id: "dark", label: t.themeDark, icon: <Moon className="h-3.5 w-3.5" /> },
    { id: "light", label: t.themeLight, icon: <Sun className="h-3.5 w-3.5" /> },
  ];

  const langs: { id: LanguagePreference; label: string }[] = [
    { id: "system", label: t.langSystem },
    { id: "tr", label: t.langTr },
    { id: "en", label: t.langEn },
  ];

  const watchModes: { id: WatchStartup; label: string }[] = [
    { id: "last", label: t.watchStartupLast },
    { id: "on", label: t.watchStartupOn },
    { id: "off", label: t.watchStartupOff },
  ];

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm p-3">
      <div className="w-full max-w-sm rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#0f1623] p-4 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 pb-3">
          <div className="flex items-center gap-2">
            <Settings className="h-4 w-4 text-amber-500" />
            <h3 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
              {t.settingsTitle}
            </h3>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-700 dark:hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-4 space-y-4">
          {/* Tema Secimi */}
          <div>
            <div className="mb-1.5 flex items-center gap-1.5 text-[11px] font-medium text-slate-700 dark:text-slate-300">
              <Sun className="h-3.5 w-3.5 text-amber-500" />
              {t.themeLabel}
            </div>
            <div className="grid grid-cols-3 gap-1.5">
              {themes.map((item) => {
                const active = settings.theme === item.id;
                return (
                  <button
                    key={item.id}
                    onClick={() => onChange({ ...settings, theme: item.id })}
                    className={`inline-flex items-center justify-center gap-1.5 rounded-xl border px-2.5 py-2 text-[11px] font-medium transition ${
                      active
                        ? "border-amber-500 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                        : "border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 text-slate-700 dark:text-slate-300 hover:border-slate-300 dark:hover:border-slate-700"
                    }`}
                  >
                    {item.icon}
                    {item.label}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Dil Secimi */}
          <div>
            <div className="mb-1.5 flex items-center gap-1.5 text-[11px] font-medium text-slate-700 dark:text-slate-300">
              <Globe className="h-3.5 w-3.5 text-amber-500" />
              {t.languageLabel}
            </div>
            <div className="grid grid-cols-3 gap-1.5">
              {langs.map((item) => {
                const active = settings.language === item.id;
                return (
                  <button
                    key={item.id}
                    onClick={() => onChange({ ...settings, language: item.id })}
                    className={`rounded-xl border px-2.5 py-2 text-[11px] font-medium transition ${
                      active
                        ? "border-amber-500 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                        : "border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 text-slate-700 dark:text-slate-300 hover:border-slate-300 dark:hover:border-slate-700"
                    }`}
                  >
                    {item.label}
                  </button>
                );
              })}
            </div>
          </div>

          {/* Baslangic */}
          <div className="border-t border-slate-200 dark:border-slate-800 pt-4">
            <div className="mb-2 flex items-center gap-1.5 text-[11px] font-medium text-slate-700 dark:text-slate-300">
              <Power className="h-3.5 w-3.5 text-amber-500" />
              {t.startupLabel}
            </div>
            <button
              role="switch"
              aria-checked={settings.launch_at_login}
              onClick={() => onChange({ ...settings, launch_at_login: !settings.launch_at_login })}
              className="flex w-full items-center justify-between gap-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 px-3 py-2 text-left transition hover:border-slate-300 dark:hover:border-slate-700"
            >
              <span>
                <span className="block text-[11px] font-medium text-slate-800 dark:text-slate-200">
                  {t.launchAtLogin}
                </span>
                <span className="block text-[10px] text-slate-500 dark:text-slate-400">
                  {t.launchAtLoginHint}
                </span>
              </span>
              <span
                className={`relative h-5 w-9 shrink-0 rounded-full transition ${
                  settings.launch_at_login ? "bg-amber-500" : "bg-slate-300 dark:bg-slate-700"
                }`}
              >
                <span
                  className={`absolute top-0.5 h-4 w-4 rounded-full bg-white shadow transition-all ${
                    settings.launch_at_login ? "left-[18px]" : "left-0.5"
                  }`}
                />
              </span>
            </button>

            <div className="mb-1.5 mt-3 flex items-center gap-1.5 text-[11px] font-medium text-slate-700 dark:text-slate-300">
              <Radar className="h-3.5 w-3.5 text-amber-500" />
              {t.watchStartupLabel}
            </div>
            <div className="grid grid-cols-3 gap-1.5">
              {watchModes.map((item) => {
                const active = settings.auto_watch_startup === item.id;
                return (
                  <button
                    key={item.id}
                    onClick={() => onChange({ ...settings, auto_watch_startup: item.id })}
                    className={`rounded-xl border px-2.5 py-2 text-[11px] font-medium transition ${
                      active
                        ? "border-amber-500 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                        : "border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 text-slate-700 dark:text-slate-300 hover:border-slate-300 dark:hover:border-slate-700"
                    }`}
                  >
                    {item.label}
                  </button>
                );
              })}
            </div>
            <p className="mt-1.5 text-[10px] leading-snug text-slate-500 dark:text-slate-400">
              {t.watchStartupHint}
            </p>
          </div>
        </div>

        <div className="mt-5 flex justify-end">
          <button
            onClick={onClose}
            className="rounded-xl bg-slate-900 dark:bg-slate-800 px-4 py-1.5 text-xs font-medium text-white dark:text-slate-200 hover:bg-slate-800 dark:hover:bg-slate-700"
          >
            {t.close}
          </button>
        </div>
      </div>
    </div>
  );
};

interface ConfirmModalProps {
  open: boolean;
  lang: ResolvedLanguage;
  title: string;
  description: string;
  confirmLabel: string;
  busy?: boolean;
  onClose: () => void;
  onConfirm: () => void;
}

/** Geri donusu olmayan islemler icin genel onay penceresi (native confirm yerine). */
export const ConfirmModal: React.FC<ConfirmModalProps> = ({
  open,
  lang,
  title,
  description,
  confirmLabel,
  busy,
  onClose,
  onConfirm,
}) => {
  const t = getDict(lang);
  if (!open) return null;
  return (
    <div
      role="dialog"
      aria-modal="true"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm p-4"
    >
      <div className="w-full max-w-sm rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#0f1623] p-5 shadow-2xl">
        <div className="flex items-start gap-3">
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-rose-500/15 text-rose-600 dark:text-rose-400">
            <AlertTriangle className="h-4 w-4" />
          </div>
          <div className="flex-1">
            <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">{title}</h3>
            <p className="max-h-44 overflow-auto whitespace-pre-line mt-1 text-xs leading-relaxed text-slate-500 dark:text-slate-400">{description}</p>
          </div>
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <button
            onClick={onClose}
            disabled={busy}
            className="rounded-xl border border-slate-300 dark:border-slate-700 px-3.5 py-2 text-xs font-medium text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
          >
            {t.cancel}
          </button>
          <button
            onClick={onConfirm}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-3.5 py-2 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
          >
            <Trash2 className="h-3.5 w-3.5" />
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  );
};

interface AboutModalProps {
  open: boolean;
  lang: ResolvedLanguage;
  dbPath: string;
  onClose: () => void;
}

export const AboutModal: React.FC<AboutModalProps> = ({ open, lang, dbPath, onClose }) => {
  const t = getDict(lang);
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm p-3">
      <div className="w-full max-w-md rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-[#0f1623] p-4 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 pb-3">
          <div className="flex items-center gap-2">
            <Info className="h-4 w-4 text-amber-500" />
            <h3 className="text-xs font-semibold text-slate-900 dark:text-slate-100">
              {t.aboutTitle}
            </h3>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-700 dark:hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-3.5 space-y-3 text-xs text-slate-600 dark:text-slate-300">
          <p className="leading-relaxed">{t.aboutDesc}</p>

          <div className="rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/70 p-3 space-y-1">
            <div className="flex items-center gap-2 text-emerald-600 dark:text-emerald-400 font-medium text-[11px]">
              <ShieldCheck className="h-4 w-4" />
              {t.portableDb}
            </div>
            <div className="break-all font-mono text-[10px] text-slate-500 dark:text-slate-400">
              {dbPath}
            </div>
          </div>

          <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 space-y-2">
            <div className="font-semibold text-amber-800 dark:text-amber-300">{t.ownerLabel}</div>
            <div className="flex flex-wrap gap-2">
              <button
                onClick={() => openExternalUrl("https://x.com/umutc6230")}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-2.5 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:border-amber-500"
              >
                X (@umutc6230)
                <ExternalLink className="h-3 w-3" />
              </button>
              <button
                onClick={() => openExternalUrl("https://github.com/umutc6230")}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-2.5 py-1 text-[11px] text-slate-700 dark:text-slate-200 hover:border-amber-500"
              >
                GitHub (umutc6230)
                <ExternalLink className="h-3 w-3" />
              </button>
            </div>
          </div>
        </div>

        <div className="mt-4 flex justify-end">
          <button
            onClick={onClose}
            className="rounded-xl bg-slate-900 dark:bg-slate-800 px-4 py-1.5 text-xs font-medium text-white dark:text-slate-200 hover:bg-slate-800 dark:hover:bg-slate-700"
          >
            {t.close}
          </button>
        </div>
      </div>
    </div>
  );
};
