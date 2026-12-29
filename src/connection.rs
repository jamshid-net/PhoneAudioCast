//! One phone = one [`Machine`] (pure logic, unit-tested) + one [`Link`] (the
//! WinRT object). The engine feeds events into the machine and executes the
//! [`Action`] it returns.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use tracing::{debug, info, warn};
use windows::Foundation::TypedEventHandler;
use windows::Media::Audio::{
    AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus as OpenStatus,
    AudioPlaybackConnectionState,
};
use windows::core::{HRESULT, HSTRING};

use crate::engine::Event;

const START_TIMEOUT: Duration = Duration::from_secs(15);
const OPEN_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_BACKOFF: Duration = Duration::from_secs(30);
/// A connection must survive this long before the backoff is reset. Otherwise a
/// link that opens and instantly drops would be retried every second forever.
const STABLE_AFTER: Duration = Duration::from_secs(10);

/// 1s, 2s, 4s, 8s, 16s, 30s, 30s, ...
pub fn backoff(attempt: u32) -> Duration {
    Duration::from_secs(1 << attempt.min(5)).min(MAX_BACKOFF)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Disabled, not present, radio off or PC suspended. No WinRT object.
    Inactive,
    /// `StartAsync` in flight.
    Starting { deadline: Instant },
    /// Announced to the phone, waiting for the user (auto-connect is off).
    Ready,
    /// `OpenAsync` in flight.
    Opening { deadline: Instant },
    /// Audio can flow.
    Open { since: Instant },
    /// Last attempt failed. The old object is kept alive so the PC stays
    /// announced as a sink; it is replaced when the timer fires.
    Backoff { until: Instant },
}

impl Phase {
    pub fn label(&self) -> &'static str {
        match self {
            Phase::Inactive => "Inactive",
            Phase::Starting { .. } => "Starting",
            Phase::Ready => "Ready",
            Phase::Opening { .. } => "Opening",
            Phase::Open { .. } => "Open",
            Phase::Backoff { .. } => "Backoff",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub enum Action {
    None,
    /// Close the old object (if any), create a new one and call `StartAsync`.
    Create,
    /// Call `OpenAsync` on the current object.
    Open,
    /// Close and drop the object.
    Close,
}

/// How a start/open attempt ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Success,
    Failed,
    /// Retrying quickly is pointless: denied by the system / unsupported device.
    Refused,
}

#[derive(Debug)]
pub struct Machine {
    phase: Phase,
    attempt: u32,
    auto_open: bool,
    /// The user pressed "Connect now" while auto-connect is off.
    want_open: bool,
}

impl Machine {
    pub fn new(auto_open: bool) -> Self {
        Self { phase: Phase::Inactive, attempt: 0, auto_open, want_open: false }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn is_active(&self) -> bool {
        self.phase != Phase::Inactive
    }

    pub fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Open { .. })
    }

    /// When [`Machine::tick`] has to be called next.
    pub fn next_wake(&self) -> Option<Instant> {
        match self.phase {
            Phase::Starting { deadline } | Phase::Opening { deadline } => Some(deadline),
            Phase::Backoff { until } => Some(until),
            _ => None,
        }
    }

    pub fn activate(&mut self, now: Instant) -> Action {
        if self.is_active() {
            return Action::None;
        }
        self.attempt = 0;
        self.create(now)
    }

    pub fn deactivate(&mut self) -> Action {
        if !self.is_active() {
            return Action::None;
        }
        self.phase = Phase::Inactive;
        self.attempt = 0;
        self.want_open = false;
        Action::Close
    }

    /// User asked for a (re)connect right now.
    pub fn kick(&mut self, now: Instant) -> Action {
        if !self.is_active() {
            return Action::None;
        }
        self.attempt = 0;
        self.want_open = true;
        self.create(now)
    }

    pub fn set_auto_open(&mut self, on: bool, now: Instant) -> Action {
        self.auto_open = on;
        if on && self.phase == Phase::Ready { self.open(now) } else { Action::None }
    }

    pub fn started(&mut self, outcome: Outcome, now: Instant) -> Action {
        if !matches!(self.phase, Phase::Starting { .. }) {
            return Action::None;
        }
        match outcome {
            Outcome::Success if self.auto_open || self.want_open => self.open(now),
            Outcome::Success => {
                self.phase = Phase::Ready;
                Action::None
            }
            _ => self.fail(outcome, now),
        }
    }

