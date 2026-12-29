//! Bluetooth radio detection through `Windows.Devices.Radios`.

use std::sync::mpsc::Sender;

use tracing::warn;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::TypedEventHandler;
use windows::core::{IInspectable, Ref, Result};

use crate::engine::Event;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RadioStatus {
    /// Not queried yet or the query failed. Must not block connecting.
    #[default]
    Unknown,
    NoAdapter,
    Off,
    On,
}

impl RadioStatus {
    pub fn usable(self) -> bool {
        matches!(self, RadioStatus::On | RadioStatus::Unknown)
    }

    pub fn label(self) -> &'static str {
        match self {
            RadioStatus::Unknown => "status unknown",
            RadioStatus::NoAdapter => "no adapter found",
            RadioStatus::Off => "off",
            RadioStatus::On => "on",
        }
    }

    /// A PC can have several adapters; one that is on is enough.
    fn combine(states: &[RadioState]) -> Self {
        if states.is_empty() {
            RadioStatus::NoAdapter
        } else if states.contains(&RadioState::On) {
            RadioStatus::On
        } else if states.contains(&RadioState::Unknown) {
            RadioStatus::Unknown
        } else {
            RadioStatus::Off // Off, or Disabled by hardware switch / policy
        }
    }
}

/// Bluetooth radios with a live `StateChanged` subscription.
pub struct Radios {
    subscriptions: Vec<(Radio, i64)>,
    pub status: RadioStatus,
}

impl Radios {
    /// Runs on the thread that completed `GetRadiosAsync`.
    fn subscribe(all: impl IntoIterator<Item = Radio>, tx: &Sender<Event>) -> Result<Self> {
        let mut radios = Self { subscriptions: Vec::new(), status: RadioStatus::Unknown };
        let mut states = Vec::new();
        for radio in all {
            if radio.Kind()? != RadioKind::Bluetooth {
                continue;
            }
            let tx = tx.clone();
            let token = radio.StateChanged(&TypedEventHandler::new(
                move |_: Ref<Radio>, _: Ref<IInspectable>| {
                    let _ = tx.send(Event::RadiosDirty);
                    Ok(())
                },
            ))?;
            // Read the state after subscribing so that no change is missed.
            states.push(radio.State()?);
            radios.subscriptions.push((radio, token));
        }
        radios.status = RadioStatus::combine(&states);
        Ok(radios)
    }
}

impl Drop for Radios {
    fn drop(&mut self) {
        for (radio, token) in self.subscriptions.drain(..) {
            if let Err(e) = radio.RemoveStateChanged(token) {
                warn!("Radio.RemoveStateChanged failed: {e}");
            }
        }
    }
}

/// Starts an asynchronous query; the answer arrives as [`Event::Radios`].
pub fn query(tx: &Sender<Event>) -> Result<()> {
    let tx = tx.clone();
    Radio::GetRadiosAsync()?.when(move |result| {
        let radios = result.and_then(|list| Radios::subscribe(&list, &tx));
        let _ = tx.send(Event::Radios(radios));
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_radio_that_is_on_wins() {
        use RadioState as S;
        assert_eq!(RadioStatus::combine(&[]), RadioStatus::NoAdapter);
        assert_eq!(RadioStatus::combine(&[S::Off, S::On]), RadioStatus::On);
        assert_eq!(RadioStatus::combine(&[S::Off, S::Disabled]), RadioStatus::Off);
        assert_eq!(RadioStatus::combine(&[S::Unknown]), RadioStatus::Unknown);
    }
}
