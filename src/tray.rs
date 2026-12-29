//! Hidden window, tray icon and menu. Runs on the main thread and never calls
//! Bluetooth APIs; it only sends events to the engine and draws its snapshot.

use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, sync_channel};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tracing::{debug, error, info, warn};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{HPOWERNOTIFY, RegisterSuspendResumeNotification, UnregisterSuspendResumeNotification};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFY_ICON_MESSAGE,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use crate::engine::{Event, Notice, Shared, Snapshot, Status};
use crate::i18n::{self, Lang, t};
use crate::audio_out::Stream;
use crate::radio::RadioStatus;
use crate::{autostart, icon, log};

pub const CLASS: PCWSTR = w!("PhoneAudioCast.MainWindow");
/// The engine published a new snapshot or notice.
pub const WM_APP_UPDATE: u32 = WM_APP + 1;
/// A second instance was started.
pub const WM_APP_SECOND_INSTANCE: u32 = WM_APP + 2;
const WM_APP_TRAY: u32 = WM_APP + 3;

const BLUETOOTH_SETTINGS: &str = "ms-settings:bluetooth";
const VOLUME_MIXER: &str = "ms-settings:apps-volume";

const TITLE: &str = "PhoneAudioCast";
const ICON_ID: u32 = 1;
/// NIN_SELECT | NINF_KEY
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;

const ID_CONNECT: usize = 1;
const ID_AUTO_OPEN: usize = 2;
const ID_NOTIFICATIONS: usize = 3;
const ID_AUTOSTART: usize = 4;
const ID_BLUETOOTH_SETTINGS: usize = 5;
const ID_VOLUME_MIXER: usize = 6;
const ID_OPEN_LOG: usize = 7;
const ID_QUIT: usize = 8;
const ID_LANGUAGE: usize = 100;
const ID_DEVICE: usize = 1000;

struct Icons {
    grey: HICON,
    blue: HICON,
    green: HICON,
    orange: HICON,
}

struct App {
    tx: Sender<Event>,
    shared: Arc<Shared>,
    icons: Icons,
    taskbar_created: u32,
    power: Option<HPOWERNOTIFY>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// What a click on the balloon shown last opens.
    static BALLOON_LINK: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Never hold the borrow across anything that pumps messages.
fn with_app<R>(f: impl FnOnce(&App) -> R) -> Option<R> {
    APP.with_borrow(|app| app.as_ref().map(f))
}

fn send(event: Event) {
    let sent = with_app(|app| app.tx.send(event).is_ok());
    if sent != Some(true) {
        error!("the engine is not running");
    }
}

/// Creates the window and the tray icon, then runs the message loop until Quit.
pub fn run(tx: Sender<Event>, shared: Arc<Shared>) -> Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread()).context("RegisterClassExW");
        }
        // A real (hidden) top-level window: message-only windows receive neither
        // WM_POWERBROADCAST nor TaskbarCreated broadcasts.
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            &HSTRING::from(TITLE),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .context("CreateWindowExW")?;

        let power = RegisterSuspendResumeNotification(HANDLE(hwnd.0), DEVICE_NOTIFY_WINDOW_HANDLE)
            .inspect_err(|e| warn!("RegisterSuspendResumeNotification failed: {e}"))
            .ok();
        let app = App {
            tx,
            shared: shared.clone(),
            icons: Icons {
                grey: make_icon(&icon::GREY)?,
                blue: make_icon(&icon::BLUE)?,
                green: make_icon(&icon::GREEN)?,
                orange: make_icon(&icon::ORANGE)?,
            },
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            power,
        };
        APP.set(Some(app));
        add_icon(hwnd);
        shared.hwnd.store(hwnd.0 as isize, Ordering::Release);
        on_update(hwnd); // anything published before the window existed

        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                0 => return Ok(()),
                -1 => bail!("GetMessageW: {}", windows::core::Error::from_thread()),
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_APP_TRAY => {
            let event = lparam.0 as u32 & 0xFFFF;
            if matches!(event, WM_CONTEXTMENU | NIN_SELECT | NIN_KEYSELECT) {
                // NOTIFYICON_VERSION_4: wParam holds signed screen coordinates.
                let x = (wparam.0 & 0xFFFF) as i16 as i32;
                let y = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
                show_menu(hwnd, POINT { x, y });
            } else if event == NIN_BALLOONUSERCLICK && let Some(link) = BALLOON_LINK.get() {
                open(link);
            }
            LRESULT(0)
        }
        WM_APP_UPDATE => {
            on_update(hwnd);
            LRESULT(0)
        }
        WM_APP_SECOND_INSTANCE => {
            balloon(hwnd, TITLE, t().already_running, None);
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            match wparam.0 as u32 {
                PBT_APMSUSPEND => {
                    // Windows allows about two seconds here.
                    let (ack, acked) = sync_channel(1);
                    send(Event::Suspend(ack));
                    if acked.recv_timeout(Duration::from_millis(1500)).is_err() {
                        warn!("connections were not closed before the PC went to sleep");
                    }
                }
                PBT_APMRESUMEAUTOMATIC => send(Event::Resume),
                _ => {}
            }
            LRESULT(1)
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            info!("Windows session is ending");
            unsafe { drop(DestroyWindow(hwnd)) };
            // The process may be killed as soon as this message returns.
            crate::shutdown_engine();
            LRESULT(0)
        }
        WM_DESTROY => {
            let data = icon_data(hwnd);
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
                if let Some(power) = APP.with_borrow_mut(|app| app.as_mut().and_then(|a| a.power.take())) {
                    let _ = UnregisterSuspendResumeNotification(power);
                }
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        // Explorer restarted: all tray icons are gone and must be added again.
        _ if msg != 0 && with_app(|app| app.taskbar_created) == Some(msg) => {
            info!("taskbar was re-created, adding the icon again");
            add_icon(hwnd);
            LRESULT(0)
        }
        // WM_CLOSE ends up here and destroys the window.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn make_icon(colors: &icon::Colors) -> Result<HICON> {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let image = icon::image(size as u32, colors);
        CreateIconFromResourceEx(&image, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR)
            .context("CreateIconFromResourceEx")
    }
}

