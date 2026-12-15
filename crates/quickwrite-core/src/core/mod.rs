use serde::{Deserialize, Serialize};

/// Core writing operations supported in MVP v0.1, strictly separated (D-001).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Operation {
    TranslatePtEn,
    FixPt,
    ImprovePrompt,
}

impl Operation {
    pub fn as_id(self) -> &'static str {
        match self {
            Operation::TranslatePtEn => "translate-pt-en",
            Operation::FixPt => "fix-pt",
            Operation::ImprovePrompt => "improve-prompt",
        }
    }
}

/// High-level runtime status surfaced in the system tray and Settings UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)]
pub enum AppStatus {
    IdleLocal,
    Processing,
    CloudActive,
    ConfigWarning,
    Error,
}

impl AppStatus {
    pub fn tray_label(self) -> &'static str {
        match self {
            AppStatus::IdleLocal => "Status: Local (Pronto)",
            AppStatus::Processing => "Status: Processando...",
            AppStatus::CloudActive => "Status: API externa ativa",
            AppStatus::ConfigWarning => "Status: Aviso na configuração",
            AppStatus::Error => "Status: Erro",
        }
    }
}
