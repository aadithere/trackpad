use crate::actions;
use crate::shapes::{self, Point};
use crate::zones::{self, Layout};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sensitivity {
    /// Volume change in percent for a full-height drag in the volume lane.
    pub volume_per_height: f64,
    /// Brightness change in percent for a full-height drag in the brightness lane.
    pub brightness_per_height: f64,
    /// Seek change in ms for a full-width drag on the bottom timeline.
    pub seek_per_width_ms: f64,
    /// A pointer press that moves less than this many pixels is a tap.
    pub tap_max_px: f64,
    /// Hold time in ms shown by the UI as the "hold to act" hint.
    pub hold_ms: u64,
}

impl Default for Sensitivity {
    fn default() -> Self {
        Self {
            volume_per_height: 100.0,
            brightness_per_height: 100.0,
            seek_per_width_ms: 60_000.0,
            tap_max_px: 14.0,
            hold_ms: 350,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct OptionItem {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub icon: String,
    pub action: String,
    #[serde(default)]
    pub param: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeBinding {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub points: Option<Vec<Point>>,
    pub action: String,
    #[serde(default)]
    pub param: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

fn default_version() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default = "default_version")]
    pub version: u32,
    pub sensitivity: Sensitivity,
    /// zone name -> event name -> action id | "scrub" | "shape" | "optionBar"
    pub zones: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub option_bar: Vec<OptionItem>,
    #[serde(default)]
    pub shapes: Vec<ShapeBinding>,
    /// zone name -> movable box on the pad (0..1). Missing zones use the defaults.
    #[serde(default)]
    pub layout: Layout,
}

impl Default for Config {
    fn default() -> Self {
        let mut zones: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut add = |zone: &str, pairs: &[(&str, &str)]| {
            let mut m = BTreeMap::new();
            for (k, v) in pairs {
                m.insert(k.to_string(), v.to_string());
            }
            zones.insert(zone.to_string(), m);
        };
        add("middle", &[("tap", "mediaPlayPause"), ("dragHorizontal", "scrub"), ("shape", "shape")]);
        add("topStrip", &[("tap", "optionBar")]);
        add("extremeLeft", &[("tap", "mediaPrevious"), ("swipeUp", "mediaPrevious"), ("swipeDown", "seekBackward")]);
        add("extremeRight", &[("tap", "mediaNext"), ("swipeUp", "mediaNext"), ("swipeDown", "seekForward")]);
        add("volume", &[("dragUp", "volumeUp"), ("dragDown", "volumeDown"), ("tap", "toggleMute")]);
        add("brightness", &[("dragUp", "brightnessUp"), ("dragDown", "brightnessDown"), ("tap", "brightnessUp")]);
        add("bottom", &[("drag", "scrub"), ("tap", "mediaPlayPause")]);

        let option_bar = vec![
            OptionItem { id: "opt-mute".into(), label: "Mute".into(), icon: "MUTE".into(), action: "toggleMute".into(), param: "".into() },
            OptionItem { id: "opt-play".into(), label: "Play / Pause".into(), icon: "PLAY".into(), action: "mediaPlayPause".into(), param: "".into() },
            OptionItem { id: "opt-prev".into(), label: "Previous".into(), icon: "PREV".into(), action: "mediaPrevious".into(), param: "".into() },
            OptionItem { id: "opt-next".into(), label: "Next".into(), icon: "NEXT".into(), action: "mediaNext".into(), param: "".into() },
            OptionItem { id: "opt-url".into(), label: "Open URL".into(), icon: "URL".into(), action: "openUrl".into(), param: "https://example.com".into() },
            OptionItem { id: "opt-app".into(), label: "Open App".into(), icon: "APP".into(), action: "openApp".into(), param: "notepad.exe".into() },
        ];

        let shape = |id: &str, name: &str, template: &str, action: &str, param: &str| ShapeBinding {
            id: id.into(),
            name: name.into(),
            template: Some(template.into()),
            points: None,
            action: action.into(),
            param: param.into(),
            enabled: true,
        };
        let shapes = vec![
            shape("shape-circle", "Circle", "circle", "mediaPlayPause", ""),
            shape("shape-square", "Square", "square", "toggleMute", ""),
            shape("shape-triangle", "Triangle", "triangle", "mediaNext", ""),
            shape("shape-vline", "Line up / down", "vline", "volumeUp", ""),
            shape("shape-hline", "Line left / right", "hline", "seekForward", ""),
            shape("shape-check", "Check mark", "check", "mediaPrevious", ""),
            shape("shape-zigzag", "Zigzag", "zigzag", "brightnessUp", ""),
            shape("shape-c", "Letter C", "c", "openUrl", "https://example.com"),
        ];

        Self {
            version: 1,
            sensitivity: Sensitivity::default(),
            zones,
            option_bar,
            shapes,
            layout: zones::default_layout(),
        }
    }
}

impl Config {
    /// Look up a zone binding. Returns None when the zone or event is unknown.
    pub fn zone_action(&self, zone: &str, event: &str) -> Option<&str> {
        self.zones.get(zone).and_then(|m| m.get(event)).map(|s| s.as_str())
    }
}

/// Clamp numbers, drop invalid actions and keep ids unique.
pub fn validate(cfg: &mut Config) -> Result<(), String> {
    let s = &mut cfg.sensitivity;
    s.volume_per_height = s.volume_per_height.clamp(10.0, 400.0);
    s.brightness_per_height = s.brightness_per_height.clamp(10.0, 400.0);
    s.seek_per_width_ms = s.seek_per_width_ms.clamp(5_000.0, 600_000.0);
    s.tap_max_px = s.tap_max_px.clamp(4.0, 48.0);
    s.hold_ms = s.hold_ms.clamp(100, 2000);

    // Every zone keeps a valid box inside the pad. Unknown names are dropped.
    let defaults_layout = zones::default_layout();
    let mut layout = Layout::new();
    for (zone, fallback) in defaults_layout {
        let mut b = cfg.layout.get(&zone).copied().unwrap_or(fallback);
        b.clamp();
        layout.insert(zone, b);
    }
    cfg.layout = layout;

    let defaults = Config::default();
    for (zone, events) in cfg.zones.iter_mut() {
        if !crate::zones::known_zone(zone) {
            continue;
        }
        for (ev, val) in events.iter_mut() {
            let special = matches!(val.as_str(), "scrub" | "shape" | "optionBar");
            if special {
                continue;
            }
            if !actions::is_action(val) {
                let fallback = defaults.zone_action(zone, ev).unwrap_or("mediaPlayPause").to_string();
                *val = fallback;
            }
        }
    }
    let mut seen = HashSet::new();
    cfg.option_bar.retain(|o| actions::is_action(&o.action));
    for (i, item) in cfg.option_bar.iter_mut().enumerate() {
        if item.id.trim().is_empty() || !seen.insert(item.id.clone()) {
            item.id = format!("opt-{i}-{}", item.action);
            seen.insert(item.id.clone());
        }
        let info = actions::find(&item.action).unwrap();
        if item.label.trim().is_empty() {
            item.label = info.label.to_string();
        }
        if item.icon.trim().is_empty() {
            item.icon = info.icon.to_string();
        }
        if item.label.chars().count() > 32 || item.icon.chars().count() > 8 {
            return Err("Option label is too long (32 characters max, icon 8 max).".into());
        }
    }

    let mut seen = HashSet::new();
    let mut valid = Vec::with_capacity(cfg.shapes.len());
    for (i, mut sh) in cfg.shapes.drain(..).enumerate() {
        if !actions::is_action(&sh.action) {
            continue;
        }
        let has_points = sh.points.as_ref().map(|p| p.len() >= 3).unwrap_or(false);
        let has_template = sh.template.as_deref().map(shapes::is_template).unwrap_or(false);
        if !has_points && !has_template {
            continue;
        }
        if !has_points {
            sh.template = sh.template.as_deref().filter(|t| shapes::is_template(t)).map(|s| s.to_string());
        }
        if has_points && !has_template {
            sh.template = None;
        }
        if sh.id.trim().is_empty() || !seen.insert(sh.id.clone()) {
            sh.id = format!("shape-{i}-{}", sh.action);
            seen.insert(sh.id.clone());
        }
        if sh.name.trim().is_empty() {
            sh.name = sh.template.clone().unwrap_or_else(|| "Custom shape".into());
        }
        if let Some(pts) = &sh.points {
            if pts.len() > 400 {
                return Err("A custom shape can hold 400 points at most. Draw a shorter stroke.".into());
            }
            if pts.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
                return Err("A custom shape has invalid points.".into());
            }
        }
        valid.push(sh);
    }
    cfg.shapes = valid;
    cfg.version = default_version();
    Ok(())
}

/// Merge a saved config over defaults so new zones or events still appear.
pub fn merge(defaults: &Config, saved: &Config) -> Config {
    let mut out = defaults.clone();
    out.sensitivity = saved.sensitivity.clone();
    for (zone, events) in defaults.zones.iter() {
        let mut merged = events.clone();
        if let Some(saved_events) = saved.zones.get(zone) {
            for (ev, val) in saved_events {
                if merged.contains_key(ev) {
                    merged.insert(ev.clone(), val.clone());
                }
            }
        }
        out.zones.insert(zone.clone(), merged);
    }
    out.option_bar = saved.option_bar.clone();
    out.shapes = saved.shapes.clone();
    out.layout = saved.layout.clone();
    if validate(&mut out).is_err() {
        // A broken saved file must not block start-up: keep the validated defaults.
        let mut fallback = defaults.clone();
        let _ = validate(&mut fallback);
        return fallback;
    }
    out
}

/// File backed config: `defaults` comes from the project config file,
/// changes are written to `save_path` as JSON.
pub struct ConfigStore {
    defaults: Config,
    save_path: PathBuf,
    current: Config,
}

impl ConfigStore {
    pub fn open(defaults_path: &Path, save_path: &Path) -> Self {
        let mut defaults = fs::read_to_string(defaults_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Config>(&s).ok())
            .unwrap_or_default();
        if validate(&mut defaults).is_err() {
            defaults = Config::default();
        }
        let current = fs::read_to_string(save_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Config>(&s).ok())
            .map(|saved| merge(&defaults, &saved))
            .unwrap_or_else(|| defaults.clone());
        Self { defaults, save_path: save_path.to_path_buf(), current }
    }

