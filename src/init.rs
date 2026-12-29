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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Claude,
    Codex,
    Aider,
    Gemini,
    Qwen,
    Cursor,
    OpenCode,
    Pi,
    Droid,
    Copilot,
    Crush,
    Windsurf,
    VsCode,
}

impl Target {
    pub fn parse(raw: &str) -> Option<Target> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Some(Target::Claude),
            "codex" | "codex-cli" | "openai" => Some(Target::Codex),
            "aider" => Some(Target::Aider),
            "gemini" | "gemini-cli" => Some(Target::Gemini),
            "qwen" | "qwen-code" => Some(Target::Qwen),
            "cursor" | "cursor-agent" => Some(Target::Cursor),
            "opencode" => Some(Target::OpenCode),
            "pi" | "pi-coding-agent" | "pi-agent" => Some(Target::Pi),
            "droid" | "factory" | "factory-droid" => Some(Target::Droid),
            "copilot" | "github-copilot" | "copilot-cli" => Some(Target::Copilot),
            "crush" => Some(Target::Crush),
            "windsurf" => Some(Target::Windsurf),
            "vscode" => Some(Target::VsCode),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Target::Claude => "claude",
            Target::Codex => "codex",
            Target::Aider => "aider",
            Target::Gemini => "gemini",
            Target::Qwen => "qwen",
            Target::Cursor => "cursor",
            Target::OpenCode => "opencode",
            Target::Pi => "pi",
            Target::Droid => "droid",
            Target::Copilot => "copilot",
            Target::Crush => "crush",
            Target::Windsurf => "windsurf",
            Target::VsCode => "vscode",
        }
    }

    fn supports_apply(self) -> bool {
        !matches!(self, Target::Aider | Target::Windsurf | Target::VsCode)
    }
}

/// Refuse `--apply` for targets that only have manual snippet setup.
pub fn check_apply(target: Target) -> Result<(), String> {
    if target.supports_apply() {
        Ok(())
    } else {
        Err(format!(
            "`{}` has no automatic `--apply` setup; run `tring init {}` for manual integration steps",
            target.label(),
            target.label()
        ))
    }
}

