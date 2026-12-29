//! The engine thread owns every WinRT object and all state. Callbacks and the
//! UI only send [`Event`]s, so there are no locks around the logic and the UI
//! thread never waits for Bluetooth.

use std::collections::{BTreeMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{debug, error, info, warn};
use windows::Devices::Radios::Radio;
use windows::Media::Audio::AudioPlaybackConnection;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::audio_out::{self, Follower, Output, Stream};
use crate::config::{Config, DeviceConfig};
use crate::connection::{Action, Link, Machine, Outcome, Phase};
use crate::radio::{self, RadioStatus, Radios};
use crate::tray::WM_APP_UPDATE;
use crate::watcher::{Change, Watcher};

/// Bluetooth needs a moment after the PC wakes up.
const RESUME_SETTLE: Duration = Duration::from_secs(3);
/// While suspended the process normally does not run at all. If it keeps
/// running this long, the resume notification was lost.
const SUSPEND_AWAKE_LIMIT: u32 = 60;
const HEALTH_INTERVAL: Duration = Duration::from_secs(2);
/// Whether to restart the phone's audio session after this many silent checks
/// in a row: three quick attempts, then one every 30 s. A paused phone looks
/// exactly like a stalled stream, so this must never give up; it is inaudible.
fn nudge_due(silent_checks: u32) -> bool {
    matches!(silent_checks, 3 | 6 | 9) || (silent_checks > 9 && silent_checks.is_multiple_of(15))
}
/// `State()` still reads Closed for a moment after `OpenAsync` succeeded.
const HEALTH_GRACE: Duration = Duration::from_secs(3);
const IDLE_INTERVAL: Duration = Duration::from_secs(30);
const RADIO_POLL: Duration = Duration::from_secs(60);
const RADIO_QUERY_TIMEOUT: Duration = Duration::from_secs(15);
const WATCHER_RETRY: Duration = Duration::from_secs(5);
/// Shorter interruptions are not reported to the user.
const DISCONNECT_NOTICE_DELAY: Duration = Duration::from_secs(5);

pub enum Event {
    Device { watch: u64, change: Change },
    ConnectionState { generation: u64, open: bool },
    Started { generation: u64, outcome: Outcome },
    Opened { generation: u64, outcome: Outcome },
    RadiosDirty,
    Radios(windows::core::Result<Radios>),
    SetEnabled { id: String, enabled: bool },
    SetAutoOpen(bool),
    SetNotifications(bool),
    ConnectNow,
    /// The sender is notified once all connections are closed.
    Suspend(SyncSender<()>),
    Resume,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Disconnected,
    Waiting,
    Connected,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub status: Status,
}

/// Everything the tray shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub devices: Vec<DeviceView>,
    /// Windows cannot receive Bluetooth audio at all.
    pub service_error: bool,
    pub radio: RadioStatus,
    pub output: Option<Output>,
    pub stream: Stream,
    pub auto_open: bool,
    pub notifications: bool,
}

/// Shown to the user as a balloon; the texts are in `i18n`.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Connected(String),
    Disconnected(String),
    PairPhone,
    OutputMuted(String),
    NoOutput,
}

/// Engine -> UI.
#[derive(Default)]
pub struct Shared {
    pub hwnd: AtomicIsize,
    snapshot: Mutex<Snapshot>,
    notices: Mutex<Vec<Notice>>,
}

impl Shared {
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.notices.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn wake_ui(&self) {
        let hwnd = self.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            let hwnd = HWND(hwnd as *mut _);
            if let Err(e) = unsafe { PostMessageW(Some(hwnd), WM_APP_UPDATE, WPARAM(0), LPARAM(0)) } {
                debug!("waking the UI failed: {e}");
            }
        }
    }
}

struct Device {
    name: String,
    enabled: bool,
    /// Currently reported by the device watcher.
    present: bool,
    machine: Machine,
    link: Option<Link>,
    logged_phase: &'static str,
    /// Last state the user was told about.
    announced: bool,
    lost_at: Option<Instant>,
}

