pub mod autostart;

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use crate::core::{ExecutionMode, Operation, ShortcutAction};

pub const APP_ID: &str = "io.github.marcospaulo12345.QuickWrite";
pub const DEFAULT_MAX_CHARS: usize = 8_000;
pub const DEFAULT_TIMEOUT_MS: u64 = 15_000;
pub const DEFAULT_CLIPBOARD_RESTORE_DELAY_MS: u64 = 80;
pub const DEFAULT_CAPTURE_TIMEOUT_MS: u64 = 400;
pub const DEFAULT_PROVIDER_NAME: &str = "Groq";
pub const DEFAULT_PROVIDER_BASE_URL: &str = "https://api.groq.com/openai/v1";
pub const DEFAULT_PROVIDER_MODEL: &str = "openai/gpt-oss-120b";

pub const IPC_CMD_OPEN_SETTINGS: &str = "OPEN_SETTINGS";
pub const IPC_CMD_CONFIG_UPDATED: &str = "CONFIG_UPDATED";
pub const IPC_CMD_GET_BOUND_SHORTCUTS: &str = "GET_BOUND_SHORTCUTS";
pub const IPC_CMD_CONFIGURE_SHORTCUTS: &str = "CONFIGURE_SHORTCUTS";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoundShortcutInfo {
    pub id: String,
    pub description: String,
    pub trigger: String,
}

pub fn encode_bound_shortcuts(items: &[BoundShortcutInfo]) -> String {
    serde_json::to_string(items).unwrap_or_else(|_| "[]".to_owned())
}

pub fn decode_bound_shortcuts(raw: &str) -> Vec<BoundShortcutInfo> {
    serde_json::from_str(raw).unwrap_or_default()
}

pub fn default_daemon_socket_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(runtime_dir).join("quickwrite.sock");
    }
    PathBuf::from("/tmp").join(format!("quickwrite-{}.sock", std::process::id()))
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file: {0}")]
    Read(#[from] std::io::Error),
    #[error("invalid TOML syntax in config file: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("failed to serialize config: {0}")]
    Serialize(#[from] toml::ser::Error),
    #[error("invalid URL '{url}': {reason}")]
    InvalidUrl { url: String, reason: String },
    #[error("provider URL '{0}' must not embed credentials")]
    CredentialsInUrl(String),
    #[error(
        "external provider URL '{0}' must use https:// (http:// is only allowed for localhost/127.0.0.1/::1)"
    )]
    InsecureExternalUrl(String),
    #[error("provider model cannot be empty when privacy_acknowledged is enabled")]
    EmptyModel,
    #[error("invalid limit '{field}': {reason}")]
    InvalidLimit { field: &'static str, reason: String },
    #[error("restore token cannot be empty")]
    EmptyRestoreToken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutConfig {
    pub translate_pt_en: String,
    pub fix_pt: String,
    pub improve_prompt: String,
    pub clipboard_translate_pt_en: String,
    pub clipboard_fix_pt: String,
    pub clipboard_improve_prompt: String,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            translate_pt_en: "<Super><Alt>t".to_owned(),
            fix_pt: "<Super><Alt>c".to_owned(),
            improve_prompt: "<Super><Alt>p".to_owned(),
            clipboard_translate_pt_en: "<Super><Alt><Shift>t".to_owned(),
            clipboard_fix_pt: "<Super><Alt><Shift>c".to_owned(),
            clipboard_improve_prompt: "<Super><Alt><Shift>p".to_owned(),
        }
    }
}

