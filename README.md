# trackpad

Turns the Windows taskbar into a control toolbar. Hold **Alt** to open a trackpad
layer over the desktop. Move, tap or draw in a zone and it runs an action.

- **Right side, outer lane:** drag up / down = volume. Tap = mute.
- **Right side, inner lane:** drag up / down = brightness.
- **Extreme right edge:** tap or swipe up = next track. Swipe down = seek forward 10 s.
- **Extreme left edge:** tap or swipe up = previous track. Swipe down = seek back 10 s.
- **Bottom edge (timeline):** drag left / right = scrub. Tap = play / pause.
- **Middle:** tap = play / pause. Draw a saved shape = run its action.
  Hold still (about 0.35 s), then drag sideways = seek.
- **Top strip:** the option bar. It shows your quick actions, in your order.

Zones, option bar items and shapes all live in one JSON config file and are edited
from the settings panel (tabs: Zones, Option bar, Shapes, General).

## Project layout

| Path | What it is |
| --- | --- |
| `src/engine.rs` | Gesture engine: pointer input -> zone / shape / action. |
| `src/shapes.rs` | Shape templates and recognition. |
| `src/zones.rs` | Pad geometry. |
| `src/config.rs`, `src/actions.rs` | Config file handling and the action list. |
| `src/adapter/` | System actions behind one adapter: `SimAdapter` (works anywhere) and `windows.rs` + `windows_helper.ps1` (real Windows actions). |
| `src/server.rs` | Local web server for the UI and the JSON API. |
| `src/web/` | Pad UI, taskbar toolbar, settings panel, shape editor. |
| `src/main.rs` | `trackpad-sim` binary: the simulator. |
| `apps/desktop/src-tauri` | Windows desktop shell (Tauri): taskbar toolbar window, Alt overlay, settings window. |
| `config/trackpad.config.json` | Default config: zones, option bar, shapes. |
| `tests/gesture.rs` | End-to-end gesture tests against the simulated adapter. |

The simulator and the Windows shell use the same engine, config, shape logic
and UI. Only the adapter and the window shell differ.

## Run on Windows

### 1. Install the tools (once)

1. Install Rust from <https://rustup.rs> (choose the MSVC toolchain).
2. Install **Visual Studio Build Tools** with the **Desktop development with C++** workload.
   The Tauri shell needs the Microsoft C++ linker.
3. WebView2 Runtime: already present on Windows 10 (from 2022) and Windows 11.
   If not, install the Evergreen Runtime from Microsoft.

Open **PowerShell** or **Command Prompt** in the project folder.

### 2. Run the tests and the simulator

```powershell
cargo test
cargo run --release --bin trackpad-sim
```

Open <http://localhost:3000> in a browser. Hold **Alt** (or click **ALT layer** on
the simulated taskbar) and use the pad with a mouse or the laptop trackpad.

In the simulator, volume, brightness, media and "open" actions only change
simulated values. Settings changes are written to `config/trackpad.config.json`.

### 3. Run the desktop app (real taskbar toolbar and real system actions)

```powershell
cargo run --release --manifest-path apps/desktop/src-tauri/Cargo.toml
```

This starts:

- the **toolbar** window docked at the bottom edge over the taskbar;
- the **overlay** window, hidden until you hold **Alt** anywhere in Windows;
- the **settings** window when you click **SET** on the toolbar.

The desktop app saves config changes to
`%APPDATA%\app.trackpad.desktop\trackpad.config.json`.

If you want a standalone exe, it is at
`apps/desktop/src-tauri/target/release/trackpad-desktop.exe`.
No installer is configured (`bundle.active` is `false`).

### Notes for Windows

- **Volume** is changed by sending the Windows volume keys in steps of about 2%,
  so the shown percentage is approximate. Brightness uses WMI (internal display
  only; most external monitors do not support it).
- **Seek** on the timeline uses the Windows media session (SMTC). It works for
  players that expose one (Edge, Spotify, most browsers and media players). If
  the player refuses, the value still updates but playback does not jump.
- **Media title/artist** are not read on Windows; the HUD shows a placeholder.
- **Option bar: "Open app"** runs the given program name or path
  (for example `notepad.exe`). **"Open URL"** accepts `http` / `https` URLs only.
- The **Alt** key is polled globally; it is never captured, so normal Alt use
  still works. Full-screen exclusive games may hide the overlay.

## What was tested here, and what was not

Tested in the Linux cloud workspace:

- `cargo test`: 20 tests pass (config validation and save/reload, zone hits,
  shape templates and noisy strokes, all gesture paths, stale/out-of-order
  pointer requests, event-time hold detection, custom shape bindings).
- `cargo build --release --bin trackpad-sim` builds.
- The simulator in a browser: Alt layer opens, volume and brightness lane drags
  change the values (40 -> 60, 60 -> 70), timeline scrub seeks, extreme right /
  left skip tracks, option bar buttons run actions, circle and square shapes run
  their bound actions, hold-then-drag scrubs, a recorded custom shape was saved
  and then run from the pad (volume 40 -> 35).
- Settings: option bar add / edit / reorder, zone action change, sensitivity
  change, and the values persisted after a server restart.

Not tested here (needs a Windows laptop):

- Building and running the Tauri desktop shell (`apps/desktop/src-tauri`); the
  `windows-sys` Alt poll and the window placement code were not compiled.
- The PowerShell helper: real volume keys, brightness WMI, media keys, SMTC
  seek, opening a program or URL.
- How the toolbar window lines up with your taskbar (taskbar height, scaling,
  multiple monitors) and whether the overlay appears above your other windows.
- Real global Alt detection and real trackpad pointer input on Windows.
