use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::config;
use crate::paths;

pub const SOUNDS: [(&str, &[u8]); 4] = [
    ("done.wav", include_bytes!("../assets/done.wav")),
    ("error.wav", include_bytes!("../assets/error.wav")),
    ("waiting.wav", include_bytes!("../assets/waiting.wav")),
    ("working.wav", include_bytes!("../assets/working.wav")),
];

/// Create config dir, write any missing bundled sounds, and (optionally) the default config.
pub fn write_assets(write_config: bool) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let cfg_dir = paths::config_dir();
    fs::create_dir_all(&cfg_dir)
        .map_err(|e| format!("cannot create {}: {e}", cfg_dir.display()))?;
    let snd_dir = paths::sounds_dir();
    fs::create_dir_all(&snd_dir)
        .map_err(|e| format!("cannot create {}: {e}", snd_dir.display()))?;
    for (name, bytes) in SOUNDS {
        let p = snd_dir.join(name);
        if !p.exists() {
            fs::write(&p, bytes).map_err(|e| format!("write {}: {e}", p.display()))?;
            notes.push(format!("wrote sound {}", p.display()));
        }
    }
    let cfg_path = paths::config_file();
    if write_config && !cfg_path.exists() {
        if let Some(parent) = cfg_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(&cfg_path, config::default_config_toml())
            .map_err(|e| format!("write {}: {e}", cfg_path.display()))?;
        notes.push(format!("wrote config {}", cfg_path.display()));
    }
    Ok(notes)
}

fn exe() -> String {
    let p = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("tring"));
    let s = p.to_string_lossy().into_owned();
    if s.contains(' ') {
        format!("\"{s}\"")
    } else {
        s
    }
}

pub fn print_snippet(target: &str) -> Result<String, String> {
    let e = exe();
    let t = target.to_ascii_lowercase();
    let out = match t.as_str() {
        "claude" | "claude-code" => format!(
            r#"Claude Code — hooks in ~/.claude/settings.json

  {e} init claude --apply

will merge these entries (existing hooks are kept; a .bak backup is written):

  UserPromptSubmit -> {e} event working --agent claude --from-stdin
  Notification     -> {e} event waiting --agent claude --from-stdin
  Stop             -> {e} event done    --agent claude --from-stdin

--from-stdin reads Claude's hook JSON on stdin and uses its session_id as the session."#
        ),
        "codex" | "codex-cli" | "openai" => format!(
            r#"Codex CLI — add to ~/.codex/config.toml (or $CODEX_HOME/config.toml):

  notify = ["{e}", "event", "done", "--agent", "codex"]

Codex calls this command when a turn completes. For start/finish around a one-off run use the wrapper:

  {e} run --agent codex -- codex exec "fix the failing tests""#
        ),
        "aider" => format!(
            r#"Aider — pass the flag or put it in ~/.aider.conf.yml:

  aider --notifications-command "{e} event done --agent aider"

Or wrap any run (reports working + done/error with exit code):

  {e} run --agent aider -- aider"#
        ),
        "gemini" | "gemini-cli" => format!(
            r#"Gemini CLI — recent versions support hooks in ~/.gemini/settings.json.
The schema differs between versions, so check your installed version's docs and wire these
commands into the lifecycle hook (Stop/AfterTurn -> done, Notification -> waiting):

  {e} event done    --agent gemini --from-stdin
  {e} event waiting --agent gemini --from-stdin
  {e} event working --agent gemini --from-stdin

Zero-config alternative that always works:

  {e} run --agent gemini -- gemini"#
        ),
        "cursor" | "windsurf" | "copilot" | "vscode" => format!(
            r#"{target} — IDE agents are best handled with the zero-config wrapper unless your version
has hooks/notify settings you can point at these commands:

  {e} event working --agent {t}
  {e} event done    --agent {t}
  {e} event error   --agent {t}
  {e} event waiting --agent {t}

Wrapper:
  {e} run --agent {t} -- <the agent command> [args...]

Or poll the process table without touching the agent:
  {e} watch"#
        ),
        "opencode" => format!(
            r#"OpenCode (V2) — install the bundled server plugin:

  {e} init opencode --apply

writes ~/.config/opencode/plugins/tring/index.ts and adds that directory to the
"plugins" array in ~/.config/opencode/opencode.jsonc (backup written first).
It subscribes to the server event stream with ctx.event.subscribe and reports:

  session.execution.started / session.step.started      -> working
  permission.replied / form.replied / form.cancelled    -> working
  session.execution.succeeded / session.execution.interrupted / session.idle -> done
  session.execution.failed / session.error / session.step.failed -> error
  permission.asked / form.created                        -> waiting

(plus older session.next.* / question.* names where the server uses them).
Event fields are read from event.data.

The plugin embeds the absolute path of this binary. Config reloads live; no restart needed.
If opencode.jsonc contains comments it cannot be edited safely, so the entry is printed
for you to paste.

Manual alternative — call tring from anything:
  {e} event working --agent opencode
  {e} event done    --agent opencode

Wrapper (no plugin needed):
  {e} run --agent opencode -- opencode"#
        ),
        "pi" | "pi-coding-agent" | "pi-agent" => format!(
            r#"Pi coding agent — install the bundled extension:

  {e} init pi --apply

writes <agent-dir>/extensions/tring/index.ts, where <agent-dir> is
$PI_CODING_AGENT_DIR or ~/.pi/agent. Pi auto-discovers the extension;
run /reload or restart Pi.

The extension reports:
  agent_start      -> working
  ui_prompt_start  -> waiting
  ui_prompt_end    -> working (or done when Pi is idle)
  agent_settled    -> done
  session_shutdown -> done if Pi quits mid-run

Manual alternative — call tring from any hook or script:
  {e} event working --agent pi
  {e} event done    --agent pi

Wrapper (no extension needed):
  {e} run --agent pi -- pi"#
        ),
        _ => format!(
            r#"Unknown target `{target}`. Known targets: claude, codex, aider, gemini, cursor, opencode, pi.

Any agent that can run a shell command at lifecycle points works. Use:

  {e} event working --agent myagent
  {e} event done    --agent myagent
  {e} event waiting --agent myagent
  {e} event error   --agent myagent

Or wrap the process (no agent support needed at all):

  {e} run --agent myagent -- myagent [args...]"#
        ),
    };
    Ok(out)
}

fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".bak");
    PathBuf::from(s)
}

fn backup(path: &Path) -> PathBuf {
    let bak = backup_path(path);
    if path.exists() {
        let _ = fs::copy(path, &bak);
    }
    bak
}

fn already_wired(v: &Value) -> bool {
    v.to_string().contains("tring")
}

fn hook_entry(cmd: String) -> Value {
    json!({ "hooks": [ { "type": "command", "command": cmd } ] })
}

fn ensure_hook(hooks: &mut Value, event: &str, cmd: String) {
    let arr = hooks
        .as_object_mut()
        .unwrap()
        .entry(event.to_string())
        .or_insert_with(|| json!([]));
    if let Some(list) = arr.as_array_mut() {
        if list.iter().any(already_wired) {
            return;
        }
        list.push(hook_entry(cmd));
    }
}

fn opencode_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(v).join("opencode");
    }
    paths::home().join(".config").join("opencode")
}

fn pi_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("PI_CODING_AGENT_DIR") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    paths::home().join(".pi").join("agent")
}

/// OpenCode V2 server plugin. Plain object export: `Plugin.define` is the identity function,
/// so no import from `@opencode/plugin` is needed and the plugin cannot break on package renames.
const OPENCODE_PLUGIN: &str = r#"// Generated by `tring init opencode --apply`. Delete this folder to uninstall.
import { spawn } from "node:child_process"

const TRING = __TRING__

type AnyEvent = {
  type?: string
  sessionID?: string
  properties?: { sessionID?: string; form?: { sessionID?: string } }
  data?: { sessionID?: string; status?: { type?: string }; form?: { sessionID?: string } }
}

function report(state: string, sessionID?: string) {
  const args = ["event", state, "--agent", "opencode", "--session", sessionID || "opencode"]
  try {
    const child = spawn(TRING, args, { detached: true, stdio: "ignore", windowsHide: true })
    child.on("error", () => {})
    child.unref()
  } catch {}
}