impl ShortcutConfig {
    pub fn trigger_for(&self, action: ShortcutAction) -> &str {
        match (action.operation, action.mode) {
            (Operation::TranslatePtEn, ExecutionMode::DirectSelection) => &self.translate_pt_en,
            (Operation::FixPt, ExecutionMode::DirectSelection) => &self.fix_pt,
            (Operation::ImprovePrompt, ExecutionMode::DirectSelection) => &self.improve_prompt,
            (Operation::TranslatePtEn, ExecutionMode::ExplicitClipboard) => {
                &self.clipboard_translate_pt_en
            }
            (Operation::FixPt, ExecutionMode::ExplicitClipboard) => &self.clipboard_fix_pt,
            (Operation::ImprovePrompt, ExecutionMode::ExplicitClipboard) => {
                &self.clipboard_improve_prompt
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LimitsConfig {
    pub max_chars: usize,
    pub timeout_ms: u64,
    pub clipboard_restore_delay_ms: u64,
    pub capture_timeout_ms: u64,
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_chars: DEFAULT_MAX_CHARS,
            timeout_ms: DEFAULT_TIMEOUT_MS,
            clipboard_restore_delay_ms: DEFAULT_CLIPBOARD_RESTORE_DELAY_MS,
            capture_timeout_ms: DEFAULT_CAPTURE_TIMEOUT_MS,
        }
    }
}

/// Extensible provider backend kind.
///
/// Phase 3 operates API-only via `OpenAiCompat`, keeping this enum ready to support
/// a local backend (e.g. Ollama) in the future without breaking the config schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProviderKind {
    #[default]
    #[serde(rename = "openai_compat")]
    OpenAiCompat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub name: String,
    pub base_url: String,
    pub model: String,
    pub privacy_acknowledged: bool,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            kind: ProviderKind::OpenAiCompat,
            name: DEFAULT_PROVIDER_NAME.to_owned(),
            base_url: DEFAULT_PROVIDER_BASE_URL.to_owned(),
            model: DEFAULT_PROVIDER_MODEL.to_owned(),
            privacy_acknowledged: false,
        }
    }
}

impl ProviderConfig {
    /// Returns true when the non-secret provider config is ready to send requests
    /// (API key presence is verified separately via `SecretStore`).
    pub fn is_ready_for_requests(&self) -> bool {
        self.privacy_acknowledged
            && !self.base_url.trim().is_empty()
            && !self.model.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BehaviorConfig {
    pub restore_clipboard: bool,
    pub autostart: bool,
}

impl Default for BehaviorConfig {
    fn default() -> Self {
        Self {
            restore_clipboard: true,
            autostart: false,
        }
    }
}

/// Persistent non-sensitive application configuration (`~/.config/quickwrite/config.toml`).
///
/// NOTE: API keys MUST NEVER be added to this struct; they live exclusively in GNOME Keyring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub shortcuts: ShortcutConfig,
    pub limits: LimitsConfig,
    pub provider: ProviderConfig,
    pub behavior: BehaviorConfig,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedConfig {
    pub config: AppConfig,
    pub path: PathBuf,
    pub created_default: bool,
    /// Present when an existing file could not be parsed or validated; the file on disk is
    /// deliberately preserved untouched so the user's edits are never lost.
    pub warning: Option<String>,
}

/// Validates provider endpoint URL policy:
/// - `https://` is allowed for any valid host.
/// - `http://` is allowed ONLY for loopback hosts (`localhost`, `127.0.0.1`, `[::1]`)
///   when `allow_loopback_http` is true.
/// - Embedded URL credentials (`user:pass@host`) are always rejected.
pub fn validate_url_policy(raw_url: &str, allow_loopback_http: bool) -> Result<(), ConfigError> {
    let parsed = Url::parse(raw_url).map_err(|err| ConfigError::InvalidUrl {
        url: raw_url.to_owned(),
        reason: err.to_string(),
    })?;

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ConfigError::CredentialsInUrl(raw_url.to_owned()));
    }

    let host = parsed.host_str().ok_or_else(|| ConfigError::InvalidUrl {
        url: raw_url.to_owned(),
        reason: "missing host".to_owned(),
    })?;

    match parsed.scheme() {
        "https" => Ok(()),
        "http" => {
            let is_loopback =
                host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]";
            if allow_loopback_http && is_loopback {
                Ok(())
            } else {
                Err(ConfigError::InsecureExternalUrl(raw_url.to_owned()))
            }
        }
        other => Err(ConfigError::InvalidUrl {
            url: raw_url.to_owned(),
            reason: format!("unsupported scheme '{other}'"),
        }),
    }
}

/// Returns true if the URL points to a remote (non-loopback) host.
pub fn is_remote_url(raw_url: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_url) else {
        return true;
    };
    let Some(host) = parsed.host_str() else {
        return true;
    };
    !(host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "[::1]")
}

