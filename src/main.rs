#[cfg(any(feature = "tray", feature = "overlay"))]
mod background;
mod config;
mod event;
mod init;
mod install;
mod output;
mod overlay;
mod paths;
mod startup;
mod tray;
mod uninstall;
mod update;
mod watch;

use clap::{CommandFactory, Parser, Subcommand};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::Instant;

use config::Config;
use event::{Event, State};
use output::Ctx;

#[derive(Parser)]
#[command(
    name = "tring",
    version,
    disable_version_flag = true,
    about = "Tiny status indicator for any coding agent"
)]
struct Cli {
    /// Print version, install method and update status
    #[arg(short = 'v', action = clap::ArgAction::SetTrue)]
    verbose_version: bool,
    /// Print just the version (one line, same as -V)
    #[arg(short = 'V', long = "version", action = clap::ArgAction::SetTrue)]
    plain_version: bool,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Report an agent event: tring event done --agent claude
    Event {
        /// working | waiting | done | error
        state: String,
        #[arg(long, default_value = "agent")]
        agent: String,
        /// Session id. Defaults to the agent name.
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        message: Option<String>,
        #[arg(long)]
        duration_ms: Option<u64>,
        /// Read the agent's hook JSON from stdin and take `session_id` from it.
        #[arg(long)]
        from_stdin: bool,
        /// Print what would run without running it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Wrap any command: emits working at start and done/error at exit.
    Run {
        #[arg(long, default_value = "agent")]
        agent: String,
        #[arg(long)]
        session: Option<String>,
        /// Print what would run and emit start/working, without executing the command.
        #[arg(long)]
        dry_run: bool,
        // On Unix, everything after `--` is the command; on Windows, `last = true` needs
        // the `--` separator too, so document both.
        #[arg(last = true, required = true)]
        command: Vec<String>,
    },
    /// Zero-config integration: poll for known agent processes and report start/finish.
    Watch {
        /// Poll interval in milliseconds (minimum 250).
        #[arg(long, default_value_t = 2000)]
        interval_ms: u64,
        /// Print what is running now and exit.
        #[arg(long)]
        once: bool,
    },
    /// Show aggregate state and recent sessions.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Remove recorded session state so stuck overlay dots disappear.
    Clear {
        /// Only clear sessions for this agent.
        #[arg(long)]
        agent: Option<String>,
        /// Only clear this session.
        #[arg(long)]
        session: Option<String>,
        /// Read the agent's hook JSON from stdin and clear its `session_id`.
        #[arg(long)]
        from_stdin: bool,
    },
    /// Fire a sample `done` event to verify the setup.
    Test {
        #[arg(long)]
        dry_run: bool,
    },
    /// Print integration snippets, or `--apply` to write config/sounds and patch the agent.
    Init {
        /// claude | codex | aider | gemini | qwen | cursor | opencode | pi | droid | copilot | crush
        target: Option<String>,
        /// Write config + bundled sounds, and patch the target's config file.
        #[arg(long)]
        apply: bool,
    },
    /// Check config, sounds, state dir and platform tools.
    Doctor,
    /// Re-extract the bundled chime files into the config dir.
    Sounds,
    /// Show status dots near the bottom-right of the desktop while sessions are active.
    Overlay {
        /// Suppress informational output (used when auto-started).
        #[arg(long, hide = true)]
        quiet: bool,
    },
    /// Run a native tray/menu-bar quick settings menu (build with `--features tray`).
    Tray {
        /// Register `tring tray` to start at login, then exit.
        #[arg(long, conflicts_with = "uninstall_startup")]
        install_startup: bool,
        /// Remove the login startup entry, then exit.
        #[arg(long, conflicts_with = "install_startup")]
        uninstall_startup: bool,
    },
    /// Remove tring config, hooks, startup entry and background processes.
    Uninstall {
        /// Show what would be removed without changing anything.
        #[arg(long)]
        dry_run: bool,
        /// Skip the confirmation prompt.
        #[arg(long, short = 'y', alias = "force")]
        yes: bool,
    },
    /// Print version, install method and update status.
    Version,
    /// Show the manual upgrade command for a newer release (never self-replaces).
    Update {
        /// stable | beta | alpha | latest
        channel: Option<String>,
        /// Check for an exact version, e.g. 0.3.0-beta.2
        #[arg(long)]
        version: Option<String>,
        /// Report status only; do not print the upgrade command.
        #[arg(long)]
        check: bool,
        /// Print machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
}

fn main() {
    let cli = Cli::parse();
    let wants_notice = cli.cmd.as_ref().map(notice_for).unwrap_or(false);
    let code = match run(cli) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("tring: {e}");
            1
        }
    };
    if wants_notice && code == 0 {
        update::after_command();
    }
    std::process::exit(code);
}