// Map an OpenCode event to a tring state. Unknown events are ignored, so this keeps working
// when OpenCode adds, renames, or re-scopes event types.
function stateFor(e: AnyEvent): string | undefined {
  const type = e.type
  if (!type) return undefined
  if (type === "session.execution.started") return "working"
  if (type === "session.execution.succeeded") return "done"
  if (type === "session.execution.failed") return "error"
  if (type === "session.execution.interrupted") return "done"
  if (type === "session.step.started") return "working"
  if (type === "session.idle") return "done"
  if (type === "session.error" || type === "session.step.failed") return "error"
  if (type === "permission.asked" || type === "form.created") return "waiting"
  if (type === "permission.replied" || type === "form.replied" || type === "form.cancelled") {
    return "working"
  }
  if (type === "session.status") {
    const s = e.data?.status?.type
    if (s === "idle") return "done"
    if (s === "busy" || s === "retry") return "working"
    return undefined
  }
  // Older/newer OpenCode V2 event names.
  switch (type) {
    case "session.next.prompted":
    case "session.next.step.started":
      return "working"
    case "session.next.step.failed":
      return "error"
    case "question.asked":
    case "question.v2.asked":
      return "waiting"
    case "question.replied":
    case "question.v2.replied":
    case "question.v2.rejected":
      return "working"
  }
  return undefined
}

export default {
  id: "tring",
  setup(ctx: any) {
    let stopped = false
    const controller = new AbortController()
    const last = new Map<string, { state: string; at: number }>()
    void (async () => {
      try {
        // Subscribe without a type filter: the plugin API rejects event names it does not
        // know, and the set of names differs between OpenCode versions.
        for await (const raw of ctx.event.subscribe({ signal: controller.signal })) {
          if (stopped) break
          const e = raw as AnyEvent
          const state = stateFor(e)
          if (!state) continue
          const sessionID =
            e.data?.sessionID ??
            e.data?.form?.sessionID ??
            e.sessionID ??
            e.properties?.sessionID ??
            e.properties?.form?.sessionID
          const key = sessionID || "opencode"
          const now = Date.now()
          const prev = last.get(key)
          if (prev && prev.state === state && now - prev.at < 1000) continue
          last.set(key, { state, at: now })
          report(state, sessionID)
        }
      } catch {}
    })()
    return () => {
      stopped = true
      controller.abort()
    }
  },
}
"#;

/// Install the OpenCode V2 plugin and register its directory in opencode.jsonc.
pub fn apply_opencode() -> Result<String, String> {
    let dir = opencode_dir();
    let plugin_dir = dir.join("plugins").join("tring");
    fs::create_dir_all(&plugin_dir)
        .map_err(|e| format!("cannot create {}: {e}", plugin_dir.display()))?;
    let exe_path =
        std::env::current_exe().map_err(|e| format!("cannot locate tring binary: {e}"))?;
    let exe_str = exe_path.to_string_lossy().replace('\\', "/");
    let exe_lit = serde_json::to_string(&exe_str).map_err(|e| e.to_string())?;
    let source = OPENCODE_PLUGIN.replace("__TRING__", &exe_lit);
    let plugin_file = plugin_dir.join("index.ts");
    fs::write(&plugin_file, source).map_err(|e| format!("write {}: {e}", plugin_file.display()))?;
    let mut notes = vec![format!("wrote {}", plugin_file.display())];

    let registration = plugin_dir.to_string_lossy().replace('\\', "/");
    let cfg = dir.join("opencode.jsonc");
    if cfg.exists() {
        let text = fs::read_to_string(&cfg).unwrap_or_default();
        match serde_json::from_str::<Value>(&text) {
            Ok(mut v) if v.is_object() => {
                backup(&cfg);
                let obj = v.as_object_mut().unwrap();
                let arr = obj.entry("plugins".to_string()).or_insert_with(|| json!([]));
                if let Some(list) = arr.as_array_mut() {
                    let present = list.iter().any(|x| {
                        x.as_str() == Some(registration.as_str())
                            || x.get("package").and_then(|p| p.as_str()) == Some(registration.as_str())
                    });
                    if !present {
                        list.push(json!(registration));
                    }
                    let pretty = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
                    fs::write(&cfg, pretty + "\n").map_err(|e| format!("write {}: {e}", cfg.display()))?;
                    notes.push(format!("registered plugin dir in {}", cfg.display()));
                } else {
                    notes.push(format!(
                        "`plugins` in {} is not an array; add \"{}\" to it manually",
                        cfg.display(),
                        registration
                    ));
                }
            }
            _ => notes.push(format!(
                "could not parse {} as plain JSON (comments?); add \"{}\" to its \"plugins\" array manually",
                cfg.display(),
                registration
            )),
        }
    } else {
        let v = json!({ "$schema": "https://opencode.ai/config.json", "plugins": [registration] });
        let pretty = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        fs::write(&cfg, pretty + "\n").map_err(|e| format!("write {}: {e}", cfg.display()))?;
        notes.push(format!("created {}", cfg.display()));
    }
    notes.push("OpenCode reloads config live; start a session and watch `tring status`.".into());
    Ok(notes.join("\n"))
}

