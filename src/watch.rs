//! `tring watch` — zero-config integration for agents with no hooks.
//!
//! Polls the process table at a low frequency and infers start/finish from the presence of
//! known agent executables. This never knows about individual turns, but it works with every
//! agent, including IDE agents and ones released after tring.

use std::collections::BTreeSet;
use std::time::Duration;

use crate::event::{Event, State};

/// Lowercased executable base names we look for, mapped to the agent label we report.
pub const KNOWN: &[(&str, &str)] = &[
    ("claude", "claude"),
    ("claude-code", "claude"),
    ("codex", "codex"),
    ("aider", "aider"),
    ("gemini", "gemini"),
    ("cursor", "cursor"),
    ("cursor-agent", "cursor"),
    ("windsurf", "windsurf"),
    ("opencode", "opencode"),
    ("cline", "cline"),
    ("crush", "crush"),
    ("goose", "goose"),
    ("amp", "amp"),
    ("qwen", "qwen"),
    ("droid", "droid"),
    ("copilot", "copilot"),
    ("pi", "pi"),
    ("pi-coding-agent", "pi"),
];

fn agent_for(process: &str) -> Option<&'static str> {
    let p = process.trim().to_ascii_lowercase();
    let p = p.trim_end_matches(".exe");
    KNOWN
        .iter()
        .find(|(name, _)| *name == p)
        .map(|(_, agent)| *agent)
}

/// Names of agent executables currently running (deduplicated).
pub fn scan() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for proc_name in process_names() {
        if let Some(agent) = agent_for(&proc_name) {
            out.insert(agent.to_string());
        }
    }
    out
}

#[cfg(windows)]
fn process_names() -> Vec<String> {
    let Ok(out) = std::process::Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if !line.starts_with('"') {
                return None;
            }
            line[1..].split('"').next().map(|s| s.to_string())
        })
        .collect()
}

#[cfg(not(windows))]
fn process_names() -> Vec<String> {
    let Ok(out) = std::process::Command::new("ps")
        .args(["-A", "-o", "comm="])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .map(|l| {
            l.trim()
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("")
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

/// Emit events for transitions between `prev` and `now`. Returns the new running set.
/// Kept pure so it can be unit-tested without a process table.
pub fn diff(prev: &BTreeSet<String>, now: &BTreeSet<String>) -> (Vec<Event>, Vec<Event>) {
    let mut started = Vec::new();
    let mut finished = Vec::new();
    for agent in now.difference(prev) {
        let mut ev = Event::new(agent.clone(), format!("watch-{agent}"), State::Working);
        ev.message = Some(format!("{agent} process detected"));
        started.push(ev);
    }
    for agent in prev.difference(now) {
        let mut ev = Event::new(agent.clone(), format!("watch-{agent}"), State::Done);
        ev.message = Some(format!("{agent} process exited"));
        finished.push(ev);
    }
    (started, finished)
}

/// Run the polling loop. `emit` is called for every transition; `interval_ms` is clamped to >= 250.
pub fn run<F: FnMut(Event)>(interval_ms: u64, once: bool, mut emit: F) {
    let wait = Duration::from_millis(interval_ms.max(250));
    let mut prev = scan();
    for agent in &prev {
        let mut ev = Event::new(agent.clone(), format!("watch-{agent}"), State::Working);
        ev.message = Some(format!("{agent} already running when watch started"));
        emit(ev);
    }
    if once {
        return;
    }
    loop {
        std::thread::sleep(wait);
        let now = scan();
        if now == prev {
            continue;
        }
        let (started, finished) = diff(&prev, &now);
        for ev in started.into_iter().chain(finished) {
            emit(ev);
        }
        prev = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_executables_to_agents() {
        assert_eq!(agent_for("claude.exe"), Some("claude"));
        assert_eq!(agent_for("C:\\x\\codex.EXE"), None); // scan() passes plain names; base-name split happens in process_names
        assert_eq!(agent_for("codex"), Some("codex"));
        assert_eq!(agent_for("  CODEX.EXE  "), Some("codex"));
        assert_eq!(agent_for("pi.exe"), Some("pi"));
        assert_eq!(agent_for("pi-coding-agent"), Some("pi"));
        assert_eq!(agent_for("copilot"), Some("copilot"));
        assert_eq!(agent_for("crush.exe"), Some("crush"));
        assert_eq!(agent_for("notepad.exe"), None);
        assert_eq!(agent_for(""), None);
    }

    #[test]
    fn known_agent_names_are_unique_and_nonempty() {
        let mut names = std::collections::BTreeSet::new();
        for (process, agent) in KNOWN {
            assert!(!process.is_empty());
            assert!(!agent.is_empty());
            assert_eq!(process.to_ascii_lowercase(), *process);
            assert!(names.insert(*process), "duplicate process {process}");
        }
        assert!(names.contains("claude"));
        assert!(names.contains("codex"));
        assert!(names.contains("pi"));
    }

    #[test]
    fn diff_reports_start_and_finish() {
        let before: BTreeSet<String> = ["aider".to_string()].into_iter().collect();
        let after: BTreeSet<String> = ["claude".to_string()].into_iter().collect();
        let (started, finished) = diff(&before, &after);
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].agent, "claude");
        assert_eq!(started[0].session, "watch-claude");
        assert_eq!(started[0].state, State::Working);
        assert_eq!(
            started[0].message.as_deref(),
            Some("claude process detected")
        );
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].agent, "aider");
        assert_eq!(finished[0].session, "watch-aider");
        assert_eq!(finished[0].state, State::Done);
        assert_eq!(finished[0].message.as_deref(), Some("aider process exited"));
        let (s2, f2) = diff(&before, &before);
        assert!(s2.is_empty() && f2.is_empty());
    }

    #[test]
    fn diff_handles_multiple_transitions_deterministically() {
        let before: BTreeSet<String> = ["claude", "codex", "pi"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let after: BTreeSet<String> = ["claude", "gemini", "pi"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let (started, finished) = diff(&before, &after);
        let started_agents: Vec<&str> = started.iter().map(|e| e.agent.as_str()).collect();
        let finished_agents: Vec<&str> = finished.iter().map(|e| e.agent.as_str()).collect();
        assert_eq!(started_agents, vec!["gemini"]);
        assert_eq!(finished_agents, vec!["codex"]);
    }
}