pub struct Engine {
    tx: Sender<Event>,
    shared: Arc<Shared>,
    config: Config,
    config_path: PathBuf,
    devices: BTreeMap<String, Device>,
    next_generation: u64,
    watcher: Option<Watcher>,
    watch: u64,
    /// Ids seen since the current watcher started.
    seen: HashSet<String>,
    watcher_retry_at: Option<Instant>,
    service_error: bool,
    /// "Pair your phone" is shown once per start.
    pairing_hint_shown: bool,
    radio_watcher: Option<Watcher>,
    radios: Option<Radios>,
    radio: RadioStatus,
    radio_query: Option<Instant>,
    radios_dirty: bool,
    radio_poll_at: Instant,
    output: Option<Output>,
    stream: Stream,
    follower: Follower,
    silent_checks: u32,
    output_check_at: Instant,
    suspended: bool,
    suspended_ticks: u32,
    resume_at: Option<Instant>,
}

/// Runs the engine until [`Event::Quit`]; `done` is signalled at the end.
pub fn spawn(
    tx: Sender<Event>,
    rx: Receiver<Event>,
    shared: Arc<Shared>,
    config_path: PathBuf,
    done: SyncSender<()>,
) -> std::io::Result<()> {
    thread::Builder::new().name("engine".into()).spawn(move || {
        if let Err(e) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            error!("RoInitialize failed: {e}");
        }
        // A bug must not leave a dead engine behind a healthy-looking tray icon.
        loop {
            let run = || Engine::new(tx.clone(), shared.clone(), config_path.clone()).run(&rx);
            match catch_unwind(AssertUnwindSafe(run)) {
                Ok(()) => break,
                Err(_) => {
                    error!("engine crashed, restarting it");
                    thread::sleep(Duration::from_secs(2));
                }
            }
        }
        let _ = done.send(());
    })?;
    Ok(())
}

impl Engine {
    fn new(tx: Sender<Event>, shared: Arc<Shared>, config_path: PathBuf) -> Self {
        let now = Instant::now();
        Self {
            tx,
            shared,
            config: Config::load(&config_path),
            config_path,
            devices: BTreeMap::new(),
            next_generation: 1,
            watcher: None,
            watch: 0,
            seen: HashSet::new(),
            watcher_retry_at: None,
            service_error: false,
            pairing_hint_shown: false,
            radio_watcher: None,
            radios: None,
            radio: RadioStatus::Unknown,
            radio_query: None,
            radios_dirty: false,
            radio_poll_at: now,
            output: None,
            stream: Stream::Idle,
            follower: Follower::default(),
            silent_checks: 0,
            output_check_at: now,
            suspended: false,
            suspended_ticks: 0,
            resume_at: None,
        }
    }

