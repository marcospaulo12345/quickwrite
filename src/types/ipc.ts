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

export interface BoundShortcutInfo {
  id: string;
  description: string;
  trigger: string;
}

export interface SettingsStatePayload {
  appId: string;
  version: string;
  pid: number;
  statusLabel: string;
  configPath: string;
  configCreatedDefault: boolean;
  configWarning: string | null;
  logDir: string;
  restoreTokenPath: string;
  autostartPath: string;
  autostartEnabled: boolean;
  hasApiKey: boolean;
  daemonRunning: boolean;
  boundShortcuts: BoundShortcutInfo[];
  config: AppConfig;
}

export interface SaveSettingsResult {
  statusLabel: string;
  daemonNotified: boolean;
  autostartEnabled: boolean;
  message: string;
}

export interface ApiKeyStatusResult {
  hasApiKey: boolean;
  daemonNotified: boolean;
  message: string;
}

export interface ConnectionTestResult {
  modelId: string;
  latencyMs: number;
  sampleOk: boolean;
}

export interface DiagnosticResult {
  ok: boolean;
  message: string;
}
