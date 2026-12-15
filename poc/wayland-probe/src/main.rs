mod atspi;
mod clipboard;
mod notify;
mod remote_desktop;
mod shortcuts;

use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use futures_util::StreamExt;

use crate::clipboard::{CaptureOutcome, ClipboardContent};
use crate::remote_desktop::{InjectMethod, KeyCombo, RemoteInputSession};

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Shortcuts,
    RemoteDesktop {
        combo: KeyCombo,
        delay_sec: u64,
        use_token: bool,
        method: InjectMethod,
    },
    ClipboardRoundtrip {
        restore_delay_ms: u64,
        capture_timeout_ms: u64,
        delay_sec: u64,
        method: InjectMethod,
    },
    AtspiProbe {
        duration_sec: u64,
    },
    NotifyAction,
    E2eProbe {
        restore_delay_ms: u64,
        capture_timeout_ms: u64,
        method: InjectMethod,
    },
    Help,
}

fn parse_u64_flag(args: &[String], flag: &str, default: u64) -> Result<u64> {
    if let Some(pos) = args.iter().position(|a| a == flag) {
        let raw = args
            .get(pos + 1)
            .ok_or_else(|| anyhow::anyhow!("missing value for {flag}"))?;
        Ok(raw.parse::<u64>()?)
    } else {
        Ok(default)
    }
}

fn parse_args(args: &[String]) -> Result<Command> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Ok(Command::Help);
    };
    let rest = &args[1..];
    let method = if rest.iter().any(|a| a == "--dbus") {
        InjectMethod::Dbus
    } else {
        InjectMethod::Eis
    };

    match sub {
        "-h" | "--help" | "help" => Ok(Command::Help),
        "shortcuts" => Ok(Command::Shortcuts),
        "remote-desktop" => {
            let combo = if let Some(pos) = rest.iter().position(|a| a == "--action") {
                match rest.get(pos + 1).map(String::as_str) {
                    Some("copy") => KeyCombo::CtrlC,
                    Some("paste") => KeyCombo::CtrlV,
                    other => bail!("invalid --action {other:?} (expected copy|paste)"),
                }
            } else {
                KeyCombo::CtrlC
            };
            let delay_sec = parse_u64_flag(rest, "--delay-sec", 3)?;
            let use_token = !rest.iter().any(|a| a == "--no-token");
            Ok(Command::RemoteDesktop {
                combo,
                delay_sec,
                use_token,
                method,
            })
        }
        "clipboard-roundtrip" => Ok(Command::ClipboardRoundtrip {
            restore_delay_ms: parse_u64_flag(rest, "--restore-delay-ms", 250)?,
            capture_timeout_ms: parse_u64_flag(rest, "--capture-timeout-ms", 350)?,
            delay_sec: parse_u64_flag(rest, "--delay-sec", 3)?,
            method,
        }),
        "atspi-probe" => Ok(Command::AtspiProbe {
            duration_sec: parse_u64_flag(rest, "--duration-sec", 10)?,
        }),
        "notify-action" => Ok(Command::NotifyAction),
        "e2e-probe" => Ok(Command::E2eProbe {
            restore_delay_ms: parse_u64_flag(rest, "--restore-delay-ms", 250)?,
            capture_timeout_ms: parse_u64_flag(rest, "--capture-timeout-ms", 350)?,
            method,
        }),
        other => bail!("unknown subcommand {other:?} (run with --help)"),
    }
}

fn dummy_transform(operation_id: &str, input: &str) -> String {
    match operation_id {
        "translate-pt-en" => format!("[QW-EN] {input}"),
        "fix-pt" => format!("[QW-PT] {input}"),
        "improve-prompt" => format!("[QW-PROMPT] {input}"),
        _ => format!("[QW-TEST] {input}"),
    }
}