impl AppConfig {
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.limits.max_chars == 0 || self.limits.max_chars > 100_000 {
            return Err(ConfigError::InvalidLimit {
                field: "limits.max_chars",
                reason: "must be between 1 and 100000".to_owned(),
            });
        }
        if self.limits.timeout_ms < 1_000 || self.limits.timeout_ms > 120_000 {
            return Err(ConfigError::InvalidLimit {
                field: "limits.timeout_ms",
                reason: "must be between 1000 and 120000 ms".to_owned(),
            });
        }
        if self.limits.clipboard_restore_delay_ms > 5_000 {
            return Err(ConfigError::InvalidLimit {
                field: "limits.clipboard_restore_delay_ms",
                reason: "must be <= 5000 ms".to_owned(),
            });
        }
        if self.limits.capture_timeout_ms < 100 || self.limits.capture_timeout_ms > 5_000 {
            return Err(ConfigError::InvalidLimit {
                field: "limits.capture_timeout_ms",
                reason: "must be between 100 and 5000 ms".to_owned(),
            });
        }

        validate_url_policy(self.provider.base_url.trim(), true)?;

        if self.provider.privacy_acknowledged && self.provider.model.trim().is_empty() {
            return Err(ConfigError::EmptyModel);
        }

        Ok(())
    }
}

pub fn default_config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("quickwrite")
}

pub fn default_config_path() -> PathBuf {
    default_config_dir().join("config.toml")
}

pub fn default_state_dir() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("quickwrite")
}

pub fn default_restore_token_path() -> PathBuf {
    default_state_dir().join("restore_token")
}

pub fn load_or_create_at(path: &Path) -> LoadedConfig {
    match fs::read_to_string(path) {
        Ok(raw) => match toml::from_str::<AppConfig>(&raw) {
            Ok(cfg) => match cfg.validate() {
                Ok(()) => LoadedConfig {
                    config: cfg,
                    path: path.to_path_buf(),
                    created_default: false,
                    warning: None,
                },
                Err(err) => LoadedConfig {
                    config: AppConfig::default(),
                    path: path.to_path_buf(),
                    created_default: false,
                    warning: Some(format!(
                        "Configuração inválida em {} (arquivo mantido intacto, usando padrões em memória): {err}",
                        path.display()
                    )),
                },
            },
            Err(err) => LoadedConfig {
                config: AppConfig::default(),
                path: path.to_path_buf(),
                created_default: false,
                warning: Some(format!(
                    "Erro de sintaxe TOML em {} (arquivo mantido intacto, usando padrões em memória): {err}",
                    path.display()
                )),
            },
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let default_cfg = AppConfig::default();
            match save_at(path, &default_cfg) {
                Ok(()) => LoadedConfig {
                    config: default_cfg,
                    path: path.to_path_buf(),
                    created_default: true,
                    warning: None,
                },
                Err(write_err) => LoadedConfig {
                    config: default_cfg,
                    path: path.to_path_buf(),
                    created_default: false,
                    warning: Some(format!(
                        "Não foi possível criar {} (usando padrões em memória): {write_err}",
                        path.display()
                    )),
                },
            }
        }
        Err(err) => LoadedConfig {
            config: AppConfig::default(),
            path: path.to_path_buf(),
            created_default: false,
            warning: Some(format!(
                "Não foi possível ler {} (usando padrões em memória): {err}",
                path.display()
            )),
        },
    }
}

