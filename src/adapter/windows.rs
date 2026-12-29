//! Real Windows system adapter. Each call runs the small PowerShell helper
//! (src/adapter/windows_helper.ps1) which uses volume keys, brightness WMI and
//! the Windows media session for seeking.

use super::{MediaKey, MediaState, SystemAdapter};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const HELPER: &str = include_str!("windows_helper.ps1");

fn helper_path() -> Result<PathBuf, String> {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    if let Some(p) = PATH.get() {
        return Ok(p.clone());
    }
    let dir = std::env::temp_dir().join("trackpad");
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create helper folder: {e}"))?;
    let path = dir.join("windows_helper.ps1");
    fs::write(&path, HELPER).map_err(|e| format!("cannot write helper script: {e}"))?;
    let _ = PATH.set(path.clone());
    Ok(path)
}

fn run_helper(args: &[&str]) -> Result<String, String> {
    let path = helper_path()?;
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&path)
        .args(args)
        .output()
        .map_err(|e| format!("cannot start PowerShell: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        Ok(stdout)
    } else if stdout.is_empty() {
        Err(if stderr.is_empty() { format!("helper exit code {:?}", output.status.code()) } else { stderr })
    } else {
        // Some helper paths print JSON and then exit with a non-zero code (for example seek unsupported).
        Err(stdout)
    }
}

pub struct WindowsAdapter {
    state: MediaState,
    last_refresh: Option<Instant>,
}

impl WindowsAdapter {
    pub fn new() -> Self {
        let mut adapter = Self {
            state: MediaState {
                volume: 50.0,
                muted: false,
                brightness: 60.0,
                playing: false,
                title: String::new(),
                artist: String::new(),
                position_ms: 0,
                duration_ms: 0,
            },
            last_refresh: None,
        };
        adapter.refresh();
        adapter
    }

    fn refresh(&mut self) {
        self.last_refresh = Some(Instant::now());
        if let Ok(text) = run_helper(&["-Cmd", "state"]) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if let Some(b) = v.get("brightness").and_then(|x| x.as_f64()) {
                    self.state.brightness = b;
                }
                if let Some(p) = v.get("positionMs").and_then(|x| x.as_f64()) {
                    self.state.position_ms = p.max(0.0) as u64;
                }
                if let Some(d) = v.get("durationMs").and_then(|x| x.as_f64()) {
                    if d > 0.0 {
                        self.state.duration_ms = d as u64;
                    }
                }
                if let Some(p) = v.get("playing").and_then(|x| x.as_bool()) {
                    self.state.playing = p;
                }
            }
        }
    }
}

impl Default for WindowsAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemAdapter for WindowsAdapter {
    fn name(&self) -> &'static str {
        "windows"
    }

    fn simulated(&self) -> bool {
        false
    }

    fn state(&mut self) -> MediaState {
        let stale = self.last_refresh.map(|t| t.elapsed() > Duration::from_millis(800)).unwrap_or(true);
        if stale {
            self.refresh();
        }
        self.state.clone()
    }

    fn set_volume(&mut self, volume: f64) {
        let target = volume.clamp(0.0, 100.0);
        // Windows volume keys move the master volume in small steps (about 2% each).
        let delta = target - self.state.volume;
        let steps = ((delta.abs() / 2.0).round() as i32).max(1);
        let signed = if delta >= 0.0 { steps } else { -steps };
        if self.state.muted && target > 0.0 {
            let _ = run_helper(&["-Cmd", "mute"]);
            self.state.muted = false;
        }
        let _ = run_helper(&["-Cmd", "volume", "-Step", &signed.to_string()]);
        self.state.volume = target;
    }

    fn set_muted(&mut self, muted: bool) {
        if muted != self.state.muted {
            let _ = run_helper(&["-Cmd", "mute"]);
            self.state.muted = muted;
        }
    }

    fn set_brightness(&mut self, brightness: f64) {
        let target = brightness.clamp(0.0, 100.0).round() as i32;
        let _ = run_helper(&["-Cmd", "brightness", "-Value", &target.to_string()]);
        self.state.brightness = target as f64;
    }

    fn media(&mut self, key: MediaKey) {
        let name = match key {
            MediaKey::PlayPause => "playpause",
            MediaKey::Next => "next",
            MediaKey::Previous => "prev",
        };
        let _ = run_helper(&["-Cmd", "media", "-Key", name]);
        match key {
            MediaKey::PlayPause => self.state.playing = !self.state.playing,
            MediaKey::Next | MediaKey::Previous => {
                self.state.position_ms = 0;
                self.state.playing = true;
            }
        }
        self.last_refresh = Some(Instant::now());
    }

    fn seek_to(&mut self, position_ms: u64) {
        let _ = run_helper(&["-Cmd", "seek", "-To", &position_ms.to_string()]);
        self.state.position_ms = position_ms.min(self.state.duration_ms.max(position_ms));
        self.last_refresh = Some(Instant::now());
    }

    fn open_url(&mut self, url: &str) -> Result<(), String> {
        run_helper(&["-Cmd", "openurl", "-Target", url]).map(|_| ())
    }

    fn open_app(&mut self, app: &str) -> Result<(), String> {
        run_helper(&["-Cmd", "openapp", "-Target", app]).map(|_| ())
    }
}
