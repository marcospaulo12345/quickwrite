import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { BoundShortcutInfo, DiagnosticResult, ShortcutConfig } from "../types/ipc";

interface ShortcutsTabProps {
  shortcuts: ShortcutConfig;
  boundShortcuts: BoundShortcutInfo[];
  daemonRunning: boolean;
  onChange: (next: ShortcutConfig) => void;
  onRefreshState: () => Promise<void>;
}

const DIRECT_ROWS: Array<{
  id: string;
  field: keyof ShortcutConfig;
  label: string;
}> = [
  { id: "translate-pt-en", field: "translate_pt_en", label: "1º Traduzir PT → EN" },
  { id: "fix-pt", field: "fix_pt", label: "2º Corrigir português" },
  { id: "improve-prompt", field: "improve_prompt", label: "3º Melhorar prompt (mesmo idioma)" },
];

const CLIPBOARD_ROWS: Array<{
  id: string;
  field: keyof ShortcutConfig;
  label: string;
}> = [
  {
    id: "clipboard-translate-pt-en",
    field: "clipboard_translate_pt_en",
    label: "Clipboard: Traduzir PT → EN",
  },
  {
    id: "clipboard-fix-pt",
    field: "clipboard_fix_pt",
    label: "Clipboard: Corrigir português",
  },
  {
    id: "clipboard-improve-prompt",
    field: "clipboard_improve_prompt",
    label: "Clipboard: Melhorar prompt",
  },
];

export function ShortcutsTab({
  shortcuts,
  boundShortcuts,
  daemonRunning,
  onChange,
  onRefreshState,
}: ShortcutsTabProps) {
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<DiagnosticResult | null>(null);

  function resolveTrigger(id: string, preferred: string): { text: string; live: boolean } {
    const match = boundShortcuts.find((item) => item.id === id);
    if (match && match.trigger.trim()) {
      return { text: match.trigger, live: true };
    }
    return { text: preferred, live: false };
  }

  async function handleOpenGnomeShortcuts() {
    setBusy(true);
    setFeedback(null);
    try {
      const res = await invoke<DiagnosticResult>("open_gnome_shortcuts");
      setFeedback(res);
    } catch (err: unknown) {
      setFeedback({ ok: false, message: String(err) });
    } finally {
      setBusy(false);
    }
  }

  async function handleRefresh() {
    setBusy(true);
    try {
      await onRefreshState();
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="tab-stack">
      <section className="card">
        <div className="card-header-row">
          <h2>Atalhos Globais Ativos (GNOME Wayland)</h2>
          <span className={`pill ${daemonRunning ? "pill-ok" : "pill-warn"}`}>
            {daemonRunning ? "Lidos do daemon" : "Daemon offline (padrões)"}
          </span>
        </div>
        <p className="hint">
          No Ubuntu 26.04 / GNOME 50 (Portal <code>GlobalShortcuts</code> v1), os atalhos ativos são
          gerenciados pelas Configurações de Teclado do GNOME.
        </p>

        <h3 className="group-title">Modo Direto (IDEs, navegador e chat)</h3>
        <ul className="shortcut-list">
          {DIRECT_ROWS.map((row) => {
            const info = resolveTrigger(row.id, shortcuts[row.field]);
            return (
              <li key={row.id} className="shortcut-item">
                <span>{row.label}</span>
                <kbd>{info.text}</kbd>
              </li>
            );
          })}
        </ul>

        <h3 className="group-title">
          Modo Explícito de Clipboard (Terminais: <code>ptyxis</code> / <code>gnome-terminal</code>)
        </h3>
        <p className="hint">
          Copie com <code>Ctrl+Shift+C</code>, acione o atalho abaixo (zero <code>Ctrl+C</code> /{" "}
          <code>SIGINT</code> no terminal) e cole com <code>Ctrl+Shift+V</code>.
        </p>
        <ul className="shortcut-list">
          {CLIPBOARD_ROWS.map((row) => {
            const info = resolveTrigger(row.id, shortcuts[row.field]);
            return (
              <li key={row.id} className="shortcut-item">
                <span>{row.label}</span>
                <kbd>{info.text}</kbd>
              </li>
            );
          })}
        </ul>

        <div className="actions">
          <button type="button" onClick={handleOpenGnomeShortcuts} disabled={busy}>
            Abrir Atalhos do GNOME
          </button>
          <button type="button" className="btn-secondary" onClick={handleRefresh} disabled={busy}>
            Atualizar leitura
          </button>
        </div>

        {feedback && (
          <div className={`alert ${feedback.ok ? "alert-ok" : "alert-error"}`}>
            {feedback.message}
          </div>
        )}
      </section>

      <section className="card">
        <details>
          <summary className="details-summary">
            Editar atalhos preferenciais iniciais (<code>config.toml</code>)
          </summary>
          <p className="hint details-hint">
            Estes valores são enviados como sugestão inicial ao portal <code>GlobalShortcuts</code>{" "}
            quando ainda não há vínculo salvo no GNOME. Para alterar vínculos já existentes, use{" "}
            <strong>Abrir Atalhos do GNOME</strong> acima.
          </p>
          <div className="form-grid two-col">
            {[...DIRECT_ROWS, ...CLIPBOARD_ROWS].map((row) => (
              <label key={row.field} className="field">
                <span>{row.label}</span>
                <input
                  type="text"
                  value={shortcuts[row.field]}
                  onChange={(e) => onChange({ ...shortcuts, [row.field]: e.target.value })}
                  spellCheck={false}
                />
              </label>
            ))}
          </div>
        </details>
      </section>
    </div>
  );
}

