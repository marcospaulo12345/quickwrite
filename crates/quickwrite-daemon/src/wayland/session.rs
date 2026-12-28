//! GNOME 50 Wayland input injection (`RemoteDesktop` + `libei`/`reis`) and zero-focus-steal
//! clipboard (`org.freedesktop.portal.Clipboard`), incorporating all Phase 1 findings:
//! - custom `AsyncFd<ei::Context>` read loop (avoids `reis 0.6.1` lost-wakeup bug);
//! - background EIS event reader keeping `latest_serial` & `depressed_mods` synchronized and
//!   answering `Ping`s;
//! - `CLOCK_MONOTONIC` microsecond timestamps for Mutter frames;
//! - `org.freedesktop.portal.Clipboard` with `SelectionOwnerChanged`, `SelectionTransfer`,
//!   and `session_is_owner` RAM buffer;
//! - persistent `restore_token` (`0600`) with transparent reconnect if EIS disconnects.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ashpd::desktop::PersistMode;
use ashpd::desktop::clipboard::{Clipboard, RequestClipboardOptions, SetSelectionOptions};
use ashpd::desktop::remote_desktop::{
    ConnectToEISOptions, DeviceType, RemoteDesktop, SelectDevicesOptions,
};
use futures_util::StreamExt;
use quickwrite_core::config::{load_restore_token_at, save_restore_token_at};
use quickwrite_core::platform::{
    CaptureResult, ClipboardSnapshot, PasteOutcome, has_plain_text_mime,
};
use reis::PendingRequestResult;
use reis::ei;
use reis::event::{Device, DeviceCapability, EiEvent, EiEventConverter};
use reis::handshake::EiHandshaker;
use tokio::io::unix::AsyncFd;
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::task::JoinHandle;

use crate::wayland::ensure_host_app_registered;

// Linux evdev keycodes (from linux/input-event-codes.h)
const KEY_LEFTCTRL: u32 = 29;
const KEY_C: u32 = 46;
const KEY_V: u32 = 47;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyCombo {
    CtrlC,
    CtrlV,
}

impl KeyCombo {
    fn keycode(self) -> u32 {
        match self {
            KeyCombo::CtrlC => KEY_C,
            KeyCombo::CtrlV => KEY_V,
        }
    }
}

async fn next_raw_event(async_fd: &AsyncFd<ei::Context>) -> Result<Option<ei::Event>, String> {
    loop {
        if let Some(pending) = async_fd.get_ref().pending_event() {
            match pending {
                PendingRequestResult::Request(event) => return Ok(Some(event)),
                PendingRequestResult::ParseError(err) => {
                    return Err(format!("EIS wire parse error: {err}"));
                }
                PendingRequestResult::InvalidObject(_) => continue,
            }
        }

        let mut guard = async_fd
            .readable()
            .await
            .map_err(|err| format!("failed awaiting EIS socket readability: {err}"))?;
        match guard.get_inner().read() {
            Ok(_) => {
                guard.clear_ready();
            }
            Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(err) => return Err(format!("failed reading EIS socket: {err}")),
        }
    }
}

fn now_monotonic_micros() -> u64 {
    static BASE: OnceLock<(u64, Instant)> = OnceLock::new();
    let (boot_us, origin) = BASE.get_or_init(|| {
        let uptime_us = fs::read_to_string("/proc/uptime")
            .ok()
            .and_then(|s| s.split_whitespace().next().map(ToOwned::to_owned))
            .and_then(|sec| sec.parse::<f64>().ok())
            .map(|sec| (sec * 1_000_000.0) as u64)
            .unwrap_or(1_000_000);
        (uptime_us, Instant::now())
    });
    boot_us.saturating_add(origin.elapsed().as_micros() as u64)
}

struct EisKeyboard {
    connection: reis::event::Connection,
    device: Device,
    keyboard: ei::Keyboard,
    latest_serial: Arc<AtomicU32>,
    depressed_mods: Arc<AtomicU32>,
    mods_notify: Arc<Notify>,
    disconnected: Arc<AtomicBool>,
    sequence: u32,
    _keepalive_task: JoinHandle<()>,
}

