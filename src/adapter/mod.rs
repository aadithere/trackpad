//! System actions behind one small adapter.
//! `SimAdapter` runs everywhere (simulator and tests).
//! `windows::WindowsAdapter` is the real Windows implementation (PowerShell helper).
//! `macos::MacAdapter` is the real macOS implementation (osascript and `open`).
//! Both real adapters only use std::process, so they compile on every platform.

pub mod macos;
pub mod windows;

use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaState {
    pub volume: f64,
    pub muted: bool,
    pub brightness: f64,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub position_ms: u64,
    pub duration_ms: u64,
}

#[derive(Clone, Copy, Debug)]
pub enum MediaKey {
    PlayPause,
    Next,
    Previous,
}

pub trait SystemAdapter: Send {
    /// Short name shown in the UI, for example "simulator" or "windows".
    fn name(&self) -> &'static str;
    /// True when actions only change simulated values.
    fn simulated(&self) -> bool;
    fn state(&mut self) -> MediaState;
    fn set_volume(&mut self, volume: f64);
    fn set_muted(&mut self, muted: bool);
    fn set_brightness(&mut self, brightness: f64);
    fn media(&mut self, key: MediaKey);
    fn seek_to(&mut self, position_ms: u64);
    fn open_url(&mut self, url: &str) -> Result<(), String>;
    fn open_app(&mut self, app: &str) -> Result<(), String>;
}

const TRACKS: [(&str, &str, u64); 4] = [
    ("Midnight Drive", "Simulator Sessions", 214_000),
    ("Neon Static", "Simulator Sessions", 187_000),
    ("Slow Orbit", "Simulator Sessions", 243_000),
    ("Last Exit", "Simulator Sessions", 198_000),
];

/// Simulated system: volume, brightness and a small playlist that advance in memory.
pub struct SimAdapter {
    state: MediaState,
    track: usize,
    last_tick: Instant,
}

impl SimAdapter {
    pub fn new() -> Self {
        let (title, artist, duration_ms) = TRACKS[0];
        Self {
            state: MediaState {
                volume: 40.0,
                muted: false,
                brightness: 60.0,
                playing: true,
                title: title.into(),
                artist: artist.into(),
                position_ms: 42_000,
                duration_ms,
            },
            track: 0,
            last_tick: Instant::now(),
        }
    }

    fn select_track(&mut self, index: usize) {
        self.track = index % TRACKS.len();
        let (title, artist, duration_ms) = TRACKS[self.track];
        self.state.title = title.into();
        self.state.artist = artist.into();
        self.state.duration_ms = duration_ms;
        self.state.position_ms = 0;
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_millis() as u64;
        self.last_tick = now;
        if self.state.playing && dt > 0 {
            self.state.position_ms += dt;
            if self.state.position_ms >= self.state.duration_ms {
                let next = (self.track + 1) % TRACKS.len();
                self.select_track(next);
            }
        }
    }
}

impl Default for SimAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemAdapter for SimAdapter {
    fn name(&self) -> &'static str {
        "simulator"
    }

    fn simulated(&self) -> bool {
        true
    }

    fn state(&mut self) -> MediaState {
        self.tick();
        self.state.clone()
    }

    fn set_volume(&mut self, volume: f64) {
        self.state.volume = volume.clamp(0.0, 100.0);
    }

    fn set_muted(&mut self, muted: bool) {
        self.state.muted = muted;
    }

    fn set_brightness(&mut self, brightness: f64) {
        self.state.brightness = brightness.clamp(0.0, 100.0);
    }

    fn media(&mut self, key: MediaKey) {
        match key {
            MediaKey::PlayPause => {
                self.state.playing = !self.state.playing;
                self.last_tick = Instant::now();
            }
            MediaKey::Next => {
                let next = (self.track + 1) % TRACKS.len();
                self.select_track(next);
                self.state.playing = true;
            }
            MediaKey::Previous => {
                if self.state.position_ms > 3_000 {
                    self.state.position_ms = 0;
                } else {
                    let prev = (self.track + TRACKS.len() - 1) % TRACKS.len();
                    self.select_track(prev);
                }
                self.state.playing = true;
            }
        }
    }

    fn seek_to(&mut self, position_ms: u64) {
        self.state.position_ms = position_ms.min(self.state.duration_ms);
    }

    fn open_url(&mut self, _url: &str) -> Result<(), String> {
        Ok(())
    }

    fn open_app(&mut self, _app: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_clamps_and_cycles_tracks() {
        let mut sim = SimAdapter::new();
        sim.set_volume(140.0);
        assert_eq!(sim.state().volume, 100.0);
        sim.set_brightness(-5.0);
        assert_eq!(sim.state().brightness, 0.0);
        let first = sim.state().title;
        sim.media(MediaKey::Next);
        assert_ne!(sim.state().title, first);
        sim.media(MediaKey::Previous);
        assert_eq!(sim.state().title, first);
        sim.seek_to(9_999_999);
        assert_eq!(sim.state().position_ms, sim.state().duration_ms);
    }
}
