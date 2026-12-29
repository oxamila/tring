use std::path::Path;
use std::process::{Command, Stdio};

use crate::event::{Aggregate, Event, State};
use crate::paths;

pub struct Ctx<'a> {
    pub ev: &'a Event,
    pub agg: &'a Aggregate,
}

/// Replace terminal control characters so event fields cannot inject escape sequences.
pub fn sanitize_terminal(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Fill `{agent}`, `{state}`, `{session}`, `{message}`, `{duration_ms}`, `{aggregate}`, `{config}`.
/// Single pass: placeholders inside substituted values are left literal.
pub fn expand(tpl: &str, ctx: &Ctx) -> String {
    let dur = ctx
        .ev
        .duration_ms
        .map(|d| d.to_string())
        .unwrap_or_default();
    let msg = ctx.ev.message.as_deref().unwrap_or("");
    let cfg = paths::config_dir().to_string_lossy().into_owned();
    let pairs = [
        ("{agent}", ctx.ev.agent.as_str()),
        ("{state}", ctx.ev.state.as_str()),
        ("{session}", ctx.ev.session.as_str()),
        ("{message}", msg),
        ("{duration_ms}", dur.as_str()),
        ("{aggregate}", ctx.agg.state),
        ("{config}", cfg.as_str()),
    ];
    let mut out = String::with_capacity(tpl.len());
    let mut rest = tpl;
    while let Some(pos) = rest.find('{') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        if let Some((key, value)) = pairs.iter().find(|(k, _)| tail.starts_with(*k)) {
            out.push_str(value);
            rest = &tail[key.len()..];
        } else {
            out.push('{');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Run one output spec such as `sound:~/chime.wav`. Returns a one-line description.
pub fn dispatch(spec: &str, ctx: &Ctx, dry: bool) -> Result<String, String> {
    let (kind, rest) = spec
        .split_once(':')
        .ok_or_else(|| format!("bad output spec (need kind:value): {spec}"))?;
    let kind = kind.trim().to_ascii_lowercase();
    match kind.as_str() {
        "sound" => {
            let path = paths::expand_tilde(expand(rest.trim(), ctx).trim());
            if dry {
                let missing = if path.exists() { "" } else { " (file missing)" };
                return Ok(format!("would play sound: {}{missing}", path.display()));
            }
            if !path.exists() {
                return Err(format!(
                    "sound file not found: {} (run `tring sounds` or `tring init --apply` to extract the bundled chimes)",
                    path.display()
                ));
            }
            play_sound(&path)?;
            Ok(format!("sound: {}", path.display()))
        }
        "notify" => {
            let text = expand(rest.trim(), ctx);
            let title = format!("tring · {}", ctx.ev.agent);
            if dry {
                return Ok(format!("would notify: {title} — {text}"));
            }
            notify(&title, &text)?;
            Ok(format!("notify: {text}"))
        }
        "file" => {
            let path = paths::expand_tilde(expand(rest.trim(), ctx).trim());
            let body = serde_json::json!({
                "state": ctx.agg.state,
                "updated_at": crate::event::now_secs(),
                "event": ctx.ev,
                "sessions": ctx.agg.sessions,
            });
            let bytes = serde_json::to_vec_pretty(&body).unwrap_or_default();
            if dry {
                return Ok(format!("would write status file: {}", path.display()));
            }
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            crate::event::write_atomic(&path, &bytes)
                .map_err(|e| format!("file {}: {e}", path.display()))?;
            Ok(format!("file: {}", path.display()))
        }
        "exec" | "shell" => {
            let cmd = expand(rest.trim(), ctx);
            if dry {
                return Ok(format!("would exec: {cmd}"));
            }
            run_shell(&cmd, ctx)?;
            Ok(format!("exec: {cmd}"))
        }
        "osc" => osc(rest.trim(), ctx, dry),
        "webhook" => http_json(expand(rest.trim(), ctx).as_str(), ctx, dry),
        "ntfy" => ntfy(expand(rest.trim(), ctx).as_str(), ctx, dry),
        "serial" => serial(rest.trim(), ctx, dry),
        other => Err(format!("unknown output kind `{other}` in `{spec}`")),
    }
}

#[cfg(windows)]
fn play_sound(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    // PlaySound only resolves files with SND_FILENAME (0x00020000) and wants backslash
    // separators. SND_SYNC is 0x00000000: we must block until playback ends, because this is
    // a one-shot process and an async sound would be cut off when it exits.
    let native = path.to_string_lossy().replace('/', "\\");
    let wide: Vec<u16> = std::ffi::OsStr::new(&native)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let ok = unsafe {
        PlaySoundW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            0x0002_0000 | 0x0000_0002,
        )
    };
    if ok == 0 {
        return Err(format!(
            "winmm could not play {} (Windows PlaySound only supports .wav)",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn play_sound(path: &Path) -> Result<(), String> {
    match Command::new("afplay")
        .arg(path)
        .stdin(Stdio::null())
        .status()
    {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err("afplay failed".into()),
        Err(e) => Err(format!("afplay: {e}")),
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn play_sound(path: &Path) -> Result<(), String> {
    let p = path.to_string_lossy().to_string();
    // PipeWire first, then PulseAudio, then plain ALSA, then ffmpeg.
    let candidates: [(&str, Vec<&str>); 4] = [
        ("pw-play", vec![p.as_str()]),
        ("paplay", vec![p.as_str()]),
        ("aplay", vec!["-q", p.as_str()]),
        (
            "ffplay",
            vec!["-nodisp", "-autoexit", "-loglevel", "quiet", p.as_str()],
        ),
    ];
    let mut last_err =
        String::from("no audio player found (install pw-play, paplay, aplay or ffplay)");
    for (bin, args) in candidates {
        match Command::new(bin)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            Ok(s) if s.success() => return Ok(()),
            Ok(_) => last_err = format!("{bin} exited with an error"),
            Err(_) => continue,
        }
    }
    Err(last_err)
}

#[cfg(windows)]
#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(psz_sound: *const u16, hmod: *mut core::ffi::c_void, fdw_sound: u32) -> i32;
}

#[cfg(target_os = "macos")]
fn notify(title: &str, text: &str) -> Result<(), String> {
    let script =
        "on run argv\n display notification (item 1 of argv) with title (item 2 of argv)\nend run";
    let status = Command::new("osascript")
        .args(["-e", script, text, title])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("osascript: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("osascript notification failed".into())
    }
}

#[cfg(windows)]
fn notify(title: &str, text: &str) -> Result<(), String> {
    let esc = |s: &str| s.replace('\'', "''").replace(['\r', '\n'], " ");
    let script = format!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null;\
         [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] | Out-Null;\
         $doc = New-Object Windows.Data.Xml.Dom.XmlDocument;\
         $doc.LoadXml([Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02).GetXml());\
         $t = $doc.GetElementsByTagName('text');\
         $t.Item(0).AppendChild($doc.CreateTextNode('{}')) | Out-Null;\
         $t.Item(1).AppendChild($doc.CreateTextNode('{}')) | Out-Null;\
         $toast = [Windows.UI.Notifications.ToastNotification]::new($doc);\
         $app = '{{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}}\\WindowsPowerShell\\v1.0\\powershell.exe';\
         [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show($toast)",
        esc(title),
        esc(text)
    );
    // Fire and forget: never make the agent wait on PowerShell startup.
    Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script.as_str(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("powershell: {e}"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn notify(title: &str, text: &str) -> Result<(), String> {
    let status = Command::new("notify-send")
        .args(["-a", "tring", title, text])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("notify-send: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("notify-send failed".into())
    }
}

/// Terminal-native indicators, zero dependencies:
///   osc:progress  Windows Terminal / WezTerm / Ghostty tab progress (OSC 9;4)
///   osc:notify    terminals that understand OSC 777 notifications
/// Only written when stdout is a real terminal, so hook runs never leak escape bytes.
/// Event fields are stripped of control characters and capped so agent output cannot
/// terminate the OSC sequence early or inject terminal escapes.
fn osc(rest: &str, ctx: &Ctx, dry: bool) -> Result<String, String> {
    use std::io::{IsTerminal, Write};
    let mode = if rest.is_empty() { "progress" } else { rest };
    let seq = match mode.to_ascii_lowercase().as_str() {
        "progress" => match ctx.ev.state {
            State::Working => "\x1b]9;4;3\x07".to_string(), // indeterminate
            State::Waiting => "\x1b]9;4;4;100\x07".to_string(), // paused / warning at 100%
            State::Error => "\x1b]9;4;2;100\x07".to_string(), // error at 100%
            State::Done => "\x1b]9;4;0\x07".to_string(),    // clear
        },
        "notify" | "777" => {
            let title = format!("tring · {}", ctx.ev.agent);
            let body = ctx
                .ev
                .message
                .clone()
                .unwrap_or_else(|| format!("{}: {}", ctx.ev.agent, ctx.ev.state.as_str()));
            format!(
                "\x1b]777;notify;{};{}\x07",
                osc_field(&title),
                osc_field(&body)
            )
        }
        other => {
            return Err(format!(
                "unknown osc mode `{other}` (use osc:progress or osc:notify)"
            ))
        }
    };
    if dry {
        return Ok(format!("would write OSC sequence {:?}", seq));
    }
    if !std::io::stdout().is_terminal() {
        return Ok("osc: skipped (stdout is not a terminal)".into());
    }
    let mut out = std::io::stdout();
    out.write_all(seq.as_bytes())
        .map_err(|e| format!("osc: {e}"))?;
    out.flush().ok();
    Ok(format!("osc: {mode}"))
}

fn osc_field(s: &str) -> String {
    sanitize_terminal(s).chars().take(200).collect()
}

fn run_shell(cmd: &str, ctx: &Ctx) -> Result<(), String> {
    #[cfg(windows)]
    let mut c = {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
        c
    };
    #[cfg(not(windows))]
    let mut c = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .env("TRING_AGENT", &ctx.ev.agent)
        .env("TRING_SESSION", &ctx.ev.session)
        .env("TRING_STATE", ctx.ev.state.as_str())
        .env("TRING_AGGREGATE", ctx.agg.state)
        .env("TRING_MESSAGE", ctx.ev.message.clone().unwrap_or_default());
    let status = c.status().map_err(|e| format!("exec failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("exec exited with {status}"))
    }
}

#[cfg(feature = "http")]
const USER_AGENT: &str = concat!("tring/", env!("CARGO_PKG_VERSION"));

#[cfg(feature = "http")]
fn http_json(url: &str, ctx: &Ctx, dry: bool) -> Result<String, String> {
    let payload = serde_json::json!({
        "agent": ctx.ev.agent, "session": ctx.ev.session, "state": ctx.ev.state.as_str(),
        "message": ctx.ev.message, "duration_ms": ctx.ev.duration_ms, "ts": ctx.ev.ts,
        "aggregate": ctx.agg.state,
    });
    if dry {
        return Ok(format!("would POST JSON to {url}"));
    }
    ureq::post(url)
        .timeout(std::time::Duration::from_secs(5))
        .set("Content-Type", "application/json")
        .set("User-Agent", USER_AGENT)
        .send_string(&payload.to_string())
        .map_err(|e| format!("webhook {url}: {e}"))?;
    Ok(format!("webhook: {url}"))
}
#[cfg(not(feature = "http"))]
fn http_json(url: &str, _ctx: &Ctx, _dry: bool) -> Result<String, String> {
    Err(format!(
        "webhook:{url} needs the `http` cargo feature (rebuild with --features http)"
    ))
}

#[cfg(feature = "http")]
fn ntfy(topic_or_url: &str, ctx: &Ctx, dry: bool) -> Result<String, String> {
    let url = if topic_or_url.starts_with("http://") || topic_or_url.starts_with("https://") {
        topic_or_url.to_string()
    } else {
        format!("https://ntfy.sh/{}", topic_or_url.trim_matches('/'))
    };
    let body = ctx
        .ev
        .message
        .clone()
        .unwrap_or_else(|| format!("{}: {}", ctx.ev.agent, ctx.ev.state.as_str()));
    let title = format!("{} · {}", ctx.ev.agent, ctx.ev.state.as_str());
    if dry {
        return Ok(format!("would ntfy {url}: {body}"));
    }
    ureq::post(&url)
        .timeout(std::time::Duration::from_secs(5))
        .set("Title", &title)
        .set("User-Agent", USER_AGENT)
        .send_string(&body)
        .map_err(|e| format!("ntfy {url}: {e}"))?;
    Ok(format!("ntfy: {url}"))
}
#[cfg(not(feature = "http"))]
fn ntfy(topic: &str, _ctx: &Ctx, _dry: bool) -> Result<String, String> {
    Err(format!(
        "ntfy:{topic} needs the `http` cargo feature (rebuild with --features http)"
    ))
}

#[cfg(feature = "serial")]
fn serial(rest: &str, ctx: &Ctx, dry: bool) -> Result<String, String> {
    // serial:<port|auto>:<payload>   (payload may contain colons, e.g. STATE:done)
    let (port_spec, payload) = rest
        .split_once(':')
        .ok_or("serial spec must be serial:<port|auto>:<payload>")?;
    let payload = expand(payload, ctx).replace("\\n", "\n");
    if dry {
        return Ok(format!(
            "would write {payload:?} to serial port {port_spec}"
        ));
    }
    let port_name = if port_spec.eq_ignore_ascii_case("auto") {
        let ports = serialport::available_ports().map_err(|e| format!("serial: {e}"))?;
        ports
            .into_iter()
            .find(|p| matches!(&p.port_type, serialport::SerialPortType::UsbPort(_)))
            .map(|p| p.port_name)
            .ok_or("serial: no USB serial device found")?
    } else {
        port_spec.to_string()
    };
    let mut port = serialport::new(&port_name, 115_200)
        .timeout(std::time::Duration::from_millis(500))
        .open()
        .map_err(|e| format!("serial {port_name}: {e}"))?;
    port.write_all(payload.as_bytes())
        .map_err(|e| format!("serial write: {e}"))?;
    port.flush().ok();
    Ok(format!("serial: {port_name} <- {payload:?}"))
}
#[cfg(not(feature = "serial"))]
fn serial(_rest: &str, _ctx: &Ctx, _dry: bool) -> Result<String, String> {
    Err("serial output needs the `serial` cargo feature (rebuild with --features serial)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ctx<'a>(ev: &'a Event, agg: &'a Aggregate) -> Ctx<'a> {
        Ctx { ev, agg }
    }

    #[cfg(feature = "http")]
    #[test]
    fn user_agent_uses_package_version() {
        assert_eq!(USER_AGENT, format!("tring/{}", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn terminal_sanitizer_strips_control_characters() {
        let cleaned = sanitize_terminal("a\x1b]0;bad\x07b\nc");
        assert_eq!(cleaned, "a ]0;bad b c");
        assert!(!cleaned.chars().any(|c| c.is_control()));
    }

    #[test]
    fn osc_field_caps_length() {
        assert_eq!(osc_field(&"x".repeat(500)).chars().count(), 200);
    }

    #[test]
    fn expand_does_not_reprocess_substituted_values() {
        let mut ev = Event::new("a".into(), "s".into(), State::Done);
        ev.message = Some("{config} {state} {agent}".into());
        let agg = Aggregate {
            state: "done",
            sessions: vec![],
        };
        let ctx = Ctx { ev: &ev, agg: &agg };
        let out = expand("{message} | {state}", &ctx);
        assert_eq!(out, "{config} {state} {agent} | done");
    }

    #[test]
    fn expand_fills_every_placeholder_and_leaves_unknowns_intact() {
        let mut ev = Event::new("claude".into(), "sess-1".into(), State::Error);
        ev.message = Some("boom".into());
        ev.duration_ms = Some(42);
        let agg = Aggregate {
            state: "waiting",
            sessions: vec![],
        };
        let ctx = sample_ctx(&ev, &agg);
        assert_eq!(
            expand(
                "{agent}/{state}/{session}/{message}/{duration_ms}/{aggregate}/{unknown}",
                &ctx
            ),
            "claude/error/sess-1/boom/42/waiting/{unknown}"
        );
        assert_eq!(
            expand("{config}", &ctx),
            crate::paths::config_dir().to_string_lossy()
        );
        ev.message = None;
        ev.duration_ms = None;
        let ctx = sample_ctx(&ev, &agg);
        assert_eq!(expand("{message}:{duration_ms}", &ctx), ":");
    }

    #[test]
    fn dispatch_rejects_malformed_and_unknown_specs() {
        let ev = Event::new("a".into(), "s".into(), State::Done);
        let agg = Aggregate {
            state: "done",
            sessions: vec![],
        };
        let ctx = sample_ctx(&ev, &agg);
        assert!(dispatch("not-a-spec", &ctx, true)
            .unwrap_err()
            .contains("need kind:value"));
        assert!(dispatch("unknown:x", &ctx, true)
            .unwrap_err()
            .contains("unknown output kind"));
    }

    #[test]
    fn missing_sound_error_hints_at_extraction_and_dry_run_reports_it() {
        let ev = Event::new("a".into(), "s".into(), State::Done);
        let agg = Aggregate {
            state: "done",
            sessions: vec![],
        };
        let ctx = sample_ctx(&ev, &agg);
        let missing = std::env::temp_dir().join(format!(
            "tring-missing-sound-{}-{}.wav",
            std::process::id(),
            crate::event::now_millis()
        ));
        let spec = format!("sound:{}", missing.to_string_lossy());
        let err = dispatch(&spec, &ctx, false).unwrap_err();
        assert!(err.contains("sound file not found"), "{err}");
        assert!(err.contains("tring sounds"), "{err}");
        let planned = dispatch(&spec, &ctx, true).unwrap();
        assert!(planned.contains("would play sound:"), "{planned}");
        assert!(planned.contains("(file missing)"), "{planned}");
    }

    #[test]
    fn dry_run_file_notify_and_exec_do_not_have_side_effects() {
        let ev = Event::new("a".into(), "s".into(), State::Done);
        let agg = Aggregate {
            state: "done",
            sessions: vec![],
        };
        let ctx = sample_ctx(&ev, &agg);
        let dir = std::env::temp_dir().join(format!(
            "tring-output-unit-{}-{}",
            std::process::id(),
            crate::event::now_millis()
        ));
        let file = dir.join("status.json");
        let spec = format!("file:{}", file.to_string_lossy());
        let line = dispatch(&spec, &ctx, true).unwrap();
        assert!(line.contains("would write status file"), "{line}");
        assert!(!file.exists());

        let line = dispatch("notify:finished {agent}", &ctx, true).unwrap();
        assert!(
            line.contains("would notify: tring · a — finished a"),
            "{line}"
        );
        let line = dispatch("exec:echo {state}", &ctx, true).unwrap();
        assert_eq!(line, "would exec: echo done");
    }

    #[test]
    fn file_output_writes_the_aggregate_json_atomically() {
        let mut ev = Event::new("a".into(), "s".into(), State::Done);
        ev.message = Some("ok".into());
        let agg = Aggregate {
            state: "done",
            sessions: vec![],
        };
        let ctx = sample_ctx(&ev, &agg);
        let dir = std::env::temp_dir().join(format!(
            "tring-output-file-{}-{}",
            std::process::id(),
            crate::event::now_millis()
        ));
        let file = dir.join("nested").join("status.json");
        let spec = format!("file:{}", file.to_string_lossy());
        let line = dispatch(&spec, &ctx, false).unwrap();
        assert!(line.starts_with("file: "), "{line}");
        let value: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(value["state"], "done");
        assert_eq!(value["event"]["agent"], "a");
        assert_eq!(value["event"]["message"], "ok");
        assert!(value["updated_at"].is_u64());
        assert!(value["sessions"].is_array());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn osc_progress_covers_all_states_and_rejects_unknown_modes() {
        let agg = Aggregate {
            state: "done",
            sessions: vec![],
        };
        for (state, expected) in [
            (State::Working, "9;4;3"),
            (State::Waiting, "9;4;4;100"),
            (State::Error, "9;4;2;100"),
            (State::Done, "9;4;0"),
        ] {
            let ev = Event::new("a".into(), "s".into(), state);
            let ctx = sample_ctx(&ev, &agg);
            let line = dispatch("osc:progress", &ctx, true).unwrap();
            assert!(line.contains(expected), "{state:?}: {line}");
        }
        let ev = Event::new("a".into(), "s".into(), State::Done);
        let ctx = sample_ctx(&ev, &agg);
        let err = dispatch("osc:bogus", &ctx, true).unwrap_err();
        assert!(err.contains("unknown osc mode"), "{err}");
    }

    #[test]
    fn http_outputs_dry_run_or_explain_the_missing_feature() {
        let mut ev = Event::new("a".into(), "s".into(), State::Done);
        ev.message = Some("hello".into());
        let agg = Aggregate {
            state: "done",
            sessions: vec![],
        };
        let ctx = sample_ctx(&ev, &agg);

        let webhook = dispatch("webhook:http://example.invalid/hook", &ctx, true);
        let ntfy = dispatch("ntfy:my-topic", &ctx, true);
        let ntfy_url = dispatch("ntfy:http://example.invalid/topic", &ctx, true);
        #[cfg(feature = "http")]
        {
            assert!(webhook
                .unwrap()
                .contains("would POST JSON to http://example.invalid/hook"));
            let line = ntfy.unwrap();
            assert!(line.contains("https://ntfy.sh/my-topic"), "{line}");
            let line = ntfy_url.unwrap();
            assert!(line.contains("http://example.invalid/topic"), "{line}");
        }
        #[cfg(not(feature = "http"))]
        {
            assert!(webhook.unwrap_err().contains("`http` cargo feature"));
            assert!(ntfy.unwrap_err().contains("`http` cargo feature"));
            assert!(ntfy_url.unwrap_err().contains("`http` cargo feature"));
        }
    }

    #[test]
    fn serial_dry_run_or_explains_the_missing_feature() {
        let ev = Event::new("a".into(), "s".into(), State::Done);
        let agg = Aggregate {
            state: "done",
            sessions: vec![],
        };
        let ctx = sample_ctx(&ev, &agg);
        let result = dispatch("serial:COM1:STATE:{state}", &ctx, true);
        #[cfg(feature = "serial")]
        {
            let line = result.unwrap();
            assert!(line.contains("COM1"), "{line}");
            assert!(line.contains("STATE:done"), "{line}");
            let err = dispatch("serial:missing-colon", &ctx, true).unwrap_err();
            assert!(err.contains("serial:<port|auto>:<payload>"), "{err}");
        }
        #[cfg(not(feature = "serial"))]
        {
            assert!(result.unwrap_err().contains("`serial` cargo feature"));
        }
    }
}