// ---- tray icon ------------------------------------------------------------

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn notify(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    let ok = unsafe { Shell_NotifyIconW(message, data) }.as_bool();
    if !ok {
        debug!("Shell_NotifyIconW({}) failed", message.0);
    }
    ok
}

/// Copies `text` into a fixed, zero-terminated UTF-16 buffer. Never cuts a
/// surrogate pair in half.
fn copy_text(target: &mut [u16], text: &str) {
    target.fill(0);
    let mut at = 0;
    for c in text.chars() {
        let mut buffer = [0; 2];
        let units = c.encode_utf16(&mut buffer);
        if at + units.len() >= target.len() {
            break;
        }
        target[at..at + units.len()].copy_from_slice(units);
        at += units.len();
    }
}

fn status_data(hwnd: HWND, app: &App) -> NOTIFYICONDATAW {
    let snapshot = app.shared.snapshot();
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_MESSAGE;
    data.uCallbackMessage = WM_APP_TRAY;
    let has = |status| snapshot.devices.iter().any(|d| d.status == status);
    data.hIcon = if has(Status::Connected) {
        if cannot_be_heard(&snapshot) { app.icons.orange } else { app.icons.green }
    } else if has(Status::Waiting) {
        app.icons.blue
    } else {
        app.icons.grey
    };
    copy_text(&mut data.szTip, &tooltip(&snapshot));
    data
}

fn cannot_be_heard(snapshot: &Snapshot) -> bool {
    snapshot.stream == Stream::Muted || snapshot.output.as_ref().is_none_or(|o| o.silent)
}

fn audio_line(snapshot: &Snapshot) -> Option<String> {
    let connected = snapshot.devices.iter().any(|d| d.status == Status::Connected);
    connected.then(|| format!("{}: {}", t().audio, t().stream(snapshot.stream)))
}

/// Windows shows at most 127 characters, so the important lines come first.
fn tooltip(snapshot: &Snapshot) -> String {
    let t = t();
    let mut lines = Vec::new();
    if !snapshot.radio.usable() {
        lines.push(format!("{}: {}", t.bluetooth, t.radio(snapshot.radio)));
    }
    for device in snapshot.devices.iter().filter(|d| d.enabled) {
        lines.push(format!("{}: {}", device.name, t.status(device.status)));
    }
    if lines.is_empty() {
        lines.push(TITLE.into());
    }
    lines.extend(audio_line(snapshot));
    lines.push(output_line(snapshot));
    lines.join("\n")
}

