use serde::Deserialize;

use crate::paths;
use crate::update::{Channel, CheckPolicy};

pub const DEFAULT_STALE_SECS: u64 = 900;
pub const DEFAULT_DEBOUNCE_MS: u64 = 1500;
pub const DEFAULT_OVERLAY_DOT_PX: u32 = 12;
pub const DEFAULT_OVERLAY_GAP_PX: u32 = 6;
pub const DEFAULT_OVERLAY_MARGIN_PX: u32 = 16;
pub const DEFAULT_OVERLAY_DONE_HOLD_MS: u64 = 8000;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub general: General,
    #[serde(default)]
    pub overlay: OverlayConfig,
    #[serde(default)]
    pub update: UpdateConfig,
    #[serde(default)]
    pub rule: Vec<Rule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct UpdateConfig {
    /// `off` (default), `daily` or `weekly`: whether normal commands refresh the cached check.
    pub check: String,
    /// `stable` (default), `beta` or `alpha`.
    pub channel: String,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        UpdateConfig {
            check: "off".into(),
            channel: "stable".into(),
        }
    }
}

impl UpdateConfig {
    #[allow(dead_code)]
    pub fn check_policy(&self) -> CheckPolicy {
        CheckPolicy::parse(&self.check)
    }

    pub fn channel(&self) -> Channel {
        Channel::parse(&self.channel).unwrap_or(Channel::Stable)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    /// Auto-start the dot overlay from events and allow `tring overlay` to run.
    pub enabled: bool,
    /// Dot diameter in logical pixels at 96 DPI.
    pub dot_px: u32,
    /// Space between dots in logical pixels at 96 DPI.
    pub gap_px: u32,
    /// Margin from the bottom and right edges of the primary work area.
    pub margin_px: u32,
    /// How long a freshly finished session keeps its green dot.
    pub done_hold_ms: u64,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        OverlayConfig {
            enabled: true,
            dot_px: DEFAULT_OVERLAY_DOT_PX,
            gap_px: DEFAULT_OVERLAY_GAP_PX,
            margin_px: DEFAULT_OVERLAY_MARGIN_PX,
            done_hold_ms: DEFAULT_OVERLAY_DONE_HOLD_MS,
        }
    }
}

