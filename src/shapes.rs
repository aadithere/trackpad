//! Shape templates and recognition for shapes drawn on the pad.
//! Strokes are resampled to a fixed point count, moved to their centre and
//! scaled by their larger side. Recognition then compares them with each
//! enabled shape binding.

use crate::config::ShapeBinding;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub const N: usize = 32;
/// Strokes closer than this mean distance count as a match.
pub const MATCH_THRESHOLD: f64 = 0.24;
pub const TEMPLATE_NAMES: [&str; 8] = ["circle", "square", "triangle", "vline", "hline", "check", "zigzag", "c"];

fn p(x: f64, y: f64) -> Point {
    Point { x, y }
}

fn dist(a: &Point, b: &Point) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

pub fn is_template(name: &str) -> bool {
    TEMPLATE_NAMES.contains(&name)
}

/// Returns template points and whether the template is rotation invariant.
pub fn template_points(name: &str) -> Option<(Vec<Point>, bool)> {
    let pts = match name {
        "circle" => {
            let mut v = Vec::new();
            let count = 48;
            for i in 0..=count {
                let a = (i as f64 / count as f64) * std::f64::consts::TAU;
                v.push(p(a.cos() * 0.5, a.sin() * 0.5));
            }
            (v, true)
        }
        "square" => (vec![p(-0.5, -0.5), p(0.5, -0.5), p(0.5, 0.5), p(-0.5, 0.5), p(-0.5, -0.48)], true),
        "triangle" => (vec![p(0.0, -0.5), p(0.5, 0.42), p(-0.5, 0.42), p(0.0, -0.48)], true),
        "vline" => (vec![p(0.0, -0.5), p(0.0, 0.5)], false),
        "hline" => (vec![p(-0.5, 0.0), p(0.5, 0.0)], false),
        "check" => (vec![p(-0.45, 0.05), p(-0.12, 0.4), p(0.5, -0.45)], false),
        "zigzag" => (vec![p(-0.5, 0.25), p(-0.25, -0.3), p(0.0, 0.25), p(0.25, -0.3), p(0.5, 0.25)], false),
        "c" => (vec![p(0.35, -0.35), p(0.05, -0.45), p(-0.3, -0.25), p(-0.45, 0.05), p(-0.3, 0.35), p(0.05, 0.45), p(0.35, 0.35)], false),
        _ => return None,
    };
    Some(pts)
}

pub fn path_length(points: &[Point]) -> f64 {
    let mut len = 0.0;
    for i in 1..points.len() {
        len += dist(&points[i - 1], &points[i]);
    }
    len
}

/// Pick `n` points at equal arc length along the stroke.
pub fn resample(points: &[Point], n: usize) -> Vec<Point> {
    if points.len() < 2 || n < 2 {
        return Vec::new();
    }
    let mut clean = vec![points[0]];
    for pt in &points[1..] {
        // Drop repeated points (zero-length segments). Works at any scale.
        if dist(pt, clean.last().unwrap()) > 1e-9 {
            clean.push(*pt);
        }
    }
    if clean.len() < 2 {
        return Vec::new();
    }
    let total = path_length(&clean);
    if total < 1e-6 {
        return Vec::new();
    }
    let step = total / (n as f64 - 1.0);
    let mut out = Vec::with_capacity(n);
    let mut seg_idx = 0usize;
    let mut acc = 0.0; // arc length at clean[seg_idx]
    for i in 0..n {
        let target = i as f64 * step;
        while seg_idx + 2 < clean.len() {
            let seg_len = dist(&clean[seg_idx], &clean[seg_idx + 1]);
            if acc + seg_len >= target {
                break;
            }
            acc += seg_len;
            seg_idx += 1;
        }
        let a = clean[seg_idx];
        let b = clean[(seg_idx + 1).min(clean.len() - 1)];
        let seg_len = dist(&a, &b);
        let t = if seg_len > 1e-12 { ((target - acc) / seg_len).clamp(0.0, 1.0) } else { 1.0 };
        out.push(p(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t));
    }
    out
}

/// Move to the centre and scale by the larger bounding box side.
pub fn normalise(points: &[Point]) -> Vec<Point> {
    if points.is_empty() {
        return Vec::new();
    }
    let n = points.len() as f64;
    let cx: f64 = points.iter().map(|q| q.x).sum::<f64>() / n;
    let cy: f64 = points.iter().map(|q| q.y).sum::<f64>() / n;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for q in points {
        min_x = min_x.min(q.x);
        max_x = max_x.max(q.x);
        min_y = min_y.min(q.y);
        max_y = max_y.max(q.y);
    }
    let scale = (max_x - min_x).max(max_y - min_y).max(1e-6);
    points.iter().map(|q| p((q.x - cx) / scale, (q.y - cy) / scale)).collect()
}

fn rotate(points: &[Point], deg: f64) -> Vec<Point> {
    let a = deg.to_radians();
    let (sin, cos) = a.sin_cos();
    points.iter().map(|q| p(q.x * cos - q.y * sin, q.x * sin + q.y * cos)).collect()
}

fn mean_distance(a: &[Point], b: &[Point]) -> f64 {
    let n = a.len().min(b.len());
    if n == 0 {
        return f64::INFINITY;
    }
    let sum: f64 = (0..n).map(|i| dist(&a[i], &b[i])).sum();
    sum / n as f64
}