    pub fn opened(&mut self, outcome: Outcome, now: Instant) -> Action {
        match (self.phase, outcome) {
            (Phase::Opening { .. }, Outcome::Success) => {
                self.set_open(now);
                Action::None
            }
            (Phase::Opening { .. } | Phase::Open { .. }, Outcome::Failed | Outcome::Refused) => {
                self.fail(outcome, now)
            }
            _ => Action::None,
        }
    }

    /// `StateChanged` fired, or the health check read `State()`.
    pub fn state_changed(&mut self, open: bool, now: Instant) -> Action {
        match (self.phase, open) {
            (Phase::Open { since }, false) => {
                if now.duration_since(since) >= STABLE_AFTER {
                    self.attempt = 0;
                }
                self.fail(Outcome::Failed, now)
            }
            (Phase::Ready | Phase::Opening { .. } | Phase::Backoff { .. }, true) => {
                self.set_open(now);
                Action::None
            }
            // Closed while starting/opening: the pending operation reports the result.
            _ => Action::None,
        }
    }

    pub fn tick(&mut self, now: Instant) -> Action {
        match self.phase {
            Phase::Starting { deadline } | Phase::Opening { deadline } if now >= deadline => {
                self.fail(Outcome::Failed, now)
            }
            Phase::Backoff { until } if now >= until => self.create(now),
            _ => Action::None,
        }
    }

    fn create(&mut self, now: Instant) -> Action {
        self.phase = Phase::Starting { deadline: now + START_TIMEOUT };
        Action::Create
    }

    fn open(&mut self, now: Instant) -> Action {
        self.phase = Phase::Opening { deadline: now + OPEN_TIMEOUT };
        Action::Open
    }

    fn set_open(&mut self, now: Instant) {
        self.want_open = false;
        self.phase = Phase::Open { since: now };
    }

    fn fail(&mut self, outcome: Outcome, now: Instant) -> Action {
        let delay = if outcome == Outcome::Refused { MAX_BACKOFF } else { backoff(self.attempt) };
        self.attempt = self.attempt.saturating_add(1);
        self.want_open = false;
        self.phase = Phase::Backoff { until: now + delay };
        Action::None
    }
}

/// Owns the `AudioPlaybackConnection`. Must stay alive for as long as audio
/// should play; dropping it closes the connection.
pub struct Link {
    conn: AudioPlaybackConnection,
    token: i64,
    generation: u64,
    cancel: Option<Box<dyn FnOnce() + Send>>,
}

