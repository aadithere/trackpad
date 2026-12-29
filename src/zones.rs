/// Pad geometry. Coordinates are normalised: x 0..1 left to right, y 0..1 top to bottom.
pub struct Rect {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
}

pub const ZONE_RECTS: &[(&str, Rect)] = &[
    ("topStrip", Rect { x0: 0.0, x1: 1.0, y0: 0.0, y1: 0.16 }),
    ("extremeLeft", Rect { x0: 0.0, x1: 0.035, y0: 0.16, y1: 1.0 }),
    ("extremeRight", Rect { x0: 0.965, x1: 1.0, y0: 0.16, y1: 1.0 }),
    ("bottom", Rect { x0: 0.035, x1: 0.965, y0: 0.84, y1: 1.0 }),
    ("brightness", Rect { x0: 0.70, x1: 0.84, y0: 0.16, y1: 0.84 }),
    ("volume", Rect { x0: 0.84, x1: 0.965, y0: 0.16, y1: 0.84 }),
    ("middle", Rect { x0: 0.035, x1: 0.70, y0: 0.16, y1: 0.84 }),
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

pub fn zone_at(x: f64, y: f64) -> &'static str {
    for name in ZONE_ORDER {
        if let Some((_, r)) = ZONE_RECTS.iter().find(|(n, _)| n == name) {
            if x >= r.x0 && x <= r.x1 && y >= r.y0 && y <= r.y1 {
                return name;
            }
        }
    }
    "middle"
}

pub fn known_zone(name: &str) -> bool {
    ZONE_RECTS.iter().any(|(n, _)| *n == name)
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
}
