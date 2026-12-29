//! PhoneAudioCast: lets a phone play audio on this PC (A2DP sink)
//! through `Windows.Media.Audio.AudioPlaybackConnection`.

#![windows_subsystem = "windows"]

mod audio_out;
mod autostart;
mod config;
mod connection;
mod engine;
mod i18n;
mod icon;
mod log;
mod radio;
mod tray;
mod watcher;

use std::process::ExitCode;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel, sync_channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use tracing::{error, info, warn};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
};
use windows::Foundation::Metadata::ApiInformation;
use windows::Media::Audio::AudioPlaybackConnection;
use windows::Win32::System::Threading::{CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, MB_ICONERROR, MB_ICONINFORMATION, MESSAGEBOX_STYLE, MessageBoxW, PostMessageW, WM_CLOSE,
};
use windows::core::{BOOL, HSTRING, w};

use engine::{Event, Shared};
use i18n::{Lang, t};

const USAGE: &str = "PhoneAudioCast

Usage: PhoneAudioCast.exe [--debug | --quit | --self-test]

  --debug      print all events to the console (and log more details)
  --quit       close the running instance and wait until it is gone
  --self-test  print what this Windows supports and exit
  --version    show the version
  --help       show this text";

/// Lets the console handler and the shutdown path reach the engine and window.
struct Running {
    tx: Sender<Event>,
    done: Mutex<Receiver<()>>,
    shared: Arc<Shared>,
}
static RUNNING: OnceLock<Running> = OnceLock::new();

fn main() -> ExitCode {
    i18n::init();
    let mut debug = false;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--debug" => debug = true,
            "--quit" => return quit_running_instance(),
            "--self-test" => {
                open_console();
                return self_test();
            }
            "--version" | "-V" => {
                message(concat!("PhoneAudioCast ", env!("CARGO_PKG_VERSION")), MB_ICONINFORMATION);
                return ExitCode::SUCCESS;
            }
            "--help" | "-h" | "/?" => {
                message(USAGE, MB_ICONINFORMATION);
                return ExitCode::SUCCESS;
            }
            _ => {
                message(&format!("Unknown option: {arg}\n\n{USAGE}"), MB_ICONERROR);
                return ExitCode::from(2);
            }
        }
    }
    if debug {
        open_console();
    }
    match run(debug) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("fatal: {e:#}");
            message(&format!("{}\n\n{e:#}", t().cannot_start), MB_ICONERROR);
            ExitCode::FAILURE
        }
    }
}

fn run(debug: bool) -> Result<()> {
    // Held until the process exits; Windows releases it even after a crash.
    let _mutex = unsafe { CreateMutexW(None, false, w!("Local\\PhoneAudioCast.SingleInstance")) }
        .context("creating the single-instance mutex")?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if let Ok(hwnd) = unsafe { FindWindowW(tray::CLASS, None) } {
            let _ = unsafe { PostMessageW(Some(hwnd), tray::WM_APP_SECOND_INSTANCE, WPARAM(0), LPARAM(0)) };
        }
        println!("already running");
        return Ok(());
    }

    let _log = log::init(debug)?;
    info!(version = env!("CARGO_PKG_VERSION"), arch = std::env::consts::ARCH, lang = Lang::current().code(), "starting");
    // The engine thread uses the MTA. This one is a UI thread, and the shell
    // functions it calls (ShellExecute) expect an STA.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok().context("CoInitializeEx")?;
    if !supported() {
        error!("AudioPlaybackConnection does not exist in this Windows");
        message(t().unsupported, MB_ICONERROR);
        return Ok(());
    }
    autostart::repair();

    let shared = Arc::new(Shared::default());
    let (tx, rx) = channel();
    let (done_tx, done_rx) = sync_channel(1);
    let running = Running { tx: tx.clone(), done: Mutex::new(done_rx), shared: shared.clone() };
    let _ = RUNNING.set(running);
    if debug && let Err(e) = unsafe { SetConsoleCtrlHandler(Some(on_console_event), true) } {
        warn!("Ctrl+C handler not installed: {e}");
    }
    engine::spawn(tx.clone(), rx, shared.clone(), config::default_path()?, done_tx)
        .context("starting the engine thread")?;

    let result = tray::run(tx, shared);
    shutdown_engine();
    info!("stopped");
    result
}

/// The API came with Windows 10 2004 and is missing in some special editions.
fn supported() -> bool {
    ApiInformation::IsTypePresent(&HSTRING::from("Windows.Media.Audio.AudioPlaybackConnection")).unwrap_or(false)
}

/// Used by the installer before it replaces or removes the exe.
fn quit_running_instance() -> ExitCode {
    unsafe {
        let Ok(hwnd) = FindWindowW(tray::CLASS, None) else { return ExitCode::SUCCESS };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, pid);
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        match process {
            Ok(process) if WaitForSingleObject(process, 8000) != WAIT_OBJECT_0 => ExitCode::FAILURE,
            _ => ExitCode::SUCCESS,
        }
    }
}

/// Used by the release build to prove that the exe starts on a clean Windows.
fn self_test() -> ExitCode {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    println!("PhoneAudioCast {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH);
    println!("language: {}", Lang::current().code());
    println!("Bluetooth audio API: {}", if supported() { "present" } else { "MISSING" });
    match AudioPlaybackConnection::GetDeviceSelector() {
        Ok(_) => println!("Bluetooth audio service: OK"),
        Err(e) => println!("Bluetooth audio service: {e}"),
    }
    match audio_out::default_output() {
        Ok(Some(output)) => println!("default output: {}{}", output.name, if output.silent { " (muted)" } else { "" }),
        Ok(None) => println!("default output: none"),
        Err(e) => println!("default output: {e}"),
    }
    ExitCode::SUCCESS
}

/// Closes all Bluetooth connections. Safe to call more than once.
pub fn shutdown_engine() {
    let Some(running) = RUNNING.get() else { return };
    if running.tx.send(Event::Quit).is_err() {
        return; // already stopped
    }
    let done = running.done.lock().unwrap_or_else(PoisonError::into_inner);
    if done.recv_timeout(Duration::from_secs(4)).is_err() {
        warn!("the engine did not stop in time");
    }
}

/// Ctrl+C or closing the `--debug` console: leave through the normal exit path.
extern "system" fn on_console_event(_: u32) -> BOOL {
    if let Some(running) = RUNNING.get() {
        let hwnd = HWND(running.shared.hwnd.load(Ordering::Acquire) as *mut _);
        let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        // After a console close the process is killed when this returns.
        std::thread::sleep(Duration::from_secs(4));
    }
    true.into()
}

/// This is a GUI program, so a console has to be attached by hand, unless
/// stdout is already redirected to a file or pipe.
fn open_console() {
    unsafe {
        let redirected =
            GetStdHandle(STD_OUTPUT_HANDLE).is_ok_and(|h| !h.is_invalid() && GetFileType(h) != FILE_TYPE_UNKNOWN);
        if !redirected && AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            let _ = AllocConsole();
        }
    }
}

fn message(text: &str, icon: MESSAGEBOX_STYLE) {
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("PhoneAudioCast"), icon) };
}
