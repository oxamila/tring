//! End-to-end tests: run the real binary against isolated config/state dirs.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn sandbox(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tring-test-{}-{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("config")).unwrap();
    dir
}

fn tring(dir: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tring"));
    c.env("TRING_CONFIG_DIR", dir.join("config"));
    c.env("TRING_STATE_DIR", dir.join("state"));
    // Keep integration tests from spawning the desktop overlay on Windows.
    c.env("TRING_NO_OVERLAY", "1");
    c
}

fn write_config(dir: &Path, body: &str) {
    fs::write(dir.join("config").join("config.toml"), body).unwrap();
}

fn fwd(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn stdout_of(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn dry_run_plans_without_executing() {
    let d = sandbox("dry");
    let status = d.join("status.json");
    write_config(
        &d,
        &format!(
            "[[rule]]\non = \"done\"\ndo = [\"file:{}\", \"exec:echo {{agent}}={{state}}\"]\n",
            fwd(&status)
        ),
    );
    let out = tring(&d)
        .args(["event", "done", "--agent", "claude", "--dry-run"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let so = stdout_of(&out);
    assert!(so.contains("would write status file"), "{so}");
    assert!(so.contains("would exec: echo claude=done"), "{so}");
    assert!(!status.exists(), "dry-run must not write files");
}

#[test]
fn debounce_skips_repeated_state_but_not_new_state() {
    let d = sandbox("debounce");
    let status = d.join("status.json");
    write_config(
        &d,
        &format!(
            "[general]\ndebounce_ms = 60000\n\n[[rule]]\non = \"*\"\ndo = [\"file:{}\"]\n",
            fwd(&status)
        ),
    );
    // First done: fires.
    let out = tring(&d)
        .args(["event", "done", "--agent", "a", "--session", "s"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(status.exists(), "first event should run the rule");
    fs::remove_file(&status).unwrap();
    // Second done within the window: recorded, but rules are not re-run.
    let out = tring(&d)
        .args(["event", "done", "--agent", "a", "--session", "s"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        !status.exists(),
        "repeat inside debounce_ms must be suppressed"
    );
    // A different state always fires.
    let out = tring(&d)
        .args(["event", "error", "--agent", "a", "--session", "s"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(status.exists(), "state change must fire");
    // A different session is independent.
    fs::remove_file(&status).unwrap();
    let out = tring(&d)
        .args(["event", "error", "--agent", "a", "--session", "other"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        status.exists(),
        "other sessions are not debounced by this one"
    );
    // The same session id under a different agent is a separate session.
    fs::remove_file(&status).unwrap();
    let out = tring(&d)
        .args(["event", "error", "--agent", "b", "--session", "s"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        status.exists(),
        "different agents with the same session id must not share debounce state"
    );
}

#[test]
fn from_stdin_reads_session_id() {
    let d = sandbox("stdin");
    write_config(&d, "[general]\n");
    let mut child = tring(&d)
        .args(["event", "done", "--agent", "claude", "--from-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(br#"{"session_id":"abc123","hook_event_name":"Stop"}"#)
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["sessions"][0]["session"], "abc123");
    assert_eq!(v["state"], "done");

    // Other agents use camelCase sessionId or conversation_id in hook payloads.
    for (payload, expected) in [
        (r#"{"conversation_id":"conv-1"}"#, "conv-1"),
        (r#"{"sessionId":"sess-2"}"#, "sess-2"),
        (r#"{"taskId":"task-3"}"#, "task-3"),
    ] {
        let mut child = tring(&d)
            .args(["event", "done", "--agent", "x", "--from-stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(payload.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let st = tring(&d).args(["status", "--json"]).output().unwrap();
        let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
        assert!(
            v["sessions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["session"] == expected),
            "missing session {expected}: {v}"
        );
    }
}

fn home_tring(dir: &Path) -> Command {
    let home = dir.join("home");
    let mut c = tring(dir);
    c.env("HOME", &home);
    c.env("USERPROFILE", &home);
    c
}

fn assert_nested_hooks(path: &Path, agent: &str, expected: &[(&str, &str)]) {
    let root: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    for (event, state) in expected {
        let needle = format!("event {state} --agent {agent} --from-stdin");
        let list = root["hooks"][*event].as_array().unwrap();
        let found = list.iter().any(|group| {
            group["hooks"].as_array().is_some_and(|hooks| {
                hooks.iter().any(|h| {
                    h["type"] == "command"
                        && h["command"].as_str().is_some_and(|c| c.contains(&needle))
                })
            })
        });
        assert!(
            found,
            "missing {event} -> {state} in {}: {root}",
            path.display()
        );
    }
}

fn assert_flat_hooks(path: &Path, agent: &str, expected: &[(&str, &str)], with_type: bool) {
    let root: serde_json::Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    for (event, state) in expected {
        let needle = format!("event {state} --agent {agent} --from-stdin");
        let list = root["hooks"][*event].as_array().unwrap();
        let found = list.iter().any(|h| {
            (!with_type || h["type"] == "command")
                && h["command"].as_str().is_some_and(|c| c.contains(&needle))
        });
        assert!(
            found,
            "missing {event} -> {state} in {}: {root}",
            path.display()
        );
    }
}

#[test]
fn aggregate_prefers_waiting_over_done() {
    let d = sandbox("agg");
    write_config(&d, "[general]\n");
    tring(&d)
        .args(["event", "done", "--agent", "claude", "--session", "a"])
        .output()
        .unwrap();
    tring(&d)
        .args(["event", "waiting", "--agent", "codex", "--session", "b"])
        .output()
        .unwrap();
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["state"], "waiting");
    // Once codex reports done, aggregate falls back to done (claude is also done).
    tring(&d)
        .args(["event", "done", "--agent", "codex", "--session", "b"])
        .output()
        .unwrap();
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["state"], "done");
}

#[test]
fn wrapper_propagates_exit_code_and_reports_state() {
    let d = sandbox("wrap");
    write_config(&d, "[general]\n");
    #[cfg(windows)]
    let out = tring(&d)
        .args(["run", "--agent", "t", "--", "cmd", "/C", "exit", "3"])
        .output()
        .unwrap();
    #[cfg(unix)]
    let out = tring(&d)
        .args(["run", "--agent", "t", "--", "sh", "-c", "exit 3"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(3),
        "wrapper must propagate the child's exit code"
    );
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["state"], "error");
    let s = &v["sessions"][0];
    let sess = s["session"].as_str().unwrap();
    assert!(sess.starts_with("t-run-"), "{sess}");
    assert!(
        sess["t-run-".len()..].chars().all(|c| c.is_ascii_digit()),
        "{sess}"
    );
    assert_eq!(s["message"], "exited with 3");
    assert!(s["duration_ms"].as_u64().is_some());
}

#[test]
fn invalid_state_is_rejected() {
    let d = sandbox("bad");
    let out = tring(&d).args(["event", "nope"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown state"));
}

#[test]
fn osc_output_dry_run_works_without_terminal() {
    let d = sandbox("osc");
    write_config(
        &d,
        "[[rule]]\non = \"waiting\"\ndo = [\"osc:progress\", \"osc:notify\"]\n",
    );
    let out = tring(&d)
        .args(["event", "waiting", "--agent", "x", "--dry-run"])
        .output()
        .unwrap();
    let so = stdout_of(&out);
    assert!(so.contains("OSC sequence"), "{so}");
}

#[test]
fn invalid_rule_is_reported_and_hook_still_exits_zero() {
    let d = sandbox("badrule");
    write_config(&d, "[[rule]]\non = \"finish\"\ndo = []\n");
    let out = tring(&d)
        .args(["event", "done", "--agent", "a"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("unknown `on = \"finish\"`"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let doctor = tring(&d).args(["doctor"]).output().unwrap();
    assert_eq!(doctor.status.code(), Some(1));
}

#[test]
fn clear_removes_matching_session_state() {
    let d = sandbox("clear");
    write_config(&d, "[general]\n");
    for (agent, session, state) in [
        ("claude", "s1", "working"),
        ("claude", "s2", "waiting"),
        ("codex", "s3", "working"),
    ] {
        let out = tring(&d)
            .args(["event", state, "--agent", agent, "--session", session])
            .output()
            .unwrap();
        assert!(out.status.success());
    }
    let out = tring(&d)
        .args(["clear", "--session", "s1"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        stdout_of(&out).contains("cleared 1 session"),
        "{}",
        stdout_of(&out)
    );

    let out = tring(&d)
        .args(["clear", "--agent", "claude"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        stdout_of(&out).contains("cleared 1 session"),
        "{}",
        stdout_of(&out)
    );

    let out = tring(&d).args(["clear"]).output().unwrap();
    assert!(out.status.success());
    assert!(
        stdout_of(&out).contains("cleared 1 session"),
        "{}",
        stdout_of(&out)
    );

    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["state"], "idle");
    assert!(v["sessions"].as_array().unwrap().is_empty());
}

#[test]
fn session_state_is_keyed_by_agent_and_raw_session_id() {
    let d = sandbox("session-key");
    write_config(&d, "[general]\n");
    for (agent, session, state) in [
        ("claude", "shared", "working"),
        ("codex", "shared", "waiting"),
        ("claude", "a/b", "done"),
        ("claude", "a_b", "error"),
    ] {
        let out = tring(&d)
            .args(["event", state, "--agent", agent, "--session", session])
            .output()
            .unwrap();
        assert!(out.status.success());
    }
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["sessions"].as_array().unwrap().len(), 4, "{v}");

    let out = tring(&d)
        .args(["clear", "--agent", "claude", "--session", "shared"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        stdout_of(&out).contains("cleared 1 session"),
        "{}",
        stdout_of(&out)
    );
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["sessions"].as_array().unwrap().len(), 3, "{v}");

    let out = tring(&d)
        .args(["clear", "--session", "shared"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["sessions"].as_array().unwrap().len(), 2, "{v}");
}

#[test]
fn clear_from_stdin_only_removes_that_session() {
    let d = sandbox("clear-stdin");
    write_config(&d, "[general]\n");
    for session in ["keep", "drop"] {
        let out = tring(&d)
            .args([
                "event",
                "working",
                "--agent",
                "claude",
                "--session",
                session,
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
    }
    // Hook input without a session_id must not clear everything.
    let mut child = tring(&d)
        .args(["clear", "--from-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"{}").unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    assert_eq!(v["sessions"].as_array().unwrap().len(), 2);

    let mut child = tring(&d)
        .args(["clear", "--from-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(br#"{"session_id":"drop","hook_event_name":"SessionEnd"}"#)
        .unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
    let st = tring(&d).args(["status", "--json"]).output().unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout_of(&st)).unwrap();
    let sessions = v["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0]["session"], "keep");
}

#[test]
fn claude_apply_wires_failure_interrupt_and_session_end_hooks() {
    let d = sandbox("claude-hooks");
    let home = d.join("home");
    fs::create_dir_all(&home).unwrap();
    let out = tring(&d)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .args(["init", "claude", "--apply"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let settings = home.join(".claude").join("settings.json");
    let cfg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    let hooks = cfg["hooks"].as_object().unwrap();
    for event in [
        "UserPromptSubmit",
        "Notification",
        "Stop",
        "StopFailure",
        "Interrupt",
        "SessionEnd",
    ] {
        assert!(hooks.contains_key(event), "missing {event} hook");
    }
    let command = |event: &str| -> String {
        hooks[event][0]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert!(command("StopFailure").contains("event error --agent claude --from-stdin"));
    assert!(command("Interrupt").contains("event done --agent claude --from-stdin"));
    assert!(command("SessionEnd").contains("clear --from-stdin"));
}

#[test]
fn run_dry_run_does_not_execute_the_command() {
    let d = sandbox("run-dry");
    write_config(&d, "[general]\n");
    let marker = d.join("ran.txt");
    #[cfg(windows)]
    let out = tring(&d)
        .args([
            "run",
            "--agent",
            "t",
            "--dry-run",
            "--",
            "cmd",
            "/C",
            &format!("echo ran>\"{}\"", marker.display()),
        ])
        .output()
        .unwrap();
    #[cfg(unix)]
    let out = tring(&d)
        .args([
            "run",
            "--agent",
            "t",
            "--dry-run",
            "--",
            "sh",
            "-c",
            &format!("echo ran > '{}'", marker.display()),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !marker.exists(),
        "run --dry-run must not execute the wrapped command"
    );
    assert!(stdout_of(&out).contains("would run:"));
}

#[test]
fn terminal_output_sanitizes_event_fields() {
    let d = sandbox("terminal");
    write_config(&d, "[general]\n");
    let out = tring(&d)
        .args([
            "event",
            "done",
            "--agent",
            "evil\x1b[31m",
            "--session",
            "s\t1",
            "--message",
            "bad\x1b]0;title\x07message",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let st = tring(&d).args(["status"]).output().unwrap();
    let so = stdout_of(&st);
    assert!(!so.contains('\x1b'), "{so:?}");
    assert!(!so.contains('\x07'), "{so:?}");
}

#[test]
fn doctor_reports_overlay_config() {
    let d = sandbox("overlay-doctor");
    write_config(
        &d,
        "[overlay]\nenabled = false\ndot_px = 18\ngap_px = 4\nmargin_px = 20\ndone_hold_ms = 500\n",
    );
    let out = tring(&d).args(["doctor"]).output().unwrap();
    assert!(out.status.success());
    let so = stdout_of(&out);
    assert!(
        so.contains(
            "overlay:   enabled=false dot_px=18 gap_px=4 margin_px=20 done_hold_ms=500 backend="
        ),
        "{so}"
    );
    assert!(
        so.contains(&format!("overlay={}", cfg!(feature = "overlay"))),
        "{so}"
    );
    assert!(
        so.contains(&format!("tray={}", cfg!(feature = "tray"))),
        "{so}"
    );
    assert!(so.contains("tray:      backend="), "{so}");
    assert!(so.contains("start_at_login="), "{so}");
    #[cfg(not(feature = "tray"))]
    assert!(so.contains("tray:      backend=not built"), "{so}");
    #[cfg(not(feature = "overlay"))]
    assert!(so.contains("backend=not built"), "{so}");
    #[cfg(all(feature = "overlay", windows))]
    assert!(so.contains("backend=windows native"), "{so}");
    #[cfg(all(feature = "overlay", target_os = "macos"))]
    assert!(so.contains("backend=macOS native (AppKit)"), "{so}");
    #[cfg(all(feature = "overlay", all(unix, not(target_os = "macos"))))]
    assert!(so.contains("backend=X11/XWayland native"), "{so}");
}

#[test]
fn overlay_command_without_usable_backend_is_explained() {
    let d = sandbox("overlay-cmd");
    write_config(&d, "[overlay]\nenabled = false\n");
    let out = tring(&d).args(["overlay"]).output().unwrap();
    #[cfg(all(feature = "overlay", any(windows, unix)))]
    {
        assert!(out.status.success());
        assert!(stdout_of(&out).contains("disabled"), "{}", stdout_of(&out));
    }
    #[cfg(not(all(feature = "overlay", any(windows, unix))))]
    {
        assert_eq!(out.status.code(), Some(1));
        let err = String::from_utf8_lossy(&out.stderr);
        if cfg!(feature = "overlay") {
            assert!(err.contains("no native backend"), "{err}");
        } else {
            assert!(err.contains("cargo feature"), "{err}");
        }
    }
}

#[test]
fn opencode_apply_installs_plugin_and_registers_it() {
    let d = sandbox("oc");
    let xdg = d.join("xdg");
    fs::create_dir_all(xdg.join("opencode")).unwrap();
    fs::write(
        xdg.join("opencode").join("opencode.jsonc"),
        "{\n  \"$schema\": \"https://opencode.ai/config.json\",\n  \"model\": \"keep-me\"\n}\n",
    )
    .unwrap();
    let out = tring(&d)
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["init", "opencode", "--apply"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let plugin = xdg
        .join("opencode")
        .join("plugins")
        .join("tring")
        .join("index.ts");
    let src = fs::read_to_string(&plugin).unwrap();
    assert!(src.contains("\"id\": \"tring\"") || src.contains("id: \"tring\""));
    assert!(!src.contains("__TRING__"));
    for needle in [
        "session.step.started",
        "session.execution.started",
        "session.execution.succeeded",
        "session.execution.failed",
        "session.execution.interrupted",
        "session.idle",
        "permission.asked",
        "form.created",
        "e.data?.sessionID",
    ] {
        assert!(src.contains(needle), "plugin missing {needle}:\n{src}");
    }
    let cfg: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(xdg.join("opencode").join("opencode.jsonc")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        cfg["model"], "keep-me",
        "unrelated config must be preserved"
    );
    let plugins = cfg["plugins"].as_array().unwrap();
    assert!(plugins
        .iter()
        .any(|p| p.as_str().unwrap_or("").ends_with("plugins/tring")));
    // Idempotent: running twice must not duplicate the entry.
    let out = tring(&d)
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["init", "opencode", "--apply"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let cfg: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(xdg.join("opencode").join("opencode.jsonc")).unwrap(),
    )
    .unwrap();
    assert_eq!(cfg["plugins"].as_array().unwrap().len(), 1);
    assert!(xdg.join("opencode").join("opencode.jsonc.bak").exists());
}

#[test]
fn codex_apply_installs_hooks() {
    let d = sandbox("codex");
    let codex_home = d.join("codex-home");
    let out = tring(&d)
        .env("CODEX_HOME", &codex_home)
        .args(["init", "codex", "--apply"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let path = codex_home.join("hooks.json");
    let expected = [
        ("UserPromptSubmit", "working"),
        ("PermissionRequest", "waiting"),
        ("PreToolUse", "working"),
        ("Stop", "done"),
        ("Interrupt", "done"),
    ];
    assert_nested_hooks(&path, "codex", &expected);
    // Idempotent and backed up on the second run.
    let out = tring(&d)
        .env("CODEX_HOME", &codex_home)
        .args(["init", "codex", "--apply"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(codex_home.join("hooks.json.bak").exists());
    let root: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    for (event, _) in expected {
        assert_eq!(
            root["hooks"][event].as_array().unwrap().len(),
            1,
            "duplicate hook for {event}"
        );
    }
}

#[test]
fn gemini_qwen_droid_apply_install_hooks() {
    let d = sandbox("nested-agents");
    let home = d.join("home");
    fs::create_dir_all(home.join(".gemini")).unwrap();
    fs::write(
        home.join(".gemini").join("settings.json"),
        "{\n  \"theme\": \"keep-me\",\n  \"hooks\": {\n    \"Notification\": [\n      {\"hooks\": [{\"type\": \"command\", \"command\": \"echo keep\"}]}\n    ]\n  }\n}\n",
    )
    .unwrap();

    for (target, path, agent, expected) in [
        (
            "gemini",
            home.join(".gemini").join("settings.json"),
            "gemini",
            vec![
                ("BeforeAgent", "working"),
                ("Notification", "waiting"),
                ("BeforeTool", "working"),
                ("AfterAgent", "done"),
            ],
        ),
        (
            "qwen",
            home.join(".qwen").join("settings.json"),
            "qwen",
            vec![
                ("UserPromptSubmit", "working"),
                ("PermissionRequest", "waiting"),
                ("PreToolUse", "working"),
                ("Stop", "done"),
                ("StopFailure", "error"),
            ],
        ),
        (
            "droid",
            home.join(".factory").join("hooks.json"),
            "droid",
            vec![
                ("UserPromptSubmit", "working"),
                ("Notification", "waiting"),
                ("PreToolUse", "working"),
                ("Stop", "done"),
            ],
        ),
    ] {
        let out = home_tring(&d)
            .args(["init", target, "--apply"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{target}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_nested_hooks(&path, agent, &expected);
    }
    let gemini: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(home.join(".gemini").join("settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(gemini["theme"], "keep-me");
    assert_eq!(
        gemini["hooks"]["Notification"].as_array().unwrap().len(),
        2,
        "existing hook must be preserved"
    );
}

#[test]
fn cursor_copilot_apply_install_flat_hooks() {
    let d = sandbox("flat-agents");
    let home = d.join("home");
    let out = home_tring(&d)
        .args(["init", "cursor", "--apply"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let cursor_out = stdout_of(&out);
    assert!(cursor_out.contains("created "), "{cursor_out}");
    assert!(!cursor_out.contains("backup:"), "{cursor_out}");
    let cursor_path = home.join(".cursor").join("hooks.json");
    assert!(!home.join(".cursor").join("hooks.json.bak").exists());
    assert_flat_hooks(
        &cursor_path,
        "cursor",
        &[("beforeSubmitPrompt", "working"), ("stop", "done")],
        false,
    );
    let cursor: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&cursor_path).unwrap()).unwrap();
    assert_eq!(cursor["version"], 1);

    let copilot_home = d.join("copilot-home");
    let out = tring(&d)
        .env("COPILOT_HOME", &copilot_home)
        .args(["init", "copilot", "--apply"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let copilot_path = copilot_home.join("hooks").join("tring.json");
    assert_flat_hooks(
        &copilot_path,
        "copilot",
        &[("userPromptSubmitted", "working"), ("agentStop", "done")],
        true,
    );
    let copilot: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&copilot_path).unwrap()).unwrap();
    assert_eq!(copilot["version"], 1);
}

#[test]
fn crush_apply_installs_hook_block() {
    let d = sandbox("crush");
    let cfg = d.join("crush-config");
    let out = tring(&d)
        .env("CRUSH_GLOBAL_CONFIG", &cfg)
        .args(["init", "crush", "--apply"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let path = cfg.join("crushrc");
    let text = fs::read_to_string(&path).unwrap();
    for needle in [
        "hook add TurnStart",
        "hook add PermissionRequest",
        "hook add TurnEnd",
        "hook add StopFailure",
        "--agent crush --from-stdin",
    ] {
        assert!(text.contains(needle), "crushrc missing {needle}:\n{text}");
    }
    // Idempotent: rerun replaces the managed block and writes a backup.
    let out = tring(&d)
        .env("CRUSH_GLOBAL_CONFIG", &cfg)
        .args(["init", "crush", "--apply"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let again = fs::read_to_string(&path).unwrap();
    assert_eq!(again, text);
    assert!(cfg.join("crushrc.bak").exists());
    assert_eq!(again.matches("# >>> tring hooks >>>").count(), 1);
}

#[test]
fn oc_plugin_source_is_valid_typescript_syntax() {
    // Best-effort syntax check when bun is available (skipped otherwise).
    let d = sandbox("ts");
    let xdg = d.join("xdg");
    fs::create_dir_all(xdg.join("opencode")).unwrap();
    let out = tring(&d)
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["init", "opencode", "--apply"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let plugin = xdg
        .join("opencode")
        .join("plugins")
        .join("tring")
        .join("index.ts");
    if let Ok(bun) = which_bun() {
        // `bun build --no-bundle` parses/transpiles the file and fails on syntax errors.
        let built = Command::new(bun)
            .args(["build", "--no-bundle", "--outdir"])
            .arg(d.join("out"))
            .arg(&plugin)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "plugin has TypeScript syntax errors:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }
}

#[test]
fn pi_apply_installs_extension() {
    let d = sandbox("pi");
    let agent_dir = d.join("pi-agent");
    let snippet = tring(&d).args(["init", "pi"]).output().unwrap();
    assert!(snippet.status.success());
    assert!(
        stdout_of(&snippet).contains("Pi coding agent"),
        "{}",
        stdout_of(&snippet)
    );

    let out = tring(&d)
        .env("PI_CODING_AGENT_DIR", &agent_dir)
        .args(["init", "pi", "--apply"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let ext = agent_dir.join("extensions").join("tring").join("index.ts");
    let src = fs::read_to_string(&ext).unwrap();
    assert!(!src.contains("__TRING__"));
    for needle in [
        "agent_start",
        "agent_settled",
        "ui_prompt_start",
        "ui_prompt_end",
        "session_shutdown",
        "\"event\", state, \"--agent\", \"pi\"",
        "getSessionId",
        "isIdle",
    ] {
        assert!(src.contains(needle), "extension missing {needle}:\n{src}");
    }
    // Re-running is idempotent.
    let out = tring(&d)
        .env("PI_CODING_AGENT_DIR", &agent_dir)
        .args(["init", "pi", "--apply"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(fs::read_to_string(&ext).unwrap(), src);
    if let Ok(bun) = which_bun() {
        let built = Command::new(bun)
            .args(["build", "--no-bundle", "--outdir"])
            .arg(d.join("out"))
            .arg(&ext)
            .output()
            .unwrap();
        assert!(
            built.status.success(),
            "extension has TypeScript syntax errors:\n{}",
            String::from_utf8_lossy(&built.stderr)
        );
    }
}

fn mock_http(status: u16, body: &str) -> (String, std::thread::JoinHandle<()>) {
    use std::io::Read;
    use std::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = body.to_string();
    let handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let reason = match status {
                200 => "OK",
                403 => "Forbidden",
                404 => "Not Found",
                _ => "Error",
            };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://{addr}/releases"), handle)
}

const MOCK_RELEASES: &str = r#"[
  {"tag_name":"v0.1.0","html_url":"https://example.invalid/releases/v0.1.0","prerelease":false,"draft":false},
  {"tag_name":"v0.3.0","html_url":"https://example.invalid/releases/v0.3.0","prerelease":false,"draft":false},
  {"tag_name":"v0.4.0-beta.1","html_url":"https://example.invalid/releases/v0.4.0-beta.1","prerelease":true,"draft":false},
  {"tag_name":"v0.5.0-alpha.1","html_url":"https://example.invalid/releases/v0.5.0-alpha.1","prerelease":true,"draft":false},
  {"tag_name":"v9.9.9","html_url":"https://example.invalid/releases/v9.9.9","prerelease":false,"draft":true}
]"#;

#[test]
fn version_flags_keep_one_line_and_detailed_version() {
    let d = sandbox("version");
    let short = format!("tring {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["--version", "-V"] {
        let out = tring(&d).arg(flag).output().unwrap();
        assert!(out.status.success());
        assert_eq!(stdout_of(&out), short, "{flag}");
    }

    let out = if cfg!(feature = "update") {
        let (url, server) = mock_http(200, MOCK_RELEASES);
        let out = tring(&d)
            .env("TRING_UPDATE_API", url)
            .env("TRING_INSTALL_METHOD", "cargo")
            .arg("-v")
            .output()
            .unwrap();
        server.join().unwrap();
        out
    } else {
        tring(&d)
            .env("TRING_INSTALL_METHOD", "cargo")
            .arg("-v")
            .output()
            .unwrap()
    };
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.starts_with(&format!("tring {} (", env!("CARGO_PKG_VERSION"))));
    assert!(text.contains("install: cargo"), "{text}");
    if cfg!(feature = "update") {
        assert!(text.contains("update:  0.3.0 available (stable)"), "{text}");
    } else {
        assert!(text.contains("unavailable in this build"), "{text}");
    }

    let out = if cfg!(feature = "update") {
        let (url, server) = mock_http(200, MOCK_RELEASES);
        let out = tring(&d)
            .env("TRING_UPDATE_API", url)
            .env("TRING_INSTALL_METHOD", "npm")
            .args(["version"])
            .output()
            .unwrap();
        server.join().unwrap();
        out
    } else {
        tring(&d)
            .env("TRING_INSTALL_METHOD", "npm")
            .args(["version"])
            .output()
            .unwrap()
    };
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("install: npm"), "{text}");
}

#[test]
fn update_without_feature_is_explicit() {
    if cfg!(feature = "update") {
        return;
    }
    let d = sandbox("update-off");
    let out = tring(&d)
        .env("TRING_INSTALL_METHOD", "cargo")
        .args(["update", "--check"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("unavailable in this build"), "{text}");
    assert!(text.contains("--features update"), "{text}");
}

#[cfg(feature = "update")]
#[test]
fn update_selects_channels_and_prints_manual_command() {
    let d = sandbox("update-on");

    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .env("TRING_INSTALL_METHOD", "cargo")
        .args(["update", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("\"target\": \"0.3.0\""), "{text}");
    assert!(text.contains("\"channel\": \"stable\""), "{text}");
    assert!(text.contains("cargo install --git"), "{text}");
    assert!(!text.contains("9.9.9"), "draft release leaked: {text}");
    server.join().unwrap();

    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .args(["update", "beta", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(stdout_of(&out).contains("\"target\": \"0.4.0-beta.1\""));
    server.join().unwrap();

    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .args(["update", "alpha", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(stdout_of(&out).contains("\"target\": \"0.5.0-alpha.1\""));
    server.join().unwrap();

    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .args(["update", "--version", "0.4.0-beta.1", "--check"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("target:  0.4.0-beta.1"), "{text}");
    assert!(!text.contains("run:"), "{text}");
    server.join().unwrap();

    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .env("TRING_INSTALL_METHOD", "npm")
        .args(["update"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(stdout_of(&out).contains("npm i -g @oxamila/tring@0.3.0"));
    server.join().unwrap();
}

#[cfg(feature = "update")]
#[test]
fn cached_update_notice_shows_only_on_interactive_commands() {
    let d = sandbox("update-notice");
    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .args(["update", "--check", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    server.join().unwrap();
    assert!(d.join("state").join("update.json").exists());

    let status = tring(&d).args(["status"]).output().unwrap();
    assert!(status.status.success());
    let err = String::from_utf8_lossy(&status.stderr);
    assert!(
        err.contains("update 0.3.0 available (stable)"),
        "missing notice: {err}"
    );

    let doctor = tring(&d).args(["doctor"]).output().unwrap();
    assert!(String::from_utf8_lossy(&doctor.stderr).contains("update 0.3.0 available"));

    // Hooks and wrapper-style commands stay silent even with a cached update.
    let event = tring(&d)
        .args(["event", "working", "--dry-run"])
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&event.stderr).contains("update"));
}

#[cfg(feature = "update")]
#[test]
fn update_network_errors_are_reported_without_panicking() {
    let d = sandbox("update-errors");
    let (url, server) = mock_http(403, r#"{"message":"API rate limit exceeded"}"#);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .args(["update"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("update check failed"), "{err}");
    assert!(err.contains("rate limit"), "{err}");
    server.join().unwrap();

    let (url, server) = mock_http(403, r#"{"message":"API rate limit exceeded"}"#);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .arg("-v")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("install:"), "{text}");
    assert!(text.contains("check failed"), "{text}");
    assert!(!text.contains("panicked"), "{text}");
    server.join().unwrap();
}

#[test]
fn help_lists_all_commands_and_flags() {
    let d = sandbox("help");
    let out = tring(&d).arg("--help").output().unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    for expected in [
        "-v",
        "-V",
        "--version",
        "event",
        "run",
        "watch",
        "status",
        "clear",
        "test",
        "init",
        "doctor",
        "sounds",
        "overlay",
        "tray",
        "version",
        "update",
        "uninstall",
    ] {
        assert!(text.contains(expected), "help missing {expected}:\n{text}");
    }
    let bare = tring(&d).output().unwrap();
    assert_eq!(bare.status.code(), Some(2));
    assert!(stdout_of(&bare).contains("Usage:"));
}

#[test]
fn init_snippets_cover_agents_and_report_unknown_targets() {
    let d = sandbox("snippets");
    let claude = tring(&d).args(["init", "claude"]).output().unwrap();
    assert!(claude.status.success());
    assert!(stdout_of(&claude).contains("Claude Code"));
    let cursor = tring(&d).args(["init", "cursor"]).output().unwrap();
    assert!(cursor.status.success());
    assert!(stdout_of(&cursor).contains("Cursor"));
    let unknown = tring(&d)
        .args(["init", "not-a-real-agent"])
        .output()
        .unwrap();
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("Unknown target"));
    let list = tring(&d).args(["init"]).output().unwrap();
    assert!(list.status.success());
    assert!(stdout_of(&list).contains("tring init"));
}

#[test]
fn init_claude_reports_malformed_hooks_without_backup() {
    let d = sandbox("init-bad-hooks");
    let settings = d.join("home").join(".claude").join("settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    let original = r#"{"hooks":{"Stop":"not-an-array"}}"#;
    fs::write(&settings, original).unwrap();
    let out = home_tring(&d)
        .args(["init", "claude", "--apply"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("`Stop` hook entry is not an array"), "{err}");
    assert_eq!(fs::read_to_string(&settings).unwrap(), original);
    assert!(!settings.with_file_name("settings.json.bak").exists());

    let original = r#"{"hooks":"not-an-object"}"#;
    fs::write(&settings, original).unwrap();
    let out = home_tring(&d)
        .args(["init", "claude", "--apply"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert_eq!(fs::read_to_string(&settings).unwrap(), original);
    assert!(!settings.with_file_name("settings.json.bak").exists());
}

#[test]
fn init_apply_rejects_unknown_and_manual_only_targets_without_writing() {
    let d = sandbox("init-apply-reject");
    let config_dir = d.join("config");
    let state_dir = d.join("state");
    for target in ["not-a-real-agent", "aider", "windsurf", "vscode"] {
        let out = home_tring(&d)
            .args(["init", target, "--apply"])
            .output()
            .unwrap();
        assert!(!out.status.success(), "{target}: {}", stdout_of(&out));
        assert!(!config_dir.join("config.toml").exists(), "{target}");
        assert!(!config_dir.join("sounds").exists(), "{target}");
        assert!(!state_dir.exists(), "{target}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("Unknown target") || err.contains("--apply"),
            "{target}: {err}"
        );
    }
}

#[test]
fn sounds_extracts_bundled_assets_idempotently() {
    let d = sandbox("sounds");
    let sounds = d.join("config").join("sounds");
    let first = tring(&d).arg("sounds").output().unwrap();
    assert!(first.status.success());
    let text = stdout_of(&first);
    for name in ["done.wav", "error.wav", "waiting.wav", "working.wav"] {
        assert!(sounds.join(name).is_file(), "missing {name}: {text}");
        assert!(fs::metadata(sounds.join(name)).unwrap().len() > 0);
    }
    let second = tring(&d).arg("sounds").output().unwrap();
    assert!(second.status.success());
    assert!(stdout_of(&second).contains("already present"));
    assert!(!stdout_of(&second).contains("wrote sound"));
}

#[test]
fn test_command_dry_run_uses_configured_outputs_without_writing() {
    let d = sandbox("test-dry");
    let status = d.join("status.json");
    write_config(
        &d,
        &format!(
            "[[rule]]\non = \"done\"\ndo = [\"notify:done {{agent}}\", \"file:{}\"]\n",
            fwd(&status)
        ),
    );
    let out = tring(&d).args(["test", "--dry-run"]).output().unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(
        text.contains("would notify: tring · tring — done tring"),
        "{text}"
    );
    assert!(text.contains("would write status file"), "{text}");
    assert!(!status.exists(), "dry-run must not write the status file");
}

#[test]
fn test_command_dry_run_on_fresh_install_reports_missing_sound_without_writing() {
    let d = sandbox("test-dry-fresh");
    let out = tring(&d).args(["test", "--dry-run"]).output().unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("would play sound:"), "{text}");
    assert!(text.contains("(file missing)"), "{text}");
    assert!(
        !d.join("config").join("sounds").exists(),
        "dry-run must not extract sounds"
    );
}

#[test]
fn test_command_fails_when_an_output_fails() {
    let d = sandbox("test-fail");
    let missing = d.join("missing.wav");
    write_config(
        &d,
        &format!(
            "[[rule]]\non = \"done\"\ndo = [\"sound:{}\"]\n",
            fwd(&missing)
        ),
    );
    let out = tring(&d).arg("test").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("sound file not found"), "{err}");
    assert!(err.contains("tring sounds"), "{err}");
    assert!(err.contains("test event failed"), "{err}");
    let text = stdout_of(&out);
    assert!(!text.contains("you should have heard"), "{text}");
}

#[test]
fn test_command_extracts_bundled_sounds_before_dispatching() {
    let d = sandbox("test-extract");
    let status = d.join("status.json");
    write_config(
        &d,
        &format!(
            "[[rule]]\non = \"done\"\ndo = [\"file:{}\"]\n",
            fwd(&status)
        ),
    );
    let out = tring(&d).arg("test").output().unwrap();
    assert!(out.status.success(), "{:?}", out);
    let text = stdout_of(&out);
    assert!(text.contains("wrote sound"), "{text}");
    assert!(text.contains("you should have heard/saw it"), "{text}");
    assert!(status.is_file(), "done rule should have run");
    for name in ["done.wav", "error.wav", "waiting.wav", "working.wav"] {
        let p = d.join("config").join("sounds").join(name);
        assert!(p.is_file(), "missing extracted sound {}", p.display());
        assert!(fs::metadata(&p).unwrap().len() > 0, "empty sound {name}");
    }
}

#[cfg(unix)]
#[test]
fn test_command_works_on_fresh_install_without_config() {
    use std::os::unix::fs::PermissionsExt;

    let d = sandbox("test-fresh");
    let bin = d.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let player = if cfg!(target_os = "macos") {
        "afplay"
    } else {
        "pw-play"
    };
    let script = bin.join(player);
    fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let out = tring(&d).env("PATH", &bin).arg("test").output().unwrap();
    assert!(out.status.success(), "{:?}", out);
    let text = stdout_of(&out);
    assert!(text.contains("you should have heard/saw it"), "{text}");
    assert!(d.join("config").join("sounds").join("done.wav").is_file());
}

#[test]
fn invalid_channel_and_version_are_rejected_before_any_network_call() {
    let d = sandbox("update-bad-args");
    let bad_channel = tring(&d).args(["update", "nightly"]).output().unwrap();
    assert_eq!(bad_channel.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_channel.stderr).contains("unknown channel"));

    let bad_version = tring(&d)
        .args(["update", "--version", "not-a-version"])
        .output()
        .unwrap();
    assert_eq!(bad_version.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_version.stderr).contains("invalid version"));
}

#[cfg(feature = "update")]
#[test]
fn update_exact_versions_report_status_without_overwriting_cache() {
    let d = sandbox("update-exact");
    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .env("TRING_INSTALL_METHOD", "cargo")
        .args(["update", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    server.join().unwrap();
    let cache_path = d.join("state").join("update.json");
    let cache_before = fs::read_to_string(&cache_path).unwrap();
    assert!(
        cache_before.contains("\"latest\": \"0.3.0\""),
        "{cache_before}"
    );

    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .env("TRING_INSTALL_METHOD", "cargo")
        .args(["update", "--version", "0.4.0-beta.1", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("\"status\": \"update-available\""), "{text}");
    assert!(text.contains("cargo install --git"), "{text}");
    server.join().unwrap();
    assert_eq!(
        fs::read_to_string(&cache_path).unwrap(),
        cache_before,
        "exact-version queries must not rewrite the channel cache"
    );

    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .env("TRING_INSTALL_METHOD", "cargo")
        .args(["update", "--version", "0.1.0", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("\"status\": \"older-requested\""), "{text}");
    assert!(text.contains("cargo install --git"), "{text}");
    server.join().unwrap();

    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .args(["update", "--version", "0.1.0", "--check"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("status:  older version requested"), "{text}");
    assert!(!text.contains("run:"), "{text}");
    server.join().unwrap();

    let current = env!("CARGO_PKG_VERSION");
    let body = format!(
        r#"[{{"tag_name":"v{current}","html_url":"https://example.invalid/releases/v{current}","prerelease":false,"draft":false}}]"#
    );
    let (url, server) = mock_http(200, &body);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .args(["update", "--version", current, "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("\"status\": \"already-installed\""), "{text}");
    assert!(text.contains("\"command\": null"), "{text}");
    server.join().unwrap();
}

#[cfg(feature = "update")]
#[test]
fn update_uses_configured_channel_by_default() {
    let d = sandbox("update-config-channel");
    write_config(&d, "[update]\nchannel = \"beta\"\n");
    let (url, server) = mock_http(200, MOCK_RELEASES);
    let out = tring(&d)
        .env("TRING_UPDATE_API", url)
        .args(["update", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = stdout_of(&out);
    assert!(text.contains("\"channel\": \"beta\""), "{text}");
    assert!(text.contains("\"target\": \"0.4.0-beta.1\""), "{text}");
    server.join().unwrap();
}

#[test]
fn tray_startup_flags_conflict() {
    let d = sandbox("tray-flags");
    let out = tring(&d)
        .args(["tray", "--install-startup", "--uninstall-startup"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("--install-startup") || err.contains("--uninstall-startup"),
        "{err}"
    );
}

#[cfg(not(feature = "tray"))]
#[test]
fn tray_startup_requires_the_tray_feature() {
    let d = sandbox("tray-off");
    let out = tring(&d)
        .args(["tray", "--install-startup"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("`tray` cargo feature"));
}

#[cfg(all(feature = "tray", unix))]
#[test]
fn tray_startup_registration_round_trips_on_unix() {
    let d = sandbox("tray-startup");
    let home = d.join("home");
    let xdg = d.join("xdg");
    fs::create_dir_all(&home).unwrap();
    let install = tring(&d)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["tray", "--install-startup"])
        .output()
        .unwrap();
    assert!(install.status.success());
    assert!(stdout_of(&install).contains("will start at login"));
    #[cfg(target_os = "macos")]
    let startup_file = home
        .join("Library")
        .join("LaunchAgents")
        .join("dev.tring.tray.plist");
    #[cfg(all(unix, not(target_os = "macos")))]
    let startup_file = xdg.join("autostart").join("tring-tray.desktop");
    assert!(startup_file.is_file(), "missing {}", startup_file.display());
    let content = fs::read_to_string(&startup_file).unwrap();
    assert!(content.contains("tray"), "{content}");

    let doctor = tring(&d)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["doctor"])
        .output()
        .unwrap();
    assert!(doctor.status.success());
    assert!(
        stdout_of(&doctor).contains("tray:      backend=")
            && stdout_of(&doctor).contains("start_at_login=yes"),
        "{}",
        stdout_of(&doctor)
    );

    let remove = tring(&d)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["tray", "--uninstall-startup"])
        .output()
        .unwrap();
    assert!(remove.status.success());
    assert!(stdout_of(&remove).contains("no longer start at login"));
    assert!(!startup_file.exists());
    // Removing again succeeds so the command is safe to rerun.
    let again = tring(&d)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["tray", "--uninstall-startup"])
        .output()
        .unwrap();
    assert!(again.status.success());
}

fn uninstall_cmd(dir: &Path) -> Command {
    let home = dir.join("home");
    let mut c = tring(dir);
    c.env("HOME", &home);
    c.env("USERPROFILE", &home);
    c.env("XDG_CONFIG_HOME", home.join(".config"));
    for var in [
        "CODEX_HOME",
        "COPILOT_HOME",
        "PI_CODING_AGENT_DIR",
        "CRUSH_GLOBAL_CONFIG",
        "TRING_CONFIG",
    ] {
        c.env_remove(var);
    }
    c
}

fn write_uninstall_fixture(dir: &Path) {
    let home = dir.join("home");
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::write(
        home.join(".claude").join("settings.json"),
        r#"{
  "theme": "keep-me",
  "hooks": {
    "Stop": [
      { "hooks": [ { "type": "command", "command": "/bin/tring event done --agent claude --from-stdin" } ] },
      { "hooks": [ { "type": "command", "command": "echo keep" } ] }
    ]
  }
}
"#,
    )
    .unwrap();
    fs::write(home.join(".claude").join("settings.json.bak"), "old").unwrap();
    fs::create_dir_all(dir.join("state").join("sessions")).unwrap();
    fs::write(dir.join("state").join("sessions").join("a.json"), "{}").unwrap();
    fs::create_dir_all(dir.join("config").join("sounds")).unwrap();
    fs::write(dir.join("config").join("config.toml"), "[general]\n").unwrap();
    fs::write(dir.join("config").join("sounds").join("done.wav"), b"RIFF").unwrap();
}

#[test]
fn uninstall_dry_run_lists_changes_without_touching_files() {
    let d = sandbox("uninstall-dry");
    write_uninstall_fixture(&d);
    let home = d.join("home");
    let out = uninstall_cmd(&d)
        .args(["uninstall", "--dry-run"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = stdout_of(&out);
    assert!(text.contains("tring uninstall would:"), "{text}");
    assert!(text.contains("remove"), "{text}");
    assert!(text.contains("settings.json"), "{text}");
    assert!(text.contains("Remove the tring binary itself"), "{text}");
    assert!(d.join("config").join("config.toml").exists());
    assert!(d.join("state").join("sessions").join("a.json").exists());
    assert!(home.join(".claude").join("settings.json").exists());
    let settings = fs::read_to_string(home.join(".claude").join("settings.json")).unwrap();
    assert!(settings.contains("tring event done"), "{settings}");
}

#[test]
fn uninstall_without_yes_refuses_when_not_a_terminal() {
    let d = sandbox("uninstall-no-tty");
    write_uninstall_fixture(&d);
    let out = uninstall_cmd(&d)
        .args(["uninstall"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("without --yes"), "{err}");
    assert!(d.join("config").join("config.toml").exists());
    assert!(d.join("state").join("sessions").join("a.json").exists());
}

#[cfg(unix)]
#[test]
fn uninstall_removes_tring_files_and_hooks_but_keeps_user_content() {
    let d = sandbox("uninstall-apply");
    write_uninstall_fixture(&d);
    let home = d.join("home");
    let out = uninstall_cmd(&d)
        .args(["uninstall", "--yes"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!d.join("config").exists());
    assert!(!d.join("state").exists());
    let settings: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(home.join(".claude").join("settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(settings["theme"], "keep-me");
    assert_eq!(settings["hooks"]["Stop"].as_array().unwrap().len(), 1);
    assert!(!home.join(".claude").join("settings.json.bak").exists());
    assert!(stdout_of(&out).contains("Remove the tring binary itself"));
    // Running again finds nothing left to do and still succeeds.
    let again = uninstall_cmd(&d)
        .args(["uninstall", "--yes"])
        .output()
        .unwrap();
    assert!(again.status.success());
    assert!(stdout_of(&again).contains("nothing to remove"));
}

fn which_bun() -> Result<PathBuf, ()> {
    let name = if cfg!(windows) { "bun.exe" } else { "bun" };
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|dir| dir.join(name))
        .find(|p| p.exists())
        .ok_or(())
}
