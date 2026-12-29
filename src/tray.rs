//! Optional native tray/menu-bar quick settings.
//!
//! The default binary has no background process. Building with `--features tray` adds
//! `tring tray`, a small native menu (Win32 Shell_NotifyIcon/muda on Windows, NSStatusItem via
//! `tray-icon` on macOS, StatusNotifierItem over D-Bus via `ksni` on Linux/BSD). Every menu
//! action updates `config.toml` in place with `toml_edit` so comments and existing rules survive.

#[cfg(all(feature = "tray", any(windows, target_os = "macos")))]
mod desktop;
#[cfg(all(feature = "tray", all(unix, not(target_os = "macos"))))]
mod linux;

pub fn backend_label() -> &'static str {
    #[cfg(not(feature = "tray"))]
    {
        "not built (rebuild with --features tray)"
    }
    #[cfg(all(feature = "tray", windows))]
    {
        "windows native"
    }
    #[cfg(all(feature = "tray", target_os = "macos"))]
    {
        "macOS menu bar (AppKit)"
    }
    #[cfg(all(feature = "tray", all(unix, not(target_os = "macos"))))]
    {
        "Linux/BSD StatusNotifierItem (D-Bus)"
    }
    #[cfg(all(feature = "tray", not(any(windows, unix))))]
    {
        "unavailable (this OS)"
    }
}

#[cfg(all(feature = "tray", any(windows, target_os = "macos")))]
fn run_platform() -> Result<i32, String> {
    desktop::run()
}

#[cfg(all(feature = "tray", all(unix, not(target_os = "macos"))))]
fn run_platform() -> Result<i32, String> {
    linux::run()
}

#[cfg(all(feature = "tray", not(any(windows, unix))))]
fn run_platform() -> Result<i32, String> {
    Err("tray has no native backend for this operating system".into())
}

#[cfg(not(feature = "tray"))]
fn run_platform() -> Result<i32, String> {
    Err("tray needs the `tray` cargo feature (rebuild with --features tray)".into())
}

/// Run the tray/menu-bar loop until the user picks Quit.
pub fn run() -> Result<i32, String> {
    #[cfg(feature = "tray")]
    {
        let Some(_instance) = crate::background::Instance::acquire("tray.lock", "tray.pid")? else {
            eprintln!("tring: tray already running");
            return Ok(0);
        };
        run_platform()
    }
    #[cfg(not(feature = "tray"))]
    {
        run_platform()
    }
}

/// Whether `tring tray` is registered to start at login. `None` when the feature is not built.
pub fn startup_enabled() -> Option<bool> {
    #[cfg(feature = "tray")]
    {
        Some(crate::startup::is_enabled())
    }
    #[cfg(not(feature = "tray"))]
    {
        None
    }
}

/// Register `tring tray` to start at login.
pub fn enable_startup() -> Result<String, String> {
    #[cfg(feature = "tray")]
    {
        crate::startup::enable()?;
        Ok("tray will start at login".to_string())
    }
    #[cfg(not(feature = "tray"))]
    {
        Err("tray needs the `tray` cargo feature (rebuild with --features tray)".into())
    }
}

/// Remove the login startup entry for `tring tray`.
pub fn disable_startup() -> Result<String, String> {
    #[cfg(feature = "tray")]
    {
        crate::startup::disable()?;
        Ok("tray will no longer start at login".to_string())
    }
    #[cfg(not(feature = "tray"))]
    {
        Err("tray needs the `tray` cargo feature (rebuild with --features tray)".into())
    }
}

#[cfg(feature = "tray")]
use std::fs;
#[cfg(feature = "tray")]
use std::path::Path;

#[cfg(feature = "tray")]
use crate::config::{
    Config, DEFAULT_DEBOUNCE_MS, DEFAULT_OVERLAY_DONE_HOLD_MS, DEFAULT_OVERLAY_DOT_PX,
    DEFAULT_OVERLAY_GAP_PX, DEFAULT_OVERLAY_MARGIN_PX, DEFAULT_STALE_SECS,
};
#[cfg(feature = "tray")]
use crate::paths;

#[cfg(feature = "tray")]
pub const ICON_SIZE: u32 = 32;

#[cfg(feature = "tray")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub overlay_enabled: bool,
    pub dot_px: u32,
    pub gap_px: u32,
    pub margin_px: u32,
    pub done_hold_ms: u64,
    pub stale_after_secs: u64,
    pub debounce_ms: u64,
    pub start_at_login: bool,
}

