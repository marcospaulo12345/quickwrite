export interface ShortcutConfig {
  translate_pt_en: string;
  fix_pt: string;
  improve_prompt: string;
}

export interface LimitsConfig {
  max_chars: number;
  timeout_ms: number;
  clipboard_restore_delay_ms: number;
}

export interface LocalProviderConfig {
  kind: "ollama" | "open_ai_compat";
  base_url: string;
  model: string;
  keep_alive: string;
}

export interface ExternalProviderConfig {
  enabled: boolean;
  name: string;
  base_url: string;
  model: string;
  privacy_acknowledged: boolean;
}

export interface BehaviorConfig {
  restore_clipboard: boolean;
  autostart: boolean;
}

export interface AppConfig {
  shortcuts: ShortcutConfig;
  limits: LimitsConfig;
  local_provider: LocalProviderConfig;
  external_provider: ExternalProviderConfig;
  behavior: BehaviorConfig;
}

export interface FoundationStatus {
  appId: string;
  version: string;
  pid: number;
  statusLabel: string;
  configPath: string;
  configCreatedDefault: boolean;
  configWarning: string | null;
  logDir: string;
  restoreTokenPath: string;
  config: AppConfig;
}

export interface DiagnosticResult {
  ok: boolean;
  message: string;
}

