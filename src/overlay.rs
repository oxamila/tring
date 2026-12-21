use crate::config::Config;

#[cfg(all(feature = "overlay", target_os = "macos"))]
mod mac;
#[cfg(all(feature = "overlay", unix))]
mod unix;
#[cfg(all(feature = "overlay", windows))]
mod win;
#[cfg(all(feature = "overlay", all(unix, not(target_os = "macos"))))]
mod x11;

/// Return a short description for `tring doctor`.
pub fn backend_label() -> &'static str {
    #[cfg(not(feature = "overlay"))]
    {
        "not built (rebuild with --features overlay)"
    }
    #[cfg(all(feature = "overlay", windows))]
    {
        "windows native"
    }
    #[cfg(all(feature = "overlay", target_os = "macos"))]
    {
        "macOS native (AppKit)"
    }
    #[cfg(all(feature = "overlay", all(unix, not(target_os = "macos"))))]
    {
        "X11/XWayland native"
    }
    #[cfg(all(feature = "overlay", not(any(windows, unix))))]
    {
        "unavailable (no native backend for this OS)"
    }
}

/// Start the overlay in the background after recording an event, if it is enabled.
///
/// Best-effort only: a failed spawn must never fail the caller's hook or wrapper.
pub fn ensure_running(_cfg: &Config) {
    #[cfg(all(feature = "overlay", windows))]
    {
        if !_cfg.overlay.enabled || overlay_disabled_by_env() {
            return;
        }
        if let Err(e) = win::spawn_detached() {
            crate::event::debug_log(&format!("overlay spawn failed: {e}"));
        }
    }
    #[cfg(all(feature = "overlay", target_os = "macos"))]
    {
        if !_cfg.overlay.enabled || overlay_disabled_by_env() {
            return;
        }
        if unix::instance_running() {
            return;
        }
        if let Err(e) = unix::spawn_detached() {
            crate::event::debug_log(&format!("overlay spawn failed: {e}"));
        }
    }
    #[cfg(all(feature = "overlay", all(unix, not(target_os = "macos"))))]
    {
        if !_cfg.overlay.enabled || overlay_disabled_by_env() {
            return;
        }
        // Wayland-only sessions without XWayland do not expose an X11 display.
        if std::env::var_os("DISPLAY").is_none() {
            return;
        }
        if unix::instance_running() {
            return;
        }
        if let Err(e) = unix::spawn_detached() {
            crate::event::debug_log(&format!("overlay spawn failed: {e}"));
        }
    }
}

#[cfg(all(feature = "overlay", any(windows, unix)))]
fn overlay_disabled_by_env() -> bool {
    std::env::var_os("TRING_NO_OVERLAY").is_some()
}

#[cfg(all(feature = "overlay", windows))]
fn run_platform(quiet: bool) -> Result<i32, String> {
    win::run(quiet)
}

#[cfg(all(feature = "overlay", target_os = "macos"))]
fn run_platform(quiet: bool) -> Result<i32, String> {
    mac::run(quiet)
}

#[cfg(all(feature = "overlay", all(unix, not(target_os = "macos"))))]
fn run_platform(quiet: bool) -> Result<i32, String> {
    x11::run(quiet)
}

#[cfg(all(feature = "overlay", not(any(windows, unix))))]
fn run_platform(_quiet: bool) -> Result<i32, String> {
    Err("overlay has no native backend for this operating system".into())
}

#[cfg(not(feature = "overlay"))]
fn run_platform(_quiet: bool) -> Result<i32, String> {
    Err("overlay needs the `overlay` cargo feature (rebuild with --features overlay)".into())
}

/// Run the overlay event loop until no visible sessions remain.
pub fn run(quiet: bool) -> Result<i32, String> {
    run_platform(quiet)
}

#[cfg(feature = "overlay")]
#[cfg_attr(all(feature = "overlay", not(any(windows, unix))), allow(dead_code))]
pub mod model {
    use std::fs;

