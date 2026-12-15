use ksni::menu::{MenuItem, StandardItem};
use ksni::{Icon, ToolTip, Tray};
use quickwrite_core::config::APP_ID;
use quickwrite_core::core::AppStatus;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug)]
pub enum DaemonCommand {
    OpenSettings { activation_token: Option<String> },
    Quit,
}

pub struct QuickWriteTray {
    status: AppStatus,
    icon_pixmap: Vec<Icon>,
    cmd_tx: UnboundedSender<DaemonCommand>,
}

impl QuickWriteTray {
    pub fn new(status: AppStatus, cmd_tx: UnboundedSender<DaemonCommand>) -> Self {
        Self {
            status,
            icon_pixmap: vec![build_argb32_icon(32)],
            cmd_tx,
        }
    }
}

/// Renders a crisp 32x32 ARGB32 (big-endian) rounded teal-blue square with a white "Q"
/// for the StatusNotifierItem tray without pulling any image/GTK dependencies into the daemon.
fn build_argb32_icon(size: i32) -> Icon {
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
                    (255u8, 20u8, 108u8, 148u8)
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
        ToolTip {
            title: "QuickWrite".to_owned(),
            description: self.status.tray_label().to_owned(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: self.status.tray_label().to_owned(),
                enabled: false,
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
            MenuItem::Separator,
            StandardItem {
                label: "Sair".to_owned(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.cmd_tx.send(DaemonCommand::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_32x32_argb32_tray_icon() {
        let icon = build_argb32_icon(32);
        assert_eq!(icon.width, 32);
        assert_eq!(icon.height, 32);
        assert_eq!(icon.data.len(), 32 * 32 * 4);
        // Center pixel should be opaque teal background (alpha = 255).
        let center_offset = ((16 * 32) + 16) * 4;
        assert_eq!(icon.data[center_offset], 255);
    }
}
