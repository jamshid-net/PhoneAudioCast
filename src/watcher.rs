//! Thin RAII wrapper around `DeviceWatcher`. Used for phones and for radios.

use tracing::{debug, warn};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationUpdate, DeviceWatcher, DeviceWatcherStatus,
};
use windows::Foundation::TypedEventHandler;
use windows::core::{HSTRING, IInspectable, Ref, Result};

#[derive(Debug)]
pub enum Change {
    Added { id: String, name: String },
    Updated { id: String },
    Removed { id: String },
    EnumerationCompleted,
    /// The watcher died on its own (we unsubscribe before stopping it ourselves).
    Stopped,
}

pub struct Watcher {
    inner: DeviceWatcher,
    added: i64,
    updated: i64,
    removed: i64,
    completed: i64,
    stopped: i64,
}

impl Watcher {
    /// `emit` runs on WinRT thread-pool threads, so it must only forward the event.
    pub fn start(selector: &HSTRING, emit: impl Fn(Change) + Clone + Send + Sync + 'static) -> Result<Self> {
        // The C# overload CreateWatcher(string) has this name in windows-rs.
        let inner = DeviceInformation::CreateWatcherAqsFilter(selector)?;

        let e = emit.clone();
        let added = inner.Added(&TypedEventHandler::new(
            move |_: Ref<DeviceWatcher>, info: Ref<DeviceInformation>| {
                if let Some(info) = info.as_ref() {
                    e(Change::Added { id: info.Id()?.to_string_lossy(), name: info.Name()?.to_string_lossy() });
                }
                Ok(())
            },
        ))?;
        let e = emit.clone();
        let updated = inner.Updated(&TypedEventHandler::new(
            move |_: Ref<DeviceWatcher>, info: Ref<DeviceInformationUpdate>| {
                if let Some(info) = info.as_ref() {
                    e(Change::Updated { id: info.Id()?.to_string_lossy() });
                }
                Ok(())
            },
        ))?;
        let e = emit.clone();
        let removed = inner.Removed(&TypedEventHandler::new(
            move |_: Ref<DeviceWatcher>, info: Ref<DeviceInformationUpdate>| {
                if let Some(info) = info.as_ref() {
                    e(Change::Removed { id: info.Id()?.to_string_lossy() });
                }
                Ok(())
            },
        ))?;
        let e = emit.clone();
        let completed = inner.EnumerationCompleted(&TypedEventHandler::new(
            move |_: Ref<DeviceWatcher>, _: Ref<IInspectable>| {
                e(Change::EnumerationCompleted);
                Ok(())
            },
        ))?;
        let stopped = inner.Stopped(&TypedEventHandler::new(
            move |_: Ref<DeviceWatcher>, _: Ref<IInspectable>| {
                emit(Change::Stopped);
                Ok(())
            },
        ))?;

        let watcher = Self { inner, added, updated, removed, completed, stopped };
        watcher.inner.Start()?;
        Ok(watcher)
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let w = &self.inner;
        for (event, result) in [
            ("Added", w.RemoveAdded(self.added)),
            ("Updated", w.RemoveUpdated(self.updated)),
            ("Removed", w.RemoveRemoved(self.removed)),
            ("EnumerationCompleted", w.RemoveEnumerationCompleted(self.completed)),
            ("Stopped", w.RemoveStopped(self.stopped)),
        ] {
            if let Err(e) = result {
                warn!("unsubscribing from {event} failed: {e}");
            }
        }
        // Stop() is only valid in these two states.
        if let Ok(DeviceWatcherStatus::Started | DeviceWatcherStatus::EnumerationCompleted) = w.Status()
            && let Err(e) = w.Stop()
        {
            debug!("DeviceWatcher.Stop failed: {e}");
        }
    }
}