#[cfg(feature = "tray")]
impl Default for Settings {
    fn default() -> Self {
        Settings {
            overlay_enabled: true,
            dot_px: DEFAULT_OVERLAY_DOT_PX,
            gap_px: DEFAULT_OVERLAY_GAP_PX,
            margin_px: DEFAULT_OVERLAY_MARGIN_PX,
            done_hold_ms: DEFAULT_OVERLAY_DONE_HOLD_MS,
            stale_after_secs: DEFAULT_STALE_SECS,
            debounce_ms: DEFAULT_DEBOUNCE_MS,
            start_at_login: false,
        }
    }
}

#[cfg(feature = "tray")]
impl Settings {
    pub fn load() -> Settings {
        match Config::load() {
            Ok(c) => Settings {
                overlay_enabled: c.overlay.enabled,
                dot_px: c.overlay.dot_px,
                gap_px: c.overlay.gap_px,
                margin_px: c.overlay.margin_px,
                done_hold_ms: c.overlay.done_hold_ms,
                stale_after_secs: c.general.stale_after_secs,
                debounce_ms: c.general.debounce_ms,
                start_at_login: crate::startup::is_enabled(),
            },
            Err(_) => Settings::default(),
        }
    }
}

#[cfg(feature = "tray")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuNode {
    Header(String),
    Item {
        id: String,
        label: String,
    },
    Check {
        id: String,
        label: String,
        checked: bool,
    },
    Submenu {
        label: String,
        items: Vec<MenuNode>,
    },
    Separator,
}

#[cfg(feature = "tray")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    None,
    Changed,
    Quit,
}

#[cfg(feature = "tray")]
fn presets(label: &str, key: &str, current: u64, values: &[(u64, &str)]) -> MenuNode {
    MenuNode::Submenu {
        label: label.to_string(),
        items: values
            .iter()
            .map(|(value, text)| MenuNode::Check {
                id: format!("{key}:{value}"),
                label: (*text).to_string(),
                checked: current == *value,
            })
            .collect(),
    }
}

#[cfg(feature = "tray")]
pub fn menu_model(s: &Settings) -> Vec<MenuNode> {
    vec![
        MenuNode::Header("tring quick settings".to_string()),
        MenuNode::Check {
            id: "overlay_enabled".to_string(),
            label: "Show status dots".to_string(),
            checked: s.overlay_enabled,
        },
        MenuNode::Submenu {
            label: "Overlay".to_string(),
            items: vec![
                presets(
                    "Dot size",
                    "dot_px",
                    u64::from(s.dot_px),
                    &[
                        (8, "8 px"),
                        (10, "10 px"),
                        (12, "12 px"),
                        (16, "16 px"),
                        (20, "20 px"),
                    ],
                ),
                presets(
                    "Gap",
                    "gap_px",
                    u64::from(s.gap_px),
                    &[(4, "4 px"), (6, "6 px"), (8, "8 px"), (12, "12 px")],
                ),
                presets(
                    "Margin",
                    "margin_px",
                    u64::from(s.margin_px),
                    &[(8, "8 px"), (16, "16 px"), (24, "24 px"), (32, "32 px")],
                ),
                presets(
                    "Done hold",
                    "done_hold_ms",
                    s.done_hold_ms,
                    &[
                        (4_000, "4 s"),
                        (8_000, "8 s"),
                        (15_000, "15 s"),
                        (30_000, "30 s"),
                    ],
                ),
            ],
        },
        MenuNode::Submenu {
            label: "Timeouts".to_string(),
            items: vec![
                presets(
                    "Stale sessions",
                    "stale_after_secs",
                    s.stale_after_secs,
                    &[
                        (300, "5 min"),
                        (900, "15 min"),
                        (1_800, "30 min"),
                        (3_600, "60 min"),
                    ],
                ),
                presets(
                    "Debounce",
                    "debounce_ms",
                    s.debounce_ms,
                    &[(500, "0.5 s"), (1_500, "1.5 s"), (3_000, "3 s")],
                ),
            ],
        },
        MenuNode::Separator,
        MenuNode::Item {
            id: "test".to_string(),
            label: "Send test event".to_string(),
        },
        MenuNode::Item {
            id: "clear".to_string(),
            label: "Clear stuck sessions".to_string(),
        },
        MenuNode::Item {
            id: "open_config".to_string(),
            label: "Open config.toml".to_string(),
        },
        MenuNode::Check {
            id: "start_at_login".to_string(),
            label: "Start at login".to_string(),
            checked: s.start_at_login,
        },
        MenuNode::Separator,
        MenuNode::Item {
            id: "quit".to_string(),
            label: "Quit tring tray".to_string(),
        },
    ]
}

