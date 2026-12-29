//! "Start with Windows" through `HKCU\...\CurrentVersion\Run`. The registry is
//! the single source of truth; the setting is deliberately not in the config.

use anyhow::{Context, Result};
use tracing::{info, warn};
use windows_registry::CURRENT_USER;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager > Startup apps stores its on/off switch here.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "PhoneAudioCast";

fn command() -> Result<String> {
    let exe = std::env::current_exe().context("locating the executable")?;
    Ok(format!("\"{}\"", exe.display()))
}

fn registered() -> Option<String> {
    CURRENT_USER.open(RUN).ok()?.get_string(NAME).ok()
}

/// An odd first byte means the user switched the entry off in Task Manager.
fn is_switched_off(approved: &[u8]) -> bool {
    approved.first().is_some_and(|b| b & 1 == 1)
}

pub fn is_enabled() -> bool {
    let switched_off = CURRENT_USER
        .open(APPROVED)
        .and_then(|key| key.get_value(NAME))
        .is_ok_and(|value| is_switched_off(&value));
    registered().is_some() && !switched_off
}

pub fn set_enabled(on: bool) -> Result<()> {
    let run = CURRENT_USER.create(RUN).context("opening the Run key")?;
    if on {
        run.set_string(NAME, command()?).context("writing the Run value")?;
    } else if registered().is_some() {
        run.remove_value(NAME).context("removing the Run value")?;
    }
    // Forget an old Task Manager override, else "on" would have no effect.
    if let Ok(key) = CURRENT_USER.options().read().write().open(APPROVED)
        && key.get_value(NAME).is_ok()
    {
        key.remove_value(NAME).context("removing the StartupApproved value")?;
    }
    info!(on, "start with Windows changed");
    Ok(())
}

/// If the exe was moved, the Run entry points to nothing: update it.
pub fn repair() {
    let Some(old) = registered() else { return };
    if std::path::Path::new(old.trim_matches('"')).exists() {
        return;
    }
    let result = command().and_then(|new| {
        info!(old, new, "autostart path is stale, updating");
        Ok(CURRENT_USER.create(RUN)?.set_string(NAME, new)?)
    });
    if let Err(e) = result {
        warn!("updating the autostart path failed: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::is_switched_off;

    #[test]
    fn task_manager_flag() {
        assert!(!is_switched_off(&[]));
        assert!(!is_switched_off(&[2, 0, 0, 0]));
        assert!(is_switched_off(&[3, 0, 0, 0]));
    }
}
