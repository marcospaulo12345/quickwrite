use ksni::menu::{MenuItem, StandardItem, SubMenu};
use ksni::{Icon, ToolTip, Tray};
use quickwrite_core::config::APP_ID;
use quickwrite_core::core::{AppStatus, ExecutionMode, Operation, ShortcutAction};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug)]
pub enum DaemonCommand {
    TriggerAction(ShortcutAction),
    CancelActive,
    RestoreLastOriginal,
    ReconnectPortals,
    OpenSettings { activation_token: Option<String> },
    Quit,
}

pub struct QuickWriteTray {
    status: AppStatus,
    status_detail: Option<String>,
    is_busy: bool,
    has_last_original: bool,
    icon_pixmap: Vec<Icon>,
    cmd_tx: UnboundedSender<DaemonCommand>,
}

impl QuickWriteTray {
    pub fn new(status: AppStatus, cmd_tx: UnboundedSender<DaemonCommand>) -> Self {
        Self {
            status,
            status_detail: None,
            is_busy: false,
            has_last_original: false,
            icon_pixmap: vec![build_argb32_icon(32, status)],
            cmd_tx,
        }
    }

    pub fn set_ui_state(
        &mut self,
        status: AppStatus,
        is_busy: bool,
        has_last_original: bool,
        status_detail: Option<String>,
    ) {
        if self.status != status {
            self.icon_pixmap = vec![build_argb32_icon(32, status)];
        }
        self.status = status;
        self.status_detail = status_detail.map(|d| truncate_detail(&d, 76));
        self.is_busy = is_busy;
        self.has_last_original = has_last_original;
    }
}

fn truncate_detail(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_owned()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn status_background_rgb(status: AppStatus) -> (u8, u8, u8) {
    match status {
        AppStatus::Ready => (20, 108, 148),
        AppStatus::Processing => (217, 119, 6),
        AppStatus::NotConfigured | AppStatus::ConfigWarning => (161, 98, 7),
        AppStatus::Error => (185, 28, 28),
    }
}

/// Renders a crisp 32x32 ARGB32 (big-endian) rounded badge with a white "Q" colored by status
/// for the StatusNotifierItem tray without pulling any image/GTK dependencies into the daemon.
fn build_argb32_icon(size: i32, status: AppStatus) -> Icon {
    let (bg_r, bg_g, bg_b) = status_background_rgb(status);
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    let size_f = size as f32;
    let cx = (size_f - 1.0) / 2.0;
    let cy = cx;
    let r_ring_out = size_f * 0.28;
    let r_ring_in = size_f * 0.16;

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let rx = (dx.abs() - size_f * 0.26).max(0.0);
            let ry = (dy.abs() - size_f * 0.26).max(0.0);
            let dist_bg = rx.hypot(ry);

            let (a, r, g, b) = if dist_bg <= size_f * 0.18 {
                let dist_c = dx.hypot(dy);
                let in_ring = dist_c >= r_ring_in && dist_c <= r_ring_out;
                let in_tail = dx > size_f * 0.06
                    && dy > size_f * 0.06
                    && (dx - dy).abs() < size_f * 0.065
                    && dist_c <= size_f * 0.34;
                if in_ring || in_tail {
                    (255u8, 248u8, 250u8, 252u8)
                } else {
                    (255u8, bg_r, bg_g, bg_b)
                }
            } else {
                (0u8, 0u8, 0u8, 0u8)
            };

            // StatusNotifierItem expects network byte order: A, R, G, B.
            data.extend_from_slice(&[a, r, g, b]);
        }
    }

    Icon {
        width: size,
        height: size,
        data,
    }
}

impl Tray for QuickWriteTray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        APP_ID.to_owned()
    }

    fn title(&self) -> String {
        "QuickWrite".to_owned()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icon_pixmap.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        let description = match &self.status_detail {
            Some(detail) => format!("{} — {detail}", self.status.tray_label()),
            None => self.status.tray_label().to_owned(),
        };
        ToolTip {
            title: "QuickWrite".to_owned(),
            description,
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let clipboard_submenu = SubMenu {
            label: "Processar clipboard (Terminal)".to_owned(),
            enabled: !self.is_busy,
            submenu: vec![
                StandardItem {
                    label: "Traduzir PT → EN".to_owned(),
                    activate: Box::new(|this: &mut Self| {
                        let _ =
                            this.cmd_tx
                                .send(DaemonCommand::TriggerAction(ShortcutAction::new(
                                    Operation::TranslatePtEn,
                                    ExecutionMode::ExplicitClipboard,
                                )));
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Corrigir português".to_owned(),
                    activate: Box::new(|this: &mut Self| {
                        let _ =
                            this.cmd_tx
                                .send(DaemonCommand::TriggerAction(ShortcutAction::new(
                                    Operation::FixPt,
                                    ExecutionMode::ExplicitClipboard,
                                )));
                    }),
                    ..Default::default()
                }
                .into(),
                StandardItem {
                    label: "Melhorar prompt".to_owned(),
                    activate: Box::new(|this: &mut Self| {
                        let _ =
                            this.cmd_tx
                                .send(DaemonCommand::TriggerAction(ShortcutAction::new(
                                    Operation::ImprovePrompt,
                                    ExecutionMode::ExplicitClipboard,
                                )));
                    }),
                    ..Default::default()
                }
                .into(),
            ],
            ..Default::default()
        };

        let mut items: Vec<MenuItem<Self>> = vec![
            StandardItem {
                label: self.status.tray_label().to_owned(),
                enabled: false,
                ..Default::default()
            }
            .into(),
        ];

        if let Some(ref detail) = self.status_detail {
            items.push(
                StandardItem {
                    label: format!("  {detail}"),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
        }

        items.extend([
            MenuItem::Separator,
            clipboard_submenu.into(),
            StandardItem {
                label: "Cancelar operação atual".to_owned(),
                enabled: self.is_busy,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(DaemonCommand::CancelActive);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Restaurar último original no clipboard".to_owned(),
                enabled: self.has_last_original && !self.is_busy,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(DaemonCommand::RestoreLastOriginal);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Abrir Configurações".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let token = ksni::current_xdg_activation_token();
                    let _ = this.cmd_tx.send(DaemonCommand::OpenSettings {
                        activation_token: token,
                    });
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Reconectar Portais".to_owned(),
                enabled: !self.is_busy,
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(DaemonCommand::ReconnectPortals);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Sair".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(DaemonCommand::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]);

        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_distinct_32x32_argb32_tray_icons_by_status() {
        let ready = build_argb32_icon(32, AppStatus::Ready);
        let processing = build_argb32_icon(32, AppStatus::Processing);
        let error = build_argb32_icon(32, AppStatus::Error);

        assert_eq!(ready.width, 32);
        assert_eq!(ready.height, 32);
        assert_eq!(ready.data.len(), 32 * 32 * 4);

        let center_offset = ((16 * 32) + 16) * 4;
        assert_eq!(ready.data[center_offset], 255);
        assert_ne!(
            &ready.data[center_offset..center_offset + 4],
            &processing.data[center_offset..center_offset + 4]
        );
        assert_ne!(
            &ready.data[center_offset..center_offset + 4],
            &error.data[center_offset..center_offset + 4]
        );
    }
}
