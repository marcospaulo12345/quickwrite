import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type {
  ApiKeyStatusResult,
  ConnectionTestResult,
  ProviderConfig,
} from "../types/ipc";

interface ProviderTabProps {
  provider: ProviderConfig;
  timeoutMs: number;
  hasApiKey: boolean;
  onChange: (next: ProviderConfig) => void;
  onApiKeyStatusChanged: (hasKey: boolean) => void;
}

interface ProviderPreset {
  id: string;
  label: string;
  name: string;
  baseUrl: string;
  defaultModel: string;
  privacyNote: string;
}

const PRESETS: ProviderPreset[] = [
  {
    id: "groq",
    label: "Groq (Recomendado)",
    name: "Groq",
    baseUrl: "https://api.groq.com/openai/v1",
    defaultModel: "openai/gpt-oss-120b",
    privacyNote:
      "A Groq não usa prompts do plano gratuito para treino de modelos segundo seus termos atuais.",
  },
  {
    id: "openrouter",
    label: "OpenRouter",
    name: "OpenRouter",
    baseUrl: "https://openrouter.ai/api/v1",
    defaultModel: "openai/gpt-oss-120b",
    privacyNote:
      "No OpenRouter, configure sua conta com retenção zero (ZDR / bloqueio de logging de prompts).",
  },
  {
    id: "custom",
    label: "Personalizado",
    name: "Custom",
    baseUrl: "https://",
    defaultModel: "",
    privacyNote:
      "Verifique a política de privacidade e retenção de dados do provedor OpenAI-compatible escolhido.",
  },
];

const GROQ_SUGGESTED_MODELS = [
  { id: "openai/gpt-oss-120b", note: "Padrão — 18/18, melhor PT-BR (~649 ms)" },
  { id: "qwen/qwen3.8-27b", note: "Ultrarrápido — 18/18 (~388 ms)" },
];

function isInsecureRemoteHttp(rawUrl: string): boolean {
  const trimmed = rawUrl.trim();
  if (!trimmed.toLowerCase().startsWith("http://")) {
    return false;
  }
  try {
    const parsed = new URL(trimmed);
    const host = parsed.hostname.toLowerCase();
    return host !== "localhost" && host !== "127.0.0.1" && host !== "::1" && host !== "[::1]";
  } catch {
    return true;
  }
}

