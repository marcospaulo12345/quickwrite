use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use ashpd::desktop::PersistMode;
use ashpd::desktop::clipboard::{Clipboard, RequestClipboardOptions, SetSelectionOptions};
use ashpd::desktop::remote_desktop::{
    ConnectToEISOptions, DeviceType, KeyState as PortalKeyState, NotifyKeyboardKeycodeOptions,
    RemoteDesktop, SelectDevicesOptions,
};
use futures_util::StreamExt;
use reis::PendingRequestResult;
use reis::ei;
use reis::event::{Device, DeviceCapability, EiEvent, EiEventConverter};
use reis::handshake::EiHandshaker;
use tokio::io::unix::AsyncFd;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use crate::shortcuts;

// Linux evdev keycodes (from linux/input-event-codes.h)
pub const KEY_LEFTCTRL: u32 = 29;
pub const KEY_C: u32 = 46;
pub const KEY_V: u32 = 47;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjectMethod {
    Eis,
    Dbus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCombo {
    CtrlC,
    CtrlV,
}

impl KeyCombo {
    pub fn keycode(self) -> u32 {
        match self {
            KeyCombo::CtrlC => KEY_C,
            KeyCombo::CtrlV => KEY_V,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            KeyCombo::CtrlC => "Ctrl+C",
            KeyCombo::CtrlV => "Ctrl+V",
        }
    }
}

pub fn default_token_path() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("quickwrite-probe").join("restore_token")
}

pub fn load_restore_token(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(content) => {
            let trimmed = content.trim().to_owned();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed))
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("failed to read token from {path:?}")),
    }
}

pub fn save_restore_token(path: &Path, token: &str) -> Result<()> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        bail!("refusing to save empty restore token");
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create token dir {parent:?}"))?;
    }
    fs::write(path, format!("{trimmed}\n"))
        .with_context(|| format!("failed to write token to {path:?}"))?;
    Ok(())
}

async fn next_raw_event(async_fd: &AsyncFd<ei::Context>) -> Result<Option<ei::Event>> {
    loop {
        if let Some(pending) = async_fd.get_ref().pending_event() {
            match pending {
                PendingRequestResult::Request(event) => return Ok(Some(event)),
                PendingRequestResult::ParseError(err) => {
                    return Err(anyhow!("EIS wire parse error: {err}"));
                }
                PendingRequestResult::InvalidObject(_) => continue,
            }
        }

        let mut guard = async_fd
            .readable()
            .await
            .context("failed awaiting EIS socket readability")?;
        match guard.get_inner().read() {
            Ok(_) => {
                guard.clear_ready();
            }
            Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(err) => return Err(err).context("failed reading EIS socket"),
        }
    }
}

/// Returns a monotonic timestamp in microseconds (aligned with boot uptime / CLOCK_MONOTONIC).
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
    sequence: u32,
    _keepalive_task: JoinHandle<()>,
}

impl Drop for EisKeyboard {
    fn drop(&mut self) {
        self._keepalive_task.abort();
    }
}

