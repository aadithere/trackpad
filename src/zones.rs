//! Pad geometry. Coordinates are normalised: x 0..1 left to right, y 0..1 top to bottom.
//! Zones are rectangles saved in the config, so every zone can be moved and resized.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Zone rectangle with inclusive edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

/// A movable zone stored in the config: x and y are the top-left corner,
/// w and h the size. All values are 0..1 of the pad.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoneBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Smallest zone side, so a zone can always be grabbed again.
pub const MIN_ZONE_SIZE: f64 = 0.03;

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

impl ZoneBox {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }

    pub fn rect(&self) -> Rect {
        Rect { x0: self.x, x1: self.right(), y0: self.y, y1: self.bottom() }
    }

    /// Keep the zone inside the pad with a minimum size, and round to 0.1%.
    pub fn clamp(&mut self) {
        if !self.x.is_finite() {
            self.x = 0.0;
        }
        if !self.y.is_finite() {
            self.y = 0.0;
        }
        if !self.w.is_finite() {
            self.w = MIN_ZONE_SIZE;
        }
        if !self.h.is_finite() {
            self.h = MIN_ZONE_SIZE;
        }
        self.w = self.w.clamp(MIN_ZONE_SIZE, 1.0);
        self.h = self.h.clamp(MIN_ZONE_SIZE, 1.0);
        self.x = self.x.clamp(0.0, 1.0 - self.w);
        self.y = self.y.clamp(0.0, 1.0 - self.h);
        self.x = round3(self.x);
        self.y = round3(self.y);
        self.w = round3(self.w);
        self.h = round3(self.h);
    }
}

/// Default layout: the same zones the app ships with.
pub const ZONE_BOXES: &[(&str, ZoneBox)] = &[
    ("topStrip", ZoneBox { x: 0.0, y: 0.0, w: 1.0, h: 0.16 }),
    ("extremeLeft", ZoneBox { x: 0.0, y: 0.16, w: 0.035, h: 0.84 }),
    ("extremeRight", ZoneBox { x: 0.965, y: 0.16, w: 0.035, h: 0.84 }),
    ("bottom", ZoneBox { x: 0.035, y: 0.84, w: 0.93, h: 0.16 }),
    ("brightness", ZoneBox { x: 0.70, y: 0.16, w: 0.14, h: 0.68 }),
    ("volume", ZoneBox { x: 0.84, y: 0.16, w: 0.125, h: 0.68 }),
    ("middle", ZoneBox { x: 0.035, y: 0.16, w: 0.665, h: 0.68 }),
];

/// The order matters: a point on a border belongs to the first zone that contains it.
pub const ZONE_ORDER: &[&str] = &[
    "topStrip",
    "extremeLeft",
    "extremeRight",
    "bottom",
    "volume",
    "brightness",
    "middle",
];

/// Zone name -> box. This is what the config file stores.
pub type Layout = BTreeMap<String, ZoneBox>;

pub fn default_box(name: &str) -> Option<ZoneBox> {
    ZONE_BOXES.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
}

pub fn default_layout() -> Layout {
    ZONE_BOXES.iter().map(|(n, b)| (n.to_string(), *b)).collect()
}

pub fn zone_at(x: f64, y: f64) -> &'static str {
    zone_at_in(x, y, &default_layout())
}

/// Zone under the point. Returns "none" when the point is outside every zone.
/// The layout comes from a validated config, so every known zone has a box.
pub fn zone_at_in(x: f64, y: f64, layout: &Layout) -> &'static str {
    for name in ZONE_ORDER {
        if let Some(b) = layout.get(*name) {
            if b.contains(x, y) {
                return name;
            }
        }
    }
    "none"
}

pub fn known_zone(name: &str) -> bool {
    ZONE_BOXES.iter().any(|(n, _)| *n == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zones_are_hit_in_order() {
        assert_eq!(zone_at(0.5, 0.05), "topStrip");
        assert_eq!(zone_at(0.5, 0.95), "bottom");
        assert_eq!(zone_at(0.9, 0.5), "volume");
        assert_eq!(zone_at(0.77, 0.5), "brightness");
        assert_eq!(zone_at(0.3, 0.5), "middle");
        assert_eq!(zone_at(0.01, 0.5), "extremeLeft");
        assert_eq!(zone_at(0.99, 0.5), "extremeRight");
        // The option bar sits above the side edges.
        assert_eq!(zone_at(0.99, 0.05), "topStrip");
        assert_eq!(zone_at(0.5, 0.84), "bottom");
    }

    #[test]
    fn moved_zones_change_hit_testing() {
        let mut layout = default_layout();
        // Move the volume lane from the right side to the left side.
        layout.insert("volume".into(), ZoneBox { x: 0.04, y: 0.2, w: 0.12, h: 0.6 });
        assert_eq!(zone_at_in(0.10, 0.5, &layout), "volume");
        // The old volume spot is not covered by any zone now.
        assert_eq!(zone_at_in(0.90, 0.5, &layout), "none");
        assert_eq!(zone_at_in(0.50, 0.5, &layout), "middle");
        // A point outside every box is not part of any zone.
        layout.remove("middle");
        assert_eq!(zone_at_in(0.50, 0.50, &layout), "none");
    }

    #[test]
    fn boxes_clamp_inside_the_pad() {
        let mut b = ZoneBox { x: -2.0, y: 0.9, w: 3.0, h: 0.5 };
        b.clamp();
        assert_eq!((b.x, b.y, b.w, b.h), (0.0, 0.5, 1.0, 0.5));
        let mut small = ZoneBox { x: 0.5, y: 0.5, w: 0.0, h: -1.0 };
        small.clamp();
        assert_eq!(small.w, MIN_ZONE_SIZE);
        assert_eq!(small.h, MIN_ZONE_SIZE);
        assert!(small.right() <= 1.0 && small.bottom() <= 1.0);
    }
}
