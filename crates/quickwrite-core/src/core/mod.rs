use serde::{Deserialize, Serialize};

/// Core writing operations supported in MVP v0.1, strictly separated (D-001).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

    pub fn label_pt(self) -> &'static str {
        match self {
            Operation::TranslatePtEn => "Traduzir PT → EN",
            Operation::FixPt => "Corrigir português",
            Operation::ImprovePrompt => "Melhorar prompt",
        }
    }
}

/// Execution mode separating direct GUI selection replacement from explicit clipboard-only
/// processing for terminals (`ptyxis`, `gnome-terminal` — D-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    DirectSelection,
    ExplicitClipboard,
}

/// Pair of `(Operation, ExecutionMode)` corresponding 1-to-1 with a GlobalShortcuts portal binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ShortcutAction {
    pub operation: Operation,
    pub mode: ExecutionMode,
}

impl ShortcutAction {
    pub const ALL: [ShortcutAction; 6] = [
        ShortcutAction {
            operation: Operation::TranslatePtEn,
            mode: ExecutionMode::DirectSelection,
        },
        ShortcutAction {
            operation: Operation::FixPt,
            mode: ExecutionMode::DirectSelection,
        },
        ShortcutAction {
            operation: Operation::ImprovePrompt,
            mode: ExecutionMode::DirectSelection,
        },
        ShortcutAction {
            operation: Operation::TranslatePtEn,
            mode: ExecutionMode::ExplicitClipboard,
        },
        ShortcutAction {
            operation: Operation::FixPt,
            mode: ExecutionMode::ExplicitClipboard,
        },
        ShortcutAction {
            operation: Operation::ImprovePrompt,
            mode: ExecutionMode::ExplicitClipboard,
        },
    ];

    pub const fn new(operation: Operation, mode: ExecutionMode) -> Self {
        Self { operation, mode }
    }

    pub fn shortcut_id(self) -> &'static str {
        match (self.operation, self.mode) {
            (Operation::TranslatePtEn, ExecutionMode::DirectSelection) => "translate-pt-en",
            (Operation::FixPt, ExecutionMode::DirectSelection) => "fix-pt",
            (Operation::ImprovePrompt, ExecutionMode::DirectSelection) => "improve-prompt",
            (Operation::TranslatePtEn, ExecutionMode::ExplicitClipboard) => {
                "clipboard-translate-pt-en"
            }
            (Operation::FixPt, ExecutionMode::ExplicitClipboard) => "clipboard-fix-pt",
            (Operation::ImprovePrompt, ExecutionMode::ExplicitClipboard) => {
                "clipboard-improve-prompt"
            }
        }
    }

    pub fn from_shortcut_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.shortcut_id() == id)
    }

    pub fn portal_description(self) -> &'static str {
        match (self.operation, self.mode) {
            (Operation::TranslatePtEn, ExecutionMode::DirectSelection) => {
                "QuickWrite: Traduzir PT -> EN"
            }
            (Operation::FixPt, ExecutionMode::DirectSelection) => "QuickWrite: Corrigir Portugues",
            (Operation::ImprovePrompt, ExecutionMode::DirectSelection) => {
                "QuickWrite: Melhorar Prompt"
            }
            (Operation::TranslatePtEn, ExecutionMode::ExplicitClipboard) => {
                "QuickWrite (Clipboard): Traduzir PT -> EN"
            }
            (Operation::FixPt, ExecutionMode::ExplicitClipboard) => {
                "QuickWrite (Clipboard): Corrigir Portugues"
            }
            (Operation::ImprovePrompt, ExecutionMode::ExplicitClipboard) => {
                "QuickWrite (Clipboard): Melhorar Prompt"
            }
        }
    }
}

/// High-level runtime status surfaced in the system tray and Settings UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppStatus {
    Ready,
    NotConfigured,
    Processing,
    ConfigWarning,
    Error,
}

impl AppStatus {
    pub fn tray_label(self) -> &'static str {
        match self {
            AppStatus::Ready => "Status: Pronto (API)",
            AppStatus::NotConfigured => "Status: API não configurada",
            AppStatus::Processing => "Status: Processando...",
            AppStatus::ConfigWarning => "Status: Aviso na configuração",
            AppStatus::Error => "Status: Erro",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_six_shortcut_ids_bidirectionally() {
        assert_eq!(ShortcutAction::ALL.len(), 6);
        for action in ShortcutAction::ALL {
            let id = action.shortcut_id();
            assert_eq!(ShortcutAction::from_shortcut_id(id), Some(action));
            assert!(!action.portal_description().is_empty());
        }
        assert_eq!(ShortcutAction::from_shortcut_id("unknown"), None);
    }
}
