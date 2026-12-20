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

fn which_bun() -> Result<PathBuf, ()> {
    let name = if cfg!(windows) { "bun.exe" } else { "bun" };
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|dir| dir.join(name))
        .find(|p| p.exists())
        .ok_or(())
}
