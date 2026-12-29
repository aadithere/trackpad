//! Gesture engine: turns pointer input on the pad into actions.
//! All decisions happen here so the simulator and the desktop shell behave the same.

use crate::actions::{self, BRIGHTNESS_STEP, SEEK_STEP_MS, VOLUME_STEP};
use crate::adapter::{MediaKey, MediaState, SystemAdapter};
use crate::config::Config;
use crate::shapes::{self, Point};
use crate::zones;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PointerInput {
    /// "down", "move", "up" or "cancel"
    pub phase: String,
    /// Pointer position in pad pixels.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Client sequence number, used to drop out-of-order requests. 0 = unchecked.
    #[serde(default)]
    pub seq: u64,
    /// Client id (one per window), so each window has its own sequence space.
    #[serde(default)]
    pub client: String,
    /// Client event time in ms (same clock as the window). 0 = use server time.
    #[serde(default)]
    pub t: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Preview {
    /// volume | brightness | seek | shape
    pub kind: String,
    pub value: f64,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Lane,
    Scrub,
    Undecided,
    Shape,
    Edge,
    OptionBar,
}

struct Session {
    zone: &'static str,
    mode: Mode,
    start_x: f64,
    start_y: f64,
    width: f64,
    height: f64,
    /// Largest distance from the start point, in pad pixels.
    max_dist: f64,
    /// Base value at pointer down: volume %, brightness % or position ms.
    base: f64,
    down_at: Instant,
    down_time: f64,
    path_px: Vec<Point>,
    stroke_norm: Vec<Point>,
}

pub struct Engine {
    pub config: Config,
    pub adapter: Box<dyn SystemAdapter>,
    pub alt: bool,
    session: Option<Session>,
    pub preview: Option<Preview>,
    /// Current drawn stroke in normalised pad coordinates, for the overlay.
    pub stroke: Vec<Point>,
    pub active_zone: Option<String>,
    pub message: Option<String>,
    pub message_seq: u64,
    pub last_shape: Option<String>,
    pub last_action: Option<String>,
    pub last_action_seq: u64,
    /// Monotonic counter of accepted pointer requests, echoed to the UI.
    last_pointer_seq: u64,
    /// Highest sequence number seen per client window.
    pointer_seqs: std::collections::HashMap<String, u64>,
}

pub fn fmt_time(ms: u64) -> String {
    let total = ms / 1000;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

impl Engine {
    pub fn new(config: Config, adapter: Box<dyn SystemAdapter>) -> Self {
        Self {
            config,
            adapter,
            alt: false,
            session: None,
            preview: None,
            stroke: Vec::new(),
            active_zone: None,
            message: None,
            message_seq: 0,
            last_shape: None,
            last_action: None,
            last_action_seq: 0,
            last_pointer_seq: 0,
            pointer_seqs: std::collections::HashMap::new(),
        }
    }

    /// Highest pointer sequence number processed so far (echoed to the UI).
    pub fn pointer_seq(&self) -> u64 {
        self.last_pointer_seq
    }

    pub fn media_state(&mut self) -> MediaState {
        self.adapter.state()
    }

    pub fn set_config(&mut self, config: Config) {
        self.config = config;
        self.cancel_session();
    }

    pub fn set_alt(&mut self, down: bool) {
        if self.alt == down {
            return;
        }
        self.alt = down;
        if !down {
            self.cancel_session();
        }
    }

    fn cancel_session(&mut self) {
        self.session = None;
        self.preview = None;
        self.stroke.clear();
        self.active_zone = None;
    }

    fn say(&mut self, text: impl Into<String>) {
        self.message = Some(text.into());
        self.message_seq += 1;
    }

    fn note_action(&mut self, action: &str) {
        self.last_action = Some(actions::label(action).to_string());
        self.last_action_seq += 1;
    }

    pub fn pointer(&mut self, input: &PointerInput) {
        if input.seq != 0 {
            // Older requests from the same window must never undo newer ones.
            let key = if input.client.is_empty() { "default".to_string() } else { input.client.clone() };
            let last = self.pointer_seqs.get(&key).copied().unwrap_or(0);
            if input.seq < last {
                return;
            }
            if self.pointer_seqs.len() > 32 && !self.pointer_seqs.contains_key(&key) {
                self.pointer_seqs.clear();
            }
            self.pointer_seqs.insert(key, input.seq);
        }
        self.last_pointer_seq = self.last_pointer_seq.wrapping_add(1);
        if !self.alt || input.width <= 0.0 || input.height <= 0.0 {
            return;
        }
        match input.phase.as_str() {
            "down" => self.pointer_down(input),
            "move" => self.pointer_move(input),
            "up" => self.pointer_up(input, true),
            "cancel" => self.pointer_up(input, false),
            _ => {}
        }
    }

    fn pointer_down(&mut self, input: &PointerInput) {
        self.cancel_session();
        let nx = clamp01(input.x / input.width);
        let ny = clamp01(input.y / input.height);
        let zone = zones::zone_at_in(nx, ny, &self.config.layout);
        if zone == "none" {
            self.active_zone = None;
            return;
        }
        let mode = match zone {
            "topStrip" => Mode::OptionBar,
            "extremeLeft" | "extremeRight" => Mode::Edge,
            "bottom" => Mode::Scrub,
            "volume" | "brightness" => Mode::Lane,
            _ => Mode::Undecided,
        };
        let st = self.adapter.state();
        let base = match zone {
            "volume" => st.volume,
            "brightness" => st.brightness,
            "bottom" | "middle" => st.position_ms as f64,
            _ => 0.0,
        };
        let p_px = Point { x: input.x, y: input.y };
        self.session = Some(Session {
            zone,
            mode,
            start_x: input.x,
            start_y: input.y,
            width: input.width,
            height: input.height,
            max_dist: 0.0,
            base,
            down_at: Instant::now(),
            down_time: input.t,
            path_px: vec![p_px],
            stroke_norm: vec![Point { x: nx, y: ny }],
        });
        self.active_zone = Some(zone.to_string());
        self.preview = None;
        self.stroke = vec![Point { x: nx, y: ny }];
    }

    fn seek_preview(base_ms: f64, dx_norm: f64, duration_ms: u64, range: f64) -> Preview {
        let dur = duration_ms.max(1) as f64;
        let target = (base_ms + dx_norm * range).clamp(0.0, dur);
        Preview {
            kind: "seek".into(),
            value: target,
            text: format!("{} / {}", fmt_time(target as u64), fmt_time(duration_ms)),
        }
    }

    fn pointer_move(&mut self, input: &PointerInput) {
        let sens = self.config.sensitivity.clone();
        let st = self.adapter.state();
        let mut next_preview: Option<Preview> = None;
        if let Some(s) = self.session.as_mut() {
            let dx_px = input.x - s.start_x;
            let dy_px = input.y - s.start_y;
            let dx_n = dx_px / s.width;
            let dy_n = dy_px / s.height; // positive = down
            let dist_px = (dx_px * dx_px + dy_px * dy_px).sqrt();
            s.max_dist = s.max_dist.max(dist_px);
            let nx = clamp01(input.x / s.width);
            let ny = clamp01(input.y / s.height);
            match s.mode {
                Mode::Lane => {
                    let up_n = -dy_n; // positive = up
                    let (range, kind, label) = if s.zone == "volume" {
                        (sens.volume_per_height, "volume", "Volume")
                    } else {
                        (sens.brightness_per_height, "brightness", "Brightness")
                    };
                    let target = (s.base + up_n * range).clamp(0.0, 100.0).round();
                    next_preview = Some(Preview {
                        kind: kind.into(),
                        value: target,
                        text: format!("{label} {target:.0}%"),
                    });
                }
                Mode::Scrub => {
                    next_preview = Some(Self::seek_preview(s.base, dx_n, st.duration_ms, sens.seek_per_width_ms));
                }
                Mode::Undecided => {
                    if dist_px > 0.5 {
                        let p_px = Point { x: input.x, y: input.y };
                        let last = *s.path_px.last().unwrap();
                        if (p_px.x - last.x).hypot(p_px.y - last.y) >= 1.0 {
                            s.path_px.push(p_px);
                        }
                        let lastn = *s.stroke_norm.last().unwrap();
                        if (nx - lastn.x).hypot(ny - lastn.y) >= 0.002 {
                            s.stroke_norm.push(Point { x: nx, y: ny });
                        }
                    }
                    // Middle zone: hold still for hold_ms, then drag sideways to scrub.
                    // Any stroke that starts moving before the hold is a drawn shape,
                    // so shapes that begin with a horizontal edge still work.
                    // When the window sends event times, judge the hold by the event
                    // time itself, so a slow link cannot turn a fast stroke into a hold.
                    let held = if input.t > 0.0 && s.down_time > 0.0 {
                        (input.t - s.down_time) >= sens.hold_ms as f64
                    } else {
                        s.down_at.elapsed().as_millis() as u64 >= sens.hold_ms
                    };
                    if held && dist_px < 12.0 {
                        s.mode = Mode::Scrub;
                        next_preview = Some(Self::seek_preview(
                            s.base,
                            dx_n,
                            st.duration_ms,
                            sens.seek_per_width_ms,
                        ));
                    } else if dist_px >= 12.0 {
                        s.mode = Mode::Shape;
                        next_preview = Some(Preview { kind: "shape".into(), value: 0.0, text: "Release to run the shape".into() });
                    }
                }
                Mode::Shape => {
                    let p_px = Point { x: input.x, y: input.y };
                    let last = *s.path_px.last().unwrap();
                    if (p_px.x - last.x).hypot(p_px.y - last.y) >= 1.0 {
                        s.path_px.push(p_px);
                    }
                    let lastn = *s.stroke_norm.last().unwrap();
                    if (nx - lastn.x).hypot(ny - lastn.y) >= 0.002 {
                        s.stroke_norm.push(Point { x: nx, y: ny });
                    }
                    next_preview = Some(Preview { kind: "shape".into(), value: 0.0, text: "Release to run the shape".into() });
                }
                Mode::Edge | Mode::OptionBar => {}
            }
        }
        self.preview = next_preview;
        self.stroke = self.session.as_ref().map(|s| s.stroke_norm.clone()).unwrap_or_default();
    }

    fn pointer_up(&mut self, input: &PointerInput, commit: bool) {
        let Some(mut s) = self.session.take() else { return };
        let st = self.adapter.state();
        let dx_px = input.x - s.start_x;
        let dy_px = input.y - s.start_y;
        let dx_n = dx_px / s.width;
        let dy_n = dy_px / s.height;
        let dist_px = (dx_px * dx_px + dy_px * dy_px).sqrt();
        let max_dist = s.max_dist.max(dist_px);
        let tap = max_dist <= self.config.sensitivity.tap_max_px;
        let preview = self.preview.take();

        // Shape drawing includes the final point.
        if matches!(s.mode, Mode::Shape) || (matches!(s.mode, Mode::Undecided) && !tap) {
            let p_px = Point { x: input.x, y: input.y };
            let last = *s.path_px.last().unwrap();
            if (p_px.x - last.x).hypot(p_px.y - last.y) >= 1.0 {
                s.path_px.push(p_px);
            }
        }

        self.stroke.clear();
        self.active_zone = None;

        if !commit {
            self.preview = None;
            return;
        }

        match s.mode {
            Mode::OptionBar => {
                if tap {
                    self.say("Tap an option in the bar above.");
                }
            }
            Mode::Lane => {
                if tap {
                    if let Some(action) = self.config.zone_action(s.zone, "tap").map(|x| x.to_string()) {
                        let msg = self.run_action(&action, "");
                        self.say(msg);
                    }
                    return;
                }
                let sens = self.config.sensitivity.clone();
                if s.zone == "volume" {
                    let delta = (-dy_n * sens.volume_per_height).round();
                    if delta.abs() < 1.0 {
                        self.say("Drag up or down in the volume lane.");
                    } else {
                        let target = (s.base + delta).clamp(0.0, 100.0);
                        self.adapter.set_volume(target);
                        self.adapter.set_muted(false);
                        let now = self.adapter.state();
                        self.note_action(if delta > 0.0 { "volumeUp" } else { "volumeDown" });
                        self.say(format!("Volume {:.0}%", now.volume));
                    }
                } else {
                    let delta = (-dy_n * sens.brightness_per_height).round();
                    if delta.abs() < 1.0 {
                        self.say("Drag up or down in the brightness lane.");
                    } else {
                        let target = (s.base + delta).clamp(0.0, 100.0);
                        self.adapter.set_brightness(target);
                        let now = self.adapter.state();
                        self.note_action(if delta > 0.0 { "brightnessUp" } else { "brightnessDown" });
                        self.say(format!("Brightness {:.0}%", now.brightness));
                    }
                }
            }
            Mode::Scrub => {
                if tap {
                    if let Some(action) = self.config.zone_action("bottom", "tap").map(|x| x.to_string()) {
                        let msg = self.run_action(&action, "");
                        self.say(msg);
                    }
                    return;
                }
                let range = self.config.sensitivity.seek_per_width_ms;
                let dur = st.duration_ms.max(1) as f64;
                let target = (s.base + dx_n * range).clamp(0.0, dur);
                self.adapter.seek_to(target as u64);
                self.note_action(if dx_n >= 0.0 { "seekForward" } else { "seekBackward" });
                self.say(format!("Seek {} / {}", fmt_time(target as u64), fmt_time(st.duration_ms)));
            }
            Mode::Undecided => {
                if tap {
                    if let Some(action) = self.config.zone_action("middle", "tap").map(|x| x.to_string()) {
                        let msg = self.run_action(&action, "");
                        self.say(msg);
                    }
                } else {
                    self.finish_shape(&s.path_px);
                }
            }
            Mode::Shape => {
                let _ = preview;
                self.finish_shape(&s.path_px);
            }
            Mode::Edge => {
                let event = if tap || dy_n.abs() < 0.04 {
                    "tap"
                } else if dy_n < 0.0 {
                    "swipeUp"
                } else {
                    "swipeDown"
                };
                if let Some(action) = self.config.zone_action(s.zone, event).map(|x| x.to_string()) {
                    let msg = self.run_action(&action, "");
                    self.say(msg);
                }
            }
        }
    }

    fn finish_shape(&mut self, path_px: &[Point]) {
        let found = shapes::recognise(path_px, &self.config.shapes);
        match found {
            Some((idx, _)) => {
                let binding = self.config.shapes[idx].clone();
                self.last_shape = Some(binding.name.clone());
                let msg = self.run_action(&binding.action, &binding.param);
                self.say(format!("{}: {}", binding.name, msg));
            }
            None => {
                self.say("No shape matched. Draw a saved shape, or hold still then drag sideways to seek.");
            }
        }
    }

    /// Run a discrete action with default step sizes.
    pub fn run_action(&mut self, action: &str, param: &str) -> String {
        self.run_with(action, param, None, false)
    }

    /// Run an action with an explicit amount (percent for volume/brightness, ms for seek).
    pub fn run_amount(&mut self, action: &str, amount: f64) -> String {
        self.run_with(action, "", Some(amount), true)
    }

    fn run_with(&mut self, action: &str, param: &str, amount: Option<f64>, counted: bool) -> String {
        let msg = match action {
            "volumeUp" | "volumeDown" => {
                let st = self.adapter.state();
                let step = amount.map(|a| a.abs()).unwrap_or(VOLUME_STEP);
                let target = (st.volume + if action == "volumeUp" { step } else { -step }).clamp(0.0, 100.0);
                self.adapter.set_volume(target);
                if st.muted {
                    self.adapter.set_muted(false);
                }
                let now = self.adapter.state();
                format!("Volume {:.0}%", now.volume)
            }
            "toggleMute" => {
                let st = self.adapter.state();
                let next = !st.muted;
                self.adapter.set_muted(next);
                if next { "Muted".to_string() } else { "Unmuted".to_string() }
            }
            "brightnessUp" | "brightnessDown" => {
                let st = self.adapter.state();
                let step = amount.map(|a| a.abs()).unwrap_or(BRIGHTNESS_STEP);
                let target = (st.brightness + if action == "brightnessUp" { step } else { -step }).clamp(0.0, 100.0);
                self.adapter.set_brightness(target);
                let now = self.adapter.state();
                format!("Brightness {:.0}%", now.brightness)
            }
            "mediaPlayPause" => {
                self.adapter.media(MediaKey::PlayPause);
                let now = self.adapter.state();
                if now.playing { "Playing".to_string() } else { "Paused".to_string() }
            }
            "mediaNext" => {
                self.adapter.media(MediaKey::Next);
                let now = self.adapter.state();
                self.track_text("Next track", &now)
            }
            "mediaPrevious" => {
                self.adapter.media(MediaKey::Previous);
                let now = self.adapter.state();
                self.track_text("Previous track", &now)
            }
            "seekForward" | "seekBackward" => {
                let st = self.adapter.state();
                let step = amount.map(|a| a.abs()).unwrap_or(SEEK_STEP_MS);
                let pos = st.position_ms as f64;
                let target = (if action == "seekForward" { pos + step } else { pos - step }).clamp(0.0, st.duration_ms.max(1) as f64);
                self.adapter.seek_to(target as u64);
                format!("Seek {} / {}", fmt_time(target as u64), fmt_time(st.duration_ms))
            }
            "openUrl" => {
                let v = param.trim();
                if v.is_empty() {
                    "No URL is set for this action. Add one in settings.".to_string()
                } else {
                    match self.adapter.open_url(v) {
                        Ok(()) => self.opened_text("Opened URL", v),
                        Err(e) => format!("Could not open URL: {e}"),
                    }
                }
            }
            "openApp" => {
                let v = param.trim();
                if v.is_empty() {
                    "No program is set for this action. Add one in settings.".to_string()
                } else {
                    match self.adapter.open_app(v) {
                        Ok(()) => self.opened_text("Opened app", v),
                        Err(e) => format!("Could not open app: {e}"),
                    }
                }
            }
            _ => format!("Unknown action: {action}"),
        };
        if !counted {
            self.note_action(action);
        }
        self.message = Some(msg.clone());
        self.message_seq += 1;
        msg
    }

    fn track_text(&self, prefix: &str, st: &MediaState) -> String {
        if st.title.is_empty() {
            prefix.to_string()
        } else {
            format!("{prefix}: {}", st.title)
        }
    }

    fn opened_text(&self, prefix: &str, target: &str) -> String {
        if self.adapter.simulated() {
            format!("{prefix} {target} (simulated on {}", self.adapter.name())
        } else {
            format!("{prefix} {target}")
        }
    }

    /// Recognise a recorded stroke for the shape editor.
    /// Returns (index, name, distance) of the best matching saved shape.
    pub fn match_shape(&self, points_px: &[Point]) -> Option<(usize, String, f64)> {
        shapes::recognise(points_px, &self.config.shapes)
            .map(|(i, d)| (i, self.config.shapes[i].name.clone(), d))
    }
}