impl Link {
    /// Creates the connection and subscribes to `StateChanged`.
    /// `Ok(None)`: Windows says this device cannot stream audio to the PC.
    pub fn create(id: &str, generation: u64, tx: &Sender<Event>) -> windows::core::Result<Option<Self>> {
        let conn = match AudioPlaybackConnection::TryCreateFromId(&HSTRING::from(id)) {
            Ok(conn) => conn,
            // windows-rs maps a null return value to an "empty" error with S_OK.
            Err(e) if e.code() == HRESULT(0) => return Ok(None),
            Err(e) => return Err(e),
        };
        let tx = tx.clone();
        let handler = TypedEventHandler::new(
            move |sender: windows::core::Ref<AudioPlaybackConnection>, _| {
                if let Some(conn) = sender.as_ref() {
                    match conn.State() {
                        Ok(state) => {
                            let open = state == AudioPlaybackConnectionState::Opened;
                            let _ = tx.send(Event::ConnectionState { generation, open });
                        }
                        Err(e) => warn!(generation, "reading connection state failed: {e}"),
                    }
                }
                Ok(())
            },
        );
        let token = conn.StateChanged(&handler)?;
        Ok(Some(Self { conn, token, generation, cancel: None }))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_open(&self) -> windows::core::Result<bool> {
        Ok(self.conn.State()? == AudioPlaybackConnectionState::Opened)
    }

    pub fn start(&mut self, tx: &Sender<Event>) -> windows::core::Result<()> {
        let generation = self.generation;
        let tx = tx.clone();
        let op = self.conn.StartAsync()?;
        op.when(move |result| {
            let outcome = match result {
                Ok(()) => {
                    info!(generation, "StartAsync: OK");
                    Outcome::Success
                }
                Err(e) => {
                    log_op_error("StartAsync", generation, &e);
                    Outcome::Failed
                }
            };
            let _ = tx.send(Event::Started { generation, outcome });
        })?;
        self.cancel = Some(Box::new(move || drop(op.Cancel())));
        Ok(())
    }

    pub fn open(&mut self, tx: &Sender<Event>) -> windows::core::Result<()> {
        let generation = self.generation;
        let tx = tx.clone();
        let op = self.conn.OpenAsync()?;
        op.when(move |result| {
            let status = result.and_then(|r| Ok((r.Status()?, r.ExtendedError()?)));
            let outcome = match status {
                Ok((status, error)) => {
                    let (name, outcome) = classify(status);
                    let hresult = format_args!("{:#010X}", error.0).to_string();
                    if outcome == Outcome::Success {
                        info!(generation, status = name, hresult, "OpenAsync finished");
                    } else {
                        warn!(generation, status = name, hresult, "OpenAsync finished: {}", error.message());
                    }
                    outcome
                }
                Err(e) => {
                    log_op_error("OpenAsync", generation, &e);
                    Outcome::Failed
                }
            };
            let _ = tx.send(Event::Opened { generation, outcome });
        })?;
        self.cancel = Some(Box::new(move || drop(op.Cancel())));
        Ok(())
    }

    /// The pending operation completed, nothing left to cancel.
    pub fn op_done(&mut self) {
        self.cancel = None;
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel();
        }
        if let Err(e) = self.conn.RemoveStateChanged(self.token) {
            warn!(self.generation, "RemoveStateChanged failed: {e}");
        }
        // Explicit Close: merely releasing our reference would leave the link up
        // while a pending operation or callback still holds another one.
        match self.conn.Close() {
            Ok(()) => debug!(self.generation, "connection object closed"),
            Err(e) => warn!(self.generation, "Close failed: {e}"),
        }
    }
}

fn log_op_error(op: &str, generation: u64, e: &windows::core::Error) {
    const CANCELLED: HRESULT = HRESULT(0x8007_04C7_u32 as i32);
    if e.code() == CANCELLED {
        debug!(generation, "{op}: cancelled");
    } else {
        warn!(generation, hresult = format!("{:#010X}", e.code().0), "{op} failed: {}", e.message());
    }
}

