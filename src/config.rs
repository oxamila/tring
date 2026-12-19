use serde::Deserialize;

use crate::paths;

pub const DEFAULT_STALE_SECS: u64 = 900;
pub const DEFAULT_DEBOUNCE_MS: u64 = 1500;

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub general: General,
    #[serde(default)]
    pub rule: Vec<Rule>,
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

    fn builtin_default() -> Config {
        let snd = |name: &str| {
            paths::sounds_dir()
                .join(name)
                .to_string_lossy()
                .into_owned()
        };
        Config {
            general: General::default(),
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
