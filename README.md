# trackpad

Turns the taskbar edge into a control toolbar. Hold **Alt** on Windows, or
**Command** on macOS, to open a trackpad layer over the desktop. Move, tap or
draw in a zone and it runs an action.

- **Right side, outer lane:** drag up / down = volume. Tap = mute.
- **Right side, inner lane:** drag up / down = brightness.
- **Right edge:** tap or swipe up = next track. Swipe down = seek forward 10 s.
- **Left edge:** tap or swipe up = previous track. Swipe down = seek back 10 s.
- **Bottom edge (timeline):** drag left / right = scrub. Tap = play / pause.
- **Middle:** tap = play / pause. Draw a saved shape = run its action.
  Hold still (about 0.35 s), then drag sideways = seek.
- **Top strip:** the option bar. It shows your quick actions, in your order.

Zones are movable: click **Move zones**, drag a zone to move it, drag its
corner to resize it, then click **Done**. The layout, the zone actions, the
option bar and the shapes all live in one JSON config file and are edited from
the settings panel (tabs: Zones, Option bar, Shapes, General).

## Download

Get the installers from the [latest release](https://github.com/aadithere/trackpad/releases/latest):

- **macOS (Apple Silicon and Intel):** `trackpad_0.2.0_universal.dmg`. Open it
  and drag **trackpad** into Applications. The app is not signed or notarized.
  On the first launch, right-click the app and choose **Open**. If macOS still
  blocks it, run `xattr -dr com.apple.quarantine /Applications/trackpad.app`.
- **Windows (x64):** `trackpad_0.2.0_x64-setup.exe`. It installs for the
  current user. The installer is not code-signed, so SmartScreen may ask you
  to confirm.

The installers are built by GitHub Actions (`.github/workflows/release.yml`)
on `macos-15-intel` and `windows-latest`. Start a new build from **Actions →
Release installers → Run workflow**.

## Project layout

| Path | What it is |
| --- | --- |
| `src/engine.rs` | Gesture engine: pointer input -> zone / shape / action. |
| `src/shapes.rs` | Shape templates and recognition. |
| `src/zones.rs` | Pad geometry and the movable zone boxes. |
| `src/config.rs`, `src/actions.rs` | Config file handling and the action list. |
| `src/adapter/` | System actions behind one adapter: `SimAdapter` (works anywhere), `windows.rs` + `windows_helper.ps1` (Windows), `macos.rs` (macOS). |
| `src/server.rs` | Local web server for the UI and the JSON API. |
| `src/web/` | Pad UI, taskbar toolbar, settings panel, shape editor (black and white). |
| `src/main.rs` | `trackpad-sim` binary: the simulator. |
| `apps/desktop/src-tauri` | Desktop shell (Tauri): toolbar window, modifier layer overlay, settings window. |
| `scripts/make_icons.py` | Draws the app icons (PNG, ICO, ICNS) with only the Python standard library. The release workflow runs it before the build. |
| `config/trackpad.config.json` | Default config: layout, zones, option bar, shapes. |
| `tests/gesture.rs` | End-to-end gesture tests against the simulated adapter. |

The simulator, the Windows shell and the macOS shell use the same engine,
config, shape logic and UI. Only the adapter and the window shell differ.

## Run from source

You need Rust from <https://rustup.rs>. On Windows, also install **Visual
Studio Build Tools** with the **Desktop development with C++** workload.
On macOS, install Xcode Command Line Tools (`xcode-select --install`).

```sh
cargo test
cargo run --release --bin trackpad-sim
```

Open <http://localhost:3000> in a browser. Hold **Alt** (Windows/Linux) or
**Command** (macOS), or click the layer button on the simulated taskbar, and
use the pad with a mouse or the laptop trackpad. In the simulator, volume,
brightness, media and "open" actions only change simulated values. Settings
changes are written to `config/trackpad.config.json`.

Desktop app with real system actions:

```sh
cargo run --release --manifest-path apps/desktop/src-tauri/Cargo.toml
```

This starts:

- the **toolbar** window docked at the bottom edge;
- the **overlay** window, hidden until you hold **Alt** (Windows) or **Command** (macOS);
- the **settings** window when you click the gear on the toolbar.

The desktop app saves config changes to `trackpad.config.json` in the app
config folder (`%APPDATA%\app.trackpad.desktop` on Windows,
`~/Library/Application Support/app.trackpad.desktop` on macOS).

To build an installer locally (on the matching system), generate the icons
first, then run the Tauri CLI:

```sh
python3 scripts/make_icons.py
cd apps/desktop/src-tauri
cargo tauri build            # Windows: NSIS setup exe; macOS: dmg
```

## Notes for Windows

- **Volume** is changed by sending the Windows volume keys in steps of about 2%,
  so the shown percentage is approximate. Brightness uses WMI (internal display
  only; most external monitors do not support it).
- **Seek** on the timeline uses the Windows media session (SMTC). It works for
  players that expose one (Edge, Spotify, most browsers and media players). If
  the player refuses, the value still updates but playback does not jump.
- **Media title/artist** are not read on Windows; the HUD shows a placeholder.
- **Open app** runs the given program name or path (for example `notepad.exe`).
  **Open URL** accepts `http` / `https` URLs only.
- The **Alt** key is polled globally; it is never captured, so normal Alt use
  still works. Full-screen exclusive games may hide the overlay.

## Notes for macOS

- **Command** opens the layer instead of Alt. **Option** still works for typing
  special characters.
- **Volume and mute** use `osascript` (`set volume output ...`).
- **Brightness** sends the brightness keys through System Events. Give the app
  Accessibility permission in System Settings -> Privacy & Security ->
  Accessibility, or the keys are ignored.
- **Media and seek** use Spotify when it is running, otherwise Music. If neither
  app is open, the media buttons do nothing.
- **Open app** and **Open URL** use the `open` command (`http` / `https` only).
- The menu bar and Dock stay in front of the overlay on macOS.

## What was tested here, and what was not

Tested in the Linux cloud workspace:

- `cargo test`: 25 tests pass (config validation and save/reload, zone hits,
  moved zones and hit testing, shape templates and noisy strokes, all gesture
  paths, stale/out-of-order pointer requests, event-time hold detection, custom
  shape bindings, moved-zone gestures, macOS URL check).
- `cargo build --release --bin trackpad-sim` builds.
- The simulator in a headless Chromium browser: the black and white UI loads
  with no console errors, the layer opens when Alt is held, a volume drag changes
  the value (40 -> 65), **Move zones** shows 7 handles, dragging the volume zone
  to the left and resizing the brightness lane saves to the config file, the
  layout survives a reload, and gestures follow the moved zone (volume 65 -> 77
  in the new spot; a drag in the old spot does nothing).
- The release workflow compiles the macOS dmg and the Windows NSIS setup exe
  (see the Actions run for the latest build).

Not tested here (needs a real Windows PC and a real Mac):

- Running the `.dmg` and the setup `.exe`. Both are unsigned.
- The Windows PowerShell helper and the macOS `osascript` helper against real
  system volume, brightness and media players.
- Global Alt polling on Windows, Command polling on macOS, and the overlay
  window placement over the taskbar or Dock.
- Gatekeeper and SmartScreen behavior on first launch.