    use crate::config::OverlayConfig;
    use crate::event::{Event, State};
    use crate::paths;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct OverlayDot {
        pub agent: String,
        pub session: String,
        pub state: State,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Color {
        pub r: u8,
        pub g: u8,
        pub b: u8,
    }

    pub const COLOR_WORKING: Color = Color {
        r: 59,
        g: 130,
        b: 246,
    };
    pub const COLOR_WAITING: Color = Color {
        r: 245,
        g: 158,
        b: 11,
    };
    pub const COLOR_ERROR: Color = Color {
        r: 239,
        g: 68,
        b: 68,
    };
    pub const COLOR_DONE: Color = Color {
        r: 34,
        g: 197,
        b: 94,
    };

    pub fn color_for(state: State) -> Color {
        match state {
            State::Working => COLOR_WORKING,
            State::Waiting => COLOR_WAITING,
            State::Error => COLOR_ERROR,
            State::Done => COLOR_DONE,
        }
    }

    fn event_time_ms(ev: &Event) -> u64 {
        if ev.ts_ms > 0 {
            ev.ts_ms
        } else {
            ev.ts.saturating_mul(1000)
        }
    }

    /// Apply visibility and hold rules to already-loaded events.
    pub fn snapshot_from_events<I>(
        events: I,
        cfg: &OverlayConfig,
        stale_after_secs: u64,
        now_ms: u64,
    ) -> Vec<OverlayDot>
    where
        I: IntoIterator<Item = Event>,
    {
        let stale_ms = stale_after_secs.saturating_mul(1000);
        let mut dots = Vec::new();
        for ev in events {
            let age = now_ms.saturating_sub(event_time_ms(&ev));
            if age > stale_ms {
                continue;
            }
            if ev.state == State::Done && age > cfg.done_hold_ms {
                continue;
            }
            dots.push(OverlayDot {
                agent: ev.agent,
                session: ev.session,
                state: ev.state,
            });
        }
        // Sort by session rather than timestamp so a dot does not jump to another slot
        // every time the same session emits a new event.
        dots.sort_by(|a, b| {
            a.session
                .cmp(&b.session)
                .then_with(|| a.agent.cmp(&b.agent))
        });
        dots
    }

    /// Read session files from the state directory and return currently visible dots.
    pub fn snapshot(cfg: &OverlayConfig, stale_after_secs: u64, now_ms: u64) -> Vec<OverlayDot> {
        let mut events = Vec::new();
        if let Ok(rd) = fs::read_dir(paths::sessions_dir()) {
            for entry in rd.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                let Ok(text) = fs::read_to_string(&path) else {
                    continue;
                };
                if let Ok(ev) = serde_json::from_str::<Event>(&text) {
                    events.push(ev);
                }
            }
        }
        snapshot_from_events(events, cfg, stale_after_secs, now_ms)
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct WorkArea {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct WindowRect {
        pub x: i32,
        pub y: i32,
        pub width: i32,
        pub height: i32,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Metrics {
        pub dot_px: i32,
        pub gap_px: i32,
        pub margin_px: i32,
    }

    pub fn dpi_scale(dpi: u32) -> f32 {
        if dpi == 0 {
            1.0
        } else {
            (dpi as f32 / 96.0).clamp(0.5, 4.0)
        }
    }

    /// Convert logical config pixels to physical pixels for the display DPI.
    pub fn metrics(cfg: &OverlayConfig, dpi: u32) -> Metrics {
        let scale = dpi_scale(dpi);
        let scaled =
            |v: u32| -> i32 { ((v as f32) * scale).round().clamp(0.0, i32::MAX as f32) as i32 };
        Metrics {
            dot_px: scaled(cfg.dot_px.clamp(4, 64)).max(4),
            gap_px: scaled(cfg.gap_px.min(64)),
            margin_px: scaled(cfg.margin_px.min(256)),
        }
    }

    /// Width and height of a horizontal row of `count` dots.
    pub fn row_size(count: usize, m: &Metrics) -> (i32, i32) {
        if count == 0 {
            return (0, 0);
        }
        let count_i = i64::try_from(count).unwrap_or(i64::MAX);
        let dot = m.dot_px as i64;
        let gap = m.gap_px as i64;
        let width = count_i
            .saturating_mul(dot)
            .saturating_add(count_i.saturating_sub(1).saturating_mul(gap));
        (width.clamp(0, i32::MAX as i64) as i32, m.dot_px)
    }

    /// Place the row at the bottom-right of the primary work area, clamped to its edges.
    pub fn window_rect(
        work: WorkArea,
        count: usize,
        cfg: &OverlayConfig,
        dpi: u32,
    ) -> Option<WindowRect> {
        if count == 0 {
            return None;
        }
        let m = metrics(cfg, dpi);
        let (width, height) = row_size(count, &m);
        let right_edge = work.right as i64 - m.margin_px as i64;
        let bottom_edge = work.bottom as i64 - m.margin_px as i64;
        let x = (right_edge - width as i64).max(work.left as i64);
        let y = (bottom_edge - height as i64).max(work.top as i64);
        Some(WindowRect {
            x: x.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            y: y.clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            width,
            height,
        })
    }

    /// Horizontal center of the dot at `index` (index 0 is the rightmost dot).
    pub fn dot_center_x(rect: &WindowRect, index: usize, m: &Metrics) -> f32 {
        rect.width as f32 - m.dot_px as f32 / 2.0 - index as f32 * (m.dot_px + m.gap_px) as f32
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::config::{
            DEFAULT_OVERLAY_DONE_HOLD_MS, DEFAULT_OVERLAY_DOT_PX, DEFAULT_OVERLAY_GAP_PX,
            DEFAULT_OVERLAY_MARGIN_PX,
        };

        fn parse_overlay_config(toml_text: &str) -> Result<OverlayConfig, String> {
            #[derive(serde::Deserialize)]
            struct Wrapper {
                #[serde(default)]
                overlay: OverlayConfig,
            }
            toml::from_str::<Wrapper>(toml_text)
                .map(|w| w.overlay.sanitized())
                .map_err(|e| e.to_string())
        }

        fn ev(session: &str, state: State, ts_ms: u64) -> Event {
            let mut e = Event::new("agent".into(), session.into(), state);
            e.ts_ms = ts_ms;
            e.ts = ts_ms / 1000;
            e
        }

        #[test]
        fn colors_are_distinct_and_match_states() {
            let working = color_for(State::Working);
            let waiting = color_for(State::Waiting);
            let error = color_for(State::Error);
            let done = color_for(State::Done);
            assert_eq!(working, COLOR_WORKING);
            assert_eq!(waiting, COLOR_WAITING);
            assert_eq!(error, COLOR_ERROR);
            assert_eq!(done, COLOR_DONE);
            let colors = [working, waiting, error, done];
            for (i, a) in colors.iter().enumerate() {
                for b in &colors[i + 1..] {
                    assert_ne!(a, b);
                }
            }
            assert!(working.b > working.r);
            assert!(waiting.r > waiting.b);
            assert!(error.r > error.g);
            assert!(done.g > done.r);
        }

        #[test]
        fn visibility_keeps_active_states_and_holds_done() {
            let cfg = OverlayConfig::default();
            let now = 10_000;
            let events = vec![
                ev("working", State::Working, now - 9_000),
                ev("waiting", State::Waiting, now - 9_000),
                ev("error", State::Error, now - 9_000),
                ev("done-recent", State::Done, now - 5_000),
                ev("done-old", State::Done, now - 8_001),
            ];
            let dots = snapshot_from_events(events, &cfg, 900, now);
            let sessions: Vec<&str> = dots.iter().map(|d| d.session.as_str()).collect();
            assert_eq!(sessions, vec!["done-recent", "error", "waiting", "working"]);
            let hold_events = vec![
                ev("done-recent", State::Done, now - 5_000),
                ev("done-edge", State::Done, now - 8_000),
            ];
            let held = snapshot_from_events(hold_events, &cfg, 900, now);
            assert_eq!(held.len(), 2);
        }

        #[test]
        fn stale_sessions_are_hidden_even_if_not_done() {
            let cfg = OverlayConfig::default();
            let now = 1_000_000;
            let events = vec![
                ev("fresh", State::Working, now - 1_000),
                ev("at-limit", State::Waiting, now - 900_000),
                ev("stale", State::Working, now - 900_001),
                ev("done-but-stale", State::Done, now - 900_001),
            ];
            let dots = snapshot_from_events(events, &cfg, 900, now);
            let sessions: Vec<&str> = dots.iter().map(|d| d.session.as_str()).collect();
            assert_eq!(sessions, vec!["at-limit", "fresh"]);
        }

        #[test]
        fn old_events_without_millis_use_seconds() {
            let cfg = OverlayConfig::default();
            let mut done = Event::new("a".into(), "s".into(), State::Done);
            done.ts = 100;
            done.ts_ms = 0;
            assert_eq!(
                snapshot_from_events([done.clone()], &cfg, 900, 105_000).len(),
                1
            );
            assert!(snapshot_from_events([done], &cfg, 900, 108_001).is_empty());
        }

        #[test]
        fn ordering_is_stable_across_timestamp_updates() {
            let cfg = OverlayConfig::default();
            let first = vec![
                ev("b", State::Working, 100),
                ev("a", State::Working, 200),
                ev("c", State::Waiting, 300),
            ];
            let second = vec![
                ev("c", State::Working, 900),
                ev("a", State::Done, 950),
                ev("b", State::Error, 999),
            ];
            let names = |evs| -> Vec<String> {
                snapshot_from_events(evs, &cfg, 900, 1_000)
                    .into_iter()
                    .map(|d| d.session)
                    .collect()
            };
            assert_eq!(names(first), vec!["a", "b", "c"]);
            assert_eq!(names(second), vec!["a", "b", "c"]);
        }

        #[test]
        fn layout_anchors_bottom_right_at_96_dpi() {
            let cfg = OverlayConfig::default();
            let work = WorkArea {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            };
            let one = window_rect(work, 1, &cfg, 96).unwrap();
            assert_eq!(
                one,
                WindowRect {
                    x: 1920 - 16 - 12,
                    y: 1040 - 16 - 12,
                    width: 12,
                    height: 12
                }
            );
            let three = window_rect(work, 3, &cfg, 96).unwrap();
            assert_eq!(three.width, 12 * 3 + 6 * 2);
            assert_eq!(three.height, 12);
            assert_eq!(three.x, 1920 - 16 - three.width);
            assert_eq!(three.y, 1040 - 16 - 12);
            assert_eq!(window_rect(work, 0, &cfg, 96), None);
        }

        #[test]
        fn layout_scales_for_hidpi_and_clamps_to_work_area() {
            let cfg = OverlayConfig::default();
            let work = WorkArea {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            };
            let m = metrics(&cfg, 192);
            assert_eq!(
                m,
                Metrics {
                    dot_px: 24,
                    gap_px: 12,
                    margin_px: 32
                }
            );
            let r = window_rect(work, 2, &cfg, 192).unwrap();
            assert_eq!(r.width, 24 * 2 + 12);
            assert_eq!(r.x, 1920 - 32 - r.width);
            assert_eq!(r.y, 1040 - 32 - 24);
            assert!((dot_center_x(&r, 0, &m) - (r.width as f32 - 12.0)).abs() < 0.01);
            assert!((dot_center_x(&r, 1, &m) - 12.0).abs() < 0.01);

            let tiny = WorkArea {
                left: 10,
                top: 20,
                right: 20,
                bottom: 30,
            };
            let clamped = window_rect(tiny, 4, &cfg, 96).unwrap();
            assert_eq!(clamped.x, 10);
            assert_eq!(clamped.y, 20);
        }

        #[test]
        fn defaults_and_sanitization_are_stable() {
            let cfg = OverlayConfig::default();
            assert!(cfg.enabled);
            assert_eq!(cfg.dot_px, DEFAULT_OVERLAY_DOT_PX);
            assert_eq!(cfg.gap_px, DEFAULT_OVERLAY_GAP_PX);
            assert_eq!(cfg.margin_px, DEFAULT_OVERLAY_MARGIN_PX);
            assert_eq!(cfg.done_hold_ms, DEFAULT_OVERLAY_DONE_HOLD_MS);
            let parsed = parse_overlay_config(
                "[overlay]\nenabled = false\ndot_px = 1\ngap_px = 999\nmargin_px = 999\ndone_hold_ms = 999999999\n",
            )
            .unwrap();
            assert!(!parsed.enabled);
            assert_eq!(parsed.dot_px, 4);
            assert_eq!(parsed.gap_px, 64);
            assert_eq!(parsed.margin_px, 256);
            assert_eq!(parsed.done_hold_ms, 3_600_000);
        }

        #[test]
        fn dpi_scale_is_bounded() {
            assert_eq!(dpi_scale(0), 1.0);
            assert_eq!(dpi_scale(96), 1.0);
            assert_eq!(dpi_scale(192), 2.0);
            assert_eq!(dpi_scale(1), 0.5);
            assert_eq!(dpi_scale(100_000), 4.0);
        }

        #[test]
        fn metrics_and_row_size_stay_within_safe_bounds() {
            let tiny = OverlayConfig {
                enabled: true,
                dot_px: 1,
                gap_px: 999,
                margin_px: 9_999,
                done_hold_ms: 1,
            };
            let m = metrics(&tiny, 96);
            assert_eq!(m.dot_px, 4);
            assert_eq!(m.gap_px, 64);
            assert_eq!(m.margin_px, 256);
            assert_eq!(row_size(0, &m), (0, 0));
            assert_eq!(row_size(3, &m), (4 * 3 + 64 * 2, 4));

            let (width, height) = row_size(usize::MAX, &m);
            assert_eq!(width, i32::MAX);
            assert_eq!(height, 4);
            let tiny_work = WorkArea {
                left: 0,
                top: 0,
                right: 100,
                bottom: 100,
            };
            let rect = window_rect(tiny_work, 4, &tiny, 96).unwrap();
            assert_eq!(rect.x, 0);
            assert_eq!(rect.y, 0);
        }
    }
}
