//! What can be heard: the default output, and the phone's own audio session.
//!
//! An `Opened` connection only means that the Bluetooth link is up. While the
//! phone streams, the Windows audio service (not this process) plays it in a
//! session named "... A2DP SNK", visible in the Volume mixer. Its level meter is
//! the only proof of sound.

use std::thread;
use std::time::Duration;

use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, DEVICE_STATE_ACTIVE, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::{Interface, PWSTR, Result};

/// Volumes below this are inaudible.
const INAUDIBLE: f32 = 0.005;

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    pub silent: bool,
}

/// Audio arriving from the phones, best case first when several are connected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stream {
    Playing,
    /// The stream runs but carries pure silence.
    Silent,
    /// Muted by the user in the Volume mixer.
    Muted,
    /// The phone sends nothing: paused, or playing somewhere else.
    #[default]
    Idle,
}

impl Stream {
    pub fn label(self) -> &'static str {
        match self {
            Stream::Playing => "playing",
            Stream::Silent => "silent or paused",
            Stream::Muted => "phone is muted in the Volume mixer",
            Stream::Idle => "nothing from the phone",
        }
    }

    fn classify(active: bool, muted: bool, peak: f32) -> Self {
        match (active, muted) {
            (false, _) => Stream::Idle,
            (true, true) => Stream::Muted,
            (true, false) if peak > 0.0 => Stream::Playing,
            (true, false) => Stream::Silent,
        }
    }
}

struct Session {
    /// Id of the output it plays on.
    output: String,
    volume: ISimpleAudioVolume,
    stream: Stream,
}