impl OverlayConfig {
    /// Keep hand-edited values within sane bounds without rejecting the whole config.
    pub fn sanitized(mut self) -> Self {
        self.dot_px = self.dot_px.clamp(4, 64);
        self.gap_px = self.gap_px.min(64);
        self.margin_px = self.margin_px.min(256);
        self.done_hold_ms = self.done_hold_ms.min(3_600_000);
        self
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct General {
    #[serde(default = "default_stale")]
    pub stale_after_secs: u64,
    /// Drop a repeated event for the same session + state within this window.
    #[serde(default = "default_debounce")]
    pub debounce_ms: u64,
}

fn default_stale() -> u64 {
    DEFAULT_STALE_SECS
}

fn default_debounce() -> u64 {
    DEFAULT_DEBOUNCE_MS
}

impl Default for General {
    fn default() -> Self {
        General {
            stale_after_secs: DEFAULT_STALE_SECS,
            debounce_ms: DEFAULT_DEBOUNCE_MS,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rule {
    /// State name (`working`, `waiting`, `done`, `error`) or `*` for every event.
    pub on: String,
    #[serde(rename = "do", default)]
    pub actions: Vec<String>,
}

impl Config {
    /// Load the config file. If it does not exist, return a usable built-in default that
    /// plays the bundled chime for the three terminal states.
    pub fn load() -> Result<Config, String> {
        let path = paths::config_file();
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let mut c = toml::from_str::<Config>(&text)
                    .map_err(|e| format!("invalid config at {}: {e}", path.display()))?;
                c.general.stale_after_secs = c.general.stale_after_secs.max(1);
                c.overlay = c.overlay.sanitized();
                for (i, rule) in c.rule.iter().enumerate() {
                    if !matches!(
                        rule.on.as_str(),
                        "working" | "waiting" | "done" | "error" | "*"
                    ) {
                        return Err(format!(
                            "invalid config at {}: rule {} has unknown `on = \"{}\"` (use working|waiting|done|error|*)",
                            path.display(),
                            i + 1,
                            rule.on
                        ));
                    }
                }
                Ok(c)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::builtin_default()),
            Err(e) => Err(format!("cannot read {}: {e}", path.display())),
        }
    }

    pub(crate) fn builtin_default() -> Config {
        let snd = |name: &str| {
            paths::sounds_dir()
                .join(name)
                .to_string_lossy()
                .into_owned()
        };
        Config {
            general: General::default(),
            overlay: OverlayConfig::default(),
            update: UpdateConfig::default(),
            rule: vec![
                Rule {
                    on: "done".into(),
                    actions: vec![format!("sound:{}", snd("done.wav"))],
                },
                Rule {
                    on: "error".into(),
                    actions: vec![format!("sound:{}", snd("error.wav"))],
                },
                Rule {
                    on: "waiting".into(),
                    actions: vec![format!("sound:{}", snd("waiting.wav"))],
                },
            ],
        }
    }

    pub fn actions_for(&self, state: &str) -> Vec<String> {
        let mut out = Vec::new();
        for r in &self.rule {
            if r.on == state || r.on == "*" {
                out.extend(r.actions.iter().cloned());
            }
        }
        out
    }
}

/// The default config written by `tring init --apply` uses absolute paths so it works
/// regardless of how the binary is launched (hooks run with a minimal PATH/cwd).
pub fn default_config_toml() -> String {
    let snd = |name: &str| {
        paths::sounds_dir()
            .join(name)
            .to_string_lossy()
            .replace('\\', "/")
    };
    format!(
        r#"# tring configuration. Docs: see README.md in the repository.
# Every rule matches an event state and runs a list of outputs.

[general]
# Sessions silent for longer than this are ignored when computing aggregate state.
stale_after_secs = 900
# Repeated identical events for one session inside this window are recorded but not re-run.
# Agents (and `watch` / plugins) can fire many "working" signals per second.
debounce_ms = 1500

[overlay]
# Always-on-top status dots near the bottom-right of the primary display.
# Native backends: Windows, macOS (AppKit) and Linux/BSD X11/XWayland.
# Requires a build with the `overlay` cargo feature (`--features overlay`).
enabled = true
dot_px = 12
gap_px = 6
margin_px = 16
done_hold_ms = 8000

[update]
# Check GitHub Releases for a newer version. "off" makes no network request unless you
# run `tring -v` or `tring update`. "daily"/"weekly" refresh the cache from normal
# interactive commands (status, doctor, init, test); hooks never check.
check = "off"
# stable = final releases only, beta = -beta.N/-rc.N, alpha = any prerelease.
channel = "stable"

[[rule]]
on = "done"
do = [
  "sound:{}",
  # "notify:Agent {{agent}} finished",
  # "ntfy:my-tring-topic",
  # "file:~/.local/state/tring/status.json",
]

[[rule]]
on = "error"
do = [
  "sound:{}",
]

[[rule]]
on = "waiting"
do = [
  "sound:{}",
  # "notify:Agent {{agent}} needs your input",
]

# Uncomment to mirror every state change to hardware / a URL / an SD card:
# [[rule]]
# on = "*"
# do = [
#   "serial:auto:STATE:{{state}}\n",
#   "webhook:http://192.168.1.50/state",
#   "exec:echo '{{agent}} -> {{state}}' >> ~/tring.log",
# ]
"#,
        snd("done.wav"),
        snd("error.wav"),
        snd("waiting.wav")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_config_is_lenient() {
        let cfg: Config = toml::from_str("").unwrap();
        assert_eq!(cfg.update.check_policy(), CheckPolicy::Off);
        assert_eq!(cfg.update.channel(), Channel::Stable);

        let cfg: Config =
            toml::from_str("[update]\ncheck = \"weekly\"\nchannel = \"beta\"\n").unwrap();
        assert_eq!(cfg.update.check_policy(), CheckPolicy::Weekly);
        assert_eq!(cfg.update.channel(), Channel::Beta);

        let cfg: Config =
            toml::from_str("[update]\ncheck = \"always\"\nchannel = \"nightly\"\n").unwrap();
        assert_eq!(cfg.update.check_policy(), CheckPolicy::Off);
        assert_eq!(cfg.update.channel(), Channel::Stable);
    }

    #[test]
    fn empty_config_uses_expected_defaults() {
        let cfg: Config = toml::from_str("").unwrap();
        assert!(cfg.rule.is_empty());
        assert_eq!(cfg.general.stale_after_secs, DEFAULT_STALE_SECS);
        assert_eq!(cfg.general.debounce_ms, DEFAULT_DEBOUNCE_MS);
        assert!(cfg.overlay.enabled);
        assert_eq!(cfg.overlay.dot_px, DEFAULT_OVERLAY_DOT_PX);
        assert_eq!(cfg.overlay.gap_px, DEFAULT_OVERLAY_GAP_PX);
        assert_eq!(cfg.overlay.margin_px, DEFAULT_OVERLAY_MARGIN_PX);
        assert_eq!(cfg.overlay.done_hold_ms, DEFAULT_OVERLAY_DONE_HOLD_MS);
        assert_eq!(cfg.update.check, "off");
        assert_eq!(cfg.update.channel, "stable");
    }

    #[test]
    fn overlay_sanitization_clamps_out_of_range_values() {
        let cfg = OverlayConfig {
            enabled: true,
            dot_px: 1,
            gap_px: 500,
            margin_px: 10_000,
            done_hold_ms: u64::MAX,
        }
        .sanitized();
        assert_eq!(cfg.dot_px, 4);
        assert_eq!(cfg.gap_px, 64);
        assert_eq!(cfg.margin_px, 256);
        assert_eq!(cfg.done_hold_ms, 3_600_000);

        let big = OverlayConfig {
            enabled: false,
            dot_px: 100,
            gap_px: 0,
            margin_px: 0,
            done_hold_ms: 0,
        }
        .sanitized();
        assert_eq!(big.dot_px, 64);
        assert_eq!(big.gap_px, 0);
        assert_eq!(big.margin_px, 0);
        assert_eq!(big.done_hold_ms, 0);
    }

    #[test]
    fn actions_for_combines_wildcard_and_matching_rules_in_order() {
        let cfg: Config = toml::from_str(
            r#"
[[rule]]
on = "done"
do = ["notify:done"]

[[rule]]
on = "*"
do = ["file:a", "file:b"]

[[rule]]
on = "done"
do = ["sound:done.wav"]
"#,
        )
        .unwrap();
        assert_eq!(
            cfg.actions_for("done"),
            vec![
                "notify:done".to_string(),
                "file:a".to_string(),
                "file:b".to_string(),
                "sound:done.wav".to_string()
            ]
        );
        assert_eq!(
            cfg.actions_for("working"),
            vec!["file:a".to_string(), "file:b".to_string()]
        );
    }

    #[test]
    fn default_config_text_is_valid_and_matches_defaults() {
        let cfg: Config = toml::from_str(&default_config_toml()).unwrap();
        assert_eq!(cfg.general.stale_after_secs, DEFAULT_STALE_SECS);
        assert_eq!(cfg.general.debounce_ms, DEFAULT_DEBOUNCE_MS);
        assert_eq!(cfg.overlay.dot_px, DEFAULT_OVERLAY_DOT_PX);
        assert_eq!(cfg.overlay.gap_px, DEFAULT_OVERLAY_GAP_PX);
        assert_eq!(cfg.overlay.margin_px, DEFAULT_OVERLAY_MARGIN_PX);
        assert_eq!(cfg.overlay.done_hold_ms, DEFAULT_OVERLAY_DONE_HOLD_MS);
        assert_eq!(cfg.update.check, "off");
        assert_eq!(cfg.update.channel, "stable");
        let states: Vec<&str> = cfg.rule.iter().map(|r| r.on.as_str()).collect();
        assert_eq!(states, vec!["done", "error", "waiting"]);
        for rule in &cfg.rule {
            assert_eq!(rule.actions.len(), 1, "{rule:?}");
            assert!(rule.actions[0].starts_with("sound:"), "{rule:?}");
        }
    }
}