/// Cached update notices are only shown after interactive setup/diagnostic commands, never
/// from hooks, `run`, `watch`, the overlay, the tray or `clear`.
fn notice_for(cmd: &Cmd) -> bool {
    matches!(
        cmd,
        Cmd::Status { .. } | Cmd::Doctor | Cmd::Init { .. } | Cmd::Test { .. }
    )
}

fn run(cli: Cli) -> Result<i32, String> {
    if cli.plain_version {
        println!("tring {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    if cli.verbose_version {
        return update::cmd_version();
    }
    let Some(cmd) = cli.cmd else {
        let mut command = Cli::command();
        let _ = command.print_help();
        println!();
        return Ok(2);
    };
    match cmd {
        Cmd::Event {
            state,
            agent,
            session,
            message,
            duration_ms,
            from_stdin,
            dry_run,
        } => {
            let st = State::parse(&state).ok_or_else(|| {
                format!("unknown state `{state}` (use working|waiting|done|error)")
            })?;
            let mut session = session;
            if from_stdin && session.is_none() {
                session = read_stdin_session();
            }
            let mut ev = Event::new(agent, session.unwrap_or_default(), st);
            if ev.session.is_empty() {
                ev.session = ev.agent.clone();
            }
            ev.message = message;
            ev.duration_ms = duration_ms;
            match emit(ev, dry_run, false) {
                Ok(_) => Ok(0),
                // A broken local config must never make an agent's hook fail.
                Err(e) if !dry_run => {
                    eprintln!("tring: {e}");
                    Ok(0)
                }
                Err(e) => Err(e),
            }
        }
        Cmd::Watch { interval_ms, once } => {
            if once {
                let found = watch::scan();
                if found.is_empty() {
                    println!("no known agent processes running");
                } else {
                    for a in &found {
                        println!("running: {a}");
                    }
                }
                return Ok(0);
            }
            eprintln!(
                "tring: watching for agent processes every {} ms (Ctrl+C to stop)",
                interval_ms.max(250)
            );
            watch::run(interval_ms, false, |ev| {
                if let Err(e) = emit(ev, false, true) {
                    eprintln!("tring: {e}");
                }
            });
            Ok(0)
        }
        Cmd::Run {
            agent,
            session,
            dry_run,
            command,
        } => {
            let (program, args) = command.split_first().ok_or("no command given")?;
            let sid = session.unwrap_or_else(|| format!("{agent}-run-{}", std::process::id()));
            if dry_run {
                let mut ev = Event::new(agent, sid, State::Working);
                ev.message = Some(format!("{program} started"));
                emit(ev, true, true)?;
                let shown = if args.is_empty() {
                    program.clone()
                } else {
                    format!("{program} {}", args.join(" "))
                };
                println!("would run: {shown}");
                return Ok(0);
            }
            let mut ev = Event::new(agent.clone(), sid.clone(), State::Working);
            ev.message = Some(format!("{program} started"));
            let _ = emit(ev, false, true);
            let started = Instant::now();
            let status = Command::new(program)
                .args(args)
                .stdin(Stdio::inherit())
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .status();
            let dur = started.elapsed().as_millis() as u64;
            match status {
                Ok(s) => {
                    let ok = s.success();
                    let code = s.code().unwrap_or(1);
                    let mut ev =
                        Event::new(agent, sid, if ok { State::Done } else { State::Error });
                    ev.duration_ms = Some(dur);
                    ev.message = Some(if ok {
                        "finished".into()
                    } else {
                        format!("exited with {code}")
                    });
                    if let Err(e) = emit(ev, dry_run, true) {
                        eprintln!("tring: {e}");
                    }
                    Ok(if ok { 0 } else { code })
                }
                Err(e) => {
                    let mut ev = Event::new(agent, sid, State::Error);
                    ev.duration_ms = Some(dur);
                    ev.message = Some(format!("failed to start {program}: {e}"));
                    let _ = emit(ev, dry_run, true);
                    Err(format!("cannot run `{program}`: {e}"))
                }
            }
        }
        Cmd::Status { json } => {
            let cfg = Config::load()?;
            let agg = event::aggregate(cfg.general.stale_after_secs);
            if json {
                println!("{}", serde_json::to_string_pretty(&agg).unwrap_or_default());
            } else {
                println!("aggregate: {}", agg.state);
                if agg.sessions.is_empty() {
                    println!("(no active sessions)");
                }
                for s in &agg.sessions {
                    println!(
                        "  {:<10} {:<12} {:<8} {:>4}s ago{}",
                        output::sanitize_terminal(&s.event.agent),
                        output::sanitize_terminal(&s.event.session),
                        s.event.state.as_str(),
                        s.age_secs,
                        s.event
                            .message
                            .as_ref()
                            .map(|m| format!("  — {}", output::sanitize_terminal(m)))
                            .unwrap_or_default()
                    );
                }
            }
            Ok(0)
        }
        Cmd::Clear {
            agent,
            session,
            from_stdin,
        } => {
            let mut session = session;
            if from_stdin && session.is_none() {
                session = read_stdin_session();
            }
            // A hook without a parseable session_id must never clear every session.
            if from_stdin && session.is_none() {
                return Ok(0);
            }
            let cleared = event::clear(agent.as_deref(), session.as_deref());
            if !from_stdin {
                println!(
                    "cleared {cleared} session{}",
                    if cleared == 1 { "" } else { "s" }
                );
            }
            Ok(0)
        }
        Cmd::Test { dry_run } => {
            if !dry_run {
                for note in init::write_assets(false)? {
                    println!("{note}");
                }
            }
            let mut ev = Event::new("tring".into(), "test".into(), State::Done);
            ev.message = Some("test event".into());
            let outcome = emit(ev, dry_run, true)?;
            if outcome.failed_outputs > 0 {
                return Err(format!(
                    "test event failed: {} output{} failed",
                    outcome.failed_outputs,
                    if outcome.failed_outputs == 1 { "" } else { "s" }
                ));
            }
            println!("tring: test event dispatched — you should have heard/saw it");
            Ok(0)
        }
        Cmd::Init { target, apply } => cmd_init(target, apply),
        Cmd::Doctor => cmd_doctor(),
        Cmd::Overlay { quiet } => overlay::run(quiet),
        Cmd::Tray {
            install_startup,
            uninstall_startup,
        } => {
            if install_startup {
                println!("{}", tray::enable_startup()?);
                Ok(0)
            } else if uninstall_startup {
                println!("{}", tray::disable_startup()?);
                Ok(0)
            } else {
                tray::run()
            }
        }
        Cmd::Uninstall { dry_run, yes } => uninstall::run(dry_run, yes),
        Cmd::Version => update::cmd_version(),
        Cmd::Update {
            channel,
            version,
            check,
            json,
        } => update::cmd_update(update::UpdateArgs {
            channel,
            exact: version,
            check,
            json,
        }),
        Cmd::Sounds => {
            let notes = init::write_assets(false)?;
            if notes.is_empty() {
                println!(
                    "bundled sounds already present in {}",
                    paths::sounds_dir().display()
                );
            } else {
                for n in notes {
                    println!("{n}");
                }
            }
            Ok(0)
        }
    }
}

fn read_stdin_session() -> Option<String> {
    let mut buf = String::new();
    let _ = std::io::stdin().read_to_string(&mut buf);
    let v = serde_json::from_str::<serde_json::Value>(&buf).ok()?;
    for key in ["session_id", "sessionId", "conversation_id", "taskId"] {
        if let Some(s) = v.get(key).and_then(|s| s.as_str()) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn cmd_init(target: Option<String>, apply: bool) -> Result<i32, String> {
    if !apply {
        match target {
            Some(t) => println!("{}", init::print_snippet(&t)?),
            None => {
                println!(
                    "tring init — pick a target, optionally with --apply:\n\n  \
                     tring init --apply claude     write config + sounds, patch ~/.claude/settings.json\n  \
                     tring init --apply opencode   write config + sounds, install the OpenCode V2 plugin\n  \
                     tring init --apply pi         write config + sounds, install the Pi extension\n  \
                     tring init --apply codex | gemini | qwen | droid | cursor | copilot | crush\n  \
                                                   write config + sounds, install native hooks\n  \
                     tring init claude             print the snippet only\n  \
                     tring init codex | aider | gemini | qwen | cursor | opencode | pi | droid | copilot | crush\n\n\
                     Outputs available in config.toml: sound, notify, file, exec, osc, webhook, ntfy, serial.\n\
                     Stuck overlay dot? Run `tring clear` to remove recorded session state."
                );
            }
        }
        return Ok(0);
    }
    for n in init::write_assets(true)? {
        println!("{n}");
    }
    match target.as_deref().map(|s| s.to_ascii_lowercase()) {
        Some(t) if t == "claude" || t == "claude-code" => {
            println!("{}", init::apply_claude()?);
        }
        Some(t) if t == "opencode" => {
            println!("{}", init::apply_opencode()?);
        }
        Some(t) if t == "pi" || t == "pi-coding-agent" || t == "pi-agent" => {
            println!("{}", init::apply_pi()?);
        }
        Some(t) if t == "codex" || t == "codex-cli" || t == "openai" => {
            println!("{}", init::apply_codex()?);
        }
        Some(t) if t == "gemini" || t == "gemini-cli" => {
            println!("{}", init::apply_gemini()?);
        }
        Some(t) if t == "qwen" || t == "qwen-code" => {
            println!("{}", init::apply_qwen()?);
        }
        Some(t) if t == "droid" || t == "factory" || t == "factory-droid" => {
            println!("{}", init::apply_droid()?);
        }
        Some(t) if t == "cursor" || t == "cursor-agent" => {
            println!("{}", init::apply_cursor()?);
        }
        Some(t) if t == "copilot" || t == "github-copilot" || t == "copilot-cli" => {
            println!("{}", init::apply_copilot()?);
        }
        Some(t) if t == "crush" => {
            println!("{}", init::apply_crush()?);
        }
        Some(t) => {
            println!("{}", init::print_snippet(&t)?);
        }
        None => {
            println!("\nConfig + sounds are ready. Now pick an agent:\n");
            println!("  tring init claude --apply");
            println!("  tring init opencode --apply");
            println!("  tring init pi --apply");
            println!("  tring init codex --apply");
            println!("  tring init gemini --apply");
            println!("  tring init cursor --apply");
            println!("  tring init --apply qwen | droid | copilot | crush");
            println!("\n  No hooks? Run `tring watch` — it polls for known agent processes.");
        }
    }
    Ok(0)
}

fn cmd_doctor() -> Result<i32, String> {
    let cfg_path = paths::config_file();
    let cfg = Config::load();
    println!("tring {}", env!("CARGO_PKG_VERSION"));
    println!(
        "config:    {} ({})",
        cfg_path.display(),
        if cfg_path.exists() {
            "present"
        } else {
            "using built-in default"
        }
    );
    match &cfg {
        Ok(c) => println!(
            "rules:     {} rule(s), stale_after_secs={}",
            c.rule.len(),
            c.general.stale_after_secs
        ),
        Err(e) => println!("config ERROR: {e}"),
    }
    println!("state dir: {}", paths::state_dir().display());
    let install = install::detect();
    println!(
        "install:   {} ({})",
        install.method.label(),
        install.display
    );
    println!("sounds:    {}", paths::sounds_dir().display());
    for (name, _) in init::SOUNDS {
        let p = paths::sounds_dir().join(name);
        println!(
            "  {} {}",
            if p.exists() { "ok     " } else { "missing" },
            p.display()
        );
    }
    #[cfg(windows)]
    println!("platform:  windows (sound via winmm .wav, notify via PowerShell toast)");
    #[cfg(target_os = "macos")]
    println!("platform:  macOS (sound via afplay, notify via osascript)");
    #[cfg(all(unix, not(target_os = "macos")))]
    println!("platform:  linux/unix (sound via pw-play/paplay/aplay, notify via notify-send)");
    println!(
        "features:  http={} serial={} overlay={} tray={} update={}",
        cfg!(feature = "http"),
        cfg!(feature = "serial"),
        cfg!(feature = "overlay"),
        cfg!(feature = "tray"),
        cfg!(feature = "update")
    );
    match &cfg {
        Ok(c) => println!(
            "overlay:   enabled={} dot_px={} gap_px={} margin_px={} done_hold_ms={} backend={}",
            c.overlay.enabled,
            c.overlay.dot_px,
            c.overlay.gap_px,
            c.overlay.margin_px,
            c.overlay.done_hold_ms,
            overlay::backend_label()
        ),
        Err(_) => println!("overlay:   backend={}", overlay::backend_label()),
    }
    match tray::startup_enabled() {
        Some(enabled) => println!(
            "tray:      backend={}, start_at_login={}",
            tray::backend_label(),
            if enabled { "yes" } else { "no" }
        ),
        None => println!(
            "tray:      backend={}, start_at_login=unavailable",
            tray::backend_label()
        ),
    }
    Ok(if cfg.is_ok() { 0 } else { 1 })
}

#[derive(Debug, Default)]
struct EmitOutcome {
    failed_outputs: usize,
}

fn emit(ev: Event, dry_run: bool, force: bool) -> Result<EmitOutcome, String> {
    let cfg = Config::load()?;
    // Debounce: a repeated identical state within the window is recorded (so the session's
    // timestamp stays fresh) but does not re-run rules. Wrapper/test/watch transitions pass force.
    if !dry_run && !force {
        if let Some((prev_state, prev_ms)) = event::last_state(&ev.session) {
            let elapsed = (event::now_millis() as u64).saturating_sub(prev_ms);
            if prev_state == ev.state && elapsed < cfg.general.debounce_ms {
                event::record(&ev);
                event::debug_log(&format!(
                    "debounced {} {} ({} ms)",
                    ev.agent,
                    ev.state.as_str(),
                    elapsed
                ));
                return Ok(EmitOutcome::default());
            }
        }
    }
    if !dry_run {
        event::record(&ev);
        // A single overlay instance polls session files; spawn it only when needed.
        overlay::ensure_running(&cfg);
    }
    let agg = if dry_run {
        // Build an aggregate that reflects this event even though it wasn't recorded.
        let mut a = event::aggregate(cfg.general.stale_after_secs);
        a.state = ev.state.as_str();
        a
    } else {
        event::aggregate(cfg.general.stale_after_secs)
    };
    let ctx = Ctx { ev: &ev, agg: &agg };
    let mut outcome = EmitOutcome::default();
    for spec in cfg.actions_for(ev.state.as_str()) {
        match output::dispatch(&spec, &ctx, dry_run) {
            Ok(line) => {
                if dry_run {
                    println!("{}", output::sanitize_terminal(&line));
                }
                event::debug_log(&format!("ok {line}"));
            }
            Err(e) => {
                outcome.failed_outputs += 1;
                event::debug_log(&format!("err {e}"));
                if dry_run {
                    println!("ERROR: {e}");
                } else {
                    eprintln!("tring: {e}");
                }
            }
        }
    }
    // Output failures never fail the agent's hook or wrapper: callers ignore the count.
    Ok(outcome)
}
