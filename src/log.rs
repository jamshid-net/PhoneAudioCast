//! Rolling log file in `%LOCALAPPDATA%\PhoneAudioCast\logs`, plus the console
//! with `--debug`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::time::ChronoLocal;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{EnvFilter, fmt};

pub fn dir() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").context("%LOCALAPPDATA% is not set")?;
    Ok(Path::new(&base).join("PhoneAudioCast").join("logs"))
}

/// Keep the guard alive until exit; dropping it flushes the file.
pub fn init(debug: bool) -> Result<WorkerGuard> {
    let dir = dir()?;
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("phone-audio-cast")
        .filename_suffix("log")
        .max_log_files(7)
        .build(&dir)
        .with_context(|| format!("opening a log file in {}", dir.display()))?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let timer = || ChronoLocal::new("%Y-%m-%d %H:%M:%S%.3f".into());
    let level = if debug { "debug" } else { "info" };
    tracing_subscriber::registry()
        .with(EnvFilter::new(level))
        .with(fmt::layer().with_ansi(false).with_timer(timer()).with_writer(writer))
        .with(debug.then(|| fmt::layer().with_ansi(false).with_timer(timer()).with_writer(std::io::stdout)))
        .init();

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("PANIC: {info}");
        default_hook(info);
    }));
    Ok(guard)
}

/// The most recently written log file.
pub fn latest_file() -> Option<PathBuf> {
    std::fs::read_dir(dir().ok()?)
        .ok()?
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|x| x == "log"))
        .max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())
        .map(|f| f.path())
}