#[cfg(feature = "tray")]
fn ensure_config_file(path: &Path) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    fs::write(path, crate::config::default_config_toml())
        .map_err(|e| format!("write {}: {e}", path.display()))
}

#[cfg(feature = "tray")]
pub fn set_value_at(
    path: &Path,
    section: &str,
    key: &str,
    value: toml_edit::Value,
) -> Result<(), String> {
    ensure_config_file(path)?;
    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut doc = text.parse::<toml_edit::DocumentMut>().map_err(|e| {
        format!(
            "{} is not valid TOML ({e}); not modifying it",
            path.display()
        )
    })?;
    let item = doc
        .as_table_mut()
        .entry(section)
        .or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
    let table = item.as_table_mut().ok_or_else(|| {
        format!(
            "existing `{section}` in {} is not a table; not modifying it",
            path.display()
        )
    })?;
    if let Some(existing) = table.get_mut(key) {
        if let Some(slot) = existing.as_value_mut() {
            *slot = value;
        } else {
            *existing = toml_edit::Item::Value(value);
        }
    } else {
        table.insert(key, toml_edit::Item::Value(value));
    }
    crate::event::write_atomic(path, doc.to_string().as_bytes())
        .map_err(|e| format!("write {}: {e}", path.display()))
}

#[cfg(feature = "tray")]
fn set_config_value(section: &str, key: &str, value: toml_edit::Value) -> Result<(), String> {
    set_value_at(&paths::config_file(), section, key, value)
}

#[cfg(feature = "tray")]
fn changed(result: Result<(), String>) -> Outcome {
    match result {
        Ok(()) => Outcome::Changed,
        Err(e) => {
            crate::event::debug_log(&format!("tray config update failed: {e}"));
            Outcome::None
        }
    }
}

#[cfg(feature = "tray")]
fn spawn_self(args: &[&str]) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let _ = cmd.spawn();
}

#[cfg(feature = "tray")]
fn open_config() -> Result<(), String> {
    let path = paths::config_file();
    ensure_config_file(&path)?;
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]).arg(&path);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(&path);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(&path);
        c
    };
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    Ok(())
}

#[cfg(feature = "tray")]
pub fn handle_action(id: &str) -> Outcome {
    match id {
        "quit" => Outcome::Quit,
        "test" => {
            spawn_self(&["test"]);
            Outcome::None
        }
        "clear" => {
            let cleared = crate::event::clear(None, None);
            crate::event::debug_log(&format!("tray cleared {cleared} session(s)"));
            Outcome::None
        }
        "open_config" => {
            if let Err(e) = open_config() {
                crate::event::debug_log(&format!("tray open config failed: {e}"));
            }
            Outcome::None
        }
        "start_at_login" => {
            let enabled = crate::startup::is_enabled();
            let result = if enabled {
                crate::startup::disable()
            } else {
                crate::startup::enable()
            };
            changed(result)
        }
        "overlay_enabled" => {
            let current = Settings::load().overlay_enabled;
            changed(set_config_value(
                "overlay",
                "enabled",
                toml_edit::Value::from(!current),
            ))
        }
        _ => {
            let Some((key, raw)) = id.split_once(':') else {
                return Outcome::None;
            };
            let Ok(value) = raw.parse::<u64>() else {
                return Outcome::None;
            };
            let section = match key {
                "stale_after_secs" | "debounce_ms" => "general",
                "dot_px" | "gap_px" | "margin_px" | "done_hold_ms" => "overlay",
                _ => return Outcome::None,
            };
            changed(set_config_value(
                section,
                key,
                toml_edit::Value::from(value as i64),
            ))
        }
    }
}

#[cfg(feature = "tray")]
fn coverage(size: u32, x: u32, y: u32) -> f32 {
    let center = (size as f32 - 1.0) / 2.0;
    let radius = size as f32 * 0.40;
    let dx = x as f32 - center;
    let dy = y as f32 - center;
    let dist = (dx * dx + dy * dy).sqrt();
    (radius + 0.5 - dist).clamp(0.0, 1.0)
}

/// Straight-alpha RGBA icon for `tray-icon` (Windows/macOS).
#[cfg(all(feature = "tray", any(windows, target_os = "macos")))]
pub fn icon_rgba(size: u32) -> Vec<u8> {
    let mut data = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let a = coverage(size, x, y);
            let idx = ((y * size + x) * 4) as usize;
            data[idx] = 59;
            data[idx + 1] = 130;
            data[idx + 2] = 246;
            data[idx + 3] = (a * 255.0).round() as u8;
        }
    }
    data
}