fn closed_path(points: &[Point]) -> bool {
    if points.len() < 3 {
        return false;
    }
    let first = points[0];
    let last = points[points.len() - 1];
    let len = path_length(points);
    len > 0.0 && dist(&first, &last) / len < 0.18
}

/// Build the comparison set for a template or custom point list.
pub fn build_reference(points: &[Point], rotation_invariant: bool) -> Vec<Vec<Point>> {
    let base = normalise(&resample(points, N));
    if base.is_empty() {
        return Vec::new();
    }
    let rotations: &[f64] = if rotation_invariant { &[0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0] } else { &[0.0] };
    let mut out = Vec::new();
    for deg in rotations {
        let r = rotate(&base, *deg);
        let mut rev = r.clone();
        rev.reverse();
        out.push(r);
        out.push(rev);
    }
    out
}

pub fn shape_reference(shape: &ShapeBinding) -> Vec<Vec<Point>> {
    if let Some(points) = &shape.points {
        if points.len() > 2 {
            return build_reference(points, closed_path(points));
        }
    }
    if let Some(tpl) = &shape.template {
        if let Some((pts, rot)) = template_points(tpl) {
            return build_reference(&pts, rot);
        }
    }
    Vec::new()
}

fn distance_to_reference(stroke: &[Point], variants: &[Vec<Point>]) -> f64 {
    variants.iter().map(|v| mean_distance(stroke, v)).fold(f64::INFINITY, f64::min)
}

/// Recognise a stroke (in pixel space) against the enabled shapes.
/// Returns the best match when it is closer than `MATCH_THRESHOLD`.
pub fn recognise(points_px: &[Point], shapes: &[ShapeBinding]) -> Option<(usize, f64)> {
    if points_px.len() < 2 || path_length(points_px) < 30.0 {
        return None;
    }
    let stroke = normalise(&resample(points_px, N));
    if stroke.len() != N {
        return None;
    }
    let mut best: Option<(usize, f64)> = None;
    for (i, shape) in shapes.iter().enumerate() {
        if !shape.enabled {
            continue;
        }
        let reference = shape_reference(shape);
        if reference.is_empty() {
            continue;
        }
        let d = distance_to_reference(&stroke, &reference);
        if best.map(|(_, bd)| d < bd).unwrap_or(true) {
            best = Some((i, d));
        }
    }
    match best {
        Some((i, d)) if d <= MATCH_THRESHOLD => Some((i, d)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn stroke(template: &str, jitter: f64, scale: f64) -> Vec<Point> {
        let (pts, _) = template_points(template).unwrap();
        // Resample on a large scale so jitter does not hit the dedupe threshold.
        let dense = resample(&pts, 96);
        let mut seed = 12345u64;
        dense
            .iter()
            .map(|q| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let rx = ((seed >> 33) as f64 / (1u64 << 31) as f64) - 0.5;
                let ry = (((seed >> 11) & 0xfffff) as f64 / (1u64 << 20) as f64) - 0.5;
                p((q.x + rx * jitter) * scale + 300.0, (q.y + ry * jitter) * scale + 200.0)
            })
            .collect()
    }

    #[test]
    fn each_template_matches_its_own_binding() {
        let cfg = Config::default();
        for (i, binding) in cfg.shapes.iter().enumerate() {
            let tpl = binding.template.as_deref().unwrap();
            let s = stroke(tpl, 0.0, 220.0);
            let found = recognise(&s, &cfg.shapes).expect("own shape should match");
            assert_eq!(found.0, i, "template {tpl} matched {}", cfg.shapes[found.0].name);
        }
    }

    #[test]
    fn noisy_strokes_match_their_template() {
        let cfg = Config::default();
        let misses: Vec<String> = cfg
            .shapes
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let tpl = b.template.as_deref().unwrap();
                let s = stroke(tpl, 0.035, 200.0);
                match recognise(&s, &cfg.shapes) {
                    Some((idx, _)) if idx == i => None,
                    Some((idx, d)) => Some(format!("{tpl} -> {} ({d:.3})", cfg.shapes[idx].name)),
                    None => Some(format!("{tpl} -> no match")),
                }
            })
            .collect();
        assert!(misses.is_empty(), "noisy strokes missed: {misses:?}");
    }

    #[test]
    fn tiny_or_squiggly_strokes_do_not_match() {
        let cfg = Config::default();
        let short = vec![p(10.0, 10.0), p(12.0, 12.0), p(14.0, 11.0)];
        assert!(recognise(&short, &cfg.shapes).is_none());
        // A tiny dot scribble is shorter than the 30 px minimum.
        let dot: Vec<Point> = (0..20).map(|i| p(50.0 + (i as f64).sin() * 2.0, 50.0)).collect();
        assert!(recognise(&dot, &cfg.shapes).is_none());
    }

    #[test]
    fn disabled_shapes_are_ignored() {
        let mut cfg = Config::default();
        cfg.shapes[0].enabled = false;
        let s = stroke("circle", 0.0, 200.0);
        let found = recognise(&s, &cfg.shapes);
        assert!(found.map(|(i, _)| i != 0).unwrap_or(true));
    }
}
