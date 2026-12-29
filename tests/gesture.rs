//! End-to-end gesture tests against the simulated adapter.
//! These run the same engine that the web UI and the Windows shell use.

use trackpad::adapter::SimAdapter;
use trackpad::config::Config;
use trackpad::engine::{Engine, PointerInput};

const W: f64 = 1000.0;
const H: f64 = 600.0;

fn engine() -> Engine {
    let mut engine = Engine::new(Config::default(), Box::new(SimAdapter::new()));
    engine.set_alt(true);
    engine
}

fn pt(phase: &str, x: f64, y: f64) -> PointerInput {
    PointerInput { phase: phase.into(), x, y, width: W, height: H, seq: 0, client: String::new(), t: 0.0 }
}

fn stroke(engine: &mut Engine, points: &[(f64, f64)]) {
    let (x, y) = points[0];
    engine.pointer(&pt("down", x, y));
    for (x, y) in &points[1..] {
        engine.pointer(&pt("move", *x, *y));
    }
    let (x, y) = *points.last().unwrap();
    engine.pointer(&pt("up", x, y));
}

fn tap(engine: &mut Engine, x: f64, y: f64) {
    engine.pointer(&pt("down", x, y));
    engine.pointer(&pt("move", x + 1.0, y + 1.0));
    engine.pointer(&pt("up", x + 1.0, y + 1.0));
}

fn drag(engine: &mut Engine, from: (f64, f64), to: (f64, f64)) {
    engine.pointer(&pt("down", from.0, from.1));
    for i in 1..=6 {
        let t = i as f64 / 6.0;
        engine.pointer(&pt("move", from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t));
    }
    engine.pointer(&pt("up", to.0, to.1));
}

fn circle_points(cx: f64, cy: f64, r: f64) -> Vec<(f64, f64)> {
    (0..=48)
        .map(|i| {
            let a = (i as f64 / 48.0) * std::f64::consts::TAU;
            (cx + a.cos() * r, cy + a.sin() * r)
        })
        .collect()
}

#[test]
fn nothing_happens_while_alt_is_up() {
    let mut e = Engine::new(Config::default(), Box::new(SimAdapter::new()));
    let before = e.media_state().volume;
    drag(&mut e, (900.0, 400.0), (900.0, 100.0));
    assert_eq!(e.media_state().volume, before);
    assert_eq!(e.active_zone, None);
}

#[test]
fn volume_lane_drag_up_and_down() {
    let mut e = engine();
    assert_eq!(e.media_state().volume, 40.0);
    // Volume lane: x 84%..96.5%, y 16%..84% -> (900, 300) is inside.
    e.pointer(&pt("down", 900.0, 300.0));
    e.pointer(&pt("move", 900.0, 150.0));
    let preview = e.preview.clone().expect("volume preview while dragging");
    assert_eq!(preview.kind, "volume");
    assert_eq!(preview.value, 65.0, "25% of pad height up adds 25");
    e.pointer(&pt("up", 900.0, 150.0));
    assert_eq!(e.media_state().volume, 65.0);
    assert!(e.preview.is_none());

    drag(&mut e, (900.0, 150.0), (900.0, 330.0)); // 30% of height down
    assert_eq!(e.media_state().volume, 35.0);
    assert_eq!(e.active_zone, None);
}

#[test]
fn volume_tap_toggles_mute_and_brightness_lane_works() {
    let mut e = engine();
    tap(&mut e, 900.0, 300.0);
    assert!(e.media_state().muted);
    tap(&mut e, 900.0, 300.0);
    assert!(!e.media_state().muted);

    // Brightness lane: x 70%..84% -> (770, 300).
    e.pointer(&pt("down", 770.0, 300.0));
    e.pointer(&pt("move", 770.0, 180.0));
    assert_eq!(e.preview.as_ref().unwrap().kind, "brightness");
    e.pointer(&pt("up", 770.0, 180.0));
    assert_eq!(e.media_state().brightness, 80.0);
    drag(&mut e, (770.0, 300.0), (770.0, 240.0)); // 10% of height down
    assert_eq!(e.media_state().brightness, 90.0);
}

#[test]
fn bottom_edge_scrubs_and_taps_play_pause() {
    let mut e = engine();
    // Bottom strip: y >= 84% -> (300, 540).
    e.pointer(&pt("down", 300.0, 540.0));
    e.pointer(&pt("move", 500.0, 540.0));
    let preview = e.preview.clone().expect("seek preview");
    assert_eq!(preview.kind, "seek");
    // 20% of the pad width = 12 s; start was 42 s.
    assert_eq!(preview.value, 54_000.0);
    e.pointer(&pt("up", 500.0, 540.0));
    let st = e.media_state();
    assert_eq!(st.position_ms, 54_000);

    let playing = st.playing;
    tap(&mut e, 500.0, 540.0);
    assert_eq!(e.media_state().playing, !playing);

    // Dragging left goes back.
    drag(&mut e, (600.0, 540.0), (300.0, 540.0));
    assert!(e.media_state().position_ms < 54_000);
}