export function ProviderTab({
  provider,
  timeoutMs,
  hasApiKey,
  onChange,
  onApiKeyStatusChanged,
}: ProviderTabProps) {
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [keyBusy, setKeyBusy] = useState(false);
  const [keyFeedback, setKeyFeedback] = useState<{ ok: boolean; text: string } | null>(null);

  const [modelsBusy, setModelsBusy] = useState(false);
  const [availableModels, setAvailableModels] = useState<string[]>([]);
  const [modelsError, setModelsError] = useState<string | null>(null);

  const [testBusy, setTestBusy] = useState(false);
  const [testFeedback, setTestFeedback] = useState<{ ok: boolean; text: string } | null>(null);

  const insecureUrl = isInsecureRemoteHttp(provider.base_url);
  const activePreset = PRESETS.find(
    (p) => p.baseUrl !== "https://" && provider.base_url.trim().startsWith(p.baseUrl),
  );

  function applyPreset(preset: ProviderPreset) {
    onChange({
      ...provider,
      name: preset.name,
      base_url: preset.baseUrl === "https://" ? provider.base_url : preset.baseUrl,
      model: preset.defaultModel || provider.model,
    });
    setAvailableModels([]);
    setModelsError(null);
    setTestFeedback(null);
  }

  async function handleSaveApiKey() {
    if (!apiKeyDraft.trim()) {
      setKeyFeedback({ ok: false, text: "Digite ou cole sua chave antes de salvar." });
      return;
    }
    setKeyBusy(true);
    setKeyFeedback(null);
    try {
      const res = await invoke<ApiKeyStatusResult>("save_api_key", { apiKey: apiKeyDraft });
      setApiKeyDraft("");
      onApiKeyStatusChanged(res.hasApiKey);
      setKeyFeedback({ ok: true, text: res.message });
    } catch (err: unknown) {
      setKeyFeedback({ ok: false, text: String(err) });
    } finally {
      setKeyBusy(false);
    }
  }

  async function handleDeleteApiKey() {
    setKeyBusy(true);
    setKeyFeedback(null);
    try {
      const res = await invoke<ApiKeyStatusResult>("delete_api_key");
      onApiKeyStatusChanged(res.hasApiKey);
      setKeyFeedback({ ok: true, text: res.message });
    } catch (err: unknown) {
      setKeyFeedback({ ok: false, text: String(err) });
    } finally {
      setKeyBusy(false);
    }
  }

  async function handleFetchModels() {
    setModelsBusy(true);
    setModelsError(null);
    try {
      const list = await invoke<string[]>("fetch_provider_models", {
        baseUrl: provider.base_url,
        apiKeyOverride: apiKeyDraft.trim() ? apiKeyDraft.trim() : null,
        timeoutMs,
      });
      setAvailableModels(list);
      if (list.length === 0) {
        setModelsError("O endpoint /models retornou uma lista vazia.");
      }
    } catch (err: unknown) {
      setModelsError(String(err));
    } finally {
      setModelsBusy(false);
    }
  }

  async function handleTestConnection() {
    setTestBusy(true);
    setTestFeedback(null);
    try {
      const res = await invoke<ConnectionTestResult>("test_connection", {
        provider,
        apiKeyOverride: apiKeyDraft.trim() ? apiKeyDraft.trim() : null,
        timeoutMs,
      });
      setTestFeedback({
        ok: res.sampleOk,
        text: `Conexão validada com ${res.modelId} em ${res.latencyMs} ms (micro-tradução OK).`,
      });
    } catch (err: unknown) {
      setTestFeedback({ ok: false, text: String(err) });
    } finally {
      setTestBusy(false);
    }
  }

  return (
    <div className="tab-stack">
      <section className="card">
        <h2>Provedor OpenAI-compatible</h2>
        <div className="preset-row" role="group" aria-label="Presets de provedor">
          {PRESETS.map((preset) => (
            <button
              key={preset.id}
              type="button"
              className={`chip-btn ${activePreset?.id === preset.id ? "chip-active" : ""}`}
              onClick={() => applyPreset(preset)}
            >
              {preset.label}
            </button>
          ))}
        </div>

        <div className="form-grid">
          <label className="field">
            <span>Nome do provedor</span>
            <input
              type="text"
              value={provider.name}
              onChange={(e) => onChange({ ...provider, name: e.target.value })}
              placeholder="Groq"
            />
          </label>

          <label className="field">
            <span>Base URL (HTTPS obrigatório para hosts externos)</span>
            <input
              type="url"
              value={provider.base_url}
              onChange={(e) => onChange({ ...provider, base_url: e.target.value })}
              placeholder="https://api.groq.com/openai/v1"
              spellCheck={false}
            />
            {insecureUrl && (
              <small className="field-error">
                HTTP não é permitido para hosts externos — use <code>https://</code> (HTTP só é
                aceito em <code>localhost</code> / <code>127.0.0.1</code>).
              </small>
            )}
          </label>

          <div className="field">
            <label htmlFor="provider-model-input">
              <span>Modelo</span>
            </label>
            <div className="inline-row">
              <input
                id="provider-model-input"
                type="text"
                value={provider.model}
                onChange={(e) => onChange({ ...provider, model: e.target.value })}
                placeholder="openai/gpt-oss-120b"
                spellCheck={false}
              />
              <button
                type="button"
                className="btn-secondary"
                onClick={handleFetchModels}
                disabled={modelsBusy || insecureUrl}
              >
                {modelsBusy ? "Carregando..." : "Carregar modelos"}
              </button>
            </div>

            {activePreset?.id === "groq" && (
              <div className="chip-suggestions">
                {GROQ_SUGGESTED_MODELS.map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    className={`chip-btn chip-small ${provider.model === item.id ? "chip-active" : ""}`}
                    onClick={() => onChange({ ...provider, model: item.id })}
                    title={item.note}
                  >
                    <code>{item.id}</code>
                  </button>
                ))}
              </div>
            )}

            {availableModels.length > 0 && (
              <label className="field-sub">
                <span>Modelos disponíveis na sua conta ({availableModels.length}):</span>
                <select
                  value={availableModels.includes(provider.model) ? provider.model : ""}
                  onChange={(e) => {
                    if (e.target.value) {
                      onChange({ ...provider, model: e.target.value });
                    }
                  }}
                >
                  <option value="">Selecionar modelo da lista...</option>
                  {availableModels.map((id) => (
                    <option key={id} value={id}>
                      {id}
                    </option>
                  ))}
                </select>
              </label>
            )}

            {modelsError && <div className="alert alert-error">{modelsError}</div>}
          </div>
        </div>
      </section>

      <section className="card">
        <div className="card-header-row">
          <h2>Chave de API (GNOME Keyring)</h2>
          <span className={`pill ${hasApiKey ? "pill-ok" : "pill-warn"}`}>
            {hasApiKey ? "Cadastrada no Keyring" : "Não cadastrada"}
          </span>
        </div>
        <p className="hint">
          A chave é salva exclusivamente no GNOME Keyring (<code>oo7</code>), nunca em{" "}
          <code>config.toml</code> ou logs, e não é exibida de volta na interface.
        </p>

        <div className="inline-row">
          <input
            type="password"
            value={apiKeyDraft}
            onChange={(e) => setApiKeyDraft(e.target.value)}
            placeholder={
              hasApiKey ? "Cole uma nova chave para substituir..." : "Cole sua chave de API..."
            }
            autoComplete="off"
            spellCheck={false}
          />
          <button
            type="button"
            onClick={handleSaveApiKey}
            disabled={keyBusy || !apiKeyDraft.trim()}
          >
            {keyBusy ? "Salvando..." : "Salvar chave"}
          </button>
          {hasApiKey && (
            <button
              type="button"
              className="btn-danger"
              onClick={handleDeleteApiKey}
              disabled={keyBusy}
            >
              Remover
            </button>
          )}
        </div>

        {keyFeedback && (
          <div className={`alert ${keyFeedback.ok ? "alert-ok" : "alert-error"}`}>
            {keyFeedback.text}
          </div>
        )}
      </section>

      <section className="card">
        <h2>Privacidade e Teste de Conexão</h2>
        <div className="privacy-box">
          <p>
            <strong>Aviso de envio externo:</strong> ao acionar um atalho, o texto selecionado (com
            blocos <code>```...```</code> e URLs mascarados localmente antes do envio) será enviado
            via HTTPS para <code>{provider.base_url || "(URL não informada)"}</code>. Nenhum texto é
            salvo em disco ou logs.
          </p>
          <p className="hint">
            {activePreset?.privacyNote ??
              "Revise os termos de retenção e treino do provedor antes de habilitar."}
          </p>
          <label className="checkbox-row">
            <input
              type="checkbox"
              checked={provider.privacy_acknowledged}
              onChange={(e) =>
                onChange({ ...provider, privacy_acknowledged: e.target.checked })
              }
            />
            <span>
              Entendo que o texto selecionado será enviado via HTTPS para o provedor configurado.
            </span>
          </label>
        </div>

        <div className="actions">
          <button
            type="button"
            className="btn-secondary"
            onClick={handleTestConnection}
            disabled={testBusy || insecureUrl || !provider.model.trim()}
          >
            {testBusy ? "Testando conexão..." : "Testar conexão (micro-tradução)"}
          </button>
        </div>

        {testFeedback && (
          <div className={`alert ${testFeedback.ok ? "alert-ok" : "alert-error"}`}>
            {testFeedback.text}
          </div>
        )}
      </section>
    </div>
  );
}

