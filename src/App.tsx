import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { BehaviorTab } from "./components/BehaviorTab";
import { DiagnosticsTab } from "./components/DiagnosticsTab";
import { ProviderTab } from "./components/ProviderTab";
import { ShortcutsTab } from "./components/ShortcutsTab";
import type { AppConfig, SaveSettingsResult, SettingsStatePayload } from "./types/ipc";

type TabId = "provider" | "shortcuts" | "behavior" | "diagnostics";

const TABS: Array<{ id: TabId; label: string }> = [
  { id: "provider", label: "Provedor IA" },
  { id: "shortcuts", label: "Atalhos" },
  { id: "behavior", label: "Comportamento" },
  { id: "diagnostics", label: "Diagnóstico" },
];

function configsEqual(a: AppConfig, b: AppConfig): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

function App() {
  const [state, setState] = useState<SettingsStatePayload | null>(null);
  const [draft, setDraft] = useState<AppConfig | null>(null);
  const [activeTab, setActiveTab] = useState<TabId>("provider");
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveBusy, setSaveBusy] = useState(false);
  const [saveFeedback, setSaveFeedback] = useState<{ ok: boolean; text: string } | null>(null);

  const loadState = useCallback(async (resetDraft: boolean) => {
    try {
      const data = await invoke<SettingsStatePayload>("get_settings_state");
      setState(data);
      if (resetDraft) {
        setDraft(data.config);
      }
      setLoadError(null);
    } catch (err: unknown) {
      setLoadError(String(err));
    }
  }, []);

  useEffect(() => {
    void loadState(true);
  }, [loadState]);

  const isDirty = state !== null && draft !== null && !configsEqual(state.config, draft);

  async function handleSave() {
    if (!draft) return;
    setSaveBusy(true);
    setSaveFeedback(null);
    try {
      const res = await invoke<SaveSettingsResult>("save_settings", { config: draft });
      setState((prev) =>
        prev
          ? {
              ...prev,
              statusLabel: res.statusLabel,
              autostartEnabled: res.autostartEnabled,
              configWarning: null,
              config: draft,
            }
          : prev,
      );
      setSaveFeedback({ ok: true, text: res.message });
    } catch (err: unknown) {
      setSaveFeedback({ ok: false, text: String(err) });
    } finally {
      setSaveBusy(false);
    }
  }

  function handleDiscard() {
    if (!state) return;
    setDraft(state.config);
    setSaveFeedback(null);
  }

  function handleApiKeyStatusChanged(hasApiKey: boolean) {
    setState((prev) => {
      if (!prev) return prev;
      const ready = hasApiKey && prev.config.provider.privacy_acknowledged;
      return {
        ...prev,
        hasApiKey,
        statusLabel: ready ? "Status: Pronto (API)" : "Status: API não configurada",
      };
    });
  }

  return (
    <div className="app-shell">
      <header className="top-bar">
        <div className="header">
          <div>
            <h1>QuickWrite</h1>
            <p className="subtitle">Configurações sob demanda (Ubuntu GNOME Wayland)</p>
          </div>
          {state && <span className="badge">{state.statusLabel}</span>}
        </div>

        <nav className="tabs" role="tablist" aria-label="Seções de configuração">
          {TABS.map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={activeTab === tab.id}
              className={`tab-btn ${activeTab === tab.id ? "tab-active" : ""}`}
              onClick={() => setActiveTab(tab.id)}
            >
              {tab.label}
            </button>
          ))}
        </nav>
      </header>

      <main className="main-content">
        {loadError && <div className="alert alert-error">Erro ao carregar estado: {loadError}</div>}

        {state?.configWarning && (
          <div className="alert alert-warn">
            <strong>Aviso de configuração:</strong> {state.configWarning}
          </div>
        )}

        {state && draft && (
          <>
            {activeTab === "provider" && (
              <ProviderTab
                provider={draft.provider}
                timeoutMs={draft.limits.timeout_ms}
                hasApiKey={state.hasApiKey}
                onChange={(provider) => setDraft({ ...draft, provider })}
                onApiKeyStatusChanged={handleApiKeyStatusChanged}
              />
            )}

            {activeTab === "shortcuts" && (
              <ShortcutsTab
                shortcuts={draft.shortcuts}
                boundShortcuts={state.boundShortcuts}
                daemonRunning={state.daemonRunning}
                onChange={(shortcuts) => setDraft({ ...draft, shortcuts })}
                onRefreshState={() => loadState(false)}
              />
            )}

            {activeTab === "behavior" && (
              <BehaviorTab
                limits={draft.limits}
                behavior={draft.behavior}
                autostartPath={state.autostartPath}
                autostartEnabled={state.autostartEnabled}
                onLimitsChange={(limits) => setDraft({ ...draft, limits })}
                onBehaviorChange={(behavior) => setDraft({ ...draft, behavior })}
              />
            )}

            {activeTab === "diagnostics" && <DiagnosticsTab state={state} />}
          </>
        )}
      </main>

      <footer className="footer-bar">
        <div className="footer-status">
          {saveFeedback ? (
            <span className={saveFeedback.ok ? "status-ok" : "status-err"}>
              {saveFeedback.text}
            </span>
          ) : isDirty ? (
            <span className="status-dirty">Alterações não salvas</span>
          ) : (
            <span className="status-clean">Configurações sincronizadas</span>
          )}
        </div>
        <div className="footer-actions">
          {isDirty && (
            <button
              type="button"
              className="btn-secondary"
              onClick={handleDiscard}
              disabled={saveBusy}
            >
              Descartar
            </button>
          )}
          <button
            type="button"
            onClick={handleSave}
            disabled={saveBusy || !draft || !isDirty}
          >
            {saveBusy ? "Salvando..." : "Salvar alterações"}
          </button>
        </div>
      </footer>
    </div>
  );
}

export default App;