#[test]
fn extreme_right_and_left_skip_tracks() {
    let mut e = engine();
    let first = e.media_state().title;
    // Extreme right: x >= 96.5% -> (990, 300).
    tap(&mut e, 990.0, 300.0);
    let second = e.media_state().title;
    assert_ne!(second, first);
    drag(&mut e, (990.0, 400.0), (990.0, 250.0)); // swipe up on the right edge
    assert_ne!(e.media_state().title, second);
    // Extreme left: x <= 3.5% -> (10, 300).
    tap(&mut e, 10.0, 300.0);
    assert_eq!(e.media_state().title, second);
    tap(&mut e, 10.0, 300.0);
    assert_eq!(e.media_state().title, first);
}

#[test]
fn middle_tap_and_hold_then_scrub() {
    let mut e = engine();
    let playing = e.media_state().playing;
    tap(&mut e, 300.0, 300.0);
    assert_eq!(e.media_state().playing, !playing);
    tap(&mut e, 300.0, 300.0);
    assert_eq!(e.media_state().playing, playing);

    // Press and hold still past holdMs, then drag sideways.
    let pos = e.media_state().position_ms;
    e.pointer(&pt("down", 200.0, 300.0));
    std::thread::sleep(std::time::Duration::from_millis(420));
    e.pointer(&pt("move", 200.0, 300.0)); // heartbeat while holding
    e.pointer(&pt("move", 275.0, 301.0));
    e.pointer(&pt("move", 350.0, 303.0));
    let preview = e.preview.clone().expect("seek preview while scrubbing");
    assert_eq!(preview.kind, "seek");
    e.pointer(&pt("up", 350.0, 303.0)); // 15% of width = 9 s
    assert_eq!(e.media_state().position_ms, pos + 9_000);
    assert!(e.last_action.is_some());

    // A fast sideways drag is a line shape, not a scrub. The horizontal-line
    // binding defaults to seek forward 10 s.
    let pos = e.media_state().position_ms;
    drag(&mut e, (200.0, 300.0), (350.0, 302.0));
    assert_eq!(e.last_shape.as_deref(), Some("Line left / right"));
    assert!(e.media_state().position_ms >= pos + 10_000);
}

#[test]
fn circle_shape_plays_pause_and_square_mutes() {
    let mut e = engine();
    let playing = e.media_state().playing;
    stroke(&mut e, &circle_points(300.0, 300.0, 80.0));
    assert_eq!(e.last_shape.as_deref(), Some("Circle"));
    assert_eq!(e.media_state().playing, !playing);
    assert!(e.preview.is_none());
    assert!(e.stroke.is_empty());

    let muted = e.media_state().muted;
    // Square in the middle.
    stroke(&mut e, &[(180.0, 220.0), (400.0, 215.0), (405.0, 430.0), (175.0, 435.0), (180.0, 222.0)]);
    assert_eq!(e.last_shape.as_deref(), Some("Square"));
    assert_eq!(e.media_state().muted, !muted);
}

#[test]
fn option_bar_runs_actions_directly() {
    let mut e = engine();
    let playing = e.media_state().playing;
    e.run_action("mediaPlayPause", "");
    assert_eq!(e.media_state().playing, !playing);
    let pos = e.media_state().position_ms;
    e.run_action("seekForward", "");
    assert_eq!(e.media_state().position_ms, pos + 10_000);
    e.run_action("brightnessUp", "");
    assert_eq!(e.media_state().brightness, 68.0);
    // Simulated open actions succeed and say so.
    let msg = e.run_action("openUrl", "https://example.com");
    assert!(msg.contains("simulated"), "message was: {msg}");
    let msg = e.run_action("openUrl", "   ");
    assert!(msg.contains("No URL"));
}

#[test]
fn stale_pointer_requests_are_ignored() {
    let mut e = engine();
    let mut down = pt("down", 900.0, 300.0);
    down.seq = 1;
    down.client = "win-a".into();
    e.pointer(&down);
    let mut up = pt("up", 900.0, 150.0);
    up.seq = 3;
    up.client = "win-a".into();
    e.pointer(&up);
    assert_eq!(e.media_state().volume, 65.0);
    let ticks = e.pointer_seq();
    // A late move from before "up" arrives with a lower sequence number.
    let mut late = pt("move", 900.0, 200.0);
    late.seq = 2;
    late.client = "win-a".into();
    e.pointer(&late);
    assert_eq!(e.active_zone, None, "late move must not reopen a session");
    assert_eq!(e.pointer_seq(), ticks, "ignored requests do not advance the counter");
    // Another window has its own sequence space and is not blocked.
    let mut other = pt("down", 900.0, 400.0);
    other.seq = 1;
    other.client = "win-b".into();
    e.pointer(&other);
    assert_eq!(e.active_zone.as_deref(), Some("volume"));
    assert!(e.pointer_seq() > ticks);
}

