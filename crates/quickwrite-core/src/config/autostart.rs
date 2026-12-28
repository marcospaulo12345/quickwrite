//! XDG autostart management (`~/.config/autostart/io.github.marcospaulo12345.QuickWrite.desktop`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::APP_ID;

pub const DAEMON_BIN_NAME: &str = "quickwrite";

pub fn default_autostart_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("autostart")
}

pub fn default_autostart_path() -> PathBuf {
    default_autostart_dir().join(format!("{APP_ID}.desktop"))
}

/// Resolves the sibling `quickwrite` daemon binary next to the current executable
/// (works in `/usr/bin/` from `.deb` as well as `target/release/` in dev), falling back to PATH.
pub fn resolve_daemon_binary(current_exe: Option<&Path>) -> PathBuf {
    if let Some(sibling) = current_exe
        .and_then(Path::parent)
        .map(|dir| dir.join(DAEMON_BIN_NAME))
        && sibling.is_file()
    {
        return sibling;
    }
    PathBuf::from(DAEMON_BIN_NAME)
}

pub fn render_autostart_desktop_entry(exec_path: &Path) -> String {
    let raw = exec_path.to_string_lossy();
    let exec_field = if raw.contains(char::is_whitespace) {
        format!("\"{}\"", raw.replace('"', "\\\""))
    } else {
        raw.into_owned()
    };

    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=QuickWrite\n\
         Comment=Assistente leve de escrita e tradução técnica para Ubuntu Wayland\n\
         Exec={exec_field}\n\
         Icon=accessories-text-editor\n\
         Terminal=false\n\
         Categories=Utility;\n\
         StartupNotify=false\n\
         StartupWMClass={APP_ID}\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

pub fn is_autostart_enabled_at(path: &Path) -> bool {
    path.is_file()
}

pub fn set_autostart_at(path: &Path, enabled: bool, exec_path: &Path) -> io::Result<()> {
    if enabled {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let content = render_autostart_desktop_entry(exec_path);
        let tmp = path.with_extension("desktop.tmp");
        fs::write(&tmp, content)?;
        fs::rename(&tmp, path)?;
    } else if let Err(err) = fs::remove_file(path)
        && err.kind() != io::ErrorKind::NotFound
    {
        return Err(err);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn unique_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "quickwrite-autostart-test-{label}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn enables_and_disables_xdg_autostart_file_cleanly() {
        let dir = unique_dir("toggle");
        let path = dir.join(format!("{APP_ID}.desktop"));
        let exec = PathBuf::from("/usr/bin/quickwrite");

        assert!(!is_autostart_enabled_at(&path));
        // Disabling when absent must succeed idempotently.
        set_autostart_at(&path, false, &exec).unwrap();

        set_autostart_at(&path, true, &exec).unwrap();
        assert!(is_autostart_enabled_at(&path));
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("Exec=/usr/bin/quickwrite"));
        assert!(raw.contains("X-GNOME-Autostart-enabled=true"));
        assert!(raw.contains(APP_ID));

        set_autostart_at(&path, false, &exec).unwrap();
        assert!(!is_autostart_enabled_at(&path));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolves_sibling_daemon_binary_when_present() {
        let dir = unique_dir("sibling");
        fs::create_dir_all(&dir).unwrap();

        let settings_bin = dir.join("quickwrite-settings");
        assert_eq!(
            resolve_daemon_binary(Some(&settings_bin)),
            PathBuf::from(DAEMON_BIN_NAME)
        );

        let daemon_bin = dir.join(DAEMON_BIN_NAME);
        fs::write(&daemon_bin, b"stub").unwrap();
        assert_eq!(resolve_daemon_binary(Some(&settings_bin)), daemon_bin);

        let _ = fs::remove_dir_all(&dir);
    }
}
