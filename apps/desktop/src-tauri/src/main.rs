//! Desktop shell for trackpad (Windows and macOS).
//!
//! Starts the same local server as the simulator, but with the real system
//! adapter, then opens three webview windows:
//!   - toolbar: docked over the taskbar (Windows) or the bottom edge (macOS)
//!   - overlay: transparent, always on top; shown only while the modifier key is held
//!   - settings: full app UI with the pad and the settings panel
//!
//! The modifier key is Alt on Windows and Command on macOS. A small polling loop
//! reads the key without consuming it, so holding it anywhere opens the pad layer.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
#[cfg(not(any(windows, target_os = "macos")))]
use trackpad::adapter::SimAdapter;
use trackpad::config::ConfigStore;
use trackpad::engine::Engine;
use trackpad::server::{self, App};

const DEFAULT_CONFIG: &str = include_str!("../../../../config/trackpad.config.json");
const TOOLBAR_HEIGHT: f64 = 48.0;

struct Port(u16);

#[tauri::command]
fn open_settings(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return Ok(());
    }
    let port = app.state::<Port>().0;
    let url = format!("http://localhost:{port}/?mode=app");
    WebviewWindowBuilder::new(&app, "settings", WebviewUrl::External(url.parse().map_err(|e| format!("bad url: {e}"))?))
        .title("trackpad settings")
        .inner_size(1320.0, 860.0)
        .min_inner_size(960.0, 640.0)
        .build()
        .map(|_| ())
        .map_err(|e| format!("cannot open settings window: {e}"))
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![open_settings])
        .setup(|app| {
            // 1. Config file: defaults come from the bundled project config,
            //    changes go to the user config folder so they persist.
            let dir = app.path().app_config_dir().map_err(|e| format!("no config dir: {e}"))?;
            fs::create_dir_all(&dir)?;
            let defaults_path = dir.join("defaults.json");
            if !defaults_path.exists() {
                fs::write(&defaults_path, DEFAULT_CONFIG)?;
            }
            let save_path = dir.join("trackpad.config.json");
            let store = ConfigStore::open(&defaults_path, &save_path);
            let config = store.config().clone();

            // 2. Real system actions behind the shared adapter.
            #[cfg(windows)]
            let adapter: Box<dyn trackpad::adapter::SystemAdapter> =
                Box::new(trackpad::adapter::windows::WindowsAdapter::new());
            #[cfg(target_os = "macos")]
            let adapter: Box<dyn trackpad::adapter::SystemAdapter> =
                Box::new(trackpad::adapter::macos::MacAdapter::new());
            #[cfg(not(any(windows, target_os = "macos")))]
            let adapter: Box<dyn trackpad::adapter::SystemAdapter> = Box::new(SimAdapter::new());

            let engine = Engine::new(config, adapter);
            let state = Arc::new(Mutex::new(App { store, engine, config_rev: 1 }));
            app.manage(state.clone());
            let port = server::spawn(state, 8765)?;
            app.manage(Port(port));

            // 3. Screen geometry in logical pixels.
            let monitor = app.primary_monitor().ok().flatten();
            let scale = monitor.as_ref().map(|m| m.scale_factor()).unwrap_or(1.0).max(0.5);
            let (phys_w, phys_h) = monitor
                .as_ref()
                .map(|m| (m.size().width as f64, m.size().height as f64))
                .unwrap_or((1920.0, 1080.0));
            let width = phys_w / scale;
            let height = phys_h / scale;

            // 4. Toolbar window docked at the bottom edge.
            let toolbar_url = format!("http://localhost:{port}/?mode=toolbar");
            WebviewWindowBuilder::new(app, "toolbar", WebviewUrl::External(toolbar_url.parse()?))
                .title("trackpad toolbar")
                .inner_size(width, TOOLBAR_HEIGHT)
                .position(0.0, height - TOOLBAR_HEIGHT)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(true)
                .resizable(false)
                .skip_taskbar(false)
                .build()?;

            // 5. Overlay window: transparent layer above the toolbar strip.
            let overlay_url = format!("http://localhost:{port}/?mode=overlay");
            let overlay = WebviewWindowBuilder::new(app, "overlay", WebviewUrl::External(overlay_url.parse()?))
                .title("trackpad layer")
                .inner_size(width, height - TOOLBAR_HEIGHT)
                .position(0.0, 0.0)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .resizable(false)
                .visible(false)
                .build()?;
            let _ = overlay.set_ignore_cursor_events(true);

            // 6. Modifier polling: show the overlay while Alt (Windows) or
            //    Command (macOS) is held anywhere.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let mut was_down = false;
                let shared = handle.state::<Arc<Mutex<App>>>();
                let app_state: Arc<Mutex<App>> = shared.inner().clone();
                loop {
                    let down = modifier_key_down();
                    if down != was_down {
                        was_down = down;
                        if let Ok(mut guard) = app_state.lock() {
                            guard.engine.set_alt(down);
                        }
                        if let Some(overlay) = handle.get_webview_window("overlay") {
                            if down {
                                let _ = overlay.set_ignore_cursor_events(false);
                                let _ = overlay.show();
                            } else {
                                let _ = overlay.set_ignore_cursor_events(true);
                                let _ = overlay.hide();
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running trackpad");
}

/// True while either Alt key is held down on Windows, checked without consuming the key.
#[cfg(windows)]
fn modifier_key_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
    // The high bit of the result is set when the key is down.
    unsafe { (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0 }
}

/// True while either Command key is held down on macOS, checked without consuming the key.
#[cfg(target_os = "macos")]
fn modifier_key_down() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
    }
    // 1 = kCGEventSourceStateHIDSystemState. 54 = right Command, 55 = left Command.
    unsafe { CGEventSourceKeyState(1, 55) || CGEventSourceKeyState(1, 54) }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn modifier_key_down() -> bool {
    false
}