async fn execute_roundtrip_portal(
    input_session: &mut RemoteInputSession,
    operation_id: &str,
    capture_timeout_ms: u64,
    restore_delay_ms: u64,
) -> Result<()> {
    let total_t0 = Instant::now();

    // 1. Read previous clipboard text WITHOUT stealing window focus.
    let previous = {
        let cb = input_session
            .portal_clipboard()
            .expect("caller checked portal_clipboard");
        let mimes = cb.latest_mimes();
        if !mimes.is_empty() && !clipboard::has_plain_text_mime(&mimes) {
            ClipboardContent::NonText(mimes)
        } else {
            match cb.read_text(input_session.session_handle()).await? {
                Some(t) if !t.is_empty() => ClipboardContent::Text(t),
                _ => ClipboardContent::Empty,
            }
        }
    };
    println!(
        "[roundtrip/portal] previous clipboard: {}",
        match &previous {
            ClipboardContent::Empty => "Empty".to_owned(),
            ClipboardContent::Text(t) => format!("Text({} chars)", t.chars().count()),
            ClipboardContent::NonText(m) => format!("NonText({m:?})"),
        }
    );

    // 2. Capture external_change_seq BEFORE injecting Ctrl+C (zero focus steal!).
    let seq_before = input_session
        .portal_clipboard()
        .expect("portal_clipboard")
        .external_change_seq();

    let copy_t0 = Instant::now();
    input_session.send_combo(KeyCombo::CtrlC).await?;

    let changed = input_session
        .portal_clipboard()
        .expect("portal_clipboard")
        .wait_for_external_change(seq_before, Duration::from_millis(capture_timeout_ms))
        .await;

    if !changed {
        let diag_after = input_session
            .portal_clipboard()
            .expect("portal_clipboard")
            .read_text(input_session.session_handle())
            .await
            .ok()
            .flatten();
        let text_actually_changed = match (&previous, &diag_after) {
            (ClipboardContent::Text(prev), Some(now)) => prev != now,
            (ClipboardContent::Empty, Some(now)) => !now.is_empty(),
            _ => false,
        };
        println!(
            "[roundtrip/portal] NO SELECTION detected (no SelectionOwnerChanged after {} ms | diag_text_changed={text_actually_changed}) | previous clipboard untouched",
            copy_t0.elapsed().as_millis()
        );
        return Ok(());
    }

    let copy_ms = copy_t0.elapsed().as_millis();
    let captured = input_session
        .portal_clipboard()
        .expect("portal_clipboard")
        .read_text(input_session.session_handle())
        .await?;

    let Some(text) = captured.filter(|t| !t.is_empty()) else {
        println!(
            "[roundtrip/portal] SelectionOwnerChanged fired in {copy_ms} ms, but text was empty -> aborting"
        );
        return Ok(());
    };

    println!(
        "[roundtrip/portal] CAPTURED {} chars in {copy_ms} ms (zero focus steal!)",
        text.chars().count()
    );

    // 3. Publish transformed text via PortalClipboard::SetSelection and inject Ctrl+V.
    let transformed = dummy_transform(operation_id, &text);
    let transfer_before = {
        let cb = input_session.portal_clipboard().expect("portal_clipboard");
        let seq = cb.transfer_seq();
        cb.write_text(input_session.session_handle(), &transformed)
            .await?;
        seq
    };
    tokio::time::sleep(Duration::from_millis(20)).await;

    let paste_t0 = Instant::now();
    input_session.send_combo(KeyCombo::CtrlV).await?;

    // Wait for the target app to ACTUALLY read our SelectionTransfer (or fallback timeout).
    let transferred = input_session
        .portal_clipboard()
        .expect("portal_clipboard")
        .wait_for_transfer(
            transfer_before,
            Duration::from_millis(restore_delay_ms.max(400)),
        )
        .await;
    let paste_ms = paste_t0.elapsed().as_millis();
    println!(
        "[roundtrip/portal] Ctrl+V sent | target_app_read_transfer={transferred} in {paste_ms} ms"
    );

    // Small safety margin after transfer before restoring previous clipboard text.
    tokio::time::sleep(Duration::from_millis(80)).await;
    if let ClipboardContent::Text(orig) = &previous {
        let cb = input_session.portal_clipboard().expect("portal_clipboard");
        cb.write_text(input_session.session_handle(), orig).await?;
        println!(
            "[roundtrip/portal] DONE in {} ms total | previous clipboard restored via portal ({} chars)",
            total_t0.elapsed().as_millis(),
            orig.chars().count()
        );
    } else {
        println!(
            "[roundtrip/portal] DONE in {} ms total | previous clipboard was non-text/empty",
            total_t0.elapsed().as_millis()
        );
    }

    Ok(())
}

