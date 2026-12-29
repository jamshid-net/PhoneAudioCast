<p align="center"><img src="assets/logo.png" width="128" alt="PhoneAudioCast"></p>

# PhoneAudioCast

[English](README.md) · [O'zbekcha](README.uz.md) · [Русский](README.ru.md)

Turns your Windows PC into a Bluetooth speaker for your phone. Play music on an iPhone or Android phone and hear it through whatever the PC uses: built-in speakers, wired headphones, a monitor or a Bluetooth headset.

- Connects by itself and reconnects after a drop, after sleep and after Bluetooth was switched off.
- Shows whether sound really arrives, not just "connected", and restarts a stream that got stuck in silence.
- Lives next to the clock. Uzbek, Russian and English.
- One small file. No drivers, no runtimes, no administrator rights: Windows itself does the Bluetooth work.

## Requirements

- Windows 10 version 2004 or newer, or Windows 11. Regular (x64) or ARM64 PC.
- Bluetooth, built in or a USB adapter, with the driver Windows installs for it.

## Getting started

1. Download `PhoneAudioCast-Setup-….exe` from the **Releases** page and run it. It asks for the language first.
   If Windows says it "protected your PC", choose **More info > Run anyway**: the app is not digitally signed yet.
2. Pair the phone once: **Settings > Bluetooth & devices > Add device > Bluetooth**.
3. The phone connects by itself within seconds. Press Play.
   If an iPhone keeps playing on its own speaker: Control Center > AirPlay icon > choose this PC.

The `portable` exe files run without installing.

## The icon

| Colour | Meaning |
|---|---|
| Grey | Not connected: no phone, phone switched off in the menu, or Bluetooth is off |
| Blue | Waiting for the phone, or reconnecting |
| Green | Connected |
| Orange | Connected but inaudible: the output or the phone is muted |

Click it for the menu: switch phones on or off, reconnect, choose the language, start with Windows, open the log.

> "Disconnect" on the phone does not last: the app reconnects, because Windows does not say why a connection ended. To stay disconnected, switch the phone off in the menu.

## Where the sound comes out

From the default Windows output. Plug in headphones or switch the output and the sound moves along. While the phone plays, the Volume mixer lists it as **"… (… A2DP SNK)"**, not under this app's name, because the Windows audio service plays it.

## Troubleshooting

| What you see | What to do |
|---|---|
| "No paired phone found" | Pair the phone. If it is paired already, remove it on both sides and pair again. |
| "no adapter found" | The PC has no Bluetooth, or its driver is missing (check Windows Update). |
| Connected, "nothing from the phone" | The phone plays somewhere else. Choose this PC as its output, then press Play. Otherwise use **Reconnect now** and press Play again. |
| Connected, "silent or paused", but music is playing | A known Windows fault. The app keeps trying to restart the stream. If that does not help: **Reconnect now**. |
| Orange icon | Open **Volume mixer** and unmute the output and the "… A2DP SNK" entry. |
| Always "Waiting" | The phone is out of range, busy, or its Bluetooth is off. The app retries at most every 30 seconds. |
| Sound stutters | One adapter may be receiving from the phone and sending to a Bluetooth headset at once. Compare with wired headphones. |
| Windows "N" edition | Install the Media Feature Pack. |

The log (**Open log**) contains the phone's name and Bluetooth address: keep that in mind before sharing it.

## Building

Needs [Rust](https://rustup.rs) and Visual Studio 2022 or newer with **Desktop development with C++**.

```powershell
.\build.cmd
```

The result is `target\release\PhoneAudioCast.exe`; `.\build.cmd test` runs the tests. The script finds a Visual Studio that has the C++ libraries. If linking fails with `LNK1104` on `build_script_build.exe`, the folder path is too long: move the project or set `CARGO_TARGET_DIR` to a short path.

Pushing a tag such as `v0.2.0` (equal to the version in `Cargo.toml`) builds x64 and ARM64, tries out the installer on both and publishes a release.

| File | Purpose |
|---|---|
| `src/engine.rs` | The single thread that owns all state and Windows objects |
| `src/connection.rs` | Connection state machine and `AudioPlaybackConnection` |
| `src/audio_out.rs` | Is there really sound? Unsticking, following the default output |
| `src/watcher.rs`, `src/radio.rs` | Phones and Bluetooth adapters coming and going |
| `src/tray.rs`, `src/icon.rs`, `src/i18n.rs` | Icon, menu, logo, translations |
| `installer/` | Inno Setup script, Uzbek translation, smoke test |
