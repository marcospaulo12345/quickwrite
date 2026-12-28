use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use quickwrite_core::config::{IPC_CMD_OPEN_SETTINGS, default_daemon_socket_path};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};

pub fn default_socket_path() -> PathBuf {
    default_daemon_socket_path()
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
                .write_all(format!("{IPC_CMD_OPEN_SETTINGS}\n").as_bytes())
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

/// Reads a single newline-delimited IPC command and returns both the command string and the
/// underlying `UnixStream` so the caller can write a response line back.
pub async fn read_command_stream(
    mut stream: UnixStream,
) -> io::Result<(Option<String>, UnixStream)> {
    let mut reader = BufReader::new(&mut stream);
    let mut line = String::new();
    let n = reader.read_line(&mut line).await?;
    if n == 0 {
        return Ok((None, stream));
    }
    Ok((Some(line.trim().to_owned()), stream))
}

pub async fn write_reply(mut stream: UnixStream, payload: &str) -> io::Result<()> {
    stream.write_all(payload.as_bytes()).await?;
    if !payload.ends_with('\n') {
        stream.write_all(b"\n").await?;
    }
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    use quickwrite_core::config::IPC_CMD_GET_BOUND_SHORTCUTS;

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
        let (cmd, stream) = read_command_stream(stream).await.unwrap();
        assert_eq!(cmd.as_deref(), Some(IPC_CMD_OPEN_SETTINGS));
        let _ = write_reply(stream, "OK").await;
        assert!(client.await.unwrap().unwrap());

        // Bidirectional request/reply roundtrip (e.g. GET_BOUND_SHORTCUTS).
        let client2_path = path.clone();
        let client2 = tokio::spawn(async move {
            let mut s = UnixStream::connect(&client2_path).await.unwrap();
            s.write_all(format!("{IPC_CMD_GET_BOUND_SHORTCUTS}\n").as_bytes())
                .await
                .unwrap();
            s.flush().await.unwrap();
            let mut reader = BufReader::new(s);
            let mut resp = String::new();
            reader.read_line(&mut resp).await.unwrap();
            resp.trim().to_owned()
        });

        let (stream2, _) = listener.accept().await.unwrap();
        let (cmd2, stream2) = read_command_stream(stream2).await.unwrap();
        assert_eq!(cmd2.as_deref(), Some(IPC_CMD_GET_BOUND_SHORTCUTS));
        write_reply(stream2, "[]").await.unwrap();
        assert_eq!(client2.await.unwrap(), "[]");

        drop(listener);
        // Socket file still exists on disk (stale) -> must report false and allow clean rebind.
        assert!(!try_notify_running_daemon(&path).await.unwrap());
        let rebound = bind_daemon_socket(&path).unwrap();
        drop(rebound);
        let _ = fs::remove_file(&path);
    }
}
