import type { BehaviorConfig, LimitsConfig } from "../types/ipc";

interface BehaviorTabProps {
  limits: LimitsConfig;
  behavior: BehaviorConfig;
  autostartPath: string;
  autostartEnabled: boolean;
  onLimitsChange: (next: LimitsConfig) => void;
  onBehaviorChange: (next: BehaviorConfig) => void;
}

function parseIntSafe(raw: string, fallback: number): number {
  const parsed = Number.parseInt(raw, 10);
  return Number.isFinite(parsed) ? parsed : fallback;
}

export function BehaviorTab({
  limits,
  behavior,
  autostartPath,
  autostartEnabled,
  onLimitsChange,
  onBehaviorChange,
}: BehaviorTabProps) {
  return (
    <div className="tab-stack">
      <section className="card">
        <h2>Limites de Segurança e Desempenho</h2>
        <div className="form-grid two-col">
          <label className="field">
            <span>Teto de caracteres (1 – 100.000)</span>
            <input
              type="number"
              min={1}
              max={100000}
              step={500}
              value={limits.max_chars}
              onChange={(e) =>
                onLimitsChange({
                  ...limits,
                  max_chars: parseIntSafe(e.target.value, limits.max_chars),
                })
              }
            />
            <small className="field-help">
              Protege contra seleções acidentais de arquivos inteiros (padrão: 8.000).
            </small>
          </label>

          <label className="field">
            <span>Timeout da API em ms (1.000 – 120.000)</span>
            <input
              type="number"
              min={1000}
              max={120000}
              step={1000}
              value={limits.timeout_ms}
              onChange={(e) =>
                onLimitsChange({
                  ...limits,
                  timeout_ms: parseIntSafe(e.target.value, limits.timeout_ms),
                })
              }
            />
            <small className="field-help">
              Tempo máximo de espera antes de abortar sem alterar o texto (padrão: 15.000 ms).
            </small>
          </label>

          <label className="field">
            <span>Timeout de captura da seleção em ms (100 – 5.000)</span>
            <input
              type="number"
              min={100}
              max={5000}
              step={50}
              value={limits.capture_timeout_ms}
              onChange={(e) =>
                onLimitsChange({
                  ...limits,
                  capture_timeout_ms: parseIntSafe(e.target.value, limits.capture_timeout_ms),
                })
              }
            />
            <small className="field-help">
              Espera por <code>SelectionOwnerChanged</code> para detectar seleção vazia (padrão:
              400 ms).
            </small>
          </label>

          <label className="field">
            <span>Atraso para restaurar clipboard em ms (0 – 5.000)</span>
            <input
              type="number"
              min={0}
              max={5000}
              step={20}
              value={limits.clipboard_restore_delay_ms}
              onChange={(e) =>
                onLimitsChange({
                  ...limits,
                  clipboard_restore_delay_ms: parseIntSafe(
                    e.target.value,
                    limits.clipboard_restore_delay_ms,
                  ),
                })
              }
            />
            <small className="field-help">
              Margem após <code>SelectionTransfer</code> antes de devolver o clipboard anterior
              (padrão: 80 ms).
            </small>
          </label>
        </div>
      </section>

      <section className="card">
        <h2>Clipboard e Inicialização (XDG)</h2>
        <div className="checkbox-stack">
          <label className="checkbox-row">
            <input
              type="checkbox"
              checked={behavior.restore_clipboard}
              onChange={(e) =>
                onBehaviorChange({ ...behavior, restore_clipboard: e.target.checked })
              }
            />
            <span>
              <strong>Restaurar clipboard anterior (texto)</strong> após colagem direta confirmada
              em apps GUI.
            </span>
          </label>

          <label className="checkbox-row">
            <input
              type="checkbox"
              checked={behavior.autostart}
              onChange={(e) => onBehaviorChange({ ...behavior, autostart: e.target.checked })}
            />
            <span>
              <strong>Iniciar automaticamente com a sessão Ubuntu</strong> (autostart XDG em{" "}
              <code>{autostartPath}</code>).
            </span>
          </label>
          <p className="hint">
            Estado atual do arquivo XDG em disco:{" "}
            <strong>{autostartEnabled ? "Ativado (.desktop presente)" : "Desativado"}</strong>{" "}
            (aplicado ao clicar em <strong>Salvar alterações</strong>).
          </p>
        </div>
      </section>
    </div>
  );
}