    pub fn config(&self) -> &Config {
        &self.current
    }

    pub fn save(&mut self, mut next: Config) -> Result<Config, String> {
        validate(&mut next)?;
        if let Some(parent) = self.save_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| format!("Could not create config folder: {e}"))?;
            }
        }
        let text = serde_json::to_string_pretty(&next).map_err(|e| e.to_string())?;
        fs::write(&self.save_path, text).map_err(|e| format!("Could not write config file: {e}"))?;
        self.current = next.clone();
        Ok(next)
    }

    pub fn reset(&mut self) -> Config {
        self.current = self.defaults.clone();
        let text = serde_json::to_string_pretty(&self.current).unwrap_or_default();
        let _ = fs::write(&self.save_path, text);
        self.current.clone()
    }

    pub fn save_path(&self) -> &Path {
        &self.save_path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("trackpad-test-{tag}-{n}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_are_valid() {
        let mut cfg = Config::default();
        validate(&mut cfg).unwrap();
        assert_eq!(cfg.shapes.len(), 8);
        assert_eq!(cfg.option_bar.len(), 6);
    }

    #[test]
    fn invalid_actions_are_repaired_and_saved() {
        let dir = temp_dir("save");
        let defaults_path = dir.join("defaults.json");
        let save_path = dir.join("config.json");
        let mut store = ConfigStore::open(&defaults_path, &save_path);
        let mut cfg = store.config().clone();
        cfg.zones.get_mut("volume").unwrap().insert("tap".into(), "notAnAction".into());
        cfg.option_bar.push(OptionItem { id: "x".into(), label: "Bad".into(), icon: "X".into(), action: "nope".into(), param: "".into() });
        cfg.shapes[0].action = "mediaNext".into();
        let saved = store.save(cfg).unwrap();
        assert_eq!(saved.zones.get("volume").unwrap().get("tap").unwrap(), "toggleMute");
        assert_eq!(saved.option_bar.len(), 6);
        assert_eq!(saved.shapes[0].action, "mediaNext");

        // Reopen from disk: the change persists across restarts.
        let mut store2 = ConfigStore::open(&defaults_path, &save_path);
        assert_eq!(store2.config().shapes[0].action, "mediaNext");
        let cfg2 = store2.config().clone();
        assert_eq!(cfg2.sensitivity.tap_max_px, 14.0);
        // Reset goes back to defaults.
        let reset = store2.reset();
        assert_eq!(reset.shapes[0].action, "mediaPlayPause");
    }

    #[test]
    fn layout_is_clamped_merged_and_saved() {
        let dir = temp_dir("layout");
        let defaults_path = dir.join("defaults.json");
        let save_path = dir.join("config.json");
        fs::write(&defaults_path, serde_json::to_string_pretty(&Config::default()).unwrap()).unwrap();
        let mut store = ConfigStore::open(&defaults_path, &save_path);
        let mut cfg = store.config().clone();
        // Move the volume lane to the left and push another zone far outside the pad.
        cfg.layout.insert("volume".into(), crate::zones::ZoneBox { x: 0.05, y: 0.2, w: 0.12, h: 0.6 });
        cfg.layout.insert("bottom".into(), crate::zones::ZoneBox { x: 1.5, y: 1.5, w: 0.0, h: 0.2 });
        let saved = store.save(cfg).unwrap();
        let vol = saved.layout.get("volume").unwrap();
        assert_eq!((vol.x, vol.y, vol.w, vol.h), (0.05, 0.2, 0.12, 0.6));
        let bottom = saved.layout.get("bottom").unwrap();
        assert!(bottom.right() <= 1.0 && bottom.bottom() <= 1.0);
        assert_eq!(bottom.w, crate::zones::MIN_ZONE_SIZE);

        // Reopen from disk: the moved zone is still there, and an old file without
        // a layout gets the default boxes.
        let store2 = ConfigStore::open(&defaults_path, &save_path);
        assert_eq!(store2.config().layout.get("volume").unwrap().x, 0.05);
        let mut old = saved.clone();
        old.layout.clear();
        fs::write(&save_path, serde_json::to_string(&old).unwrap()).unwrap();
        let store3 = ConfigStore::open(&defaults_path, &save_path);
        assert_eq!(store3.config().layout.len(), 7);
        assert_eq!(store3.config().layout.get("volume").unwrap().x, 0.84);
    }
}