pub fn save_at(path: &Path, config: &AppConfig) -> Result<(), ConfigError> {
    config.validate()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let serialized = toml::to_string_pretty(config)?;
    let tmp_path = path.with_extension("toml.tmp");
    fs::write(&tmp_path, serialized)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[allow(dead_code)]
pub fn save_restore_token_at(path: &Path, token: &str) -> Result<(), ConfigError> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::EmptyRestoreToken);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = path.with_extension("tmp");
    fs::write(&tmp_path, format!("{trimmed}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

#[allow(dead_code)]
pub fn load_restore_token_at(path: &Path) -> Result<Option<String>, ConfigError> {
    match fs::read_to_string(path) {
        Ok(raw) => {
            let trimmed = raw.trim().to_owned();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed))
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(ConfigError::Read(err)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "quickwrite-cfg-test-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn creates_default_config_and_reloads_cleanly() {
        let dir = unique_temp_dir("default");
        let path = dir.join("config.toml");

        let loaded = load_or_create_at(&path);
        assert!(loaded.created_default);
        assert!(loaded.warning.is_none());
        assert_eq!(loaded.config, AppConfig::default());
        assert!(path.exists());

        let serialized = fs::read_to_string(&path).unwrap();
        assert!(!serialized.contains("api_key"));

        let reloaded = load_or_create_at(&path);
        assert!(!reloaded.created_default);
        assert!(reloaded.warning.is_none());
        assert_eq!(reloaded.config, AppConfig::default());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preserves_corrupted_config_file_without_overwriting() {
        let dir = unique_temp_dir("corrupt");
        let path = dir.join("config.toml");
        fs::create_dir_all(&dir).unwrap();
        let broken = "this is = [not valid toml\n";
        fs::write(&path, broken).unwrap();

        let loaded = load_or_create_at(&path);
        assert!(!loaded.created_default);
        assert!(loaded.warning.is_some());
        assert_eq!(loaded.config, AppConfig::default());
        // Original broken file MUST remain untouched on disk!
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn enforces_https_on_external_urls_and_loopback_on_local_http() {
        assert!(validate_url_policy("https://api.groq.com/openai/v1", true).is_ok());
        assert!(validate_url_policy("http://127.0.0.1:8080/v1", true).is_ok());
        assert!(validate_url_policy("http://localhost:8080/v1", true).is_ok());
        assert!(validate_url_policy("http://[::1]:8080/v1", true).is_ok());
        assert!(matches!(
            validate_url_policy("http://192.168.1.20:8080/v1", true),
            Err(ConfigError::InsecureExternalUrl(_))
        ));
        assert!(matches!(
            validate_url_policy("http://api.groq.com/openai/v1", true),
            Err(ConfigError::InsecureExternalUrl(_))
        ));
        assert!(matches!(
            validate_url_policy("https://user:secret@api.groq.com/openai/v1", true),
            Err(ConfigError::CredentialsInUrl(_))
        ));
        assert!(matches!(
            validate_url_policy("http://127.0.0.1:8080", false),
            Err(ConfigError::InsecureExternalUrl(_))
        ));
    }

    #[test]
    fn rejects_invalid_external_url_on_save_and_preserves_invalid_file_on_load() {
        let dir = unique_temp_dir("ext-http");
        let path = dir.join("config.toml");

        let mut cfg = AppConfig::default();
        cfg.provider.privacy_acknowledged = true;
        cfg.provider.base_url = "http://api.example.com/v1".to_owned();
        assert!(matches!(
            save_at(&path, &cfg),
            Err(ConfigError::InsecureExternalUrl(_))
        ));
        assert!(!path.exists());

        cfg.provider.base_url = "https://api.groq.com/openai/v1".to_owned();
        cfg.provider.model = "   ".to_owned();
        assert!(matches!(save_at(&path, &cfg), Err(ConfigError::EmptyModel)));
        assert!(!path.exists());

        // Manually written insecure external URL must produce warning without clobbering disk.
        fs::create_dir_all(&dir).unwrap();
        let manual =
            "[provider]\nprivacy_acknowledged = true\nbase_url = \"http://api.example.com\"\n";
        fs::write(&path, manual).unwrap();
        let loaded = load_or_create_at(&path);
        assert!(loaded.warning.is_some());
        assert_eq!(fs::read_to_string(&path).unwrap(), manual);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_restore_token_with_0600_permissions() {
        let dir = unique_temp_dir("token");
        let path = dir.join("restore_token");

        assert_eq!(load_restore_token_at(&path).unwrap(), None);
        assert!(matches!(
            save_restore_token_at(&path, "   "),
            Err(ConfigError::EmptyRestoreToken)
        ));

        save_restore_token_at(&path, "tok_abc123").unwrap();
        assert_eq!(
            load_restore_token_at(&path).unwrap(),
            Some("tok_abc123".to_owned())
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