impl Drop for EisKeyboard {
    fn drop(&mut self) {
        self._keepalive_task.abort();
    }
}

impl EisKeyboard {
    async fn connect(fd: std::os::fd::OwnedFd) -> Result<Self, String> {
        // `EiEventConverter` in `reis 0.6.1` is `!Send`, and `reis` uses `MSG_DONTWAIT` inside
        // `Backend::read()` (returning `Ok(0)` on `EAGAIN`). Running the brief (~5 ms) handshake
        // and keyboard discovery on a dedicated ephemeral `current_thread` Tokio runtime inside
        // `spawn_blocking` preserves our proven Phase 1 `AsyncFd` loop while keeping this future
        // strictly `Send`.
        let (context, connection, ready_device) = tokio::task::spawn_blocking(move || {
            let stream = UnixStream::from(fd);
            stream
                .set_nonblocking(true)
                .map_err(|err| format!("failed to set EIS UnixStream nonblocking: {err}"))?;

            let context = ei::Context::new(stream)
                .map_err(|err| format!("failed to create ei::Context: {err}"))?;
            context
                .flush()
                .map_err(|err| format!("failed initial EIS flush: {err}"))?;

            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
                .map_err(|err| format!("failed to create EIS setup runtime: {err}"))?;

            rt.block_on(async move {
                // SAFETY: `ei::Context` owns an Arc containing the underlying UnixStream fd,
                // which stays valid for the entire lifetime of `AsyncFd<ei::Context>`.
                let async_fd = unsafe {
                    AsyncFd::register_with_interest(context.clone(), tokio::io::Interest::READABLE)
                }
                .map_err(|err| {
                    format!("failed to register EIS setup socket with AsyncFd: {err}")
                })?;

                let mut handshaker =
                    EiHandshaker::new("quickwrite", ei::handshake::ContextType::Sender);
                let handshake_resp = tokio::time::timeout(Duration::from_secs(5), async {
                    while let Some(raw) = next_raw_event(&async_fd).await? {
                        if let Some(resp) = handshaker
                            .handle_event(raw)
                            .map_err(|err| format!("EIS handshake protocol error: {err}"))?
                        {
                            return Ok::<_, String>(resp);
                        }
                    }
                    Err("EIS socket closed during handshake".to_owned())
                })
                .await
                .map_err(|_| "timed out during EIS handshake".to_owned())??;

                let mut converter = EiEventConverter::new(&context, handshake_resp);
                let connection = converter.connection().clone();
                let mut keyboard_device: Option<Device> = None;

                let ready_device = tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        while let Some(event) = converter.next_event() {
                            match event {
                                EiEvent::SeatAdded(seat_added) => {
                                    seat_added
                                        .seat
                                        .bind_capabilities(DeviceCapability::Keyboard.into());
                                    connection.flush().map_err(|err| {
                                        format!("EIS flush after seat bind failed: {err}")
                                    })?;
                                }
                                EiEvent::DeviceAdded(device_added) => {
                                    if device_added
                                        .device
                                        .has_capability(DeviceCapability::Keyboard)
                                    {
                                        keyboard_device = Some(device_added.device);
                                    }
                                }
                                EiEvent::DeviceResumed(resumed) => {
                                    if resumed.device.has_capability(DeviceCapability::Keyboard) {
                                        return Ok::<Device, String>(resumed.device);
                                    }
                                    if let Some(dev) = keyboard_device.clone()
                                        && dev == resumed.device
                                    {
                                        return Ok(dev);
                                    }
                                }
                                EiEvent::Disconnected(disc) => {
                                    return Err(format!(
                                        "EIS server disconnected during setup: reason={:?}",
                                        disc.reason
                                    ));
                                }
                                _ => {}
                            }
                        }

                        let Some(raw) = next_raw_event(&async_fd).await? else {
                            return Err(
                                "EIS stream ended before keyboard device resumed".to_owned()
                            );
                        };
                        converter
                            .handle_event(raw)
                            .map_err(|err| format!("EIS event converter error: {err}"))?;
                    }
                })
                .await
                .map_err(|_| "timed out waiting for EIS keyboard device to resume".to_owned())??;

                // Explicitly deregister from the setup runtime's epoll before returning `context`.
                drop(converter);
                drop(async_fd);
                Ok::<_, String>((context, connection, ready_device))
            })
        })
        .await
        .map_err(|err| format!("EIS setup task panicked: {err}"))??;

        // SAFETY: `ei::Context` owns an Arc containing the underlying UnixStream fd, which stays
        // valid for the entire lifetime of `AsyncFd<ei::Context>`.
        let async_fd = unsafe {
            AsyncFd::register_with_interest(context.clone(), tokio::io::Interest::READABLE)
        }
        .map_err(|err| format!("failed to register EIS socket with Tokio AsyncFd: {err}"))?;

        let keyboard = ready_device
            .interface::<ei::Keyboard>()
            .ok_or_else(|| "resumed EIS device does not expose ei::Keyboard".to_owned())?;

        let latest_serial = Arc::new(AtomicU32::new(connection.serial()));
        let depressed_mods = Arc::new(AtomicU32::new(0));
        let mods_notify = Arc::new(Notify::new());
        let disconnected = Arc::new(AtomicBool::new(false));

        let serial_bg = Arc::clone(&latest_serial);
        let mods_bg = Arc::clone(&depressed_mods);
        let mods_notify_bg = Arc::clone(&mods_notify);
        let disconnected_bg = Arc::clone(&disconnected);

        let keepalive_task = tokio::spawn(async move {
            loop {
                match next_raw_event(&async_fd).await {
                    Ok(Some(ei::Event::Connection(_, ei::connection::Event::Ping { ping }))) => {
                        ping.done(0);
                        let _ = async_fd.get_ref().flush();
                    }
                    Ok(Some(ei::Event::Connection(
                        _,
                        ei::connection::Event::Disconnected {
                            last_serial,
                            reason,
                            ..
                        },
                    ))) => {
                        serial_bg.store(last_serial, Ordering::SeqCst);
                        disconnected_bg.store(true, Ordering::SeqCst);
                        tracing::warn!(
                            target: "quickwrite::wayland",
                            ?reason,
                            "EIS connection disconnected; will reconnect on next operation"
                        );
                        break;
                    }
                    Ok(Some(ei::Event::Connection(
                        _,
                        ei::connection::Event::InvalidObject { last_serial, .. },
                    ))) => {
                        serial_bg.store(last_serial, Ordering::SeqCst);
                    }
                    Ok(Some(ei::Event::Device(_, ei::device::Event::Resumed { serial })))
                    | Ok(Some(ei::Event::Device(_, ei::device::Event::Paused { serial }))) => {
                        serial_bg.store(serial, Ordering::SeqCst);
                    }
                    Ok(Some(ei::Event::Keyboard(
                        _,
                        ei::keyboard::Event::Modifiers {
                            serial, depressed, ..
                        },
                    ))) => {
                        serial_bg.store(serial, Ordering::SeqCst);
                        mods_bg.store(depressed, Ordering::SeqCst);
                        mods_notify_bg.notify_waiters();
                    }
                    Ok(Some(_)) => {}
                    Ok(None) | Err(_) => {
                        disconnected_bg.store(true, Ordering::SeqCst);
                        tracing::warn!(
                            target: "quickwrite::wayland",
                            "EIS event loop ended; marking session for reconnect"
                        );
                        break;
                    }
                }
            }
        });

        Ok(Self {
            connection,
            device: ready_device,
            keyboard,
            latest_serial,
            depressed_mods,
            mods_notify,
            disconnected,
            sequence: 1,
            _keepalive_task: keepalive_task,
        })
    }

    fn is_alive(&self) -> bool {
        !self.disconnected.load(Ordering::SeqCst)
    }

    async fn wait_modifiers_clear(&self, timeout: Duration) {
        if self.depressed_mods.load(Ordering::SeqCst) == 0 {
            return;
        }
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        loop {
            let notified = self.mods_notify.notified();
            if self.depressed_mods.load(Ordering::SeqCst) == 0 {
                return;
            }
            tokio::select! {
                _ = &mut deadline => return,
                _ = notified => {
                    if self.depressed_mods.load(Ordering::SeqCst) == 0 {
                        return;
                    }
                }
            }
        }
    }

    async fn send_combo(&mut self, combo: KeyCombo) -> Result<(), String> {
        if !self.is_alive() {
            return Err("EIS keyboard session disconnected".to_owned());
        }

        let serial = self.latest_serial.load(Ordering::SeqCst);
        let seq = self.sequence;
        self.sequence = self.sequence.wrapping_add(1);

        self.device.device().start_emulating(serial, seq);
        self.keyboard
            .key(KEY_LEFTCTRL, ei::keyboard::KeyState::Press);
        self.device.device().frame(
            self.latest_serial.load(Ordering::SeqCst),
            now_monotonic_micros(),
        );
        self.connection
            .flush()
            .map_err(|err| format!("EIS flush failed (ctrl down): {err}"))?;

        tokio::time::sleep(Duration::from_millis(20)).await;

        self.keyboard
            .key(combo.keycode(), ei::keyboard::KeyState::Press);
        self.device.device().frame(
            self.latest_serial.load(Ordering::SeqCst),
            now_monotonic_micros(),
        );
        self.connection
            .flush()
            .map_err(|err| format!("EIS flush failed (key down): {err}"))?;

        tokio::time::sleep(Duration::from_millis(25)).await;

        self.keyboard
            .key(combo.keycode(), ei::keyboard::KeyState::Released);
        self.device.device().frame(
            self.latest_serial.load(Ordering::SeqCst),
            now_monotonic_micros(),
        );
        self.keyboard
            .key(KEY_LEFTCTRL, ei::keyboard::KeyState::Released);
        self.device.device().frame(
            self.latest_serial.load(Ordering::SeqCst),
            now_monotonic_micros(),
        );
        self.device
            .device()
            .stop_emulating(self.latest_serial.load(Ordering::SeqCst));
        self.connection
            .flush()
            .map_err(|err| format!("EIS flush failed (release + stop): {err}"))?;

        Ok(())
    }
}