pub fn snippet(target: Target) -> String {
    let e = exe();
    match target {
        Target::Claude => format!(
            r#"Claude Code — hooks in ~/.claude/settings.json

  {e} init claude --apply

will merge these entries (existing hooks are kept; a .bak backup is written):

  UserPromptSubmit -> {e} event working --agent claude --from-stdin
  Notification     -> {e} event waiting --agent claude --from-stdin
  Stop             -> {e} event done    --agent claude --from-stdin
  StopFailure      -> {e} event error   --agent claude --from-stdin
  Interrupt        -> {e} event done    --agent claude --from-stdin
  SessionEnd       -> {e} clear --from-stdin

--from-stdin reads Claude's hook JSON on stdin and uses its session_id as the session.
StopFailure covers quota/API errors that skip Stop; SessionEnd clears the session state."#
        ),
        Target::Codex => format!(
            r#"Codex CLI — install lifecycle hooks (recommended):

  {e} init codex --apply

writes ~/.codex/hooks.json (or $CODEX_HOME/hooks.json) and merges:
  UserPromptSubmit  -> working
  PermissionRequest -> waiting
  PreToolUse        -> working
  Stop / Interrupt  -> done

Start a new Codex session and approve the hooks if Codex asks.

Minimal alternative in ~/.codex/config.toml (done only):
  notify = ["{e}", "event", "done", "--agent", "codex"]

Wrapper for a one-off run:
  {e} run --agent codex -- codex exec "fix the failing tests""#
        ),
        Target::Aider => format!(
            r#"Aider — pass the flag or put it in ~/.aider.conf.yml:

  aider --notifications-command "{e} event done --agent aider"

Or wrap any run (reports working + done/error with exit code):

  {e} run --agent aider -- aider"#
        ),
        Target::Gemini => format!(
            r#"Gemini CLI — install lifecycle hooks:

  {e} init gemini --apply

writes ~/.gemini/settings.json and merges:
  BeforeAgent  -> working
  Notification -> waiting
  BeforeTool   -> working
  AfterAgent   -> done

Restart Gemini CLI or reload hooks to pick up the changes.

Zero-config alternative that always works:
  {e} run --agent gemini -- gemini"#
        ),
        Target::Qwen => format!(
            r#"Qwen Code — install lifecycle hooks:

  {e} init qwen --apply

writes ~/.qwen/settings.json and merges:
  UserPromptSubmit  -> working
  PermissionRequest -> waiting
  PreToolUse        -> working
  Stop              -> done
  StopFailure       -> error

Restart Qwen Code or reload its hooks to pick up the changes.

Wrapper alternative:
  {e} run --agent qwen -- qwen"#
        ),
        Target::Droid => format!(
            r#"Droid (Factory) — install lifecycle hooks:

  {e} init droid --apply

writes ~/.factory/hooks.json and merges:
  UserPromptSubmit -> working
  Notification     -> waiting
  PreToolUse       -> working
  Stop             -> done

Restart Droid to load the new hooks.

Wrapper alternative:
  {e} run --agent droid -- droid"#
        ),
        Target::Cursor => format!(
            r#"Cursor — install Agent hooks:

  {e} init cursor --apply

writes ~/.cursor/hooks.json and merges:
  beforeSubmitPrompt -> working
  stop               -> done

Cursor reloads hooks.json automatically. Manual events or the wrapper also work:
  {e} event working --agent cursor
  {e} event done    --agent cursor
  {e} run --agent cursor -- <cursor agent command>"#
        ),
        Target::Copilot => format!(
            r#"GitHub Copilot CLI — install user hooks:

  {e} init copilot --apply

writes $COPILOT_HOME/hooks/tring.json (default ~/.copilot/hooks/tring.json) and merges:
  userPromptSubmitted -> working
  agentStop           -> done

Restart GitHub Copilot CLI to load the user hooks. This target is for the GitHub
Copilot CLI, not the Microsoft 365 Copilot desktop/web app."#
        ),
        Target::Crush => format!(
            r#"Crush — install hooks in the global crushrc:

  {e} init crush --apply

appends a managed block to ~/.config/crush/crushrc (or $CRUSH_GLOBAL_CONFIG):
  TurnStart         -> working
  PermissionRequest -> waiting
  PermissionResult  -> working
  TurnEnd / Interrupt -> done
  StopFailure       -> error

Restart Crush to load the hooks.

Wrapper alternative:
  {e} run --agent crush -- crush"#
        ),
        Target::Windsurf | Target::VsCode => {
            let t = target.label();
            format!(
                r#"{t} — IDE agents are best handled with the zero-config wrapper unless your version
has hooks/notify settings you can point at these commands:

  {e} event working --agent {t}
  {e} event done    --agent {t}
  {e} event error   --agent {t}
  {e} event waiting --agent {t}

Wrapper:
  {e} run --agent {t} -- <the agent command> [args...]

Or poll the process table without touching the agent:
  {e} watch"#
            )
        }
        Target::OpenCode => format!(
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
        Target::Pi => format!(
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
    }
}

pub fn unknown_target_message(target: &str) -> String {
    let e = exe();
    format!(
        r#"Unknown target `{target}`. Known targets: claude, codex, aider, gemini, qwen, cursor, opencode, pi, droid, copilot, crush, windsurf, vscode.

Any agent that can run a shell command at lifecycle points works. Use:

  {e} event working --agent myagent
  {e} event done    --agent myagent
  {e} event waiting --agent myagent
  {e} event error   --agent myagent

Or wrap the process (no agent support needed at all):

  {e} run --agent myagent -- myagent [args...]"#
    )
}

fn backup_path(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(".bak");
    PathBuf::from(s)
}

/// Copy `path` to `<path>.bak` once. An existing backup is kept so the original pre-tring
/// config is never overwritten; returns `None` when there was no file to back up.
fn backup(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let bak = backup_path(path);
    if bak.exists() {
        return Ok(Some(bak));
    }
    fs::copy(path, &bak).map_err(|e| {
        format!(
            "cannot back up {} to {}: {e}",
            path.display(),
            bak.display()
        )
    })?;
    Ok(Some(bak))
}

fn updated_message(path: &Path, backup: Option<&Path>, next: &str) -> String {
    match backup {
        Some(bak) => format!(
            "updated {} (backup: {})\n{next}",
            path.display(),
            bak.display()
        ),
        None => format!("created {}\n{next}", path.display()),
    }
}

/// True only for commands looking like a tring hook, not for any command that mentions the word.
pub(crate) fn is_tring_command(command: &str) -> bool {
    if !command.contains("tring") || !command.contains("--from-stdin") {
        return false;
    }
    command.contains(" event ") || command.contains(" clear ")
}

fn already_wired(v: &Value) -> bool {
    fn walk(value: &Value) -> bool {
        match value {
            Value::String(text) => is_tring_command(text),
            Value::Array(items) => items.iter().any(walk),
            Value::Object(map) => {
                if let Some(command) = map.get("command").and_then(Value::as_str) {
                    return is_tring_command(command);
                }
                map.values().any(walk)
            }
            _ => false,
        }
    }
    walk(v)
}

fn hook_entry(cmd: String) -> Value {
    json!({ "hooks": [ { "type": "command", "command": cmd } ] })
}

fn ensure_event_entry(hooks: &mut Value, event: &str, entry: Value) -> Result<(), String> {
    let object = hooks
        .as_object_mut()
        .ok_or_else(|| "existing `hooks` key is not an object".to_string())?;
    let arr = object.entry(event.to_string()).or_insert_with(|| json!([]));
    let list = arr
        .as_array_mut()
        .ok_or_else(|| format!("existing `{event}` hook entry is not an array"))?;
    if list.iter().any(already_wired) {
        return Ok(());
    }
    list.push(entry);
    Ok(())
}

fn ensure_hook(hooks: &mut Value, event: &str, cmd: String) -> Result<(), String> {
    ensure_event_entry(hooks, event, hook_entry(cmd))
}

fn read_json_object(path: &Path) -> Result<Value, String> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    let v: Value = serde_json::from_str(&text).map_err(|e| {
        format!(
            "{} is not valid JSON ({e}); not modifying it",
            path.display()
        )
    })?;
    if !v.is_object() {
        return Err(format!(
            "{} does not contain a JSON object; not modifying it",
            path.display()
        ));
    }
    Ok(v)
}

fn write_json_with_backup(path: &Path, root: &Value) -> Result<Option<PathBuf>, String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let backup = backup(path)?;
    let pretty = serde_json::to_string_pretty(root).map_err(|e| e.to_string())?;
    crate::event::write_atomic(path, (pretty + "\n").as_bytes())
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(backup)
}

