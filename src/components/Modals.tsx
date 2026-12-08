import React, { useEffect, useState } from "react";
import {
  AlertTriangle,
  ExternalLink,
  Info,
  Play,
  RotateCcw,
  ShieldCheck,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import type { AgentProfile } from "../types";
import { openExternalUrl } from "../api";

interface NewFlightModalProps {
  open: boolean;
  profiles: AgentProfile[];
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
  busy,
  onClose,
  onSubmit,
}) => {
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
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4">
      <div className="w-full max-w-xl rounded-2xl border border-slate-700/80 bg-[#0f1623] shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 px-5 py-4">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-amber-500/15 text-amber-400">
              <Play className="h-4 w-4" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-slate-100">Yeni Ucus Kaydi Baslat</h2>
              <p className="text-xs text-slate-400">
                Komut calisirken ciktilar maskelenir ve dosya farklari kaydedilir.
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            disabled={busy}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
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
          className="space-y-4 p-5"
        >
          <div>
            <label className="mb-1.5 block text-xs font-medium text-slate-300">
              Ajan Profili
            </label>
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
              {profiles.map((p) => {
                const active = profile === p.id;
                return (
                  <button
                    type="button"
                    key={p.id}
                    onClick={() => handleProfileChange(p.id)}
                    className={`rounded-xl border px-3 py-2 text-left text-xs transition ${
                      active
                        ? "border-amber-500/70 bg-amber-500/10 text-amber-200"
                        : "border-slate-800 bg-slate-900/60 text-slate-300 hover:border-slate-700"
                    }`}
                  >
                    <div className="font-semibold">{p.name}</div>
                    <div className="truncate text-[10px] text-slate-400">
                      {p.default_binary || "ozel"}
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          <div>
            <label className="mb-1.5 block text-xs font-medium text-slate-300">
              Calisma Dizini (Workspace)
            </label>
            <input
              type="text"
              value={cwd}
              onChange={(e) => setCwd(e.target.value)}
              placeholder="C:\Projeler\proje-adi"
              className="w-full rounded-xl border border-slate-700 bg-slate-950/80 px-3.5 py-2.5 font-mono text-xs text-slate-100 outline-none focus:border-amber-500"
              required
            />
          </div>

          <div>
            <label className="mb-1.5 block text-xs font-medium text-slate-300">
              Komut
            </label>
            <div className="relative">
              <Terminal className="pointer-events-none absolute left-3 top-3 h-4 w-4 text-slate-500" />
              <input
                type="text"
                value={command}
                onChange={(e) => setCommand(e.target.value)}
                placeholder='claude -p "Testleri calistir ve hatalari duzelt"'
                className="w-full rounded-xl border border-slate-700 bg-slate-950/80 py-2.5 pl-9 pr-3.5 font-mono text-xs text-slate-100 outline-none focus:border-amber-500"
                required
              />
            </div>
            <p className="mt-1.5 text-[11px] leading-relaxed text-slate-400">
              Etkilesimli (TUI) ajanlar icin terminalden:{" "}
              <code className="rounded bg-slate-800 px-1.5 py-0.5 text-amber-300">
                agentflight-cli run -i --profile {profile} -- {profile === "custom" ? "<komut>" : profile}
              </code>
            </p>
          </div>

          <div className="flex items-center justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={onClose}
              disabled={busy}
              className="rounded-xl border border-slate-700 px-4 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
            >
              Vazgec
            </button>
            <button
              type="submit"
              disabled={busy}
              className="inline-flex items-center gap-2 rounded-xl bg-amber-500 px-4 py-2 text-xs font-semibold text-slate-950 hover:bg-amber-400 disabled:opacity-50"
            >
              <Play className="h-3.5 w-3.5" />
              {busy ? "Calisiyor..." : "Ucusu Baslat"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};

interface ConfirmRollbackModalProps {
  open: boolean;
  title: string;
  description: string;
  busy: boolean;
  onClose: () => void;
  onConfirm: (force: boolean) => void;
}

export const ConfirmRollbackModal: React.FC<ConfirmRollbackModalProps> = ({
  open,
  title,
  description,
  busy,
  onClose,
  onConfirm,
}) => {
  const [force, setForce] = useState(false);
  // Her acilista guvenli varsayilana don: bir onceki "zorla" secimi tasinmaz
  useEffect(() => {
    if (open) setForce(false);
  }, [open]);
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4">
      <div className="w-full max-w-md rounded-2xl border border-slate-700 bg-[#0f1623] p-5 shadow-2xl">
        <div className="flex items-start gap-3">
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-rose-500/15 text-rose-400">
            <RotateCcw className="h-4 w-4" />
          </div>
          <div className="flex-1">
            <h3 className="text-sm font-semibold text-slate-100">{title}</h3>
            <p className="mt-1 text-xs leading-relaxed text-slate-400">{description}</p>
          </div>
        </div>

        <div className="mt-3 flex items-start gap-2 rounded-xl border border-slate-700 bg-slate-900/60 p-3 text-xs text-slate-300">
          <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-emerald-400" />
          <span>
            Geri alma ham yedekten birebir yapilir; maskeli icerik asla dosyaya yazilmaz. Sorunlu tek bir dosya
            bile varsa hicbir dosyaya dokunulmaz.
          </span>
        </div>

        <label className="mt-4 flex cursor-pointer items-center gap-2 text-xs text-slate-300">
          <input
            type="checkbox"
            checked={force}
            onChange={(e) => setForce(e.target.checked)}
            className="h-3.5 w-3.5 rounded border-slate-600 bg-slate-900 accent-amber-500"
          />
          Dosya oturumdan sonra degistiyse bile uzerine yaz
        </label>

        <div className="mt-5 flex justify-end gap-2">
          <button
            onClick={onClose}
            disabled={busy}
            className="rounded-xl border border-slate-700 px-3.5 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            Iptal
          </button>
          <button
            onClick={() => onConfirm(force)}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-3.5 py-2 text-xs font-semibold text-white hover:bg-rose-500 disabled:opacity-50"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            {busy ? "Geri Aliniyor..." : "Guvenle Geri Al"}
          </button>
        </div>
      </div>
    </div>
  );
};

interface ConfirmModalProps {
  open: boolean;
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
  title,
  description,
  confirmLabel,
  busy,
  onClose,
  onConfirm,
}) => {
  if (!open) return null;
  return (
    <div
      role="dialog"
      aria-modal="true"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4"
    >
      <div className="w-full max-w-sm rounded-2xl border border-slate-700 bg-[#0f1623] p-5 shadow-2xl">
        <div className="flex items-start gap-3">
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-rose-500/15 text-rose-400">
            <AlertTriangle className="h-4 w-4" />
          </div>
          <div className="flex-1">
            <h3 className="text-sm font-semibold text-slate-100">{title}</h3>
            <p className="mt-1 text-xs leading-relaxed text-slate-400">{description}</p>
          </div>
        </div>
        <div className="mt-5 flex justify-end gap-2">
          <button
            onClick={onClose}
            disabled={busy}
            className="rounded-xl border border-slate-700 px-3.5 py-2 text-xs font-medium text-slate-300 hover:bg-slate-800"
          >
            Vazgec
          </button>
          <button
            onClick={onConfirm}
            disabled={busy}
            autoFocus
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
  dbPath: string;
  onClose: () => void;
}

export const AboutModal: React.FC<AboutModalProps> = ({ open, dbPath, onClose }) => {
  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4">
      <div className="w-full max-w-md rounded-2xl border border-slate-700 bg-[#0f1623] p-5 shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-800 pb-3">
          <div className="flex items-center gap-2">
            <Info className="h-4 w-4 text-amber-400" />
            <h3 className="text-sm font-semibold text-slate-100">AgentFlight Hakkinda</h3>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-800 hover:text-slate-200"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-4 space-y-3 text-xs text-slate-300">
          <p className="leading-relaxed text-slate-300">
            <strong>AgentFlight</strong>, Claude Code, Codex, OpenCode ve genel CLI kodlama
            ajanlari icin gelistirilmis yerel bir <strong>kara kutu (flight recorder)</strong>{" "}
            uygulamasidir. Komut gunluklerini kaydeder, sirlari otomatik maskeler, once/sonra
            dosya farklarini gosterir ve guvenli geri alma saglar.
          </p>

          <div className="rounded-xl border border-slate-800 bg-slate-950/70 p-3 space-y-1.5">
            <div className="flex items-center gap-2 text-emerald-400 font-medium">
              <ShieldCheck className="h-4 w-4" />
              Portable SQLite Veritabani
            </div>
            <div className="break-all font-mono text-[11px] text-slate-400">{dbPath}</div>
          </div>

          <div className="rounded-xl border border-amber-500/25 bg-amber-500/5 p-3 space-y-2">
            <div className="font-semibold text-amber-300">Urun sahibi: Umut Celik</div>
            <div className="flex flex-wrap gap-2">
              <button
                onClick={() => openExternalUrl("https://x.com/umutc6230")}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-[11px] text-slate-200 hover:border-amber-500/60 hover:text-amber-200"
              >
                X (@umutc6230)
                <ExternalLink className="h-3 w-3" />
              </button>
              <button
                onClick={() => openExternalUrl("https://github.com/umutc6230")}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-900 px-2.5 py-1.5 text-[11px] text-slate-200 hover:border-amber-500/60 hover:text-amber-200"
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
            className="rounded-xl bg-slate-800 px-4 py-2 text-xs font-medium text-slate-200 hover:bg-slate-700"
          >
            Kapat
          </button>
        </div>
      </div>
    </div>
  );
};
