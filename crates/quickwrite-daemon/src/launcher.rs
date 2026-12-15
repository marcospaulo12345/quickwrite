use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;

pub const SETTINGS_BIN_NAME: &str = "quickwrite-settings";

pub fn resolve_settings_binary(current_exe: Option<&Path>) -> PathBuf {
    if let Some(sibling) = current_exe
        .and_then(Path::parent)
        .map(|dir| dir.join(SETTINGS_BIN_NAME))
        && sibling.is_file()
    {
        return sibling;
    }
    PathBuf::from(SETTINGS_BIN_NAME)
}

/// Launches the on-demand Tauri 2 Settings UI as an independent child process.
///
/// When the user closes the Settings window, that child process exits completely and the
/// Linux kernel reclaims 100% of WebKitGTK + NVIDIA EGL memory immediately.
pub fn spawn_settings_ui(activation_token: Option<String>) {
    let current = std::env::current_exe().ok();
    let bin = resolve_settings_binary(current.as_deref());

    let mut cmd = Command::new(&bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    if let Some(token) = activation_token.filter(|t| !t.trim().is_empty()) {
        cmd.env("XDG_ACTIVATION_TOKEN", token);
    }

    match cmd.spawn() {
        Ok(mut child) => {
            let child_pid = child.id();
            tracing::info!(
                target: "quickwrite::window",
                binary = %bin.display(),
                child_pid = ?child_pid,
                "launched on-demand quickwrite-settings subprocess"
            );
            // Reap the child process asynchronously on exit so it never becomes a zombie.
            tokio::spawn(async move {
                match child.wait().await {
                    Ok(status) => {
                        tracing::info!(
                            target: "quickwrite::window",
                            child_pid = ?child_pid,
                            exit_status = %status,
                            "quickwrite-settings subprocess exited; WebKitGTK memory reclaimed"
                        );
                    }
                    Err(err) => {
                        tracing::warn!(
                            target: "quickwrite::window",
                            error = %err,
                            "error waiting for quickwrite-settings subprocess"
                        );
                    }
                }
            });
        }
        Err(err) => {
            tracing::error!(
                target: "quickwrite::window",
                binary = %bin.display(),
                error = %err,
                "failed to launch quickwrite-settings subprocess"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn resolves_sibling_binary_when_present_and_falls_back_to_path() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "quickwrite-launcher-test-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let daemon = dir.join("quickwrite");
        assert_eq!(
            resolve_settings_binary(Some(&daemon)),
            PathBuf::from(SETTINGS_BIN_NAME)
        );

        let sibling = dir.join(SETTINGS_BIN_NAME);
        fs::write(&sibling, b"stub").unwrap();
        assert_eq!(resolve_settings_binary(Some(&daemon)), sibling);

        let _ = fs::remove_dir_all(&dir);
    }
}