/// Merge `{"hooks": {Event: [matcher groups]}}` JSON (Claude/Codex/Gemini/Qwen/Droid style).
fn apply_nested_hooks(path: &Path, events: &[(&str, String)]) -> Result<Option<PathBuf>, String> {
    let mut root = read_json_object(path)?;
    let hooks = root
        .as_object_mut()
        .unwrap()
        .entry("hooks".to_string())
        .or_insert_with(|| json!({}));
    if !hooks.is_object() {
        return Err(format!(
            "existing `hooks` key in {} is not an object; not modifying it",
            path.display()
        ));
    }
    for (event, cmd) in events {
        ensure_hook(hooks, event, cmd.clone())
            .map_err(|e| format!("{e} in {}; not modifying it", path.display()))?;
    }
    write_json_with_backup(path, &root)
}

/// Merge `{"version": 1, "hooks": {Event: [flat hook entries]}}` JSON (Cursor/Copilot style).
fn apply_flat_hooks(
    path: &Path,
    version: bool,
    with_type: bool,
    events: &[(&str, String)],
) -> Result<Option<PathBuf>, String> {
    let mut root = read_json_object(path)?;
    let obj = root.as_object_mut().unwrap();
    if version && !obj.contains_key("version") {
        obj.insert("version".to_string(), json!(1));
    }
    let hooks = obj.entry("hooks".to_string()).or_insert_with(|| json!({}));
    if !hooks.is_object() {
        return Err(format!(
            "existing `hooks` key in {} is not an object; not modifying it",
            path.display()
        ));
    }
    for (event, cmd) in events {
        let entry = if with_type {
            json!({ "type": "command", "command": cmd })
        } else {
            json!({ "command": cmd })
        };
        ensure_event_entry(hooks, event, entry)
            .map_err(|e| format!("{e} in {}; not modifying it", path.display()))?;
    }
    write_json_with_backup(path, &root)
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

const queues = new Map<string, Promise<void>>()

function runTring(args: string[]): Promise<void> {
  return new Promise((resolve) => {
    try {
      const child = spawn(TRING, args, { detached: true, stdio: "ignore", windowsHide: true })
      child.on("error", () => resolve())
      child.on("exit", () => resolve())
      child.unref()
    } catch {
      resolve()
    }
  })
}

// One tring invocation at a time per session keeps rapid state changes in order.
function report(state: string, sessionID?: string) {
  const session = sessionID || "opencode"
  const args = ["event", state, "--agent", "opencode", "--session", session]
  const queued = (queues.get(session) ?? Promise.resolve()).then(() => runTring(args))
  queues.set(session, queued)
  void queued.finally(() => {
    if (queues.get(session) === queued) queues.delete(session)
  })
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
    crate::event::write_atomic(&plugin_file, source.as_bytes())
        .map_err(|e| format!("write {}: {e}", plugin_file.display()))?;
    let mut notes = vec![format!("wrote {}", plugin_file.display())];

    let registration = plugin_dir.to_string_lossy().replace('\\', "/");
    let cfg = dir.join("opencode.jsonc");
    if cfg.exists() {
        let text = fs::read_to_string(&cfg).unwrap_or_default();
        match serde_json::from_str::<Value>(&text) {
            Ok(mut v) if v.is_object() => {
                let obj = v.as_object_mut().unwrap();
                let arr = obj.entry("plugins".to_string()).or_insert_with(|| json!([]));
                if let Some(list) = arr.as_array_mut() {
                    let present = list.iter().any(|x| {
                        x.as_str() == Some(registration.as_str())
                            || x.get("package").and_then(|p| p.as_str())
                                == Some(registration.as_str())
                    });
                    if !present {
                        list.push(json!(registration));
                    }
                    let _backup = backup(&cfg)?;
                    let pretty = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
                    crate::event::write_atomic(&cfg, (pretty + "\n").as_bytes())
                        .map_err(|e| format!("write {}: {e}", cfg.display()))?;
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
        crate::event::write_atomic(&cfg, (pretty + "\n").as_bytes())
            .map_err(|e| format!("write {}: {e}", cfg.display()))?;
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

const queues = new Map<string, Promise<void>>()

function runTring(args: string[]): Promise<void> {
  return new Promise((resolve) => {
    try {
      const child = spawn(TRING, args, {
        detached: true,
        stdio: "ignore",
        windowsHide: true,
      })
      child.on("error", () => resolve())
      child.on("exit", () => resolve())
      child.unref()
    } catch {
      resolve()
    }
  })
}

// One tring invocation at a time per session keeps rapid state changes in order.
function report(state: string, ctx: AnyContext) {
  const session = sessionId(ctx)
  const now = Date.now()
  const key = `${session}:${state}`
  if (key === lastKey && now - lastAt < 1000) return
  lastKey = key
  lastAt = now
  const args = ["event", state, "--agent", "pi", "--session", session]
  const queued = (queues.get(session) ?? Promise.resolve()).then(() => runTring(args))
  queues.set(session, queued)
  void queued.finally(() => {
    if (queues.get(session) === queued) queues.delete(session)
  })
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
    crate::event::write_atomic(&file, source.as_bytes())
        .map_err(|e| format!("write {}: {e}", file.display()))?;
    Ok(format!(
        "wrote {}\nRestart Pi or run /reload to load the extension; then check `tring status`.",
        file.display()
    ))
}

fn env_or(var: &str, fallback: PathBuf) -> PathBuf {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or(fallback)
}

fn hook_events(
    e: &str,
    agent: &str,
    events: &[(&'static str, &str)],
) -> Vec<(&'static str, String)> {
    events
        .iter()
        .map(|(ev, state)| {
            (
                *ev,
                format!("{e} event {state} --agent {agent} --from-stdin"),
            )
        })
        .collect()
}

/// Install Claude-style lifecycle hooks in `<codex_home>/hooks.json`.
pub fn apply_codex() -> Result<String, String> {
    let e = exe();
    let path = env_or("CODEX_HOME", paths::home().join(".codex")).join("hooks.json");
    let events = hook_events(
        &e,
        "codex",
        &[
            ("UserPromptSubmit", "working"),
            ("PermissionRequest", "waiting"),
            ("PreToolUse", "working"),
            ("Stop", "done"),
            ("Interrupt", "done"),
        ],
    );
    let bak = apply_nested_hooks(&path, &events)?;
    Ok(updated_message(
        &path,
        bak.as_deref(),
        "Start a new Codex session and approve the hooks if Codex asks.",
    ))
}

/// Merge lifecycle hooks into `~/.gemini/settings.json`.
pub fn apply_gemini() -> Result<String, String> {
    let e = exe();
    let path = paths::home().join(".gemini").join("settings.json");
    let events = hook_events(
        &e,
        "gemini",
        &[
            ("BeforeAgent", "working"),
            ("Notification", "waiting"),
            ("BeforeTool", "working"),
            ("AfterAgent", "done"),
        ],
    );
    let bak = apply_nested_hooks(&path, &events)?;
    Ok(updated_message(
        &path,
        bak.as_deref(),
        "Restart Gemini CLI or reload hooks to pick up the changes.",
    ))
}

/// Merge lifecycle hooks into `~/.qwen/settings.json`.
pub fn apply_qwen() -> Result<String, String> {
    let e = exe();
    let path = paths::home().join(".qwen").join("settings.json");
    let events = hook_events(
        &e,
        "qwen",
        &[
            ("UserPromptSubmit", "working"),
            ("PermissionRequest", "waiting"),
            ("PreToolUse", "working"),
            ("Stop", "done"),
            ("StopFailure", "error"),
        ],
    );
    let bak = apply_nested_hooks(&path, &events)?;
    Ok(updated_message(
        &path,
        bak.as_deref(),
        "Restart Qwen Code or reload its hooks to pick up the changes.",
    ))
}

/// Install Droid/Factory lifecycle hooks in `~/.factory/hooks.json`.
pub fn apply_droid() -> Result<String, String> {
    let e = exe();
    let path = paths::home().join(".factory").join("hooks.json");
    let events = hook_events(
        &e,
        "droid",
        &[
            ("UserPromptSubmit", "working"),
            ("Notification", "waiting"),
            ("PreToolUse", "working"),
            ("Stop", "done"),
        ],
    );
    let bak = apply_nested_hooks(&path, &events)?;
    Ok(updated_message(
        &path,
        bak.as_deref(),
        "Restart Droid to load the new hooks.",
    ))
}

/// Install Cursor agent hooks in `~/.cursor/hooks.json`.
pub fn apply_cursor() -> Result<String, String> {
    let e = exe();
    let path = paths::home().join(".cursor").join("hooks.json");
    let events = hook_events(
        &e,
        "cursor",
        &[("beforeSubmitPrompt", "working"), ("stop", "done")],
    );
    let bak = apply_flat_hooks(&path, true, false, &events)?;
    Ok(updated_message(
        &path,
        bak.as_deref(),
        "Cursor reloads hooks.json automatically.",
    ))
}

/// Install GitHub Copilot CLI user hooks in `<copilot_home>/hooks/tring.json`.
pub fn apply_copilot() -> Result<String, String> {
    let e = exe();
    let path = env_or("COPILOT_HOME", paths::home().join(".copilot"))
        .join("hooks")
        .join("tring.json");
    let events = hook_events(
        &e,
        "copilot",
        &[("userPromptSubmitted", "working"), ("agentStop", "done")],
    );
    let bak = apply_flat_hooks(&path, true, true, &events)?;
    Ok(updated_message(
        &path,
        bak.as_deref(),
        "Restart GitHub Copilot CLI to load the user hooks.",
    ))
}

fn crush_config_dir() -> PathBuf {
    if let Some(v) = std::env::var_os("CRUSH_GLOBAL_CONFIG") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    #[cfg(windows)]
    let base = paths::home().join(".config");
    #[cfg(not(windows))]
    let base = env_or("XDG_CONFIG_HOME", paths::home().join(".config"));
    base.join("crush")
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Add tring hooks to Crush's global `crushrc` (Bash config).
pub fn apply_crush() -> Result<String, String> {
    const START: &str = "# >>> tring hooks >>>";
    const END: &str = "# <<< tring hooks <<<";
    let e = exe();
    let path = crush_config_dir().join("crushrc");
    let mut block = String::from(START);
    block.push('\n');
    for (event, name, state) in [
        ("TurnStart", "tring-working", "working"),
        ("PermissionRequest", "tring-waiting", "waiting"),
        ("PermissionResult", "tring-resumed", "working"),
        ("TurnEnd", "tring-done", "done"),
        ("StopFailure", "tring-error", "error"),
        ("Interrupt", "tring-interrupted", "done"),
    ] {
        let cmd = shell_single_quote(&format!("{e} event {state} --agent crush --from-stdin"));
        block.push_str(&format!("hook add {event} --name {name} --command {cmd}\n"));
    }
    block.push_str(END);
    block.push('\n');

    let text = if path.exists() {
        fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?
    } else {
        String::new()
    };
    let new_text = if let (Some(start), Some(end)) = (text.find(START), text.find(END)) {
        let end = end + END.len();
        let end = if text[end..].starts_with("\r\n") {
            end + 2
        } else if text[end..].starts_with('\n') {
            end + 1
        } else {
            end
        };
        format!("{}{}{}", &text[..start], block, &text[end..])
    } else if text.trim().is_empty() {
        block
    } else {
        format!("{}\n\n{}", text.trim_end(), block)
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let bak = backup(&path)?;
    crate::event::write_atomic(&path, new_text.as_bytes())
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(updated_message(
        &path,
        bak.as_deref(),
        "Restart Crush to load the hooks.",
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

    let e = exe();
    let hooks = root
        .as_object_mut()
        .unwrap()
        .entry("hooks".to_string())
        .or_insert_with(|| json!({}));
    if !hooks.is_object() {
        return Err(format!(
            "existing `hooks` key in {} is not an object; not modifying it",
            path.display()
        ));
    }
    for (event, cmd) in [
        (
            "UserPromptSubmit",
            format!("{e} event working --agent claude --from-stdin"),
        ),
        (
            "Notification",
            format!("{e} event waiting --agent claude --from-stdin"),
        ),
        (
            "Stop",
            format!("{e} event done --agent claude --from-stdin"),
        ),
        (
            "StopFailure",
            format!("{e} event error --agent claude --from-stdin"),
        ),
        (
            "Interrupt",
            format!("{e} event done --agent claude --from-stdin"),
        ),
        ("SessionEnd", format!("{e} clear --from-stdin")),
    ] {
        ensure_hook(hooks, event, cmd)
            .map_err(|err| format!("{err} in {}; not modifying it", path.display()))?;
    }
    let bak = backup(&path)?;
    let pretty = serde_json::to_string_pretty(&root).map_err(|e| e.to_string())?;
    crate::event::write_atomic(&path, (pretty + "\n").as_bytes())
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(updated_message(
        &path,
        bak.as_deref(),
        "Now run `tring test` and then finish a Claude Code turn.",
    ))
}

/// Write assets and install hooks/plugins for targets that support automatic setup.
pub fn apply(target: Target) -> Result<String, String> {
    match target {
        Target::Claude => apply_claude(),
        Target::Codex => apply_codex(),
        Target::Gemini => apply_gemini(),
        Target::Qwen => apply_qwen(),
        Target::Cursor => apply_cursor(),
        Target::OpenCode => apply_opencode(),
        Target::Pi => apply_pi(),
        Target::Droid => apply_droid(),
        Target::Copilot => apply_copilot(),
        Target::Crush => apply_crush(),
        Target::Aider | Target::Windsurf | Target::VsCode => {
            check_apply(target).map(|()| String::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tring-init-unit-{}-{}-{name}",
            std::process::id(),
            crate::event::now_millis()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn snippets_cover_known_targets_and_explain_unknown() {
        for raw in [
            "claude", "codex", "aider", "gemini", "qwen", "cursor", "opencode", "pi", "droid",
            "copilot", "crush", "windsurf", "vscode",
        ] {
            let target = Target::parse(raw).unwrap_or_else(|| panic!("{raw} should parse"));
            let snippet = snippet(target);
            assert!(
                snippet.contains("init") || snippet.contains("run --agent"),
                "{raw}: {snippet}"
            );
            assert!(!snippet.contains("Unknown target"), "{raw}: {snippet}");
        }
        let aliases = snippet(Target::parse("CLAUDE-CODE").unwrap());
        assert!(aliases.contains("Claude Code"));
        assert!(Target::parse("not-a-real-agent").is_none());
        let cobalt = unknown_target_message("not-a-real-agent");
        assert!(cobalt.contains("Unknown target `not-a-real-agent`"));
        assert!(cobalt.contains("claude, codex, aider"));
        assert!(cobalt.contains("windsurf, vscode"), "{cobalt}");
    }

    #[test]
    fn apply_support_is_limited_to_targets_with_automatic_setup() {
        for raw in [
            "claude", "codex", "gemini", "qwen", "cursor", "opencode", "pi", "droid", "copilot",
            "crush",
        ] {
            let target = Target::parse(raw).unwrap();
            assert!(check_apply(target).is_ok(), "{raw}");
        }
        for raw in ["aider", "windsurf", "vscode"] {
            let target = Target::parse(raw).unwrap();
            let err = check_apply(target).unwrap_err();
            assert!(err.contains(raw), "{err}");
            assert!(err.contains("--apply"), "{err}");
        }
    }

    #[test]
    fn ensure_hook_is_idempotent_and_preserves_other_events() {
        let mut hooks =
            json!({ "Stop": [ { "hooks": [ { "type": "command", "command": "other" } ] } ] });
        let working = "/bin/tring event working --from-stdin";
        let done = "/bin/tring event done --from-stdin";
        ensure_hook(&mut hooks, "UserPromptSubmit", working.into()).unwrap();
        ensure_hook(&mut hooks, "UserPromptSubmit", working.into()).unwrap();
        assert_eq!(hooks["UserPromptSubmit"].as_array().unwrap().len(), 1);
        assert_eq!(hooks["Stop"].as_array().unwrap().len(), 1);
        ensure_hook(&mut hooks, "Stop", done.into()).unwrap();
        assert_eq!(hooks["Stop"].as_array().unwrap().len(), 2);
        // Once the event contains a tring hook, another attempt is a no-op.
        ensure_hook(&mut hooks, "Stop", done.into()).unwrap();
        assert_eq!(hooks["Stop"].as_array().unwrap().len(), 2);
        // A user command that merely mentions "tring" must not suppress the real hook.
        let mut decoy =
            json!({ "Stop": [ { "hooks": [ { "type": "command", "command": "echo tring" } ] } ] });
        ensure_hook(&mut decoy, "Stop", done.into()).unwrap();
        assert_eq!(decoy["Stop"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn nested_hooks_merge_preserves_existing_config_and_writes_backup() {
        let dir = temp_dir("nested");
        let path = dir.join("hooks.json");
        let original = r#"{"keep":true,"hooks":{"Stop":[]}}"#;
        fs::write(&path, original).unwrap();
        let events = vec![
            ("Stop", "tring event done --from-stdin".to_string()),
            ("Start", "tring event working --from-stdin".to_string()),
        ];
        let bak = apply_nested_hooks(&path, &events).unwrap().unwrap();
        let root: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(root["keep"], true);
        assert_eq!(root["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert_eq!(root["hooks"]["Start"].as_array().unwrap().len(), 1);
        assert_eq!(bak, dir.join("hooks.json.bak"));
        assert_eq!(fs::read_to_string(&bak).unwrap(), original);

        // Re-running keeps the original pre-tring backup intact.
        apply_nested_hooks(
            &path,
            &[("Stop", "tring event done --from-stdin".to_string())],
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&bak).unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_files_have_no_backup_and_existing_backups_are_kept() {
        let dir = temp_dir("backup");
        let path = dir.join("hooks.json");
        assert_eq!(backup(&path).unwrap(), None);

        fs::write(&path, "original").unwrap();
        let first = backup(&path).unwrap().unwrap();
        assert_eq!(fs::read_to_string(&first).unwrap(), "original");
        fs::write(&path, "changed").unwrap();
        let second = backup(&path).unwrap().unwrap();
        assert_eq!(second, first);
        assert_eq!(fs::read_to_string(&first).unwrap(), "original");

        let fresh = dir.join("fresh.json");
        let bak = apply_nested_hooks(
            &fresh,
            &[("Stop", "tring event done --from-stdin".to_string())],
        )
        .unwrap();
        assert_eq!(bak, None);
        assert!(!dir.join("fresh.json.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn flat_hooks_add_version_and_type_when_requested() {
        let dir = temp_dir("flat");
        let path = dir.join("hooks.json");
        let events = vec![(
            "beforeSubmitPrompt",
            "tring event working --from-stdin".to_string(),
        )];
        apply_flat_hooks(&path, true, true, &events).unwrap();
        let root: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(root["version"], 1);
        assert_eq!(root["hooks"]["beforeSubmitPrompt"][0]["type"], "command");
        assert_eq!(
            root["hooks"]["beforeSubmitPrompt"][0]["command"],
            "tring event working --from-stdin"
        );
        apply_flat_hooks(&path, false, false, &events).unwrap();
        let root: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(root["version"], 1);
        assert_eq!(
            root["hooks"]["beforeSubmitPrompt"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_json_is_not_overwritten() {
        let dir = temp_dir("invalid");
        let path = dir.join("hooks.json");
        fs::write(&path, "{not json").unwrap();
        let err = apply_nested_hooks(&path, &[("Stop", "tring".into())]).unwrap_err();
        assert!(err.contains("not valid JSON"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{not json");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn malformed_event_entry_is_reported_without_touching_files() {
        let dir = temp_dir("malformed");
        let nested = dir.join("hooks.json");
        let original = r#"{"hooks":{"Stop":"not-an-array"}}"#;
        fs::write(&nested, original).unwrap();
        let err = apply_nested_hooks(&nested, &[("Stop", "tring event done --from-stdin".into())])
            .unwrap_err();
        assert!(err.contains("`Stop` hook entry is not an array"), "{err}");
        assert_eq!(fs::read_to_string(&nested).unwrap(), original);
        assert!(!dir.join("hooks.json.bak").exists());

        let flat = dir.join("flat.json");
        let original_flat = r#"{"version":1,"hooks":{"stop":{"command":"x"}}}"#;
        fs::write(&flat, original_flat).unwrap();
        let err = apply_flat_hooks(
            &flat,
            true,
            false,
            &[("stop", "tring event done --from-stdin".into())],
        )
        .unwrap_err();
        assert!(err.contains("`stop` hook entry is not an array"), "{err}");
        assert_eq!(fs::read_to_string(&flat).unwrap(), original_flat);
        assert!(!dir.join("flat.json.bak").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn generated_plugins_queue_events_per_session() {
        for source in [OPENCODE_PLUGIN, PI_EXTENSION] {
            assert!(source.contains("const queues = new Map<string, Promise<void>>()"));
            assert!(source.contains("function runTring(args: string[]): Promise<void>"));
            assert!(source.contains("queues.get(session)"));
            assert!(source.contains("if (queues.get(session) === queued) queues.delete(session)"));
        }
    }

    #[test]
    fn shell_quoting_and_backup_path_are_safe() {
        assert_eq!(shell_single_quote("plain"), "'plain'");
        assert_eq!(shell_single_quote("it's"), "'it'\\''s'");
        let p = Path::new("/tmp/config.toml");
        assert_eq!(backup_path(p), PathBuf::from("/tmp/config.toml.bak"));
    }
}