fn output_line(snapshot: &Snapshot) -> String {
    let t = t();
    match &snapshot.output {
        Some(output) if output.silent => format!("{}: {} ({})", t.output, output.name, t.muted),
        Some(output) => format!("{}: {}", t.output, output.name),
        None => format!("{}: {}", t.output, t.no_output),
    }
}

/// During logon the taskbar may not exist yet. That is fine: it broadcasts
/// TaskbarCreated when it appears, and every update retries as well.
fn add_icon(hwnd: HWND) -> bool {
    let Some(mut data) = with_app(|app| status_data(hwnd, app)) else { return false };
    if !notify(NIM_ADD, &data) {
        return false;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    notify(NIM_SETVERSION, &data)
}

fn on_update(hwnd: HWND) {
    let Some(data) = with_app(|app| status_data(hwnd, app)) else { return };
    if !notify(NIM_MODIFY, &data) {
        add_icon(hwnd);
    }
    for notice in with_app(|app| app.shared.take_notices()).unwrap_or_default() {
        let (title, body) = t().notice(&notice);
        let link = match notice {
            Notice::PairPhone => Some(BLUETOOTH_SETTINGS),
            Notice::OutputMuted(_) => Some(VOLUME_MIXER),
            _ => None,
        };
        balloon(hwnd, &title, &body, link);
    }
}

fn balloon(hwnd: HWND, title: &str, body: &str, link: Option<&'static str>) {
    BALLOON_LINK.set(link);
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
    copy_text(&mut data.szInfoTitle, title);
    copy_text(&mut data.szInfo, body);
    notify(NIM_MODIFY, &data);
}

// ---- menu -----------------------------------------------------------------

fn show_menu(hwnd: HWND, at: POINT) {
    let Some(snapshot) = with_app(|app| app.shared.snapshot()) else { return };
    let autostart = autostart::is_enabled();
    match unsafe { track_menu(hwnd, at, &snapshot, autostart) } {
        Ok(0) => {}
        Ok(command) => on_command(hwnd, command, &snapshot, autostart),
        Err(e) => error!("showing the menu failed: {e}"),
    }
}

unsafe fn track_menu(hwnd: HWND, at: POINT, snapshot: &Snapshot, autostart: bool) -> windows::core::Result<usize> {
    let t = t();
    let checked = |on| if on { MF_CHECKED } else { MF_UNCHECKED };
    unsafe {
        let menu = CreatePopupMenu()?;
        let languages = CreatePopupMenu()?;
        let add = |flags: MENU_ITEM_FLAGS, id: usize, text: &str| {
            // '&' would underline the next letter.
            AppendMenuW(menu, MF_STRING | flags, id, &HSTRING::from(text.replace('&', "&&")))
        };
        let separator = || AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let build = || {
            add(MF_GRAYED, 0, &format!("{}: {}", t.bluetooth, t.radio(snapshot.radio)))?;
            if snapshot.service_error {
                add(MF_GRAYED, 0, t.service_error)?;
            }
            add(MF_GRAYED, 0, &output_line(snapshot))?;
            if let Some(line) = audio_line(snapshot) {
                add(MF_GRAYED, 0, &line)?;
            }
            separator()?;
            if snapshot.devices.is_empty() {
                add(MF_GRAYED, 0, t.no_phone)?;
            }
            for (i, device) in snapshot.devices.iter().enumerate() {
                // The part after the tab is right-aligned.
                let text = format!("{}\t{}", device.name.replace('\t', " "), t.status(device.status));
                add(checked(device.enabled), ID_DEVICE + i, &text)?;
            }
            separator()?;
            let can_connect = snapshot.devices.iter().any(|d| d.enabled) && snapshot.radio != RadioStatus::Off;
            let connect = if snapshot.auto_open { t.reconnect_now } else { t.connect_now };
            add(if can_connect { MF_ENABLED } else { MF_GRAYED }, ID_CONNECT, connect)?;
            add(checked(snapshot.auto_open), ID_AUTO_OPEN, t.auto_open)?;
            add(checked(snapshot.notifications), ID_NOTIFICATIONS, t.notifications)?;
            add(checked(autostart), ID_AUTOSTART, t.autostart)?;
            for (i, lang) in Lang::ALL.into_iter().enumerate() {
                let flags = MF_STRING | checked(lang == Lang::current());
                AppendMenuW(languages, flags, ID_LANGUAGE + i, &HSTRING::from(lang.name()))?;
            }
            // The attached submenu is destroyed together with its parent.
            AppendMenuW(menu, MF_POPUP, languages.0 as usize, &HSTRING::from(t.language))?;
            separator()?;
            add(MF_ENABLED, ID_BLUETOOTH_SETTINGS, t.bluetooth_settings)?;
            add(MF_ENABLED, ID_VOLUME_MIXER, t.volume_mixer)?;
            add(MF_ENABLED, ID_OPEN_LOG, t.open_log)?;
            separator()?;
            add(MF_ENABLED, ID_QUIT, t.quit)
        };
        let built = build();
        let mut command = 0;
        if built.is_ok() {
            // Required, otherwise the menu does not close on an outside click.
            let _ = SetForegroundWindow(hwnd);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            command = TrackPopupMenuEx(menu, flags.0, at.x, at.y, hwnd, None).0 as usize;
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
        DestroyMenu(menu)?;
        built.map(|()| command)
    }
}

fn on_command(hwnd: HWND, command: usize, snapshot: &Snapshot, autostart: bool) {
    match command {
        ID_CONNECT => send(Event::ConnectNow),
        ID_AUTO_OPEN => send(Event::SetAutoOpen(!snapshot.auto_open)),
        ID_NOTIFICATIONS => send(Event::SetNotifications(!snapshot.notifications)),
        ID_AUTOSTART => {
            if let Err(e) = autostart::set_enabled(!autostart) {
                error!("changing autostart failed: {e:#}");
                balloon(hwnd, TITLE, t().autostart_failed, None);
            }
        }
        ID_BLUETOOTH_SETTINGS => open(BLUETOOTH_SETTINGS),
        ID_VOLUME_MIXER => open(VOLUME_MIXER),
        ID_OPEN_LOG => match log::latest_file() {
            Some(file) => open(&file.to_string_lossy()),
            None => warn!("no log file found"),
        },
        ID_QUIT => {
            info!("quit requested by the user");
            unsafe { drop(DestroyWindow(hwnd)) };
        }
        _ if (ID_LANGUAGE..ID_DEVICE).contains(&command) => {
            if let Some(lang) = Lang::ALL.get(command - ID_LANGUAGE) {
                i18n::set(*lang);
                on_update(hwnd); // the tooltip
            }
        }
        _ => {
            if let Some(device) = command.checked_sub(ID_DEVICE).and_then(|i| snapshot.devices.get(i)) {
                send(Event::SetEnabled { id: device.id.clone(), enabled: !device.enabled });
            }
        }
    }
}

fn open(target: &str) {
    let result = unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL)
    };
    // By contract a value above 32 means success.
    if result.0 as usize <= 32 {
        warn!(target, code = result.0 as usize, "ShellExecuteW failed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_out::Output;
    use crate::engine::DeviceView;

    #[test]
    fn text_is_truncated_on_a_character_boundary() {
        let mut buffer = [0xFFFF; 4];
        copy_text(&mut buffer, "ab😀");
        assert_eq!(buffer, ['a' as u16, 'b' as u16, 0, 0]);
        copy_text(&mut buffer, "abcdef");
        assert_eq!(buffer, ['a' as u16, 'b' as u16, 'c' as u16, 0]);
    }

    #[test]
    fn tooltip_shows_the_important_things_first() {
        let device = |name: &str, enabled, status| DeviceView {
            id: name.into(),
            name: name.into(),
            enabled,
            status,
        };
        let mut snapshot = Snapshot {
            devices: vec![
                device("iPhone", true, Status::Connected),
                device("Old phone", false, Status::Disconnected),
            ],
            radio: RadioStatus::On,
            output: Some(Output { id: "x".into(), name: "Speakers".into(), silent: true }),
            ..Default::default()
        };
        assert_eq!(tooltip(&snapshot), "iPhone: Connected\nAudio: nothing from the phone\nOutput: Speakers (muted)");
        snapshot.radio = RadioStatus::Off;
        snapshot.devices.clear();
        snapshot.output = None;
        assert_eq!(tooltip(&snapshot), "Bluetooth: off\nOutput: none");
    }
}
