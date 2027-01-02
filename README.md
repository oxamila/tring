# tring

[![CI](https://github.com/oxamila/tring/actions/workflows/ci.yml/badge.svg)](https://github.com/oxamila/tring/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/oxamila/tring?sort=semver)](https://github.com/oxamila/tring/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**A tiny status indicator for any coding agent, on any OS.**

Your agent calls `tring` when it starts, needs input, finishes or fails. tring turns that into a
chime, a desktop notification, a phone push, a status file, a webhook, a shell command — or a line
on a serial port so an ESP32 can light up an LED.

One small static binary. No daemon. No runtime. No GUI toolkit dependency. It starts in a few
milliseconds, does its job, and exits. An optional `overlay` feature can show always-on-top status
dots on Windows, macOS and Linux/X11 without becoming a permanent background service.

```text
agent hook ──► tring event done ──► rules ──┬─► sound:chime.wav
                                            ├─► notify:agent finished
                                            ├─► ntfy:<topic>            (phone push)
                                            ├─► file:status.json        (SD card / status page)
                                            ├─► webhook:http://esp32.local/state
                                            ├─► serial:auto:STATE:done  (USB → LED)
                                            └─► exec:any command you like
```

## Why it is built this way

- **Daemonless.** A hook is a short-lived process, so tring is too. State lives in small
  per-session JSON files with a staleness TTL; aggregate state is computed on read. Nothing stays
  resident when you are not coding.
- **No audio or notification libraries.** Windows uses `winmm` (10 lines of FFI), macOS uses
  `afplay`/`osascript`, Linux uses `pw-play`/`paplay`/`aplay`/`ffplay` and `notify-send`. The core binary
  stays well under 1 MB and builds without ALSA or cgo pain.
- **Agent-neutral.** Use hooks where the agent has them, a process wrapper where it does not, or
  `tring watch` where you do not want to configure anything. `tring run -- <any command>` works
  with literally anything.
- **Outputs are strings in a config file**, not compiled-in integrations. New hardware or service
  = one new line, or `exec:` for everything else.

## Install

### From a release

Download the archive for your OS and architecture from the
[Releases page](https://github.com/oxamila/tring/releases), verify it against `SHA256SUMS.txt`, and
put `tring` (or `tring.exe`) on your `PATH`:

```bash
# example: linux x64
sha256sum --check --ignore-missing SHA256SUMS.txt
tar -xzf tring-0.2.2-x86_64-unknown-linux-gnu.tar.gz
sudo install -m 755 tring /usr/local/bin/tring
```

Archives: `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-apple-darwin`,
`aarch64-apple-darwin`, `x86_64-pc-windows-msvc` (`.zip`).

### From source

Rust 1.92 or newer. On Linux, building `serial`/`tray` needs `pkg-config`, `libudev-dev` and
`libdbus-1-dev` (libdbus is linked statically, so the resulting binary has no libdbus runtime
dependency):

```bash
cargo install --git https://github.com/oxamila/tring --features http,serial,overlay,tray,update
# or, in a clone:
cargo build --release --features http,serial,overlay,tray,update
```

`http` adds `webhook:` and `ntfy:` outputs; `serial` adds the USB-serial output; `overlay` adds the
always-on-top dot overlay (native Windows, macOS AppKit and Linux/BSD X11 including XWayland); `tray`
adds `tring tray`, a native tray/menu-bar quick-settings menu; `update` lets `tring -v` and
`tring update` check GitHub Releases and print the right manual upgrade command. All are optional
so a minimal build stays small (`--no-default-features` is the default build). Native Wayland-only
sessions without an X11 `DISPLAY` do not show dots yet; under XWayland the X11 backend works.

### Package managers (npm, Bun, pnpm)

The launcher package (`@oxamila/tring`) and per-platform binary packages live in [`npm/`](npm/)
and are published on npm. The same wrapper works with any of:

| Runtime | Install | One-off |
| --- | --- | --- |
| npm | `npm i -g @oxamila/tring` | `npx @oxamila/tring init` |
| Bun | `bun add -g @oxamila/tring` | `bunx @oxamila/tring init` |
| pnpm | `pnpm add -g @oxamila/tring` | `pnpm dlx @oxamila/tring init` |

Publishing and staging steps are in [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md).

### Set up

```bash
tring init --apply              # writes config.toml + bundled chimes, prints next steps
tring init claude --apply       # additionally patches ~/.claude/settings.json
tring init opencode --apply     # installs the OpenCode V2 plugin
tring init pi --apply           # installs the Pi extension
tring init codex --apply        # also: gemini, qwen, droid, cursor, copilot, crush
tring test                      # extracts bundled sounds and fires a sample event
tring doctor                    # checks config, sounds, state dir, enabled features
tring watch --once              # shows which known agents are running right now
```

## Connect your agent

| Agent | How | Command |
| --- | --- | --- |
| **Claude Code** | hooks (`UserPromptSubmit`, `Notification`, `Stop`, `StopFailure`, `Interrupt`, `SessionEnd`) | `tring init claude --apply` |
| **Codex CLI** | lifecycle hooks in `~/.codex/hooks.json` | `tring init codex --apply` |
| **Aider** | `--notifications-command` | `tring init aider` |
| **OpenCode (V2)** | server plugin via `ctx.event.subscribe` | `tring init opencode --apply` |
| **Pi** | extension via Pi lifecycle events | `tring init pi --apply` |
| **Gemini CLI** | lifecycle hooks in `~/.gemini/settings.json` | `tring init gemini --apply` |
| **Qwen Code** | lifecycle hooks in `~/.qwen/settings.json` | `tring init qwen --apply` |
| **Droid (Factory)** | lifecycle hooks in `~/.factory/hooks.json` | `tring init droid --apply` |
| **Cursor** | Agent hooks in `~/.cursor/hooks.json` | `tring init cursor --apply` |
| **GitHub Copilot CLI** | user hooks in `~/.copilot/hooks/tring.json` | `tring init copilot --apply` |
| **Crush** | hooks in the global `crushrc` | `tring init crush --apply` |
| **Windsurf, VS Code, anything else** | wrapper, or `tring watch` with no config | `tring run --agent windsurf -- <cmd>` / `tring watch` |

The `copilot` target is for the **GitHub Copilot CLI** (`~/.copilot/hooks/tring.json`). The
**Microsoft 365 Copilot** desktop/web app has no shell or hook lifecycle and is not supported;
neither is a GUI-only chat app. Use `tring watch` or `tring run` for tools without hooks.

`tring init` never replaces your agent configuration: it merges into `hooks` (Claude Code), keeps
existing entries, writes a `.bak` backup first, and uses the absolute path of the binary so hooks
work even with a minimal `PATH`. For any agent without hook support, the wrapper is the whole
integration:

```bash
tring run --agent aider -- aider --message "fix the tests"
```

### OpenCode V2 plugin

`tring init opencode --apply` writes `~/.config/opencode/plugins/tring/index.ts` (a plain
`{ id, setup }` object, no imports from OpenCode packages) and appends that directory to `plugins`
in `~/.config/opencode/opencode.jsonc`. If the JSONC file contains comments and cannot be parsed
as JSON, tring leaves it untouched and prints the line to add.

Event mapping (OpenCode 2.x):

| OpenCode event | tring state |
| --- | --- |
| `session.execution.started`, `session.step.started`, `session.status` (`busy`/`retry`), `permission.replied`, `form.replied`, `form.cancelled` | `working` |
| `session.execution.succeeded`, `session.execution.interrupted`, `session.idle`, `session.status` (`idle`) | `done` |
| `session.execution.failed`, `session.error`, `session.step.failed` | `error` |
| `permission.asked`, `form.created` | `waiting` |

Older builds whose event names are `session.next.*` / `question.*` are mapped too. The plugin
subscribes without an event-type filter and reads `event.data` (falling back to top-level
fields), so unknown or renamed events are ignored instead of breaking it.

The plugin launches the binary detached and never blocks the event loop. Repeated `working`
signals inside `debounce_ms` are coalesced by tring.

### Pi extension

`tring init pi --apply` writes `<agent-dir>/extensions/tring/index.ts`, where `<agent-dir>` is
`$PI_CODING_AGENT_DIR` or `~/.pi/agent`. Pi auto-discovers the extension; run `/reload` or restart
Pi to load it. No settings file is modified and the binary path is embedded, so it works with a
minimal `PATH`.

Event mapping (Pi):

| Pi event | tring state |
| --- | --- |
| `agent_start` | `working` |
| `ui_prompt_start` | `waiting` |
| `ui_prompt_end` | `working`, or `done` if Pi is idle |
| `agent_settled` | `done` |
| `session_shutdown` while active | `done` |

The extension launches `tring` detached and never blocks Pi's event loop. It uses Pi's final
`agent_settled` boundary (not `agent_end`, which can still be followed by retries, compaction or
queued messages), and clears the session if Pi quits mid-run.

### Other hook-based CLI agents

`--apply` merges hooks into existing JSON config without removing unrelated settings, writes a
`.bak` backup before editing, and is idempotent when re-run:

| Command | File | Hook events |
| --- | --- | --- |
| `tring init codex --apply` | `$CODEX_HOME/hooks.json` or `~/.codex/hooks.json` | `UserPromptSubmit`/`PreToolUse` → `working`, `PermissionRequest` → `waiting`, `Stop`/`Interrupt` → `done` |
| `tring init gemini --apply` | `~/.gemini/settings.json` | `BeforeAgent`/`BeforeTool` → `working`, `Notification` → `waiting`, `AfterAgent` → `done` |
| `tring init qwen --apply` | `~/.qwen/settings.json` | `UserPromptSubmit`/`PreToolUse` → `working`, `PermissionRequest` → `waiting`, `Stop` → `done`, `StopFailure` → `error` |
| `tring init droid --apply` | `~/.factory/hooks.json` | `UserPromptSubmit`/`PreToolUse` → `working`, `Notification` → `waiting`, `Stop` → `done` |
| `tring init cursor --apply` | `~/.cursor/hooks.json` | `beforeSubmitPrompt` → `working`, `stop` → `done` |
| `tring init copilot --apply` | `$COPILOT_HOME/hooks/tring.json` or `~/.copilot/hooks/tring.json` | `userPromptSubmitted` → `working`, `agentStop` → `done` |
| `tring init crush --apply` | `$CRUSH_GLOBAL_CONFIG/crushrc` or `~/.config/crush/crushrc` | `TurnStart`/`PermissionResult` → `working`, `PermissionRequest` → `waiting`, `TurnEnd`/`Interrupt` → `done`, `StopFailure` → `error` |

`--from-stdin` reads the session id from `session_id`, `sessionId`, `conversation_id`, or `taskId`,
whichever the agent's hook payload provides. Restart the agent (or run its hook reload command)
after applying hooks.

### Stuck overlay dots

If an agent dies or ends a turn without sending a finishing event, its last dot stays visible
until `general.stale_after_secs` (15 minutes by default). Claude Code turns ending on quota/API
errors, interrupts, and session exits are covered by `StopFailure`, `Interrupt`, and `SessionEnd`
after running `tring init claude --apply`. For any other stuck state, remove it immediately:

```bash
tring clear                            # clear every recorded session
tring clear --agent claude             # only one agent
tring clear --session <session-id>     # only one session (see `tring status`)
```

### `tring watch` — no integration at all

```bash
tring watch          # every 2 s; emits working when an agent process appears, done when it exits
tring watch --once   # just print what is running
```

Polls the process table for `claude`, `codex`, `aider`, `gemini`, `cursor`, `windsurf`, `opencode`,
`cline`, `crush`, `goose`, `amp`, `qwen`, `droid`, `copilot` and `pi`. It cannot see individual turns
(one long-lived process is "working" until it exits), which is why hooks are still better where
they exist.

## Commands

| Command | Purpose |
| --- | --- |
| `tring event <working\|waiting\|done\|error> --agent X [--session S] [--message M] [--duration-ms N]` | Report an event. The primitive everything else uses. |
| `tring event ... --from-stdin` | Read the agent's hook JSON on stdin and take the session id (`session_id`, `sessionId`, `conversation_id`, or `taskId`). |
| `tring event ... --dry-run` | Print what each rule would do, execute nothing. Use this when debugging config. |
| `tring run --agent X -- <command...>` | Wrap any process: emits `working`, then `done` or `error` with exit code and duration. Propagates the child's exit code. With `--dry-run`, prints planned outputs and the command without executing it. |
| `tring watch [--interval-ms 2000] [--once]` | Poll the process table for known agents and report start/finish. |
| `tring status [--json]` | Aggregate state plus per-session detail. |
| `tring clear [--agent X] [--session S] [--from-stdin]` | Remove recorded session state so stuck overlay dots disappear immediately (all sessions when no filter is given). |
| `tring overlay` | Run the always-on-top status-dot overlay until no visible sessions remain. |
| `tring tray [--install-startup\|--uninstall-startup]` | Run a native tray/menu-bar quick settings menu (build with `--features tray`), or register/remove its start-at-login entry. |
| `tring test` | Sample `done` event; extracts bundled sounds on first run and exits non-zero if an output fails. |
| `tring init [target] [--apply]` | Print or install integration snippets and configuration. |
| `tring doctor` | Environment and config check. |
| `tring sounds` | Extract any missing bundled chimes (existing files are kept). |
| `tring -v`, `tring version` | Show version, target, install method and update status. `-V`/`--version` stay a one-line version. |
| `tring update [stable\|beta\|alpha] [--version X] [--check] [--json]` | Print the manual upgrade command for a newer release. Never downloads or replaces the binary. |
| `tring uninstall [--dry-run] [--yes]` | Stop tring background processes and remove tring config, state, sounds, startup entry, and installed agent hooks/plugins while keeping unrelated files. Prints the command to remove the binary itself. |

## Updates

`tring` has **no auto-updater**. It only checks and tells you the exact command to run yourself.

```text
$ tring -v
tring 0.2.2 (x86_64-pc-windows-msvc)
install: cargo (~/.cargo/bin/tring.exe)
update:  0.3.0 available (stable)
         run `tring update` for the upgrade command

$ tring update
current: 0.2.2 (x86_64-pc-windows-msvc)
channel: stable
latest:  0.3.0
status:  update available
install: cargo (~/.cargo/bin/tring.exe)
run:     cargo install --git https://github.com/oxamila/tring --tag v0.3.0 --locked --force --features http,serial,overlay,tray,update
```

- Channels: `stable` (final releases only), `beta` (stable plus `-beta.N`/`-rc.N`), `alpha` (stable
  plus any prerelease). Use `tring update beta` / `alpha`, or pin an exact release with
  `tring update --version 0.3.0-beta.2`.
- Install detection uses the running binary's path plus `TRING_INSTALL_METHOD` (set by the npm
  launcher). npm, Bun, pnpm, Yarn, Cargo, Homebrew, Scoop, winget, Chocolatey and Nix get their
  package-manager command. System and release-archive installs get the release URL and a reminder
  to verify against `SHA256SUMS.txt` and replace the binary manually.
- Cached notices: with `[update] check = "off"` (the default), normal commands never touch the
  network; a notice is shown only when an earlier `tring -v`, `tring version` or `tring update`
  already found one. `check = "daily"` or `"weekly"` lets `status`, `doctor`, `init` and `test`
  refresh that cache at most once per period. Hooks, `event`, `run`, `watch`, `overlay`, `tray` and
  `clear` never check or print update notices.
- The `update` Cargo feature is required for checking (release builds include it). `tring -v` and
  `tring update` always check live, even when `check = "off"`. `TRING_UPDATE_API` overrides the
  GitHub Releases API URL for testing or a mirror.

## Uninstall

```bash
tring uninstall            # shows the plan, asks for confirmation
tring uninstall --dry-run  # only shows what would be removed
tring uninstall --yes      # skips the confirmation (scripts)
```

`tring uninstall` stops running `tring tray` and `tring overlay` processes, removes the
start-at-login entry, removes tring's config directory (`config.toml` and `sounds/`), state directory
(sessions, cached update data, logs, PID/lock files), and the tring-generated hooks or plugins from
Claude Code, Codex, Gemini, Qwen, Droid, Cursor, Copilot, Crush, OpenCode and Pi. Shared agent
config files are edited in place: only tring entries are removed, other settings are preserved, and
tring's `.bak` backups for those files are deleted. Files in an overridden config/state directory
that tring did not create are left alone.

tring never deletes its own binary. The command prints the matching package-manager uninstall
command (npm, Bun, pnpm, Yarn, Cargo, Homebrew, Scoop, winget, Chocolatey, Nix) or the path to
remove manually for archive/system installs.

## Configuration

`tring` reads `$TRING_CONFIG`, else `%APPDATA%\tring\config.toml` on Windows, else
`$XDG_CONFIG_HOME/tring/config.toml`, else `~/.config/tring/config.toml`.

```toml
[general]
# Sessions silent for longer than this are ignored when folding aggregate state.
stale_after_secs = 900
# Repeated identical events for one session inside this window are recorded but not re-run.
debounce_ms = 1500

[overlay]
enabled = true        # auto-start dots from events (build with `overlay` feature)
dot_px = 12           # logical dot diameter at 96 DPI
gap_px = 6            # space between dots
margin_px = 16        # distance from the bottom/right of the primary work area
done_hold_ms = 8000   # how long a finished session keeps its green dot

[update]
check = "off"         # off | daily | weekly (refresh the cached update check)
channel = "stable"    # stable | beta | alpha

[[rule]]
on = "done"                     # working | waiting | done | error | *
do = [
  "sound:{config}/sounds/done.wav",
  "notify:{agent} finished in {duration_ms}ms",
]

[[rule]]
on = "waiting"
do = ["sound:{config}/sounds/waiting.wav", "ntfy:<my-agent-topic>"]

[[rule]]
on = "*"
do = [
  "serial:auto:STATE:{state}\n",
  "file:{config}/status.json",
  "webhook:http://192.168.1.50/state",
]
```

Template variables in every value: `{agent}`, `{state}`, `{session}`, `{message}`, `{duration_ms}`,
`{aggregate}`, `{config}`. `~` is expanded. Rules are additive; `on = "*"` fires for every state.

### Outputs

| Spec | What it does | Notes |
| --- | --- | --- |
| `sound:<path>` | Plays a file, blocking until it ends | Windows: **.wav only** (`winmm`). macOS: any `afplay` format. Linux: `pw-play`/`paplay`/`aplay`/`ffplay` — WAV is the safe choice everywhere. |
| `notify:<text>` | Desktop notification, fire-and-forget | `osascript` (macOS), `notify-send` (Linux), WinRT toast via PowerShell (Windows). Windows may suppress toasts under Focus Assist. |
| `file:<path>` | Writes aggregate status JSON (state, updated_at, event, sessions) | The SD-card story: point it at any mounted volume. Cheap, one-way, fine for a status page or a device that reads it later. |
| `exec:<command>` | Runs a shell command with `TRING_*` env vars | The escape hatch: Telegram, Slack, Home Assistant, OBS, smart plugs, Stream Deck, anything. |
| `osc:progress` | Terminal tab/taskbar progress via OSC `9;4` | Working = indeterminate, waiting = paused 100%, error = red 100%, done = cleared. Works in Windows Terminal, WezTerm, Ghostty. No-op unless stdout is a terminal. |
| `osc:notify` | Terminal notification via OSC `777` | No-op unless stdout is a terminal. Use with `tring run` or `tring watch`. |
| `webhook:<url>` | `POST` JSON event to any URL (`--features http`) | Payload: `{agent, session, state, message, duration_ms, ts, aggregate}`. Synchronous with a 5 s timeout. |
| `ntfy:<topic-or-url>` | Phone push via [ntfy](https://ntfy.sh) (`--features http`) | No account needed. `ntfy:<topic>` posts to `https://ntfy.sh/<topic>`; a full URL works for self-hosted. Treat the topic name like a password. Synchronous with a 5 s timeout. |
| `serial:<port\|auto>:<payload>` | Writes payload to a serial port at 115200 (`--features serial`) | `auto` picks the first USB serial device. Use `\n` for a newline. No custom USB protocol or driver. |

`webhook:` and `ntfy:` run synchronously inside `tring event`, with a 5 s timeout per request.
A slow endpoint can therefore delay a hook by up to 5 s; if your agent waits on hooks, point it at a
fast local endpoint or run the network call yourself in the background via `exec:`.

Deliberately **not** supported: raw 802.11 tricks (use HTTP/MQTT over your LAN) and USB mass-storage
emulation in the core (firmware job).

### State model

Each event writes `sessions/<session>.json` under `%LOCALAPPDATA%\tring\state` (Windows) or
`$XDG_STATE_HOME/tring` / `~/.local/state/tring`. Aggregate folding, most urgent first:

```text
any waiting → waiting      (needs you)
else any working → working
else any error → error
else any done → done
else idle
```

Sessions older than `stale_after_secs` drop out, so a killed agent cannot leave a stuck "working"
light forever. `tring status --json` is machine-readable for a status bar, tmux, or a tiny web page.

### Desktop dot overlay (Windows, macOS, Linux/X11)

Builds with `--features overlay` (including the release archives) show one dot per active session
near the bottom-right of the display work area, above the taskbar or Dock (on X11, the current
desktop's EWMH `_NET_WORKAREA`, falling back to the root window):

| State | Dot | Visibility |
| --- | --- | --- |
| `working` | blue | while the session is not stale |
| `waiting` | amber | while the session is not stale |
| `error` | red | while the session is not stale |
| `done` | green | for `done_hold_ms` (default 8 s), then disappears |

The overlay reads the same session JSON files as `tring status`; no extra agent integration is
needed. Dots are arranged in a compact row with stable ordering and scale with display DPI (logical
pixels on Windows, logical points on macOS so Retina displays stay sharp, and `Xft.dpi` on X11 when
set). Dots are plain colored discs with no outline. The window is transparent, borderless,
always-on-top, click-through, non-activating and hidden from the taskbar, so it never steals focus
or blocks clicks. macOS uses an AppKit accessory window that joins all Spaces, including over
full-screen apps. Linux/BSD uses an override-redirect X11 window with Shape masks for the circular
bounding region and an empty input region, so it needs no compositor or ARGB visual and also works
under XWayland; X11 core arc drawing means its edges are not anti-aliased. Native Wayland-only
sessions without an X11 `DISPLAY` have no overlay yet. Exclusive-fullscreen games can still cover
any topmost window; that is an operating-system limitation.

The first event auto-starts one overlay process (a Windows named mutex on Windows, a `flock` lock
file in the state directory on Unix prevents duplicates), and the process exits automatically once
no dots remain. `tring overlay` runs it manually; it exits when there is nothing to show. Set
`TRING_NO_OVERLAY=1` to disable auto-start. `tring doctor` reports the feature, backend and
`[overlay]` settings.

### Tray quick settings (Windows, macOS, Linux)

Builds with `--features tray` (including the release archives) add `tring tray`: a small native
tray/menu-bar process with no WebView and no Tauri runtime. Right-click (Windows) or click the
status item (macOS) or tray icon (Linux/BSD StatusNotifierItem) to:

- toggle status dots (`[overlay] enabled`)
- choose dot size, gap, margin, done-hold timeout, stale-session timeout and debounce presets
- send a test event, clear stuck sessions, open `config.toml`, or quit

Every change rewrites only the matching key in `config.toml` with `toml_edit`, so comments,
formatting and rules are preserved. The tray process does not replace the one-shot event path; it
runs only while you keep `tring tray` open. To bring the icon back automatically after a reboot,
check **Start at login** in the tray menu or run:

```bash
tring tray --install-startup
tring tray --uninstall-startup   # remove it
```

This records `tring tray` in the user's login items: the `HKCU` Run key on Windows, a LaunchAgent
in `~/Library/LaunchAgents` on macOS, or an XDG autostart `.desktop` entry on Linux/BSD. On Windows
the login-started tray detaches its console so no terminal window stays open. Normal
commands and event hooks never register startup entries. `tring doctor` reports the `tray` feature,
backend and `start_at_login` state.

Platform details:

- **Windows:** native notification area via Win32 (`tray-icon`); may appear inside the `^` overflow
  area. The icon uses a fixed notification-area identity so Windows remembers the user's show/hide
  choice across updates, and `tring tray` retries registration if Explorer is not ready at login or
  restarts later. A second `tring tray` exits instead of creating a duplicate icon.
- **macOS:** `NSStatusItem` menu in the menu bar (accessory app, no Dock icon); users can hide it
  via System Settings → Menu Bar.
- **Linux/BSD:** StatusNotifierItem over D-Bus (`ksni`); works on KDE Plasma, XFCE and Ubuntu's
  pre-enabled AppIndicator extension. Plain GNOME without that extension has no tray host, so use
  `config.toml` / `tring clear` there. Source builds on Linux need `libdbus-1-dev` at build time
  (the shipped binary links the vendored libdbus statically).

Overlay config changes are picked up by a running overlay process within about a second; changes to
timeouts/debounce apply to new events immediately. If you hide the tray icon or run on plain GNOME,
editing `config.toml` directly always works.

## Hardware: ESP32 over USB serial

No custom protocol, no drivers. Flash
[`firmware/esp32_serial/esp32_serial.ino`](firmware/esp32_serial/esp32_serial.ino), plug the board
in, and add:

```toml
[[rule]]
on = "*"
do = ["serial:auto:STATE:{state}\n"]
```

The sketch reads `STATE:<name>` lines and drives a NeoPixel: blue pulse = working, amber blink =
waiting, green = done, red = error, off = idle. Any board with a USB-serial bridge works, including
a Pi Pico or a plain Arduino.

## Security and privacy

- **No telemetry, no analytics, no auto-updater, no hidden network calls.** Outbound requests
  happen only for outputs you configured yourself (`webhook:`, `ntfy:`), when you explicitly run
  `tring -v`, `tring version` or `tring update`, or when you opt into
  `[update] check = "daily" | "weekly"`. `tring` never downloads or replaces its own binary.
- **`exec:` runs your own shell commands from your own config.** Event fields — including
  `{message}`, which an agent can influence — are substituted into the command string, so do not
  interpolate `{message}` into a shell command unless you control it.
- **Secrets never belong in a git checkout.** `.env`, key material and local configs are
  git-ignored; CI runs a [gitleaks](https://github.com/gitleaks/gitleaks) secret scan on every PR
  and push (with custom rules for machine paths and real ntfy topics), and the repository has
  secret scanning with push protection enabled.
- **Least privilege in CI.** Workflows run with `contents: read` by default; only the release job
  gets `contents: write`, and no workflow uses `pull_request_target` or runs PR code with secrets.
- Please **redact config snippets and logs** before posting them in an issue. Report vulnerabilities
  privately via [SECURITY.md](SECURITY.md).

## Contributing

Issues and pull requests from anyone are welcome. Only the maintainer
([@oxamila](https://github.com/oxamila)) reviews and merges. Read
[CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) (rules for AI coding agents) before
opening a PR. Releases are cut from `v*` tags — see [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md).

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features http,serial,overlay,tray,update -- -D warnings
cargo test --release --features http,serial,overlay,tray,update
cargo test --release

# When touching npm/ or scripts/
npm ci
npm run typecheck
npm run build
```

## License

[MIT](LICENSE) © oxamila. Changes are listed in [CHANGELOG.md](CHANGELOG.md).
