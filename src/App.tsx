import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { DiagnosticResult, FoundationStatus } from "./types/ipc";

function App() {
  const [status, setStatus] = useState<FoundationStatus | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [keyringResult, setKeyringResult] = useState<DiagnosticResult | null>(null);
  const [keyringBusy, setKeyringBusy] = useState(false);
  const [logResult, setLogResult] = useState<DiagnosticResult | null>(null);

  useEffect(() => {
    let active = true;
    invoke<FoundationStatus>("get_foundation_status")
      .then((data) => {
        if (active) {
          setStatus(data);
        }
      })
      .catch((err: unknown) => {
        if (active) {
          setLoadError(String(err));
        }
      });
    return () => {
      active = false;
    };
  }, []);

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
    <main className="container">
      <header className="header">
        <div>
          <h1>QuickWrite</h1>
          <p className="subtitle">Fundação Tauri 2 (Fase 2 — Diagnóstico de Configurações)</p>
        </div>
        {status && <span className="badge">{status.statusLabel}</span>}
      </header>

      <p className="hint">
        Fechar esta janela no <strong>X</strong> encerra o processo de interface (liberando 100% da
        memória do WebKitGTK/GPU) e mantém o daemon leve do QuickWrite rodando na barra superior.
      </p>

      {loadError && <div className="alert alert-error">Erro ao carregar estado: {loadError}</div>}

      {status?.configWarning && (
        <div className="alert alert-warn">
          <strong>Aviso de configuração:</strong> {status.configWarning}
        </div>
      )}

      {status && (
        <>
          <section className="card">
            <h2>Identidade e Processo</h2>
            <dl className="grid">
              <dt>App ID</dt>
              <dd><code>{status.appId}</code></dd>
              <dt>Versão / PID</dt>
              <dd><code>v{status.version}</code> · PID <code>{status.pid}</code></dd>
              <dt>Arquivo de config</dt>
              <dd>
                <code>{status.configPath}</code>
                {status.configCreatedDefault ? " (criado com padrões)" : ""}
              </dd>
              <dt>Diretório de logs</dt>
              <dd><code>{status.logDir}</code></dd>
              <dt>Restore token (0600)</dt>
              <dd><code>{status.restoreTokenPath}</code></dd>
            </dl>
          </section>

          <section className="card">
            <h2>Configuração Ativa (Resumo)</h2>
            <dl className="grid">
              <dt>Provedor de IA</dt>
              <dd>
                <strong>{status.config.provider.name || "OpenAI-compatible"}</strong> (
                <code>{status.config.provider.kind}</code>) ·{" "}
                <code>{status.config.provider.base_url}</code> · modelo{" "}
                <code>{status.config.provider.model}</code>
              </dd>
              <dt>Consentimento de privacidade</dt>
              <dd>
                {status.config.provider.privacy_acknowledged
                  ? "Confirmado (envio autorizado via HTTPS com chave no GNOME Keyring)"
                  : "Pendente (nenhum texto é enviado até confirmar e cadastrar a chave)"}
              </dd>
              <dt>Limites</dt>
              <dd>
                máx. <code>{status.config.limits.max_chars}</code> chars · timeout{" "}
                <code>{status.config.limits.timeout_ms} ms</code>
              </dd>
              <dt>Atalhos diretos (GUI)</dt>
              <dd>
                Traduzir: <code>{status.config.shortcuts.translate_pt_en}</code> · Corrigir:{" "}
                <code>{status.config.shortcuts.fix_pt}</code> · Prompt:{" "}
                <code>{status.config.shortcuts.improve_prompt}</code>
              </dd>
              <dt>Atalhos clipboard (Terminal)</dt>
              <dd>
                Traduzir: <code>{status.config.shortcuts.clipboard_translate_pt_en}</code> ·
                Corrigir: <code>{status.config.shortcuts.clipboard_fix_pt}</code> · Prompt:{" "}
                <code>{status.config.shortcuts.clipboard_improve_prompt}</code>
              </dd>
            </dl>
          </section>

          <section className="card">
            <h2>Verificações de Fundação</h2>
            <div className="actions">
              <button type="button" onClick={handleKeyringTest} disabled={keyringBusy}>
                {keyringBusy ? "Testando Keyring..." : "Testar GNOME Keyring (oo7)"}
              </button>
              <button type="button" onClick={handleLogTest}>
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
        </>
      )}
    </main>
  );
}

export default App;