/// Reads all bytes from a `PortalClipboard` `SelectionRead` pipe fd, safely handling
/// `O_NONBLOCK` (`WouldBlock` / `os error 11`) pipes returned by `xdg-desktop-portal`.
fn read_pipe_fd_to_end(fd: std::os::fd::OwnedFd, timeout: Duration) -> std::io::Result<Vec<u8>> {
    let mut file = fs::File::from(fd);
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let deadline = Instant::now() + timeout;
    loop {
        match file.read(&mut chunk) {
            Ok(0) => return Ok(buf),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "timed out waiting for non-blocking clipboard pipe",
                    ));
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            Err(err) => return Err(err),
        }
    }
}

/// Writes all bytes to a `PortalClipboard` `SelectionWrite` pipe fd, safely handling
/// `O_NONBLOCK` (`WouldBlock`) pipes when transferring larger payloads.
fn write_pipe_fd_all(
    fd: std::os::fd::OwnedFd,
    bytes: &[u8],
    timeout: Duration,
) -> std::io::Result<()> {
    let mut file = fs::File::from(fd);
    let mut written = 0usize;
    let deadline = Instant::now() + timeout;
    while written < bytes.len() {
        match file.write(&bytes[written..]) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "failed writing clipboard pipe",
                ));
            }
            Ok(n) => written += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "timed out writing non-blocking clipboard pipe",
                    ));
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            Err(err) => return Err(err),
        }
    }
    file.flush()
}