unsafe fn take_string(raw: PWSTR) -> String {
    unsafe {
        let text = raw.to_string().unwrap_or_default();
        CoTaskMemFree(Some(raw.0 as _));
        text
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// `Ok(None)`: the PC has no active playback device.
pub fn default_output() -> Result<Option<Output>> {
    const NAME: PROPERTYKEY = PKEY_Device_FriendlyName;
    unsafe {
        let device = match enumerator()?.GetDefaultAudioEndpoint(eRender, eMultimedia) {
            Ok(device) => device,
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
            Err(e) => return Err(e),
        };
        let id = take_string(device.GetId()?);
        let name = device.OpenPropertyStore(STGM_READ)?.GetValue(&NAME)?.to_string();
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        let silent = volume.GetMute()?.as_bool() || volume.GetMasterVolumeLevelScalar()? < INAUDIBLE;
        Ok(Some(Output { id, name, silent }))
    }
}

/// The phones' sessions on all outputs (the user may have moved them).
fn phone_sessions() -> Result<Vec<Session>> {
    let mut found = Vec::new();
    unsafe {
        let devices = enumerator()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            // A device can vanish at any moment; the others still count.
            let Ok(device) = devices.Item(i) else { continue };
            let Ok(output) = device.GetId().map(|id| take_string(id)) else { continue };
            let sessions = device
                .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                .and_then(|m| m.GetSessionEnumerator());
            let Ok(sessions) = sessions else { continue };
            for j in 0..sessions.GetCount()? {
                let session = sessions.GetSession(j)?;
                if !take_string(session.GetDisplayName()?).contains("A2DP SNK") {
                    continue;
                }
                let volume: ISimpleAudioVolume = session.cast()?;
                let muted = volume.GetMute()?.as_bool() || volume.GetMasterVolume()? < INAUDIBLE;
                let peak = session.cast::<IAudioMeterInformation>()?.GetPeakValue()?;
                let active = session.GetState()? == AudioSessionStateActive;
                found.push(Session { output: output.clone(), volume, stream: Stream::classify(active, muted, peak) });
            }
        }
    }
    Ok(found)
}

/// The best stream and the id of the output it plays on (if any).
pub fn phone_stream() -> Result<(Stream, Option<String>)> {
    let best = phone_sessions()?.into_iter().min_by_key(|s| s.stream);
    Ok(match best {
        Some(session) if session.stream != Stream::Idle => (session.stream, Some(session.output)),
        _ => (Stream::Idle, None),
    })
}

/// Decides what to do when the default output changes while a phone is
/// connected: headphones plugged in or out, a Bluetooth headset switched on.
/// Normally Windows moves the phone's stream along. If it does not, the
/// connection has to be re-opened, or the sound would be lost.
#[derive(Debug, Default)]
pub struct Follower {
    last: Option<String>,
    moving: Option<u32>,
}

impl Follower {
    const PATIENCE: u32 = 3;

    /// Called on every check. Returns true if the stream was left behind.
    pub fn check(&mut self, old: Option<&str>, new: Option<&str>, playing_on: Option<&str>) -> bool {
        if old != new && self.last.is_some() && self.last.as_deref() == old {
            // Streams the user pinned to another output are left alone.
            self.moving = Some(0);
        }
        if playing_on.is_some() {
            self.last = playing_on.map(Into::into);
        }
        let (Some(checks), Some(_)) = (self.moving, new) else { return false };
        if playing_on == new {
            self.moving = None;
            return false;
        }
        self.moving = Some(checks + 1);
        if checks + 1 < Self::PATIENCE {
            return false;
        }
        self.moving = None;
        true
    }
}

/// Windows sometimes receives the phone's packets but never plays them. Muting
/// and unmuting the session restarts it without dropping the connection.
/// Blocks for a second per silent session; user-muted sessions are not touched.
pub fn nudge() -> Result<()> {
    for session in phone_sessions()?.iter().filter(|s| s.stream == Stream::Silent) {
        unsafe {
            session.volume.SetMute(true, std::ptr::null())?;
            thread::sleep(Duration::from_secs(1));
            // Windows remembers a mute, so try hard to undo ours.
            session
                .volume
                .SetMute(false, std::ptr::null())
                .or_else(|_| session.volume.SetMute(false, std::ptr::null()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_mute_is_never_mistaken_for_a_stall() {
        assert_eq!(Stream::classify(true, true, 0.0), Stream::Muted);
        assert_eq!(Stream::classify(true, false, 0.0), Stream::Silent);
        assert_eq!(Stream::classify(true, false, 0.1), Stream::Playing);
        assert_eq!(Stream::classify(false, false, 0.0), Stream::Idle);
    }

    #[test]
    fn follows_the_default_output() {
        let (a, b) = (Some("a"), Some("b"));
        // Windows moved the stream itself: nothing to do.
        let mut f = Follower::default();
        assert!(!f.check(a, a, a));
        assert!(!f.check(a, b, a));
        assert!(!f.check(b, b, b));
        assert!((0..9).all(|_| !f.check(b, b, b)));
        // The stream stays behind, or vanishes with the old output.
        for stuck in [a, None] {
            let mut f = Follower::default();
            assert!(!f.check(a, a, a));
            assert!(!f.check(a, b, stuck));
            assert!(!f.check(b, b, stuck));
            assert!(f.check(b, b, stuck));
            assert!(!f.check(b, b, stuck));
        }
        // No output for a while (only headphones, unplugged): wait for one.
        let mut f = Follower::default();
        assert!(!f.check(a, a, a));
        assert!((0..9).all(|i| !f.check(if i == 0 { a } else { None }, None, None)));
        assert!(!f.check(None, b, None));
        assert!(!f.check(b, b, None));
        assert!(f.check(b, b, None));
    }

    #[test]
    fn leaves_pinned_and_absent_streams_alone() {
        let (a, b, c) = (Some("a"), Some("b"), Some("c"));
        let mut pinned = Follower::default();
        assert!(!pinned.check(a, a, c));
        assert!(!pinned.check(a, b, c));
        assert!((0..9).all(|_| !pinned.check(b, b, c)));
        let mut never_played = Follower::default();
        assert!(!never_played.check(a, b, None));
        assert!((0..9).all(|_| !never_played.check(b, b, None)));
    }

    #[test]
    fn one_playing_phone_is_enough() {
        assert_eq!([Stream::Idle, Stream::Playing, Stream::Silent].iter().min(), Some(&Stream::Playing));
    }
}