    fn run(mut self, rx: &Receiver<Event>) {
        self.start_watchers();
        self.query_radios();
        loop {
            let now = Instant::now();
            self.tick(now);
            self.reconcile(now);
            self.publish(now);
            match rx.recv_timeout(self.sleep_time(Instant::now())) {
                Ok(Event::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(event) => self.handle(event),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
        info!("engine stopping, closing all connections");
        self.close_all();
    }

    fn sleep_time(&self, now: Instant) -> Duration {
        if self.suspended {
            return Duration::from_secs(1);
        }
        let mut wake = self.output_check_at.min(self.radio_poll_at);
        let timers = [
            self.watcher_retry_at,
            self.resume_at,
            self.radio_query.map(|t| t + RADIO_QUERY_TIMEOUT),
        ];
        for t in timers.into_iter().flatten() {
            wake = wake.min(t);
        }
        for d in self.devices.values() {
            let notice = d.lost_at.map(|t| t + DISCONNECT_NOTICE_DELAY);
            for t in [d.machine.next_wake(), notice].into_iter().flatten() {
                wake = wake.min(t);
            }
        }
        wake.saturating_duration_since(now)
    }

    // ---- events ---------------------------------------------------------

    fn handle(&mut self, event: Event) {
        let now = Instant::now();
        match event {
            Event::Device { watch, change } if watch == self.watch => self.on_device_change(change),
            Event::Device { .. } => {}
            Event::Started { generation, outcome } => self.with_link(generation, |engine, id| {
                engine.update(id, |m| m.started(outcome, now));
            }),
            Event::Opened { generation, outcome } => self.with_link(generation, |engine, id| {
                engine.update(id, |m| m.opened(outcome, now));
            }),
            Event::ConnectionState { generation, open } => {
                let Some(id) = self.find(generation) else { return };
                info!(
                    device = self.devices[&id].name,
                    generation,
                    state = if open { "Opened" } else { "Closed" },
                    "StateChanged"
                );
                self.update(&id, |m| m.state_changed(open, now));
            }
            Event::RadiosDirty => {
                self.radios_dirty = true;
                self.query_radios();
            }
            Event::Radios(result) => self.on_radios(result),
            Event::SetEnabled { id, enabled } => {
                if let Some(device) = self.devices.get_mut(&id) {
                    info!(device = device.name, enabled, "device switched by the user");
                    device.enabled = enabled;
                    let entry = DeviceConfig { name: device.name.clone(), enabled };
                    self.config.devices.insert(id, entry);
                    self.save_config();
                }
            }
            Event::SetAutoOpen(on) => {
                info!(on, "auto-connect switched by the user");
                self.config.auto_open = on;
                self.save_config();
                for id in self.ids() {
                    self.update(&id, |m| m.set_auto_open(on, now));
                }
            }
            Event::SetNotifications(on) => {
                self.config.notifications = on;
                self.save_config();
            }
            Event::ConnectNow => {
                info!("connect requested by the user");
                for id in self.ids() {
                    self.update(&id, |m| m.kick(now));
                }
            }
            Event::Suspend(ack) => {
                info!("PC is going to sleep, closing all connections");
                self.suspended = true;
                self.suspended_ticks = 0;
                self.resume_at = None;
                self.close_all();
                let _ = ack.try_send(());
            }
            Event::Resume => {
                info!("PC resumed");
                self.resume();
            }
            Event::Quit => {}
        }
    }

    /// Runs `f` for the device that owns `generation`; results that belong to
    /// an already replaced connection object are dropped here.
    fn with_link(&mut self, generation: u64, f: impl FnOnce(&mut Self, &str)) {
        match self.find(generation) {
            Some(id) => {
                if let Some(link) = self.devices.get_mut(&id).and_then(|d| d.link.as_mut()) {
                    link.op_done();
                }
                f(self, &id);
            }
            None => debug!(generation, "ignoring a result of a closed connection"),
        }
    }

    fn find(&self, generation: u64) -> Option<String> {
        let owns = |d: &Device| d.link.as_ref().is_some_and(|l| l.generation() == generation);
        self.devices.iter().find(|(_, d)| owns(d)).map(|(id, _)| id.clone())
    }

    fn ids(&self) -> Vec<String> {
        self.devices.keys().cloned().collect()
    }

    fn on_device_change(&mut self, change: Change) {
        match change {
            Change::Added { id, name } => {
                info!(name, id, "device added");
                self.seen.insert(id.clone());
                let known = self.config.devices.get(&id);
                let enabled = known.map_or(self.config.enable_new_devices, |d| d.enabled);
                let entry = DeviceConfig { name: name.clone(), enabled };
                if known != Some(&entry) {
                    self.config.devices.insert(id.clone(), entry);
                    self.save_config();
                }
                let auto_open = self.config.auto_open;
                let device = self.devices.entry(id).or_insert_with(|| Device {
                    name: String::new(),
                    enabled,
                    present: false,
                    machine: Machine::new(auto_open),
                    link: None,
                    logged_phase: "Inactive",
                    announced: false,
                    lost_at: None,
                });
                device.name = name;
                device.present = true;
            }
            // Property changes (e.g. signal strength) say nothing about the
            // audio link; reconnecting here would interrupt playback.
            Change::Updated { id } => debug!(id, "device updated"),
            Change::Removed { id } => {
                info!(id, "device removed");
                self.seen.remove(&id);
                if let Some(device) = self.devices.get_mut(&id) {
                    device.present = false;
                }
            }
            Change::EnumerationCompleted => {
                info!(devices = self.seen.len(), "device enumeration completed");
                for (id, device) in &mut self.devices {
                    device.present = self.seen.contains(id);
                }
                if self.seen.is_empty() && !self.pairing_hint_shown {
                    self.pairing_hint_shown = true;
                    push_notice(&self.shared, Notice::PairPhone);
                }
            }
            Change::Stopped => {
                warn!("device watcher stopped unexpectedly");
                self.watcher = None;
                self.watcher_retry_at = Some(Instant::now() + WATCHER_RETRY);
            }
        }
    }

    // ---- watchers and radios --------------------------------------------

    fn start_watchers(&mut self) {
        self.watcher_retry_at = None;
        self.watcher = None;
        self.watch += 1;
        self.seen.clear();
        let watch = self.watch;
        let tx = self.tx.clone();
        let result = AudioPlaybackConnection::GetDeviceSelector().and_then(|selector| {
            debug!(selector = selector.to_string_lossy(), "device selector");
            Watcher::start(&selector, move |change| {
                let _ = tx.send(Event::Device { watch, change });
            })
        });
        match result {
            Ok(watcher) => {
                info!(watch, "device watcher started");
                self.watcher = Some(watcher);
                self.service_error = false;
            }
            Err(e) => {
                error!(hresult = format!("{:#010X}", e.code().0), "starting the device watcher failed: {}", e.message());
                self.watcher_retry_at = Some(Instant::now() + WATCHER_RETRY);
                self.service_error = true;
            }
        }

        // Reports adapters being plugged in or removed.
        let tx = self.tx.clone();
        let result = Radio::GetDeviceSelector().and_then(|selector| {
            Watcher::start(&selector, move |_| {
                let _ = tx.send(Event::RadiosDirty);
            })
        });
        self.radio_watcher = result
            .inspect_err(|e| warn!("radio watcher unavailable, falling back to polling: {e}"))
            .ok();
    }

    fn query_radios(&mut self) {
        if self.radio_query.is_some() {
            return; // `radios_dirty` triggers another round when it finishes
        }
        self.radios_dirty = false;
        let now = Instant::now();
        self.radio_poll_at = now + RADIO_POLL;
        match radio::query(&self.tx) {
            Ok(()) => self.radio_query = Some(now),
            Err(e) => warn!("GetRadiosAsync failed: {e}"),
        }
    }

    fn on_radios(&mut self, result: windows::core::Result<Radios>) {
        self.radio_query = None;
        let status = match result {
            Ok(radios) => {
                let status = radios.status;
                self.radios = Some(radios);
                status
            }
            Err(e) => {
                warn!("GetRadiosAsync failed: {e}");
                RadioStatus::Unknown
            }
        };
        if status != self.radio {
            info!(from = self.radio.label(), to = status.label(), "Bluetooth radio");
            let came_back = status == RadioStatus::On && !self.radio.usable();
            self.radio = status;
            if came_back && !self.suspended {
                self.start_watchers();
            }
        }
        if self.radios_dirty {
            self.query_radios();
        }
    }

    // ---- timers ---------------------------------------------------------

    fn tick(&mut self, now: Instant) {
        if self.suspended {
            self.suspended_ticks += 1;
            if self.suspended_ticks > SUSPEND_AWAKE_LIMIT {
                warn!("still running after a suspend notification, resuming");
                self.resume();
            }
            return;
        }
        if self.resume_at.is_some_and(|t| now >= t) {
            self.resume_at = None;
            self.start_watchers();
            self.radio_query = None;
            self.query_radios();
        }
        if self.watcher_retry_at.is_some_and(|t| now >= t) {
            self.start_watchers();
        }
        if self.radio_query.is_some_and(|t| now >= t + RADIO_QUERY_TIMEOUT) {
            warn!("GetRadiosAsync did not finish in time");
            self.radio_query = None;
        }
        if now >= self.radio_poll_at {
            self.query_radios();
        }
        if now >= self.output_check_at {
            self.check_health(now);
            let old = self.output.as_ref().map(|o| o.id.clone());
            self.check_output(now);
            self.check_stream(old, now);
        }
        for id in self.ids() {
            self.update(&id, |m| m.tick(now));
        }
    }

    /// Catches a lost `StateChanged` event: "Connected" in the tray must mean
    /// that Windows also says Opened.
    fn check_health(&mut self, now: Instant) {
        for id in self.ids() {
            let device = &self.devices[&id];
            match device.machine.phase() {
                Phase::Open { since } if now >= since + HEALTH_GRACE => {}
                _ => continue,
            }
            let open = match device.link.as_ref().map(Link::is_open) {
                Some(Ok(open)) => open,
                Some(Err(e)) => {
                    warn!(device = device.name, "health check failed: {e}");
                    false
                }
                None => false,
            };
            if !open {
                warn!(device = device.name, "connection is closed but no event was received");
                self.update(&id, |m| m.state_changed(false, now));
            }
        }
    }

    fn check_output(&mut self, now: Instant) {
        let connected = self.devices.values().any(|d| d.machine.is_open());
        self.output_check_at = now + if connected { HEALTH_INTERVAL } else { IDLE_INTERVAL };
        let output = audio_out::default_output().unwrap_or_else(|e| {
            warn!("reading the default output failed: {e}");
            None
        });
        if output == self.output {
            return;
        }
        let id = |o: &Option<Output>| o.as_ref().map(|o| o.id.clone());
        let device_changed = id(&output) != id(&self.output);
        let silent = |o: &Option<Output>| o.as_ref().is_none_or(|o| o.silent);
        let became_silent = silent(&output) && (!silent(&self.output) || device_changed);
        info!(
            output = output.as_ref().map_or("(none)", |o| &o.name),
            silent = silent(&output),
            "default output"
        );
        self.output = output;
        if connected && became_silent {
            self.notify_silent();
        }
    }

    /// An open connection does not prove that anything can be heard.
    fn check_stream(&mut self, old_output: Option<String>, now: Instant) {
        let connected = self.devices.values().any(|d| d.machine.is_open());
        if !connected {
            self.follower = Follower::default();
        }
        let result = if connected { audio_out::phone_stream() } else { Ok((Stream::Idle, None)) };
        let (stream, playing_on) = match result {
            Ok(found) => found,
            Err(e) => {
                debug!("reading the phone's audio session failed: {e}");
                return;
            }
        };
        let new_output = self.output.as_ref().map(|o| o.id.as_str());
        if self.follower.check(old_output.as_deref(), new_output, playing_on.as_deref()) {
            info!("the phone's stream did not follow the new default output, re-opening");
            for id in self.ids() {
                if self.devices[&id].machine.is_open() {
                    self.update(&id, |m| m.kick(now));
                }
            }
        }
        if stream != self.stream {
            info!("phone audio: {} -> {}", self.stream.label(), stream.label());
            self.stream = stream;
        }
        if stream != Stream::Silent {
            self.silent_checks = 0;
            return;
        }
        self.silent_checks += 1;
        if nudge_due(self.silent_checks) {
            if self.silent_checks <= 9 {
                info!("the stream is open but silent, restarting its audio session");
            } else {
                debug!("still silent, restarting the audio session");
            }
            if let Err(e) = audio_out::nudge() {
                warn!("restarting the audio session failed: {e}");
            }
        }
    }

    fn resume(&mut self) {
        // Also covers a resume without a preceding suspend (critical suspend).
        self.close_all();
        self.suspended = false;
        self.resume_at = Some(Instant::now() + RESUME_SETTLE);
    }

    // ---- connections ----------------------------------------------------

    /// Starts and stops connections so that they match what is wanted.
    fn reconcile(&mut self, now: Instant) {
        let usable = !self.suspended && self.resume_at.is_none() && self.radio.usable();
        for id in self.ids() {
            let device = &self.devices[&id];
            let wanted = usable && device.enabled && device.present;
            if wanted != device.machine.is_active() {
                self.update(&id, |m| if wanted { m.activate(now) } else { m.deactivate() });
            }
        }
    }

    fn close_all(&mut self) {
        for id in self.ids() {
            self.update(&id, Machine::deactivate);
        }
    }

    /// Applies a state-machine step and executes the resulting action.
    fn update(&mut self, id: &str, step: impl FnOnce(&mut Machine) -> Action) {
        let Some(device) = self.devices.get_mut(id) else { return };
        let mut action = step(&mut device.machine);
        loop {
            log_transition(device);
            let result = match action {
                Action::None => return,
                Action::Close => {
                    device.link = None;
                    return;
                }
                Action::Create => {
                    device.link = None; // close the old object first
                    let generation = self.next_generation;
                    self.next_generation += 1;
                    match Link::create(id, generation, &self.tx) {
                        Ok(Some(mut link)) => {
                            let started = link.start(&self.tx);
                            device.link = Some(link);
                            started.map_err(|e| ("StartAsync", Outcome::Failed, e))
                        }
                        Ok(None) => {
                            warn!(device = device.name, "Windows reports no audio streaming support");
                            action = device.machine.started(Outcome::Refused, Instant::now());
                            continue;
                        }
                        Err(e) => Err(("TryCreateFromId", Outcome::Failed, e)),
                    }
                }
                Action::Open => match device.link.as_mut() {
                    Some(link) => link.open(&self.tx).map_err(|e| ("OpenAsync", Outcome::Failed, e)),
                    None => Ok(()), // unreachable; the open timeout recovers from it
                },
            };
            let Err((call, outcome, e)) = result else { return };
            warn!(
                device = device.name,
                hresult = format!("{:#010X}", e.code().0),
                "{call} failed: {}",
                e.message()
            );
            let now = Instant::now();
            action = match action {
                Action::Create => device.machine.started(outcome, now),
                _ => device.machine.opened(outcome, now),
            };
        }
    }

    // ---- output to the UI -----------------------------------------------

    fn publish(&mut self, now: Instant) {
        let mut connected_now = false;
        for device in self.devices.values_mut() {
            if device.machine.is_open() {
                device.lost_at = None;
                if !device.announced {
                    device.announced = true;
                    connected_now = true;
                    if self.config.notifications {
                        push_notice(&self.shared, Notice::Connected(device.name.clone()));
                    }
                }
            } else if device.announced {
                let lost_at = *device.lost_at.get_or_insert(now);
                if now >= lost_at + DISCONNECT_NOTICE_DELAY {
                    device.announced = false;
                    device.lost_at = None;
                    if self.config.notifications && !self.suspended {
                        push_notice(&self.shared, Notice::Disconnected(device.name.clone()));
                    }
                }
            }
        }
        if connected_now {
            self.output_check_at = now; // switch to the short interval
            if self.output.as_ref().is_none_or(|o| o.silent) {
                self.notify_silent();
            }
        }

        let devices = self.devices.iter().filter(|(_, d)| d.present || d.machine.is_active());
        let snapshot = Snapshot {
            devices: devices
                .map(|(id, d)| DeviceView {
                    id: id.clone(),
                    name: d.name.clone(),
                    enabled: d.enabled,
                    status: status(d.machine.phase()),
                })
                .collect(),
            service_error: self.service_error,
            radio: self.radio,
            output: self.output.clone(),
            stream: self.stream,
            auto_open: self.config.auto_open,
            notifications: self.config.notifications,
        };
        let mut current = self.shared.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        if *current != snapshot {
            *current = snapshot;
            drop(current);
            self.shared.wake_ui();
        }
    }

    fn notify_silent(&self) {
        let notice = match &self.output {
            Some(output) => Notice::OutputMuted(output.name.clone()),
            None => Notice::NoOutput,
        };
        warn!("connected, but the output is silent: {notice:?}");
        if self.config.notifications {
            push_notice(&self.shared, notice);
        }
    }

    fn save_config(&self) {
        if let Err(e) = self.config.save(&self.config_path) {
            error!("saving the config failed: {e:#}");
        }
    }
}

fn push_notice(shared: &Shared, notice: Notice) {
    shared.notices.lock().unwrap_or_else(PoisonError::into_inner).push(notice);
    shared.wake_ui();
}

fn status(phase: Phase) -> Status {
    match phase {
        Phase::Inactive => Status::Disconnected,
        Phase::Open { .. } => Status::Connected,
        _ => Status::Waiting,
    }
}

fn log_transition(device: &mut Device) {
    let phase = device.machine.phase();
    let label = phase.label();
    if label != device.logged_phase {
        let retry = match phase {
            Phase::Backoff { until } => {
                format!(", retry in {:.0?}", until.saturating_duration_since(Instant::now()))
            }
            _ => String::new(),
        };
        info!(device = device.name, "{} -> {label}{retry}", device.logged_phase);
        device.logged_phase = label;
    }
}

#[cfg(test)]
mod tests {
    use super::nudge_due;

    #[test]
    fn silent_streams_are_restarted_quickly_then_slowly_but_forever() {
        let due: Vec<u32> = (0..=60).filter(|n| nudge_due(*n)).collect();
        assert_eq!(due, [3, 6, 9, 15, 30, 45, 60]);
    }
}
