use std::time::Duration;

use anyhow::{Context, Result};
use ashpd::zbus;
use ashpd::zbus::proxy::CacheProperties;
use ashpd::zbus::wire::OwnedObjectPath;
use tokio::process::Command;

// AT-SPI2 state bit indices from at-spi2-core (AtspiStateType)
const ATSPI_STATE_ACTIVE: u32 = 1;
const ATSPI_STATE_FOCUSED: u32 = 12;

fn has_atspi_state(state_set: &[u32], state_id: u32) -> bool {
    let word = (state_id / 32) as usize;
    let bit = state_id % 32;
    state_set
        .get(word)
        .is_some_and(|mask| (mask & (1u32 << bit)) != 0)
}

async fn read_toolkit_accessibility() -> String {
    match Command::new("gsettings")
        .args([
            "get",
            "org.gnome.desktop.interface",
            "toolkit-accessibility",
        ])
        .output()
        .await
    {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        _ => "unknown".to_owned(),
    }
}

async fn uncached_proxy<'a>(
    conn: &'a zbus::Connection,
    dest: &'a str,
    path: &'a str,
    iface: &'a str,
) -> zbus::Result<zbus::Proxy<'a>> {
    zbus::proxy::Builder::new(conn)
        .destination(dest)
        .path(path)
        .interface(iface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

async fn sample_active_windows(a11y_conn: &zbus::Connection) -> Result<Vec<String>> {
    let root = uncached_proxy(
        a11y_conn,
        "org.a11y.atspi.Registry",
        "/org/a11y/atspi/accessible/root",
        "org.a11y.atspi.Accessible",
    )
    .await
    .context("failed to build AT-SPI root proxy")?;

    let child_count: i32 = root
        .get_property("ChildCount")
        .await
        .context("failed to read AT-SPI root ChildCount")?;

    let mut active = Vec::new();

    for idx in 0..child_count {
        let (app_bus, app_path): (String, OwnedObjectPath) =
            match root.call("GetChildAtIndex", &(idx,)).await {
                Ok(v) => v,
                Err(_) => continue,
            };
        if app_bus.is_empty() {
            continue;
        }

        let Ok(app_proxy) = uncached_proxy(
            a11y_conn,
            app_bus.as_str(),
            app_path.as_str(),
            "org.a11y.atspi.Accessible",
        )
        .await
        else {
            continue;
        };

        let app_name: String = app_proxy.get_property("Name").await.unwrap_or_default();
        let win_count: i32 = app_proxy.get_property("ChildCount").await.unwrap_or(0);

        for w_idx in 0..win_count {
            let Ok((win_bus, win_path)): Result<(String, OwnedObjectPath), _> =
                app_proxy.call("GetChildAtIndex", &(w_idx,)).await
            else {
                continue;
            };
            if win_bus.is_empty() {
                continue;
            }

            let Ok(win_proxy) = uncached_proxy(
                a11y_conn,
                win_bus.as_str(),
                win_path.as_str(),
                "org.a11y.atspi.Accessible",
            )
            .await
            else {
                continue;
            };

            let states: Vec<u32> = win_proxy.call("GetState", &()).await.unwrap_or_default();
            if has_atspi_state(&states, ATSPI_STATE_ACTIVE)
                || has_atspi_state(&states, ATSPI_STATE_FOCUSED)
            {
                let win_title: String = win_proxy.get_property("Name").await.unwrap_or_default();
                active.push(format!("app={app_name:?} window={win_title:?}"));
            }
        }
    }

    Ok(active)
}

pub async fn run_probe(duration_sec: u64) -> Result<()> {
    let setting = read_toolkit_accessibility().await;
    println!("[atspi] gsettings toolkit-accessibility = {setting} (read-only, NOT modified)");

    let session = zbus::Connection::session()
        .await
        .context("failed to connect to session D-Bus")?;

    let bus_proxy = zbus::Proxy::new(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus")
        .await
        .context("failed to build org.a11y.Bus proxy")?;

    let address: String = match bus_proxy.call("GetAddress", &()).await {
        Ok(addr) => addr,
        Err(err) => {
            println!("[atspi] org.a11y.Bus GetAddress failed: {err}");
            println!(
                "[atspi] RESULT: AT-SPI2 bus is not active in default Ubuntu config -> confirms D-012 explicit clipboard mode."
            );
            return Ok(());
        }
    };

    println!("[atspi] connected address: {address}");
    let a11y_conn = zbus::connection::Builder::address(address.as_str())
        .build()
        .await
        .context("failed to connect to AT-SPI2 D-Bus")?;

    println!(
        "[atspi] sampling active windows for {duration_sec}s — switch between Antigravity, Firefox, and Ptyxis/Terminal..."
    );

    for tick in 1..=duration_sec {
        match sample_active_windows(&a11y_conn).await {
            Ok(active) if active.is_empty() => {
                println!("  [{tick:02}s] active_windows: <NONE DETECTED>");
            }
            Ok(active) => {
                println!("  [{tick:02}s] active_windows: {}", active.join(" | "));
            }
            Err(err) => {
                println!("  [{tick:02}s] error querying AT-SPI2: {err:#}");
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_atspi_state_bitmask_correctly() {
        let active_only = vec![1u32 << ATSPI_STATE_ACTIVE, 0];
        assert!(has_atspi_state(&active_only, ATSPI_STATE_ACTIVE));
        assert!(!has_atspi_state(&active_only, ATSPI_STATE_FOCUSED));

        let focused_only = vec![1u32 << ATSPI_STATE_FOCUSED];
        assert!(has_atspi_state(&focused_only, ATSPI_STATE_FOCUSED));
        assert!(!has_atspi_state(&focused_only, ATSPI_STATE_ACTIVE));

        assert!(!has_atspi_state(&[], ATSPI_STATE_ACTIVE));
    }
}