/// Pi coding-agent extension. Pi auto-discovers `extensions/tring/index.ts` under its agent
/// directory; the extension spawns tring detached and never blocks Pi's event loop.
const PI_EXTENSION: &str = r#"// Generated by `tring init pi --apply`. Delete this folder to uninstall.
import { spawn } from "node:child_process"
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent"

const TRING = __TRING__

type AnyContext = {
  sessionManager?: { getSessionId?: () => string }
  isIdle?: () => boolean
}

let active = false
let waiting = false
let lastKey = ""
let lastAt = 0

function sessionId(ctx: AnyContext): string {
  try {
    const id = ctx.sessionManager?.getSessionId?.()
    if (id) return id
  } catch {}
  return "pi"
}

function report(state: string, ctx: AnyContext) {
  const session = sessionId(ctx)
  const now = Date.now()
  const key = `${session}:${state}`
  if (key === lastKey && now - lastAt < 1000) return
  lastKey = key
  lastAt = now
  const args = ["event", state, "--agent", "pi", "--session", session]
  try {
    const child = spawn(TRING, args, {
      detached: true,
      stdio: "ignore",
      windowsHide: true,
    })
    child.on("error", () => {})
    child.unref()
  } catch {}
}

export default function (pi: ExtensionAPI) {
  pi.on("agent_start", async (_event, ctx) => {
    active = true
    report("working", ctx)
  })

  pi.on("agent_settled", async (_event, ctx) => {
    active = false
    waiting = false
    report("done", ctx)
  })

  pi.on("ui_prompt_start", async (_event, ctx) => {
    waiting = true
    report("waiting", ctx)
  })

  pi.on("ui_prompt_end", async (_event, ctx) => {
    if (!waiting) return
    waiting = false
    let idle = false
    try {
      idle = ctx.isIdle?.() ?? false
    } catch {}
    report(idle ? "done" : "working", ctx)
  })

  pi.on("session_shutdown", async (_event, ctx) => {
    if (!active && !waiting) return
    active = false
    waiting = false
    report("done", ctx)
  })
}
"#;

/// Install the Pi extension and tell the user how to load it.
pub fn apply_pi() -> Result<String, String> {
    let dir = pi_dir().join("extensions").join("tring");
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let exe_path =
        std::env::current_exe().map_err(|e| format!("cannot locate tring binary: {e}"))?;
    let exe_str = exe_path.to_string_lossy().replace('\\', "/");
    let exe_lit = serde_json::to_string(&exe_str).map_err(|e| e.to_string())?;
    let source = PI_EXTENSION.replace("__TRING__", &exe_lit);
    let file = dir.join("index.ts");
    fs::write(&file, source).map_err(|e| format!("write {}: {e}", file.display()))?;
    Ok(format!(
        "wrote {}\nRestart Pi or run /reload to load the extension; then check `tring status`.",
        file.display()
    ))
}

/// Merge tring hooks into ~/.claude/settings.json, preserving everything else.
pub fn apply_claude() -> Result<String, String> {
    let dir = paths::home().join(".claude");
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = dir.join("settings.json");
    let mut root: Value = if path.exists() {
        let text =
            fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        if text.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&text).map_err(|e| {
                format!(
                    "{} is not valid JSON ({e}); not modifying it",
                    path.display()
                )
            })?
        }
    } else {
        json!({})
    };
    if !root.is_object() {
        return Err(format!(
            "{} does not contain a JSON object; not modifying it",
            path.display()
        ));
    }
    backup(&path);

    let e = exe();
    let hooks = root
        .as_object_mut()
        .unwrap()
        .entry("hooks".to_string())
        .or_insert_with(|| json!({}));
    if !hooks.is_object() {
        return Err("existing `hooks` key is not an object; not modifying it".into());
    }
    ensure_hook(
        hooks,
        "UserPromptSubmit",
        format!("{e} event working --agent claude --from-stdin"),
    );
    ensure_hook(
        hooks,
        "Notification",
        format!("{e} event waiting --agent claude --from-stdin"),
    );
    ensure_hook(
        hooks,
        "Stop",
        format!("{e} event done --agent claude --from-stdin"),
    );

    let pretty = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    fs::write(&path, pretty + "\n").map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(format!(
        "updated {} (backup: {})\nNow run `tring test` and then finish a Claude Code turn.",
        path.display(),
        backup_path(&path).display()
    ))
}