fn classify(status: OpenStatus) -> (&'static str, Outcome) {
    match status {
        OpenStatus::Success => ("Success", Outcome::Success),
        OpenStatus::RequestTimedOut => ("RequestTimedOut", Outcome::Failed),
        OpenStatus::DeniedBySystem => ("DeniedBySystem", Outcome::Refused),
        OpenStatus::UnknownFailure => ("UnknownFailure", Outcome::Failed),
        _ => ("(undocumented status)", Outcome::Failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: Duration = Duration::from_secs(1);

    fn open_machine(now: Instant) -> Machine {
        let mut m = Machine::new(true);
        assert_eq!(m.activate(now), Action::Create);
        assert_eq!(m.started(Outcome::Success, now), Action::Open);
        assert_eq!(m.opened(Outcome::Success, now), Action::None);
        assert!(m.is_open());
        m
    }

    #[test]
    fn backoff_doubles_up_to_30s() {
        let secs: Vec<_> = (0..8).map(|a| backoff(a).as_secs()).collect();
        assert_eq!(secs, [1, 2, 4, 8, 16, 30, 30, 30]);
        assert_eq!(backoff(u32::MAX).as_secs(), 30);
    }

    #[test]
    fn failures_back_off_exponentially_then_retry() {
        let mut now = Instant::now();
        let mut m = Machine::new(true);
        assert_eq!(m.activate(now), Action::Create);
        for expected in [1, 2, 4, 8, 16, 30, 30] {
            assert_eq!(m.started(Outcome::Success, now), Action::Open);
            // The object must be kept (no Close) so the PC stays announced.
            assert_eq!(m.opened(Outcome::Failed, now), Action::None);
            assert_eq!(m.phase(), Phase::Backoff { until: now + expected * SEC });
            assert_eq!(m.tick(now + expected * SEC - Duration::from_millis(1)), Action::None);
            now += expected * SEC;
            assert_eq!(m.tick(now), Action::Create);
        }
    }

    #[test]
    fn stable_connection_resets_backoff_but_flapping_does_not() {
        let mut now = Instant::now();
        let mut m = open_machine(now);
        for expected in [1, 2, 4] {
            assert_eq!(m.state_changed(false, now), Action::None);
            assert_eq!(m.phase(), Phase::Backoff { until: now + expected * SEC });
            now += expected * SEC;
            assert_eq!(m.tick(now), Action::Create);
            let _ = m.started(Outcome::Success, now);
            let _ = m.opened(Outcome::Success, now);
            assert!(m.is_open());
        }
        now += STABLE_AFTER;
        let _ = m.state_changed(false, now);
        assert_eq!(m.phase(), Phase::Backoff { until: now + SEC });
    }

    #[test]
    fn hung_operations_hit_the_watchdog() {
        let now = Instant::now();
        let mut m = Machine::new(true);
        let _ = m.activate(now);
        assert_eq!(m.next_wake(), Some(now + START_TIMEOUT));
        let _ = m.tick(now + START_TIMEOUT);
        assert!(matches!(m.phase(), Phase::Backoff { .. }));

        let mut m = Machine::new(true);
        let _ = m.activate(now);
        let _ = m.started(Outcome::Success, now);
        let _ = m.tick(now + OPEN_TIMEOUT);
        assert!(matches!(m.phase(), Phase::Backoff { .. }));
    }

    #[test]
    fn refused_waits_the_maximum() {
        let now = Instant::now();
        let mut m = Machine::new(true);
        let _ = m.activate(now);
        let _ = m.started(Outcome::Success, now);
        let _ = m.opened(Outcome::Refused, now);
        assert_eq!(m.phase(), Phase::Backoff { until: now + MAX_BACKOFF });
    }

    #[test]
    fn manual_mode_waits_for_the_user_and_stays_announced() {
        let now = Instant::now();
        let mut m = Machine::new(false);
        let _ = m.activate(now);
        assert_eq!(m.started(Outcome::Success, now), Action::None);
        assert_eq!(m.phase(), Phase::Ready);
        // One manual attempt, then back to Ready instead of retrying forever.
        assert_eq!(m.kick(now), Action::Create);
        assert_eq!(m.started(Outcome::Success, now), Action::Open);
        let _ = m.opened(Outcome::Failed, now);
        assert_eq!(m.tick(now + SEC), Action::Create);
        assert_eq!(m.started(Outcome::Success, now + SEC), Action::None);
        assert_eq!(m.phase(), Phase::Ready);
        assert_eq!(m.set_auto_open(true, now + SEC), Action::Open);
    }

    #[test]
    fn phone_initiated_open_is_accepted_during_backoff() {
        let now = Instant::now();
        let mut m = Machine::new(true);
        let _ = m.activate(now);
        let _ = m.started(Outcome::Success, now);
        let _ = m.opened(Outcome::Failed, now);
        let _ = m.state_changed(true, now);
        assert!(m.is_open());
        assert_eq!(m.next_wake(), None);
    }

    #[test]
    fn deactivate_closes_and_ignores_late_results() {
        let now = Instant::now();
        let mut m = open_machine(now);
        assert_eq!(m.deactivate(), Action::Close);
        assert_eq!(m.deactivate(), Action::None);
        assert_eq!(m.opened(Outcome::Success, now), Action::None);
        assert_eq!(m.state_changed(true, now), Action::None);
        assert_eq!(m.kick(now), Action::None);
        assert_eq!(m.phase(), Phase::Inactive);
    }

    #[test]
    fn every_open_status_is_handled() {
        assert_eq!(classify(OpenStatus::Success).1, Outcome::Success);
        assert_eq!(classify(OpenStatus::RequestTimedOut).1, Outcome::Failed);
        assert_eq!(classify(OpenStatus::DeniedBySystem).1, Outcome::Refused);
        assert_eq!(classify(OpenStatus::UnknownFailure).1, Outcome::Failed);
        assert_eq!(classify(OpenStatus(99)).1, Outcome::Failed);
    }
}
