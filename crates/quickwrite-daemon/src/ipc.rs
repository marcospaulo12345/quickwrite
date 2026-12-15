use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

pub const CMD_OPEN_SETTINGS: &str = "OPEN_SETTINGS";

pub fn default_socket_path() -> PathBuf {
    if let Some(runtime_dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(runtime_dir).join("quickwrite.sock");
    }
    PathBuf::from("/tmp").join(format!("quickwrite-{}.sock", std::process::id()))
}

/// Attempts to connect to an already-running daemon over the Unix socket and ask it to
/// open/focus the Settings window.
///
/// Returns `Ok(true)` if an existing daemon accepted the command, or `Ok(false)` if no live
/// daemon is listening (missing or stale socket).
pub async fn try_notify_running_daemon(path: &Path) -> io::Result<bool> {
    match UnixStream::connect(path).await {
        Ok(mut stream) => {
            stream
                .write_all(format!("{CMD_OPEN_SETTINGS}\n").as_bytes())
                .await?;
            stream.flush().await?;
            Ok(true)
        }
        Err(err)
            if matches!(
                err.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            Ok(false)
        }
        Err(err) => Err(err),
    }
}

/// Removes any stale socket file and binds a fresh `UnixListener` restricted to mode `0600`.
pub fn bind_daemon_socket(path: &Path) -> io::Result<UnixListener> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    let listener = UnixListener::bind(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(listener)
}

pub async fn read_command(stream: UnixStream) -> io::Result<Option<String>> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let n = reader.read_line(&mut line).await?;
    if n == 0 {
        return Ok(None);
    }
    Ok(Some(line.trim().to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_sock(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "quickwrite-ipc-test-{label}-{}-{n}.sock",
            std::process::id()
        ))
    }

    #[tokio::test]
    async fn notifies_running_daemon_and_recovers_stale_socket() {
        let path = unique_sock("roundtrip");
        let _ = fs::remove_file(&path);

        assert!(!try_notify_running_daemon(&path).await.unwrap());

        let listener = bind_daemon_socket(&path).unwrap();

        let client_path = path.clone();
        let client = tokio::spawn(async move { try_notify_running_daemon(&client_path).await });

        let (stream, _) = listener.accept().await.unwrap();
        let cmd = read_command(stream).await.unwrap();
        assert_eq!(cmd.as_deref(), Some(CMD_OPEN_SETTINGS));
        assert!(client.await.unwrap().unwrap());

        drop(listener);
        // Socket file still exists on disk (stale) -> must report false and allow clean rebind.
        assert!(!try_notify_running_daemon(&path).await.unwrap());
        let rebound = bind_daemon_socket(&path).unwrap();
        drop(rebound);
        let _ = fs::remove_file(&path);
    }
}
