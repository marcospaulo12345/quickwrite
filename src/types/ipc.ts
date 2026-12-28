export interface ShortcutConfig {
  translate_pt_en: string;
  fix_pt: string;
  improve_prompt: string;
  clipboard_translate_pt_en: string;
  clipboard_fix_pt: string;
  clipboard_improve_prompt: string;
}

export interface LimitsConfig {
  max_chars: number;
  timeout_ms: number;
  clipboard_restore_delay_ms: number;
  capture_timeout_ms: number;
}

export interface ProviderConfig {
  kind: "openai_compat";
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
  provider: ProviderConfig;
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