async fn execute_roundtrip_wl(
    input_session: &mut RemoteInputSession,
    operation_id: &str,
    capture_timeout_ms: u64,
    restore_delay_ms: u64,
) -> Result<()> {
    let total_t0 = Instant::now();
    let previous = clipboard::snapshot().await?;
    println!(
        "[roundtrip/wl] previous clipboard: {}",
        match &previous {
            ClipboardContent::Empty => "Empty".to_owned(),
            ClipboardContent::Text(t) => format!("Text({} chars)", t.chars().count()),
            ClipboardContent::NonText(m) => format!("NonText({m:?})"),
        }
    );

    let sentinel = clipboard::make_sentinel();
    let write_t0 = Instant::now();
    clipboard::write_text(&sentinel).await?;
    println!(
        "[roundtrip/wl] sentinel written in {} ms -> injecting Ctrl+C",
        write_t0.elapsed().as_millis()
    );
    tokio::time::sleep(Duration::from_millis(20)).await;

    input_session.send_combo(KeyCombo::CtrlC).await?;

    let outcome = clipboard::wait_for_capture_change(
        &sentinel,
        Duration::from_millis(capture_timeout_ms),
        Duration::from_millis(15),
    )
    .await?;

    match outcome {
        CaptureOutcome::NoSelection { waited_ms } => {
            clipboard::restore_snapshot(&previous).await?;
            let after_restore = clipboard::read_text().await?;
            let restored_ok = match &previous {
                ClipboardContent::Text(orig) => after_restore.as_deref() == Some(orig.as_str()),
                ClipboardContent::Empty => after_restore.is_none(),
                ClipboardContent::NonText(_) => true,
            };
            println!(
                "[roundtrip/wl] NO SELECTION detected after {waited_ms} ms | clipboard_restored_ok={restored_ok}"
            );
            return Ok(());
        }
        CaptureOutcome::Selected { text, elapsed_ms } => {
            println!(
                "[roundtrip/wl] CAPTURED {} chars in {elapsed_ms} ms",
                text.chars().count()
            );
            let transformed = dummy_transform(operation_id, &text);
            clipboard::write_text(&transformed).await?;
            tokio::time::sleep(Duration::from_millis(25)).await;

            let paste_t0 = Instant::now();
            input_session.send_combo(KeyCombo::CtrlV).await?;
            println!(
                "[roundtrip/wl] injected Ctrl+V in {} ms; waiting {restore_delay_ms} ms before restoring clipboard...",
                paste_t0.elapsed().as_millis()
            );

            tokio::time::sleep(Duration::from_millis(restore_delay_ms)).await;
            clipboard::restore_snapshot(&previous).await?;
            let after_restore = clipboard::read_text().await?;
            let restored_ok = match &previous {
                ClipboardContent::Text(orig) => after_restore.as_deref() == Some(orig.as_str()),
                ClipboardContent::Empty => after_restore.is_none(),
                ClipboardContent::NonText(_) => true,
            };
            println!(
                "[roundtrip/wl] DONE in {} ms total | clipboard_restored_ok={restored_ok}",
                total_t0.elapsed().as_millis()
            );
        }
    }

    Ok(())
}

async fn execute_roundtrip(
    input_session: &mut RemoteInputSession,
    operation_id: &str,
    capture_timeout_ms: u64,
    restore_delay_ms: u64,
) -> Result<()> {
    if input_session.portal_clipboard().is_some() {
        execute_roundtrip_portal(
            input_session,
            operation_id,
            capture_timeout_ms,
            restore_delay_ms,
        )
        .await
    } else {
        execute_roundtrip_wl(
            input_session,
            operation_id,
            capture_timeout_ms,
            restore_delay_ms,
        )
        .await
    }
}