impl EisKeyboard {
    async fn connect(fd: std::os::fd::OwnedFd) -> Result<Self> {
        let stream = UnixStream::from(fd);
        stream
            .set_nonblocking(true)
            .context("failed to set EIS UnixStream nonblocking")?;

        let context = ei::Context::new(stream).context("failed to create reis ei::Context")?;
        context.flush().context("failed initial EIS flush")?;
        // SAFETY: ei::Context owns an Arc<BackendInner> containing the UnixStream, so the fd
        // remains valid and open for the entire lifetime of AsyncFd<ei::Context>.
        let async_fd = unsafe {
            AsyncFd::register_with_interest(context.clone(), tokio::io::Interest::READABLE)
        }
        .context("failed to register EIS socket with Tokio AsyncFd")?;

        // Manual handshake loop using AsyncFd::readable() to avoid reis 0.6.1 lost-wakeup bug.
        let mut handshaker = EiHandshaker::new(
            "quickwrite-phase1-probe",
            ei::handshake::ContextType::Sender,
        );
        let handshake_resp = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(raw) = next_raw_event(&async_fd).await? {
                if let Some(resp) = handshaker
                    .handle_event(raw)
                    .context("EIS handshake protocol error")?
                {
                    return Ok::<_, anyhow::Error>(resp);
                }
            }
            Err(anyhow!("EIS socket closed during handshake"))
        })
        .await
        .context("timed out during EIS handshake")??;

        let mut converter = EiEventConverter::new(&context, handshake_resp);
        let connection = converter.connection().clone();
        println!(
            "[eis] handshake succeeded (initial serial={})",
            connection.serial()
        );

        let mut keyboard_device: Option<Device> = None;

        let ready_device = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                while let Some(event) = converter.next_event() {
                    match event {
                        EiEvent::SeatAdded(seat_added) => {
                            println!("[eis] SeatAdded: {:?}", seat_added.seat.name());
                            seat_added
                                .seat
                                .bind_capabilities(DeviceCapability::Keyboard.into());
                            connection.flush().context("flush after seat bind failed")?;
                        }
                        EiEvent::DeviceAdded(device_added) => {
                            let has_kb = device_added
                                .device
                                .has_capability(DeviceCapability::Keyboard);
                            println!(
                                "[eis] DeviceAdded: {:?} (keyboard={has_kb})",
                                device_added.device.name()
                            );
                            if has_kb {
                                keyboard_device = Some(device_added.device);
                            }
                        }
                        EiEvent::DeviceResumed(resumed) => {
                            println!(
                                "[eis] DeviceResumed: {:?} (serial={})",
                                resumed.device.name(),
                                resumed.serial
                            );
                            if resumed.device.has_capability(DeviceCapability::Keyboard) {
                                return Ok::<Device, anyhow::Error>(resumed.device);
                            }
                            if let Some(dev) = keyboard_device.clone()
                                && dev == resumed.device
                            {
                                return Ok(dev);
                            }
                        }
                        EiEvent::Disconnected(disc) => {
                            bail!(
                                "EIS server disconnected: reason={:?}, explanation={:?}",
                                disc.reason,
                                disc.explanation
                            );
                        }
                        other => {
                            println!("[eis] event: {other:?}");
                        }
                    }
                }

                let Some(raw) = next_raw_event(&async_fd).await? else {
                    return Err(anyhow!(
                        "EIS event stream ended before keyboard device resumed"
                    ));
                };
                converter
                    .handle_event(raw)
                    .context("EIS event converter error")?;
            }
        })
        .await
        .context("timed out waiting for EIS keyboard device to resume")??;

        let keyboard = ready_device
            .interface::<ei::Keyboard>()
            .ok_or_else(|| anyhow!("resumed EIS device does not expose ei::Keyboard"))?;

        let latest_serial = Arc::new(AtomicU32::new(connection.serial()));
        let depressed_mods = Arc::new(AtomicU32::new(0));
        let mods_notify = Arc::new(Notify::new());

        // Keep reading EIS server events in background: answer Pings, keep server serial current,
        // and track physical depressed modifiers so we never inject Ctrl+C with stale serial or held Alt/Super.
        let serial_bg = Arc::clone(&latest_serial);
        let mods_bg = Arc::clone(&depressed_mods);
        let mods_notify_bg = Arc::clone(&mods_notify);
        let keepalive_task = tokio::spawn(async move {
            while let Ok(Some(raw)) = next_raw_event(&async_fd).await {
                match raw {
                    ei::Event::Connection(_, ei::connection::Event::Ping { ping }) => {
                        ping.done(0);
                        let _ = async_fd.get_ref().flush();
                    }
                    ei::Event::Connection(
                        _,
                        ei::connection::Event::Disconnected {
                            last_serial,
                            reason,
                            explanation,
                        },
                    ) => {
                        serial_bg.store(last_serial, Ordering::SeqCst);
                        eprintln!(
                            "[eis] DISCONNECTED: reason={reason:?} explanation={explanation:?}"
                        );
                        break;
                    }
                    ei::Event::Connection(
                        _,
                        ei::connection::Event::InvalidObject {
                            last_serial,
                            invalid_id,
                        },
                    ) => {
                        serial_bg.store(last_serial, Ordering::SeqCst);
                        eprintln!("[eis] INVALID_OBJECT: id={invalid_id} serial={last_serial}");
                    }
                    ei::Event::Device(_, ei::device::Event::Resumed { serial }) => {
                        serial_bg.store(serial, Ordering::SeqCst);
                    }
                    ei::Event::Device(_, ei::device::Event::Paused { serial }) => {
                        serial_bg.store(serial, Ordering::SeqCst);
                        eprintln!("[eis] DevicePaused (serial={serial})");
                    }
                    ei::Event::Keyboard(
                        _,
                        ei::keyboard::Event::Modifiers {
                            serial, depressed, ..
                        },
                    ) => {
                        serial_bg.store(serial, Ordering::SeqCst);
                        mods_bg.store(depressed, Ordering::SeqCst);
                        mods_notify_bg.notify_waiters();
                    }
                    _ => {}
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
            sequence: 1,
            _keepalive_task: keepalive_task,
        })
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

    async fn send_combo(&mut self, combo: KeyCombo) -> Result<()> {
        let serial = self.latest_serial.load(Ordering::SeqCst);
        let mods = self.depressed_mods.load(Ordering::SeqCst);
        let seq = self.sequence;
        self.sequence = self.sequence.wrapping_add(1);
        println!(
            "[eis] injecting {} (serial={serial}, seq={seq}, depressed_mods={mods})",
            combo.label()
        );

        self.device.device().start_emulating(serial, seq);
        self.keyboard
            .key(KEY_LEFTCTRL, ei::keyboard::KeyState::Press);
        self.device.device().frame(
            self.latest_serial.load(Ordering::SeqCst),
            now_monotonic_micros(),
        );
        self.connection
            .flush()
            .context("EIS flush failed (ctrl down)")?;

        tokio::time::sleep(Duration::from_millis(20)).await;

        self.keyboard
            .key(combo.keycode(), ei::keyboard::KeyState::Press);
        self.device.device().frame(
            self.latest_serial.load(Ordering::SeqCst),
            now_monotonic_micros(),
        );
        self.connection
            .flush()
            .context("EIS flush failed (key down)")?;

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
            .context("EIS flush failed (release + stop)")?;

        Ok(())
    }
}

/// Zero-focus-steal clipboard controller backed by `org.freedesktop.portal.Clipboard`.
pub struct PortalClipboard {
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
    async fn attach(proxy: Clipboard) -> Result<Self> {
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
        let (owner_ready_tx, owner_ready_rx) = tokio::sync::oneshot::channel::<Result<()>>();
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
                    let _ = owner_ready_tx.send(Err(anyhow!(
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
        let (transfer_ready_tx, transfer_ready_rx) = tokio::sync::oneshot::channel::<Result<()>>();
        let transfer_task = tokio::spawn(async move {
            let transfer_stream = match proxy_bg.receive_selection_transfer::<RemoteDesktop>().await
            {
                Ok(s) => {
                    let _ = transfer_ready_tx.send(Ok(()));
                    s
                }
                Err(err) => {
                    let _ = transfer_ready_tx.send(Err(anyhow!(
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
                                let mut file = fs::File::from(std::os::fd::OwnedFd::from(fd));
                                file.write_all(&bytes)?;
                                file.flush()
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
                        eprintln!("[portal-clipboard] SelectionWrite failed: {err}");
                        let _ = proxy_bg.selection_write_done(&sess, serial, false).await;
                    }
                }
            }
        });

        owner_ready_rx
            .await
            .context("owner listener task exited early")??;
        transfer_ready_rx
            .await
            .context("transfer listener task exited early")??;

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

    pub fn external_change_seq(&self) -> u64 {
        self.external_change_seq.load(Ordering::SeqCst)
    }

    pub fn transfer_seq(&self) -> u64 {
        self.transfer_seq.load(Ordering::SeqCst)
    }

    pub fn latest_mimes(&self) -> Vec<String> {
        self.latest_mimes
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub async fn wait_for_external_change(&self, since_seq: u64, timeout: Duration) -> bool {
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

    pub async fn wait_for_transfer(&self, since_seq: u64, timeout: Duration) -> bool {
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

    pub async fn read_text(
        &self,
        session: &ashpd::desktop::Session<RemoteDesktop>,
    ) -> Result<Option<String>> {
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
                        let mut file = fs::File::from(std::os::fd::OwnedFd::from(fd));
                        let mut buf = Vec::new();
                        file.read_to_end(&mut buf)?;
                        Ok(buf)
                    }),
                )
                .await
                .context("timed out reading PortalClipboard SelectionRead fd")?
                .context("PortalClipboard reader task panicked")?
                .context("failed reading PortalClipboard fd")?;

                return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
        Ok(None)
    }

    pub async fn write_text(
        &self,
        session: &ashpd::desktop::Session<RemoteDesktop>,
        text: &str,
    ) -> Result<()> {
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
            .context("PortalClipboard::set_selection failed")?;
        self.session_is_owner.store(true, Ordering::SeqCst);
        Ok(())
    }
}

pub struct RemoteInputSession {
    proxy: RemoteDesktop,
    session: ashpd::desktop::Session<RemoteDesktop>,
    eis: Option<EisKeyboard>,
    clipboard: Option<PortalClipboard>,
    method: InjectMethod,
}

impl RemoteInputSession {
    pub async fn start(
        already_registered: bool,
        use_token: bool,
        method: InjectMethod,
        request_clipboard: bool,
    ) -> Result<Self> {
        if !already_registered {
            shortcuts::register_host_identity().await?;
        }

        let token_path = default_token_path();
        let initial_token = if use_token {
            load_restore_token(&token_path)?
        } else {
            None
        };

        let proxy = RemoteDesktop::new()
            .await
            .context("failed to connect to org.freedesktop.portal.RemoteDesktop")?;
        println!(
            "[remote-desktop] portal interface version: {}",
            proxy.version()
        );

        let available = proxy
            .available_device_types()
            .await
            .context("failed to query AvailableDeviceTypes")?;
        println!("[remote-desktop] available device types: {available:?}");

        let clipboard_proxy = if request_clipboard {
            match Clipboard::new().await {
                Ok(cb) => {
                    println!(
                        "[portal-clipboard] portal interface version: {}",
                        cb.version()
                    );
                    Some(cb)
                }
                Err(err) => {
                    println!(
                        "[portal-clipboard] unavailable ({err}); will fall back to wl-clipboard"
                    );
                    None
                }
            }
        } else {
            None
        };

        // Try with saved token first; if clipboard was requested but an older keyboard-only token
        // returned clipboard_enabled=false, retry once without token so GNOME grants both.
        let mut attempt_token = initial_token;
        let (session, selected) = loop {
            println!(
                "[remote-desktop] starting session (method={method:?}, had_saved_token={}, request_clipboard={})",
                attempt_token.is_some(),
                clipboard_proxy.is_some()
            );

            let session = proxy
                .create_session(Default::default())
                .await
                .context("RemoteDesktop::create_session failed")?;
            println!("[remote-desktop] session created");

            let mut opts = SelectDevicesOptions::default()
                .set_devices(DeviceType::KEYBOARD)
                .set_persist_mode(PersistMode::ExplicitlyRevoked);
            if let Some(ref tok) = attempt_token {
                opts = opts.set_restore_token(tok.as_str());
            }

            proxy
                .select_devices(&session, opts)
                .await
                .context("RemoteDesktop::select_devices failed")?
                .response()
                .context("RemoteDesktop::select_devices response failed")?;

            if let Some(ref cb) = clipboard_proxy {
                cb.request(&session, RequestClipboardOptions::default())
                    .await
                    .context("Clipboard::request failed")?;
            }

            let start_started = Instant::now();
            let selected = proxy
                .start(&session, None, Default::default())
                .await
                .context("RemoteDesktop::start failed")?
                .response()
                .context("RemoteDesktop::start response failed (user cancelled?)")?;
            let start_ms = start_started.elapsed().as_millis();

            println!(
                "[remote-desktop] started in {start_ms} ms | granted_devices={:?} | clipboard_enabled={} | returned_restore_token={}",
                selected.devices(),
                selected.is_clipboard_enabled(),
                selected.restore_token().is_some()
            );

            if clipboard_proxy.is_some()
                && !selected.is_clipboard_enabled()
                && attempt_token.is_some()
            {
                println!(
                    "[remote-desktop] saved token lacked clipboard permission -> retrying once to request Keyboard + Clipboard..."
                );
                let _ = session.close().await;
                attempt_token = None;
                continue;
            }

            if let Some(new_token) = selected.restore_token() {
                if use_token {
                    save_restore_token(&token_path, new_token)?;
                    let rotated = attempt_token.as_deref() != Some(new_token);
                    println!(
                        "[remote-desktop] saved restore_token to {} (rotated={rotated})",
                        token_path.display()
                    );
                }
            } else {
                println!("[remote-desktop] WARNING: portal did not return a restore_token!");
            }

            break (session, selected);
        };

        let clipboard = if selected.is_clipboard_enabled() {
            match clipboard_proxy {
                Some(cb) => Some(PortalClipboard::attach(cb).await?),
                None => None,
            }
        } else {
            None
        };

        let eis = match method {
            InjectMethod::Eis => {
                let fd = proxy
                    .connect_to_eis(&session, ConnectToEISOptions::default())
                    .await
                    .context("RemoteDesktop::connect_to_eis failed")?;
                Some(EisKeyboard::connect(fd).await?)
            }
            InjectMethod::Dbus => None,
        };

        Ok(Self {
            proxy,
            session,
            eis,
            clipboard,
            method,
        })
    }

    pub fn portal_clipboard(&self) -> Option<&PortalClipboard> {
        self.clipboard.as_ref()
    }

    pub fn session_handle(&self) -> &ashpd::desktop::Session<RemoteDesktop> {
        &self.session
    }

    pub async fn wait_modifiers_clear(&self, timeout: Duration) {
        if let Some(ref eis) = self.eis {
            eis.wait_modifiers_clear(timeout).await;
        }
    }

    pub async fn send_combo(&mut self, combo: KeyCombo) -> Result<()> {
        match self.method {
            InjectMethod::Eis => {
                let eis = self
                    .eis
                    .as_mut()
                    .ok_or_else(|| anyhow!("EIS backend not initialized"))?;
                eis.send_combo(combo).await
            }
            InjectMethod::Dbus => {
                let opts = NotifyKeyboardKeycodeOptions::default();
                self.proxy
                    .notify_keyboard_keycode(
                        &self.session,
                        KEY_LEFTCTRL as i32,
                        PortalKeyState::Pressed,
                        opts,
                    )
                    .await?;
                tokio::time::sleep(Duration::from_millis(20)).await;
                self.proxy
                    .notify_keyboard_keycode(
                        &self.session,
                        combo.keycode() as i32,
                        PortalKeyState::Pressed,
                        NotifyKeyboardKeycodeOptions::default(),
                    )
                    .await?;
                tokio::time::sleep(Duration::from_millis(25)).await;
                self.proxy
                    .notify_keyboard_keycode(
                        &self.session,
                        combo.keycode() as i32,
                        PortalKeyState::Released,
                        NotifyKeyboardKeycodeOptions::default(),
                    )
                    .await?;
                self.proxy
                    .notify_keyboard_keycode(
                        &self.session,
                        KEY_LEFTCTRL as i32,
                        PortalKeyState::Released,
                        NotifyKeyboardKeycodeOptions::default(),
                    )
                    .await?;
                Ok(())
            }
        }
    }
}

pub async fn run_probe(
    combo: KeyCombo,
    delay_sec: u64,
    use_token: bool,
    method: InjectMethod,
) -> Result<()> {
    let mut session = RemoteInputSession::start(false, use_token, method, false).await?;

    println!(
        "[remote-desktop] switch focus to your target app (IDE/Firefox). Sending {} in {}s...",
        combo.label(),
        delay_sec
    );
    for remaining in (1..=delay_sec).rev() {
        println!("  ... {remaining}s");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }

    let t0 = Instant::now();
    session.send_combo(combo).await?;
    println!(
        "[remote-desktop] sent {} via {:?} in {} ms",
        combo.label(),
        method,
        t0.elapsed().as_millis()
    );

    // Keep session alive briefly so compositor finishes delivering keystrokes cleanly.
    tokio::time::sleep(Duration::from_millis(250)).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_loads_and_rotates_restore_token() {
        let dir = std::env::temp_dir().join(format!(
            "quickwrite-probe-token-test-{}",
            std::process::id()
        ));
        let path = dir.join("restore_token");
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(load_restore_token(&path).unwrap(), None);

        save_restore_token(&path, "token-v1").unwrap();
        assert_eq!(
            load_restore_token(&path).unwrap(),
            Some("token-v1".to_owned())
        );

        save_restore_token(&path, "token-v2").unwrap();
        assert_eq!(
            load_restore_token(&path).unwrap(),
            Some("token-v2".to_owned())
        );

        assert!(save_restore_token(&path, "   ").is_err());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn evdev_keycodes_match_linux_standard() {
        assert_eq!(KEY_LEFTCTRL, 29);
        assert_eq!(KeyCombo::CtrlC.keycode(), 46);
        assert_eq!(KeyCombo::CtrlV.keycode(), 47);
    }

    #[test]
    fn monotonic_micros_is_non_decreasing() {
        let a = now_monotonic_micros();
        let b = now_monotonic_micros();
        assert!(b >= a);
    }
}
