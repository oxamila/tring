use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::paths;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Working,
    Waiting,
    Done,
    Error,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Working => "working",
            State::Waiting => "waiting",
            State::Done => "done",
            State::Error => "error",
        }
    }
    pub fn parse(s: &str) -> Option<State> {
        match s.trim().to_ascii_lowercase().as_str() {
            "working" | "busy" | "start" | "started" => Some(State::Working),
            "waiting" | "attention" | "needs_input" | "permission" => Some(State::Waiting),
            "done" | "finished" | "idle" | "stop" | "completed" => Some(State::Done),
            "error" | "failed" | "fail" => Some(State::Error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub agent: String,
    pub session: String,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// Seconds since the Unix epoch. Used for staleness and ordering.
    pub ts: u64,
    /// Milliseconds since the Unix epoch. Used for debounce windows; defaults to 0 for old files.
    #[serde(default)]
    pub ts_ms: u64,
}

impl Event {
    pub fn new(agent: String, session: String, state: State) -> Self {
        Event {
            agent,
            session,
            state,
            message: None,
            duration_ms: None,
            ts: now_secs(),
            ts_ms: now_millis() as u64,
        }
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect()
}

fn session_path(session: &str) -> PathBuf {
    paths::sessions_dir().join(format!("{}.json", sanitize(session)))
}

/// Write via a per-process temp file + rename so concurrent readers never see partial JSON.
/// Falls back to a direct write on filesystems where replace-by-rename is refused.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    if fs::write(&tmp, bytes).is_ok() && fs::rename(&tmp, path).is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&tmp);
    fs::write(path, bytes)
}

/// Persist this session's latest state. Best-effort: never block the agent on I/O errors.
pub fn record(ev: &Event) {
    let dir = paths::sessions_dir();
    let _ = fs::create_dir_all(&dir);
    let path = session_path(&ev.session);
    let Ok(body) = serde_json::to_string(ev) else {
        return;
    };
    let _ = write_atomic(&path, body.as_bytes());
}

/// State most recently recorded for a session and when (epoch ms). Used for debouncing.
pub fn last_state(session: &str) -> Option<(State, u64)> {
    let text = fs::read_to_string(session_path(session)).ok()?;
    let ev: Event = serde_json::from_str(&text).ok()?;
    Some((ev.state, ev.ts_ms))
}

/// Remove recorded session files so their state and overlay dots disappear.
/// Filters are ANDed; with no filters every session is cleared.
pub fn clear(agent: Option<&str>, session: Option<&str>) -> usize {
    let dir = paths::sessions_dir();
    if let Some(session) = session {
        let path = session_path(session);
        if let Some(agent) = agent {
            let Ok(text) = fs::read_to_string(&path) else {
                return 0;
            };
            let Ok(ev) = serde_json::from_str::<Event>(&text) else {
                return 0;
            };
            if ev.agent != agent {
                return 0;
            }
        }
        return usize::from(fs::remove_file(&path).is_ok());
    }
    let Ok(rd) = fs::read_dir(&dir) else {
        return 0;
    };
    let mut cleared = 0;
    for entry in rd.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Some(agent) = agent {
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let matches = serde_json::from_str::<Event>(&text)
                .map(|ev| ev.agent == agent)
                .unwrap_or(false);
            if !matches {
                continue;
            }
        }
        if fs::remove_file(&path).is_ok() {
            cleared += 1;
        }
    }
    cleared
}

/// Milliseconds since the Unix epoch (for sub-second windows such as debounce).
pub fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionView {
    #[serde(flatten)]
    pub event: Event,
    pub age_secs: u64,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Aggregate {
    pub state: &'static str,
    pub sessions: Vec<SessionView>,
}

/// Read every session file, drop stale entries from the view, and fold to one state.
pub fn aggregate(stale_after_secs: u64) -> Aggregate {
    let now = now_secs();
    let mut sessions: Vec<SessionView> = Vec::new();
    if let Ok(rd) = fs::read_dir(paths::sessions_dir()) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(ev) = serde_json::from_str::<Event>(&text) else {
                continue;
            };
            let age = now.saturating_sub(ev.ts);
            let stale = age > stale_after_secs;
            if !stale {
                sessions.push(SessionView {
                    event: ev,
                    age_secs: age,
                    stale,
                });
            }
        }
    }
    sessions.sort_by_key(|v| std::cmp::Reverse(v.event.ts));

    let has = |s: State| sessions.iter().any(|v| v.event.state == s);
    let state = if has(State::Waiting) {
        "waiting"
    } else if has(State::Working) {
        "working"
    } else if has(State::Error) {
        "error"
    } else if has(State::Done) {
        "done"
    } else {
        "idle"
    };
    Aggregate { state, sessions }
}

/// Append a line to a debug log when TRING_DEBUG is set. Used for `doctor`.
pub fn debug_log(line: &str) {
    if std::env::var_os("TRING_DEBUG").is_none() {
        return;
    }
    let dir = paths::state_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("tring.log"))
    {
        let _ = writeln!(f, "[{}] {}", now_secs(), line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_parse_accepts_aliases_and_is_case_insensitive() {
        let cases = [
            ("working", State::Working),
            (" BUSY ", State::Working),
            ("start", State::Working),
            ("waiting", State::Waiting),
            ("permission", State::Waiting),
            ("done", State::Done),
            ("completed", State::Done),
            ("error", State::Error),
            ("failed", State::Error),
        ];
        for (text, expected) in cases {
            assert_eq!(State::parse(text), Some(expected), "{text}");
            assert_eq!(expected.as_str(), {
                match expected {
                    State::Working => "working",
                    State::Waiting => "waiting",
                    State::Done => "done",
                    State::Error => "error",
                }
            });
        }
        assert_eq!(State::parse(""), None);
        assert_eq!(State::parse("unknown"), None);
    }

    #[test]
    fn old_event_json_without_millis_or_optional_fields_still_loads() {
        let old: Event =
            serde_json::from_str(r#"{"agent":"claude","session":"s1","state":"done","ts":123}"#)
                .unwrap();
        assert_eq!(old.agent, "claude");
        assert_eq!(old.state, State::Done);
        assert_eq!(old.ts, 123);
        assert_eq!(old.ts_ms, 0);
        assert!(old.message.is_none());
        assert!(old.duration_ms.is_none());

        let serialized = serde_json::to_string(&old).unwrap();
        assert!(!serialized.contains("message"));
        assert!(!serialized.contains("duration_ms"));
    }

    #[test]
    fn session_filename_sanitizer_removes_path_characters_and_caps_length() {
        let cleaned = sanitize("../a b\\c\u{00e9}");
        assert!(!cleaned.contains('/'));
        assert!(!cleaned.contains('\\'));
        assert!(!cleaned.contains(' '));
        assert!(cleaned.is_ascii());
        assert_eq!(sanitize(&"x".repeat(200)).len(), 80);
        assert_eq!(sanitize("ok-name_1.2"), "ok-name_1.2");
    }

    #[test]
    fn write_atomic_replaces_existing_content() {
        let dir = std::env::temp_dir().join(format!(
            "tring-event-unit-{}-{}",
            std::process::id(),
            now_millis()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("status.json");
        write_atomic(&path, b"first").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "first");
        write_atomic(&path, b"second").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "second");
        let _ = fs::remove_dir_all(&dir);
    }
}