async fn run_clipboard_roundtrip(
    restore_delay_ms: u64,
    capture_timeout_ms: u64,
    delay_sec: u64,
    method: InjectMethod,
) -> Result<()> {
    let mut input_session = RemoteInputSession::start(false, true, method, true).await?;
    println!(
        "[roundtrip] focus your target app (with OR without text selected). Running in {delay_sec}s..."
    );
    for remaining in (1..=delay_sec).rev() {
        println!("  ... {remaining}s");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    execute_roundtrip(
        &mut input_session,
        "test",
        capture_timeout_ms,
        restore_delay_ms,
    )
    .await
}

async fn run_e2e_probe(
    restore_delay_ms: u64,
    capture_timeout_ms: u64,
    method: InjectMethod,
) -> Result<()> {
    // Register identity ONCE for all portals on the shared ashpd D-Bus connection.
    shortcuts::register_host_identity().await?;
    let shortcut_state = shortcuts::open_and_bind(true).await?;
    let mut input_session = RemoteInputSession::start(true, true, method, true).await?;

    let mut activated = shortcut_state.proxy.receive_activated().await?;
    let mut deactivated = shortcut_state.proxy.receive_deactivated().await?;
    println!(
        "[e2e] READY! (clipboard_mode={}) Select text in IDE/Firefox and press one of your QuickWrite shortcuts (Ctrl+C here to exit).",
        if input_session.portal_clipboard().is_some() {
            "org.freedesktop.portal.Clipboard"
        } else {
            "wl-clipboard-fallback"
        }
    );

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                println!("[e2e] Ctrl+C received, exiting.");
                break;
            }
            Some(evt) = activated.next() => {
                let id = evt.shortcut_id().to_owned();
                println!("[e2e] shortcut triggered: {id} (waiting for key release...)");
                let _ = tokio::time::timeout(Duration::from_millis(600), async {
                    while let Some(deact) = deactivated.next().await {
                        if deact.shortcut_id() == id {
                            break;
                        }
                    }
                })
                .await;
                // Wait for physical modifiers (Alt/Super) to be released per Mutter EIS state.
                input_session.wait_modifiers_clear(Duration::from_millis(500)).await;
                tokio::time::sleep(Duration::from_millis(40)).await;
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {
                        println!("[e2e] Ctrl+C received during roundtrip, exiting.");
                        break;
                    }
                    res = execute_roundtrip(
                        &mut input_session,
                        &id,
                        capture_timeout_ms,
                        restore_delay_ms,
                    ) => {
                        if let Err(err) = res {
                            eprintln!("[e2e] roundtrip error: {err:#}");
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

fn print_help() {
    println!(
        "QuickWrite Phase 1 Wayland Probe (Ubuntu 26.04 / GNOME 50)

USAGE:
  wayland-probe <SUBCOMMAND> [OPTIONS]

SUBCOMMANDS:
  shortcuts
      Register AppID and bind/listen to 3 GlobalShortcuts portal bindings.

  remote-desktop [--action copy|paste] [--delay-sec 3] [--dbus] [--no-token]
      Create RemoteDesktop session (with restore_token), connect via EIS/libei
      (or --dbus fallback), and inject Ctrl+C or Ctrl+V after countdown.

  clipboard-roundtrip [--restore-delay-ms 250] [--capture-timeout-ms 350] [--delay-sec 3] [--dbus]
      Capture selection via Ctrl+C -> detect empty vs selected -> paste [QW-TEST]
      -> restore previous clipboard (uses Portal Clipboard when available).

  atspi-probe [--duration-sec 10]
      Read-only AT-SPI2 active window probe (never modifies toolkit-accessibility).

  notify-action
      Display GNOME notification with [Enviar via nuvem] / [Cancelar] action buttons.

  e2e-probe [--restore-delay-ms 250] [--capture-timeout-ms 350] [--dbus]
      Chain GlobalShortcuts + RemoteDesktop + Portal Clipboard with dummy transform."
    );
}

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_args(&args)? {
        Command::Help => {
            print_help();
            Ok(())
        }
        Command::Shortcuts => shortcuts::run_probe().await,
        Command::RemoteDesktop {
            combo,
            delay_sec,
            use_token,
            method,
        } => remote_desktop::run_probe(combo, delay_sec, use_token, method).await,
        Command::ClipboardRoundtrip {
            restore_delay_ms,
            capture_timeout_ms,
            delay_sec,
            method,
        } => run_clipboard_roundtrip(restore_delay_ms, capture_timeout_ms, delay_sec, method).await,
        Command::AtspiProbe { duration_sec } => atspi::run_probe(duration_sec).await,
        Command::NotifyAction => notify::run_probe().await,
        Command::E2eProbe {
            restore_delay_ms,
            capture_timeout_ms,
            method,
        } => run_e2e_probe(restore_delay_ms, capture_timeout_ms, method).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn parses_subcommands_and_flags() {
        assert_eq!(parse_args(&[]).unwrap(), Command::Help);
        assert_eq!(parse_args(&s(&["shortcuts"])).unwrap(), Command::Shortcuts);
        assert_eq!(
            parse_args(&s(&[
                "remote-desktop",
                "--action",
                "paste",
                "--delay-sec",
                "5",
                "--dbus",
                "--no-token"
            ]))
            .unwrap(),
            Command::RemoteDesktop {
                combo: KeyCombo::CtrlV,
                delay_sec: 5,
                use_token: false,
                method: InjectMethod::Dbus,
            }
        );
        assert_eq!(
            parse_args(&s(&[
                "clipboard-roundtrip",
                "--restore-delay-ms",
                "400",
                "--capture-timeout-ms",
                "200"
            ]))
            .unwrap(),
            Command::ClipboardRoundtrip {
                restore_delay_ms: 400,
                capture_timeout_ms: 200,
                delay_sec: 3,
                method: InjectMethod::Eis,
            }
        );
        assert!(parse_args(&s(&["unknown-cmd"])).is_err());
    }

    #[test]
    fn dummy_transform_prefixes_by_operation() {
        assert_eq!(dummy_transform("translate-pt-en", "ola"), "[QW-EN] ola");
        assert_eq!(dummy_transform("fix-pt", "ola"), "[QW-PT] ola");
        assert_eq!(dummy_transform("improve-prompt", "ola"), "[QW-PROMPT] ola");
    }
}
