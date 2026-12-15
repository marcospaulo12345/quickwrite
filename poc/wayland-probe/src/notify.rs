use std::sync::mpsc;
use std::time::Duration;

use anyhow::{Context, Result};
use notify_rust::{Notification, Timeout};

pub async fn run_probe() -> Result<()> {
    println!(
        "[notify] sending interactive notification with actions [Enviar via nuvem] and [Cancelar]..."
    );
    println!("[notify] click one of the notification buttons within 30s.");

    let action = tokio::task::spawn_blocking(|| -> Result<String> {
        let handle = Notification::new()
            .appname("QuickWrite (Phase 1 Probe)")
            .summary("QuickWrite: Motor local indisponivel (teste)")
            .body("Clique em um dos botoes para validar callbacks de acao no GNOME 50.")
            .action("send_cloud", "Enviar via nuvem")
            .action("cancel", "Cancelar")
            .timeout(Timeout::Milliseconds(30_000))
            .show()
            .context("failed to display desktop notification")?;

        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            handle.wait_for_action(|action_id| {
                let _ = tx.send(action_id.to_owned());
            });
        });

        match rx.recv_timeout(Duration::from_secs(32)) {
            Ok(id) => Ok(id),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok("__timeout".to_owned()),
            Err(mpsc::RecvTimeoutError::Disconnected) => Ok("__disconnected".to_owned()),
        }
    })
    .await
    .context("notification task panicked")??;

    println!("[notify] callback received action_id = {action:?}");
    Ok(())
}
