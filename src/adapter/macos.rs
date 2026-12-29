//! Real macOS system adapter. Each call runs `osascript` (or `open`) and is
//! best effort: a missing permission or app never crashes the pad.
//!
//! - Volume and mute: `set volume output volume` / `set volume output muted`.
//! - Brightness: the brightness keys (F1 / F2) sent through System Events.
//!   Needs Accessibility permission for the app in System Settings.
//! - Media and seek: Spotify if it is running, otherwise Music.

use super::{MediaKey, MediaState, SystemAdapter};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn osa(script: &str) -> Result<String, String> {
    let output = Command::new("osascript")
        .args(["-e", script])
        .output()
        .map_err(|e| format!("cannot start osascript: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

fn is_running(app: &str) -> bool {
    osa(&format!("tell application \"System Events\" to exists process \"{app}\""))
        .map(|s| s == "true")
        .unwrap_or(false)
}

/// Spotify when it is running, else Music, else None.
fn media_app() -> Option<&'static str> {
    if is_running("Spotify") {
        Some("Spotify")
    } else if is_running("Music") {
        Some("Music")
    } else {
        None
    }
}

fn valid_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

pub struct MacAdapter {
    state: MediaState,
    last_refresh: Option<Instant>,
}

impl MacAdapter {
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
        if let Ok(text) = osa("set v to output volume of (get volume settings)\nset m to output muted of (get volume settings)\nreturn (v as text) & \",\" & (m as text)") {
            let parts: Vec<&str> = text.split(',').collect();
            if let Some(v) = parts.first().and_then(|s| s.trim().parse::<f64>().ok()) {
                self.state.volume = v.clamp(0.0, 100.0);
            }
            if let Some(m) = parts.get(1) {
                self.state.muted = m.trim().eq_ignore_ascii_case("true");
            }
        }
        if let Some(app) = media_app() {
            if let Ok(text) = osa(&format!(
                "tell application \"{app}\" to return ((player position as text) & \",\" & ((duration of current track) as text) & \",\" & (player state as text))"
            )) {
                let parts: Vec<&str> = text.split(',').map(|s| s.trim()).collect();
                let pos = parts.first().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                let dur = parts.get(1).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                // Spotify reports track duration in ms, Music in seconds.
                let dur_ms = if app == "Spotify" { dur } else { dur * 1000.0 };
                if dur_ms > 0.0 {
                    self.state.duration_ms = dur_ms as u64;
                    self.state.position_ms = ((pos * 1000.0) as u64).min(self.state.duration_ms);
                }
                if let Some(ps) = parts.get(2) {
                    self.state.playing = ps.to_ascii_lowercase().contains("playing");
                }
            }
        }
    }

    fn send_brightness_keys(&self, up: bool, times: usize) {
        if times == 0 {
            return;
        }
        // Key code 144 = brightness up, 145 = brightness down.
        let code = if up { 144 } else { 145 };
        let script = format!(
            "tell application \"System Events\"\n  repeat {times} times\n    key code {code}\n  end repeat\nend tell"
        );
        let _ = osa(&script);
    }
}

impl Default for MacAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemAdapter for MacAdapter {
    fn name(&self) -> &'static str {
        "macos"
    }

    fn simulated(&self) -> bool {
        false
    }

    fn state(&mut self) -> MediaState {
        let stale = self.last_refresh.map(|t| t.elapsed() > Duration::from_millis(900)).unwrap_or(true);
        if stale {
            self.refresh();
        }
        self.state.clone()
    }

    fn set_volume(&mut self, volume: f64) {
        let target = volume.clamp(0.0, 100.0).round();
        let _ = osa(&format!("set volume output volume {}", target as i32));
        if self.state.muted && target > 0.0 {
            let _ = osa("set volume output muted false");
            self.state.muted = false;
        }
        self.state.volume = target;
    }

    fn set_muted(&mut self, muted: bool) {
        let _ = osa(&format!("set volume output muted {}", if muted { "true" } else { "false" }));
        self.state.muted = muted;
    }

    fn set_brightness(&mut self, brightness: f64) {
        let target = brightness.clamp(0.0, 100.0).round();
        let delta = target - self.state.brightness;
        // One brightness key press is about 6 or 7 percent on most Macs.
        let steps = ((delta.abs() / 6.25).round() as usize).max(1);
        if delta.abs() >= 1.0 {
            self.send_brightness_keys(delta > 0.0, steps);
        }
        self.state.brightness = target;
    }

    fn media(&mut self, key: MediaKey) {
        let Some(app) = media_app() else { return };
        let cmd = match key {
            MediaKey::PlayPause => "playpause",
            MediaKey::Next => "next track",
            MediaKey::Previous => "previous track",
        };
        let _ = osa(&format!("tell application \"{app}\" to {cmd}"));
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
        let seconds = position_ms as f64 / 1000.0;
        if let Some(app) = media_app() {
            let _ = osa(&format!("tell application \"{app}\" to set player position to {seconds:.2}"));
            self.state.position_ms = position_ms.min(self.state.duration_ms.max(position_ms));
            self.last_refresh = Some(Instant::now());
        }
    }

    fn open_url(&mut self, url: &str) -> Result<(), String> {
        if !valid_url(url) {
            return Err("only http and https URLs are allowed".into());
        }
        Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("cannot open URL: {e}"))
    }

    fn open_app(&mut self, app: &str) -> Result<(), String> {
        let target = app.trim();
        if target.is_empty() {
            return Err("empty app target".into());
        }
        let mut cmd = Command::new("open");
        if Path::new(target).exists() {
            cmd.arg(target);
        } else {
            cmd.args(["-a", target]);
        }
        cmd.spawn().map(|_| ()).map_err(|e| format!("cannot open app: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_http_urls_are_valid() {
        assert!(valid_url("https://example.com"));
        assert!(valid_url("http://localhost:3000"));
        assert!(!valid_url("file:///etc/passwd"));
        assert!(!valid_url("notepad.exe"));
    }
}