#[test]
fn hold_is_judged_by_event_time() {
    // A stroke that starts moving 120 ms after pointer down is a shape, even if
    // the request reaches the engine much later (slow link, busy machine).
    let mut e = engine();
    let mut down = pt("down", 300.0, 300.0);
    down.t = 1000.0;
    e.pointer(&down);
    let mut move1 = pt("move", 420.0, 305.0);
    move1.t = 1120.0;
    e.pointer(&move1);
    let mut up = pt("up", 420.0, 305.0);
    up.t = 1125.0;
    e.pointer(&up);
    assert_eq!(e.last_shape.as_deref(), Some("Line left / right"));

    // A heartbeat with the pointer still, 400 ms after down, starts the scrub.
    let mut down = pt("down", 300.0, 300.0);
    down.t = 5000.0;
    e.pointer(&down);
    let mut beat = pt("move", 300.0, 300.0);
    beat.t = 5400.0;
    e.pointer(&beat);
    assert_eq!(e.preview.as_ref().map(|p| p.kind.as_str()), Some("seek"));
    let mut beat2 = pt("move", 360.0, 300.0);
    beat2.t = 5500.0;
    e.pointer(&beat2);
    let mut up = pt("up", 360.0, 300.0);
    up.t = 5520.0;
    e.pointer(&up);
    assert!(e.message.as_deref().unwrap_or("").starts_with("Seek "), "message was {:?}", e.message);
    // 60 px of 1000 = 6% of 60 s = 3.6 s added to the earlier position.
    assert!(e.media_state().position_ms >= 45_000);
}

#[test]
fn alt_release_cancels_the_session() {
    let mut e = engine();
    e.pointer(&pt("down", 900.0, 300.0));
    e.pointer(&pt("move", 900.0, 150.0));
    assert!(e.preview.is_some());
    e.set_alt(false);
    assert!(e.preview.is_none());
    assert_eq!(e.active_zone, None);
    // Later pointer events are ignored until Alt is held again.
    e.pointer(&pt("up", 900.0, 150.0));
    assert_eq!(e.media_state().volume, 40.0);
}

#[test]
fn moved_zones_follow_the_saved_layout() {
    use trackpad::config::Config;
    use trackpad::zones::ZoneBox;
    let mut config = Config::default();
    // Move the volume lane to the left side and shrink the middle zone.
    config.layout.insert("volume".into(), ZoneBox { x: 0.05, y: 0.2, w: 0.12, h: 0.6 });
    let mut e = Engine::new(config, Box::new(SimAdapter::new()));
    e.set_alt(true);
    // The old volume spot is not covered by any zone: a drag there does nothing.
    let volume = e.media_state().volume;
    drag(&mut e, (900.0, 400.0), (900.0, 150.0));
    assert_eq!(e.active_zone, None);
    assert_eq!(e.media_state().volume, volume);
    // The middle zone still taps play / pause.
    let playing = e.media_state().playing;
    tap(&mut e, 500.0, 300.0);
    assert_eq!(e.media_state().playing, !playing);
    // The new volume spot controls volume.
    e.pointer(&pt("down", 100.0, 300.0));
    assert_eq!(e.active_zone.as_deref(), Some("volume"));
    e.pointer(&pt("move", 100.0, 150.0)); // 25% of height up adds 25
    assert_eq!(e.preview.as_ref().unwrap().kind, "volume");
    e.pointer(&pt("up", 100.0, 150.0));
    assert_eq!(e.media_state().volume, 65.0);
}

#[test]
fn custom_shape_bindings_are_recognised() {
    use trackpad::config::ShapeBinding;
    use trackpad::shapes::Point;
    let mut config = Config::default();
    // A "V" shape as a custom binding bound to brightness down.
    let v = [(200.0, 220.0), (300.0, 420.0), (400.0, 220.0)];
    config.shapes.push(ShapeBinding {
        id: "shape-v".into(),
        name: "V mark".into(),
        template: None,
        points: Some(v.iter().map(|(x, y)| Point { x: *x, y: *y }).collect()),
        action: "brightnessDown".into(),
        param: "".into(),
        enabled: true,
    });
    let mut e = Engine::new(config, Box::new(SimAdapter::new()));
    e.set_alt(true);
    // Draw a V with a slightly different size and position.
    stroke(&mut e, &[(500.0, 250.0), (600.0, 430.0), (705.0, 245.0)]);
    assert_eq!(e.last_shape.as_deref(), Some("V mark"));
    assert_eq!(e.media_state().brightness, 52.0);
}
