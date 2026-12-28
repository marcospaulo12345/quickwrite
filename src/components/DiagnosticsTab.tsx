import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DiagnosticResult, SettingsStatePayload } from "../types/ipc";

interface DiagnosticsTabProps {
  state: SettingsStatePayload;
}

export function DiagnosticsTab({ state }: DiagnosticsTabProps) {
  const [keyringBusy, setKeyringBusy] = useState(false);
  const [keyringResult, setKeyringResult] = useState<DiagnosticResult | null>(null);
  const [logResult, setLogResult] = useState<DiagnosticResult | null>(null);

  async function handleKeyringTest() {
    setKeyringBusy(true);
    setKeyringResult(null);
    try {
      const res = await invoke<DiagnosticResult>("check_keyring_roundtrip");
      setKeyringResult(res);
    } catch (err: unknown) {
      setKeyringResult({ ok: false, message: String(err) });
    } finally {
      setKeyringBusy(false);
    }
  }

  async function handleLogTest() {
    try {
      const res = await invoke<DiagnosticResult>("emit_test_audit_log");
      setLogResult(res);
    } catch (err: unknown) {
      setLogResult({ ok: false, message: String(err) });
    }
  }

  return (
    <div className="tab-stack">
      <section className="card">
        <h2>Identidade, Processo e Caminhos XDG</h2>
        <dl className="grid">
          <dt>App ID</dt>
          <dd>
            <code>{state.appId}</code>
          </dd>
          <dt>Versão / PID (UI)</dt>
          <dd>
            <code>v{state.version}</code> · PID <code>{state.pid}</code>
          </dd>
          <dt>Daemon em segundo plano</dt>
          <dd>{state.daemonRunning ? "Conectado via Unix socket (0600)" : "Não detectado"}</dd>
          <dt>Configuração</dt>
          <dd>
            <code>{state.configPath}</code>
            {state.configCreatedDefault ? " (criado com padrões)" : ""}
          </dd>
          <dt>Diretório de logs</dt>
          <dd>
            <code>{state.logDir}</code>
          </dd>
          <dt>Restore token (0600)</dt>
          <dd>
            <code>{state.restoreTokenPath}</code>
          </dd>
          <dt>Autostart XDG</dt>
          <dd>
            <code>{state.autostartPath}</code> ({state.autostartEnabled ? "ativo" : "desativado"})
          </dd>
        </dl>
      </section>

      <section className="card">
        <h2>Verificações de Segurança e Memória</h2>
        <p className="hint">
          Fechar esta janela no <strong>X</strong> encerra o subprocesso{" "}
          <code>quickwrite-settings</code>, devolvendo 100% da memória do WebKitGTK/GPU ao sistema
          enquanto o daemon leve permanece na barra superior.
        </p>
        <div className="actions">
          <button
            type="button"
            className="btn-secondary"
            onClick={handleKeyringTest}
            disabled={keyringBusy}
          >
            {keyringBusy ? "Testando Keyring..." : "Testar GNOME Keyring (oo7)"}
          </button>
          <button type="button" className="btn-secondary" onClick={handleLogTest}>
            Registrar log de auditoria (teste)
          </button>
        </div>

        {keyringResult && (
          <div className={`alert ${keyringResult.ok ? "alert-ok" : "alert-error"}`}>
            {keyringResult.message}
          </div>
        )}
        {logResult && (
          <div className={`alert ${logResult.ok ? "alert-ok" : "alert-error"}`}>
            {logResult.message}
          </div>
        )}
      </section>
    </div>
  );
}