/// ARGB32 network-byte-order icon for StatusNotifierItem (`ksni`).
#[cfg(all(feature = "tray", all(unix, not(target_os = "macos"))))]
pub fn icon_argb(size: u32) -> Vec<u8> {
    let mut data = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let a = coverage(size, x, y);
            let idx = ((y * size + x) * 4) as usize;
            data[idx] = (a * 255.0).round() as u8;
            data[idx + 1] = 59;
            data[idx + 2] = 130;
            data[idx + 3] = 246;
        }
    }
    data
}

#[cfg(all(test, feature = "tray"))]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("tring-tray-unit-{}-{name}", std::process::id()))
    }

    #[test]
    fn icon_has_visible_center_and_transparent_corner() {
        let size = ICON_SIZE as usize;
        let center = ((size / 2) * size + size / 2) * 4;
        #[cfg(any(windows, target_os = "macos"))]
        {
            let rgba = icon_rgba(ICON_SIZE);
            assert_eq!(rgba.len(), size * size * 4);
            assert!(rgba[center + 3] > 200);
            assert_eq!(rgba[3], 0);
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let argb = icon_argb(ICON_SIZE);
            assert_eq!(argb.len(), size * size * 4);
            assert!(argb[center] > 200);
            assert_eq!(argb[0], 0);
        }
    }

    #[test]
    fn menu_model_matches_settings_and_contains_actions() {
        let settings = Settings {
            overlay_enabled: false,
            dot_px: 16,
            gap_px: 8,
            margin_px: 24,
            done_hold_ms: 15_000,
            stale_after_secs: 1_800,
            debounce_ms: 3_000,
            start_at_login: true,
        };
        let nodes = menu_model(&settings);
        let text = format!("{nodes:?}");
        assert!(text.contains("overlay_enabled"));
        assert!(text.contains("dot_px:16"));
        assert!(text.contains("checked: true"));
        assert!(text.contains("start_at_login"));
        assert!(text.contains("Start at login"));
        assert!(text.contains("open_config"));
        assert!(text.contains("quit"));
        assert!(text.contains("Send test event"));
    }

    #[test]
    fn set_value_at_preserves_comments_and_updates_typed_values() {
        let path = temp_path("update.toml");
        let _ = fs::remove_file(&path);
        fs::write(
            &path,
            "# keep this comment\n[general]\ndebounce_ms = 1500\n\n[overlay]\n# dots\ndot_px = 12\n",
        )
        .unwrap();
        set_value_at(&path, "overlay", "dot_px", toml_edit::Value::from(16i64)).unwrap();
        set_value_at(
            &path,
            "general",
            "debounce_ms",
            toml_edit::Value::from(3000i64),
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("# keep this comment"));
        assert!(text.contains("# dots"));
        let value: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(value["overlay"]["dot_px"].as_integer(), Some(16));
        assert_eq!(value["general"]["debounce_ms"].as_integer(), Some(3000));
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn set_value_at_creates_config_when_missing() {
        let dir = temp_path("new");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        set_value_at(&path, "overlay", "enabled", toml_edit::Value::from(false)).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let value: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(value["overlay"]["enabled"].as_bool(), Some(false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_value_at_refuses_invalid_or_non_table_config_without_writing() {
        let dir = temp_path("invalid");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let bad = "this is not = [valid";
        fs::write(&path, bad).unwrap();
        let err =
            set_value_at(&path, "overlay", "enabled", toml_edit::Value::from(true)).unwrap_err();
        assert!(err.contains("not valid TOML"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);

        let scalar = "overlay = \"dots\"\n";
        fs::write(&path, scalar).unwrap();
        let err =
            set_value_at(&path, "overlay", "enabled", toml_edit::Value::from(true)).unwrap_err();
        assert!(err.contains("not a table"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), scalar);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_defaults_match_config_defaults() {
        let settings = Settings::default();
        assert!(settings.overlay_enabled);
        assert_eq!(settings.dot_px, DEFAULT_OVERLAY_DOT_PX);
        assert_eq!(settings.gap_px, DEFAULT_OVERLAY_GAP_PX);
        assert_eq!(settings.margin_px, DEFAULT_OVERLAY_MARGIN_PX);
        assert_eq!(settings.done_hold_ms, DEFAULT_OVERLAY_DONE_HOLD_MS);
        assert_eq!(settings.stale_after_secs, DEFAULT_STALE_SECS);
        assert_eq!(settings.debounce_ms, DEFAULT_DEBOUNCE_MS);
        assert!(!settings.start_at_login);
    }
}