struct PortalClipboard {
    proxy: Arc<Clipboard>,
    owned_payload: Arc<Mutex<Option<Vec<u8>>>>,
    session_is_owner: Arc<AtomicBool>,
    external_change_seq: Arc<AtomicU64>,
    external_change_notify: Arc<Notify>,
    transfer_seq: Arc<AtomicU64>,
    transfer_notify: Arc<Notify>,
    latest_mimes: Arc<Mutex<Vec<String>>>,
    _owner_task: JoinHandle<()>,
    _transfer_task: JoinHandle<()>,
}

impl Drop for PortalClipboard {
    fn drop(&mut self) {
        self._owner_task.abort();
        self._transfer_task.abort();
    }
}

impl PortalClipboard {
    async fn attach(proxy: Clipboard) -> Result<Self, String> {
        let proxy = Arc::new(proxy);
        let owned_payload: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
        let session_is_owner = Arc::new(AtomicBool::new(false));
        let external_change_seq = Arc::new(AtomicU64::new(0));
        let external_change_notify = Arc::new(Notify::new());
        let transfer_seq = Arc::new(AtomicU64::new(0));
        let transfer_notify = Arc::new(Notify::new());
        let latest_mimes: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));

        let proxy_owner = Arc::clone(&proxy);
        let owner_flag_bg = Arc::clone(&session_is_owner);
        let owner_seq_bg = Arc::clone(&external_change_seq);
        let owner_notify_bg = Arc::clone(&external_change_notify);
        let mimes_bg = Arc::clone(&latest_mimes);
        let (owner_ready_tx, owner_ready_rx) =
            tokio::sync::oneshot::channel::<Result<(), String>>();
        let owner_task = tokio::spawn(async move {
            let owner_stream = match proxy_owner
                .receive_selection_owner_changed::<RemoteDesktop>()
                .await
            {
                Ok(s) => {
                    let _ = owner_ready_tx.send(Ok(()));
                    s
                }
                Err(err) => {
                    let _ = owner_ready_tx.send(Err(format!(
                        "failed to subscribe to SelectionOwnerChanged: {err}"
                    )));
                    return;
                }
            };
            tokio::pin!(owner_stream);
            while let Some((_sess, evt)) = owner_stream.next().await {
                let is_ours = evt.session_is_owner().unwrap_or(false);
                owner_flag_bg.store(is_ours, Ordering::SeqCst);
                if let Ok(mut guard) = mimes_bg.lock() {
                    *guard = evt.mime_types().to_vec();
                }
                if !is_ours {
                    owner_seq_bg.fetch_add(1, Ordering::SeqCst);
                    owner_notify_bg.notify_waiters();
                }
            }
        });

        let proxy_bg = Arc::clone(&proxy);
        let payload_bg = Arc::clone(&owned_payload);
        let transfer_seq_bg = Arc::clone(&transfer_seq);
        let transfer_notify_bg = Arc::clone(&transfer_notify);
        let (transfer_ready_tx, transfer_ready_rx) =
            tokio::sync::oneshot::channel::<Result<(), String>>();
        let transfer_task = tokio::spawn(async move {
            let transfer_stream = match proxy_bg.receive_selection_transfer::<RemoteDesktop>().await
            {
                Ok(s) => {
                    let _ = transfer_ready_tx.send(Ok(()));
                    s
                }
                Err(err) => {
                    let _ = transfer_ready_tx.send(Err(format!(
                        "failed to subscribe to SelectionTransfer: {err}"
                    )));
                    return;
                }
            };
            tokio::pin!(transfer_stream);
            while let Some((sess, _mime, serial)) = transfer_stream.next().await {
                let data = payload_bg.lock().ok().and_then(|g| g.clone());
                let Some(bytes) = data else {
                    let _ = proxy_bg.selection_write_done(&sess, serial, false).await;
                    continue;
                };
                match proxy_bg.selection_write(&sess, serial).await {
                    Ok(fd) => {
                        let write_res =
                            tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                                write_pipe_fd_all(
                                    std::os::fd::OwnedFd::from(fd),
                                    &bytes,
                                    Duration::from_secs(2),
                                )
                            })
                            .await;
                        let ok = matches!(write_res, Ok(Ok(())));
                        let _ = proxy_bg.selection_write_done(&sess, serial, ok).await;
                        if ok {
                            transfer_seq_bg.fetch_add(1, Ordering::SeqCst);
                            transfer_notify_bg.notify_waiters();
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            target: "quickwrite::wayland",
                            error = %err,
                            "PortalClipboard SelectionWrite failed"
                        );
                        let _ = proxy_bg.selection_write_done(&sess, serial, false).await;
                    }
                }
            }
        });

        owner_ready_rx
            .await
            .map_err(|_| "clipboard owner listener exited early".to_owned())??;
        transfer_ready_rx
            .await
            .map_err(|_| "clipboard transfer listener exited early".to_owned())??;

        Ok(Self {
            proxy,
            owned_payload,
            session_is_owner,
            external_change_seq,
            external_change_notify,
            transfer_seq,
            transfer_notify,
            latest_mimes,
            _owner_task: owner_task,
            _transfer_task: transfer_task,
        })
    }

    fn external_change_seq(&self) -> u64 {
        self.external_change_seq.load(Ordering::SeqCst)
    }

    fn transfer_seq(&self) -> u64 {
        self.transfer_seq.load(Ordering::SeqCst)
    }

    fn latest_mimes(&self) -> Vec<String> {
        self.latest_mimes
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    async fn wait_for_external_change(&self, since_seq: u64, timeout: Duration) -> bool {
        if self.external_change_seq() > since_seq {
            return true;
        }
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        loop {
            let notified = self.external_change_notify.notified();
            if self.external_change_seq() > since_seq {
                return true;
            }
            tokio::select! {
                _ = &mut deadline => return self.external_change_seq() > since_seq,
                _ = notified => {
                    if self.external_change_seq() > since_seq {
                        return true;
                    }
                }
            }
        }
    }

    async fn wait_for_transfer(&self, since_seq: u64, timeout: Duration) -> bool {
        if self.transfer_seq() > since_seq {
            return true;
        }
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        loop {
            let notified = self.transfer_notify.notified();
            if self.transfer_seq() > since_seq {
                return true;
            }
            tokio::select! {
                _ = &mut deadline => return self.transfer_seq() > since_seq,
                _ = notified => {
                    if self.transfer_seq() > since_seq {
                        return true;
                    }
                }
            }
        }
    }

    async fn read_text(
        &self,
        session: &ashpd::desktop::Session<RemoteDesktop>,
    ) -> Result<Option<String>, String> {
        if self.session_is_owner.load(Ordering::SeqCst)
            && let Some(bytes) = self.owned_payload.lock().ok().and_then(|g| g.clone())
        {
            return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
        }
        for mime in ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING"] {
            if let Ok(fd) = self.proxy.selection_read(session, mime).await {
                let bytes = tokio::time::timeout(
                    Duration::from_secs(2),
                    tokio::task::spawn_blocking(move || -> std::io::Result<Vec<u8>> {
                        read_pipe_fd_to_end(std::os::fd::OwnedFd::from(fd), Duration::from_secs(2))
                    }),
                )
                .await
                .map_err(|_| "timed out reading PortalClipboard SelectionRead fd".to_owned())?
                .map_err(|err| format!("PortalClipboard reader task panicked: {err}"))?
                .map_err(|err| format!("failed reading PortalClipboard fd: {err}"))?;

                return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
        Ok(None)
    }

    async fn snapshot(
        &self,
        session: &ashpd::desktop::Session<RemoteDesktop>,
    ) -> Result<ClipboardSnapshot, String> {
        if self.session_is_owner.load(Ordering::SeqCst)
            && let Some(bytes) = self.owned_payload.lock().ok().and_then(|g| g.clone())
        {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            return Ok(if text.is_empty() {
                ClipboardSnapshot::Empty
            } else {
                ClipboardSnapshot::Text(text)
            });
        }

        let mimes = self.latest_mimes();
        if !mimes.is_empty() && !has_plain_text_mime(&mimes) {
            return Ok(ClipboardSnapshot::NonText(mimes));
        }

        match self.read_text(session).await? {
            Some(text) if !text.is_empty() => Ok(ClipboardSnapshot::Text(text)),
            _ => Ok(ClipboardSnapshot::Empty),
        }
    }

    async fn write_text(
        &self,
        session: &ashpd::desktop::Session<RemoteDesktop>,
        text: &str,
    ) -> Result<(), String> {
        if let Ok(mut guard) = self.owned_payload.lock() {
            *guard = Some(text.as_bytes().to_vec());
        }
        self.proxy
            .set_selection(
                session,
                SetSelectionOptions::default()
                    .set_mime_types(&["text/plain;charset=utf-8", "text/plain"]),
            )
            .await
            .map_err(|err| format!("PortalClipboard::set_selection failed: {err}"))?;
        self.session_is_owner.store(true, Ordering::SeqCst);
        Ok(())
    }
}

struct LiveWaylandSession {
    _proxy: RemoteDesktop,
    session: ashpd::desktop::Session<RemoteDesktop>,
    eis: EisKeyboard,
    clipboard: PortalClipboard,
}

impl LiveWaylandSession {
    async fn connect(token_path: &Path) -> Result<Self, String> {
        ensure_host_app_registered().await?;

        let initial_token = load_restore_token_at(token_path)
            .map_err(|err| format!("failed to load restore_token: {err}"))?;

        let proxy = RemoteDesktop::new()
            .await
            .map_err(|err| format!("failed to connect to RemoteDesktop portal: {err}"))?;
        let clipboard_proxy = Clipboard::new()
            .await
            .map_err(|err| format!("failed to connect to Clipboard portal: {err}"))?;

        let mut attempt_token = initial_token;
        let (session, selected) = loop {
            let session = proxy
                .create_session(Default::default())
                .await
                .map_err(|err| format!("RemoteDesktop::create_session failed: {err}"))?;

            let mut opts = SelectDevicesOptions::default()
                .set_devices(DeviceType::KEYBOARD)
                .set_persist_mode(PersistMode::ExplicitlyRevoked);
            if let Some(ref tok) = attempt_token {
                opts = opts.set_restore_token(tok.as_str());
            }

            proxy
                .select_devices(&session, opts)
                .await
                .map_err(|err| format!("RemoteDesktop::select_devices failed: {err}"))?
                .response()
                .map_err(|err| format!("RemoteDesktop::select_devices response failed: {err}"))?;

            clipboard_proxy
                .request(&session, RequestClipboardOptions::default())
                .await
                .map_err(|err| format!("Clipboard::request failed: {err}"))?;

            let started = Instant::now();
            let selected = proxy
                .start(&session, None, Default::default())
                .await
                .map_err(|err| format!("RemoteDesktop::start failed: {err}"))?
                .response()
                .map_err(|err| format!("RemoteDesktop::start denied or cancelled: {err}"))?;

            tracing::info!(
                target: "quickwrite::wayland",
                start_ms = started.elapsed().as_millis() as u64,
                clipboard_enabled = selected.is_clipboard_enabled(),
                had_saved_token = attempt_token.is_some(),
                returned_token = selected.restore_token().is_some(),
                "RemoteDesktop + Clipboard portal session started"
            );

            if !selected.is_clipboard_enabled() && attempt_token.is_some() {
                tracing::warn!(
                    target: "quickwrite::wayland",
                    "saved restore_token lacked clipboard permission; retrying once without token"
                );
                let _ = session.close().await;
                attempt_token = None;
                continue;
            }

            if !selected.is_clipboard_enabled() {
                let _ = session.close().await;
                return Err(
                    "GNOME portal did not grant Clipboard access for RemoteDesktop session"
                        .to_owned(),
                );
            }

            if let Some(new_token) = selected.restore_token()
                && let Err(err) = save_restore_token_at(token_path, new_token)
            {
                tracing::warn!(
                    target: "quickwrite::wayland",
                    error = %err,
                    "failed to persist rotated restore_token"
                );
            }

            break (session, selected);
        };

        let _ = selected;
        let clipboard = PortalClipboard::attach(clipboard_proxy).await?;

        let fd = proxy
            .connect_to_eis(&session, ConnectToEISOptions::default())
            .await
            .map_err(|err| format!("RemoteDesktop::connect_to_eis failed: {err}"))?;
        let eis = EisKeyboard::connect(fd).await?;

        Ok(Self {
            _proxy: proxy,
            session,
            eis,
            clipboard,
        })
    }

    fn is_healthy(&self) -> bool {
        self.eis.is_alive()
    }
}

/// Thread-safe Wayland desktop session wrapper with transparent reconnect via `restore_token`.
pub struct WaylandDesktopSession {
    token_path: PathBuf,
    live: AsyncMutex<Option<LiveWaylandSession>>,
}

impl WaylandDesktopSession {
    pub fn new(token_path: PathBuf) -> Self {
        Self {
            token_path,
            live: AsyncMutex::new(None),
        }
    }

    pub async fn connect_or_reconnect(&self) -> Result<(), String> {
        let mut guard = self.live.lock().await;
        if let Some(old) = guard.take() {
            let _ = old.session.close().await;
        }
        let fresh = LiveWaylandSession::connect(&self.token_path).await?;
        *guard = Some(fresh);
        Ok(())
    }

    async fn ensure_live<'a>(
        &self,
        guard: &'a mut Option<LiveWaylandSession>,
    ) -> Result<&'a mut LiveWaylandSession, String> {
        let needs_reconnect = match guard.as_ref() {
            Some(s) => !s.is_healthy(),
            None => true,
        };
        if needs_reconnect {
            if let Some(old) = guard.take() {
                let _ = old.session.close().await;
            }
            tracing::info!(
                target: "quickwrite::wayland",
                "connecting/reconnecting RemoteDesktop + PortalClipboard session"
            );
            let fresh = LiveWaylandSession::connect(&self.token_path).await?;
            *guard = Some(fresh);
        }
        Ok(guard.as_mut().expect("session populated"))
    }

    pub async fn snapshot_clipboard(&self) -> Result<ClipboardSnapshot, String> {
        let mut guard = self.live.lock().await;
        let session = self.ensure_live(&mut guard).await?;
        session.clipboard.snapshot(&session.session).await
    }

    pub async fn write_clipboard_text(&self, text: &str) -> Result<(), String> {
        let mut guard = self.live.lock().await;
        let session = self.ensure_live(&mut guard).await?;
        session.clipboard.write_text(&session.session, text).await
    }

    pub async fn capture_selection(
        &self,
        capture_timeout_ms: u64,
    ) -> Result<CaptureResult, String> {
        let mut guard = self.live.lock().await;
        let session = self.ensure_live(&mut guard).await?;

        session
            .eis
            .wait_modifiers_clear(Duration::from_millis(500))
            .await;
        tokio::time::sleep(Duration::from_millis(35)).await;

        let seq_before = session.clipboard.external_change_seq();
        if let Err(err) = session.eis.send_combo(KeyCombo::CtrlC).await {
            // If EIS dropped right at injection time, drop session so next attempt reconnects.
            let _ = guard.take();
            return Err(err);
        }

        let changed = session
            .clipboard
            .wait_for_external_change(seq_before, Duration::from_millis(capture_timeout_ms))
            .await;
        if !changed {
            return Ok(CaptureResult::NoSelection);
        }

        match session.clipboard.read_text(&session.session).await? {
            Some(text) if !text.trim().is_empty() => Ok(CaptureResult::Selected(text)),
            _ => Ok(CaptureResult::NoSelection),
        }
    }

    pub async fn paste_text(
        &self,
        text: &str,
        confirm_timeout_ms: u64,
    ) -> Result<PasteOutcome, String> {
        let mut guard = self.live.lock().await;
        let session = self.ensure_live(&mut guard).await?;

        let transfer_before = session.clipboard.transfer_seq();
        session.clipboard.write_text(&session.session, text).await?;
        tokio::time::sleep(Duration::from_millis(20)).await;

        if let Err(err) = session.eis.send_combo(KeyCombo::CtrlV).await {
            // Transformed text is already safely published in PortalClipboard even if Ctrl+V failed.
            tracing::warn!(
                target: "quickwrite::wayland",
                error = %err,
                "Ctrl+V injection failed after publishing clipboard text"
            );
            return Ok(PasteOutcome::UnconfirmedTimeout);
        }

        let confirmed = session
            .clipboard
            .wait_for_transfer(
                transfer_before,
                Duration::from_millis(confirm_timeout_ms.max(400)),
            )
            .await;

        Ok(if confirmed {
            PasteOutcome::ConfirmedByTarget
        } else {
            PasteOutcome::UnconfirmedTimeout
        })
    }
}
