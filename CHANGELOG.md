# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `tring uninstall [--dry-run] [--yes]` stops running `tring tray`/`tring overlay` processes,
  removes the start-at-login entry, removes tring's config, sounds and state directories, and
  surgically removes tring hooks, plugins and `.bak` backups from Claude Code, Codex, Gemini, Qwen,
  Droid, Cursor, Copilot, Crush, OpenCode and Pi while keeping unrelated settings and files in
  overridden/shared directories. It never deletes its own binary; it prints the package-manager
  uninstall command or the path to remove manually.
- Tray start-at-login: the tray menu has a **Start at login** checkbox and
  `tring tray --install-startup` / `tring tray --uninstall-startup` register or remove the login
  entry (Windows `HKCU` Run key, macOS LaunchAgent in `~/Library/LaunchAgents`, Linux/BSD XDG
  autostart `.desktop` entry). This keeps the icon visible after a reboot instead of requiring a
  manual `tring tray` launch. `tring doctor` reports `start_at_login=yes|no|unavailable`; hooks and
  normal commands never create startup entries.
- Update reporting with no auto-updater: `tring -v` / `tring version` print the version, target,
  install method and live update status; `tring update [stable|beta|alpha] [--version X] [--check]
  [--json]` prints the exact manual upgrade command for the detected install (npm, Bun, pnpm, Yarn,
  Cargo, Homebrew, Scoop, winget, Chocolatey, Nix, or a release URL for archive/system installs).
  Never downloads or replaces the binary. Gated behind the optional `update` feature and included in
  release builds. Optional `[update] check = "off" | "daily" | "weekly"` refreshes a cached result
  from `status`/`doctor`/`init`/`test` only; hooks, `event`, `run`, `watch`, `overlay`, `tray` and
  `clear` never check or show notices. `TRING_INSTALL_METHOD` from the npm launcher improves install
  detection. `tring -V`/`--version` remain the one-line version.
- Pi coding-agent integration: `tring init pi --apply` installs a global Pi extension at
  `$PI_CODING_AGENT_DIR/extensions/tring/index.ts` (default `~/.pi/agent/extensions/tring/index.ts`)
  that maps Pi's lifecycle events to status dots (`agent_start` → `working`,
  `ui_prompt_start`/`ui_prompt_end` → `waiting`/`working`, `agent_settled` → `done`, and clears an
  active session on shutdown). `tring init pi` prints the snippet, and `tring watch` now detects
  running `pi` processes.
- Native hook installation via `tring init <agent> --apply` for Codex CLI (`~/.codex/hooks.json`),
  Gemini CLI (`~/.gemini/settings.json`), Qwen Code (`~/.qwen/settings.json`), Droid
  (`~/.factory/hooks.json`), Cursor (`~/.cursor/hooks.json`), GitHub Copilot CLI
  (`~/.copilot/hooks/tring.json`) and Crush (`~/.config/crush/crushrc`). Existing config entries are
  preserved, backups are written and re-running is idempotent. `tring event --from-stdin` now also
  reads `sessionId`, `conversation_id` and `taskId` session fields, and `tring init` snippets/help
  list the new targets.
- Native macOS (AppKit) and Linux/BSD X11 (including XWayland) backends for the optional `overlay`
  feature, so always-on-top status dots now work on all three release platforms. macOS uses a
  borderless non-activating accessory window that joins all Spaces; X11 uses an override-redirect
  window with Shape masks for click-through dots and core X11 drawing (no compositor required).
  Unix builds use a state-directory `flock` lock file for singleton auto-start and detached
  spawning; `TRING_NO_OVERLAY=1` still disables auto-start. Native Wayland-only sessions without
  an X11 `DISPLAY` do not auto-start the overlay yet.
- `tring clear [--agent X] [--session S] [--from-stdin]` removes recorded session state so stuck
  overlay dots disappear immediately, without waiting for `general.stale_after_secs`.
- Optional `tray` Cargo feature (included in release builds) adding `tring tray`: a native
  tray/menu-bar quick-settings process with a small menu to toggle status dots, pick dot/gap/
  margin/done-hold/stale/debounce presets, send a test event, clear stuck sessions, open
  `config.toml` or quit. Windows/macOS use `tray-icon`/`muda` (Win32 notification area and AppKit
  `NSStatusItem`); Linux/BSD uses StatusNotifierItem over D-Bus (`ksni`, with vendored libdbus linked
  statically). Config edits use `toml_edit` and preserve comments and rules; running overlays reload
  config changes within about a second. `tring doctor` reports the tray feature and backend; the
  default no-feature build stays unchanged.

### Changed

- The minimum Rust version is now 1.92 because the tray backend uses `tray-icon` 0.27.

- Release tags now publish the npm packages automatically from `.github/workflows/release.yml`:
  the `publish-npm` job stages every platform package from the release archives on Linux (so Unix
  binaries keep their executable bit), verifies the packed tarballs, publishes the platform
  packages first and then `@oxamila/tring`, and uses the `alpha`/`beta` dist-tags for prerelease
  versions while stable releases update `latest`.

- Maintain the npm launcher and staging script as TypeScript (`npm/src/tring.ts`,
  `scripts/stage-npm.ts`); compiled JavaScript is built into git-ignored paths by
  `npm run build` and npm's `prepack` hook. Published packages still run on Node 18+ and Bun.

- Publish the npm wrapper as `@oxamila/tring` (npm rejects unscoped `tring` as too similar to
  existing names); update install commands and the `npm publish` docs to run from inside `npm/`.

### Fixed

- `tring init --apply` now validates targets before writing anything: unknown targets and
  manual-only targets (`aider`, `windsurf`, `vscode`) exit non-zero with an explanation, malformed
  existing hook entries are reported instead of silently skipped, and hook detection only matches
  actual `tring event`/`tring clear` commands. Existing configs are backed up once (the original
  `.bak` is never overwritten), new files no longer claim a false backup, and agent config files
  are written atomically.
- Generated OpenCode and Pi plugins now serialize `tring` invocations per session so rapid event
  transitions are delivered in order.
- `webhook:` and `ntfy:` `User-Agent` headers now report the actual version instead of `tring/0.1`,
  and the README explains that both outputs run synchronously with a 5 s timeout.
- Session state is keyed by agent and a hash of the raw session id, so identical session ids across
  agents and ids that collapse to the same sanitized filename no longer overwrite each other;
  `tring clear` now filters by the parsed event's agent/session.
- `tring uninstall` now removes a tring-generated `status.json` from the config directory and finds
  `tring tray`/`tring overlay` processes even when their PID files are missing or stale, warning if
  the process table cannot be scanned.
- Quitting the Linux tray now shuts down the D-Bus service so the PID-file guard drops cleanly and
  `tray.pid` is removed.
- Windows `tring tray` started at login now detaches its own console, so no terminal window stays
  open and closing that window can no longer terminate the tray and remove its icon. A tray started
  from an existing terminal keeps that terminal attached.
- Help text and README wording now match actual behavior: `tring sounds` only writes missing
  bundled chimes, known init targets include `windsurf` and `vscode`, and the Linux audio fallback
  lists `ffplay`.
- Windows tray reliability: the icon now uses a fixed notification-area GUID with `tray-icon`
  0.27 (so Windows remembers its show/hide preference), macOS saves the menu-bar position, and
  `tring tray` probes for the icon and re-registers it when Explorer was not ready at login or
  restarts. A second `tring tray` exits instead of racing the first one, and tray/overlay processes
  record PID files so `tring uninstall` can stop them reliably.
- `tring test` now extracts the bundled sounds on first run instead of failing on a fresh install,
  prints an actionable hint (`tring sounds` or `tring init --apply`) when a configured sound file
  is missing, and exits non-zero without printing the success line when any output fails.
  `tring test --dry-run` reports missing files without writing anything.
- npm platform packages published for Linux and macOS now stay executable. Staging on Linux/macOS
  fails if the executable bit could not be applied, the release workflow checks the packed tarball
  mode before publishing, and the launcher restores the executable bit on Unix when the installed
  binary lacks it.
- Claude Code integration now also wires `StopFailure` (quota/API errors) to `error`, `Interrupt`
  to `done`, and `SessionEnd` to `tring clear --from-stdin`. Turns that end without `Stop` no
  longer leave the overlay showing a blue `working` dot until the session goes stale.

## [0.2.2] - 2026-12-19

### Changed

- Overlay dots are now plain anti-aliased colored discs without the outer dark halo or white
  outline ring.

## [0.2.1] - 2026-12-19

### Fixed

- Overlay dots now re-assert topmost z-order while visible, so always-on-top
  fullscreen windows such as video players no longer keep covering the dots when
  they enter the topmost band after the overlay has appeared. Truly exclusive
  fullscreen modes can still cover topmost windows by design of the OS.

## [0.2.0] - 2026-12-19

### Added

- Optional `overlay` Cargo feature (included in release builds) that shows one small
  always-on-top, click-through, non-activating status dot per active agent session near the
  bottom-right of the primary display work area (Windows native; non-Windows builds compile a
  clean stub). Dots use blue for `working`, amber for `waiting`, red for `error` and green for
  `done`; done dots disappear after `overlay.done_hold_ms` (default 8 s), stale sessions are
  ignored, and the overlay hides/exits when no visible sessions remain.
- `tring overlay` command and automatic singleton start from events via a Windows named mutex.
  New `[overlay]` config keys: `enabled`, `dot_px`, `gap_px`, `margin_px`, `done_hold_ms`.
  `tring doctor` reports overlay feature, backend and settings; `TRING_NO_OVERLAY=1` disables
  auto-start.

## [0.1.4] - 2026-12-19

### Fixed

- Hook-style `tring event` runs now exit 0 and print a short error even when the config is
  invalid or unreadable, so a local config mistake cannot fail the agent. `doctor` and
  `status` still report config errors; unknown rule `on = "..."` states are now rejected
  instead of silently never matching.
- Template placeholders are expanded in one pass, so `{config}` or `{agent}` inside an event
  message stays literal instead of being expanded again into paths or fields.
- `tring run --dry-run` no longer executes the wrapped command; it prints planned outputs and
  the command only.
- Terminal-facing text (`osc:`, `status`, `--dry-run`) strips control characters, and OSC
  fields are capped in length, so agent-supplied messages cannot inject terminal escapes.
- Session and `file:` status writes use a temp file + rename to avoid readers seeing partial
  JSON.
- `tring init cursor` (and windsurf/copilot/vscode) no longer describes `tring watch` as a
  planned roadmap item.
- npm staging no longer falls back to the host binary when staging another target, and the
  release workflow now verifies every `optionalDependencies` version matches the release.

## [0.1.3] - 2026-12-19

### Fixed

- OpenCode plugin now maps `session.execution.started` to `working`,
  `session.execution.succeeded` / `session.execution.interrupted` to `done`, and
  `session.execution.failed` to `error`. OpenCode 2.6.4 marks the end of a turn with
  `session.execution.succeeded` and does not always emit `session.idle` or
  `session.status(idle)`, so the completion sound was never triggered.

## [0.1.2] - 2026-12-19

### Fixed

- OpenCode plugin now works with the current OpenCode 2.x event stream. It reads event fields
  from `event.data` and maps the real event names (`session.step.started`, `session.idle`,
  `session.status`, `session.step.failed`, `permission.asked`/`replied`,
  `form.created`/`replied`/`cancelled`), while keeping the older `session.next.*` and
  `question.*` mappings. It also subscribes without an event-type filter, so the server no
  longer drops unknown event names, and coalesces duplicate states within one second.

## [0.1.1] - 2026-12-19

### Fixed

- Windows sound output now passes `SND_FILENAME` to `PlaySoundW` and blocks until playback
  finishes (instead of treating the path as an alias and playing asynchronously), so `tring test`
  and hook events actually play the configured `.wav` files.
- npm platform packages are published under the `@oxamila` scope (`@oxamila/tring-<platform>`)
  because the account does not own the `@tring` org.

## [0.1.0] - 2026-12-19

First public release.

### Added

- Single-binary, daemonless CLI (`tring`) for coding-agent status events: `working`, `waiting`,
  `done`, `error`.
- Input methods: direct `tring event`, the `tring run -- <command>` process wrapper, `--from-stdin`
  for hook payloads carrying `session_id`, and `tring watch` process polling for agents without hooks.
- Outputs configured as strings in `config.toml`: `sound:`, `notify:`, `file:`, `exec:`,
  `osc:progress`, `osc:notify`, plus feature-gated `webhook:`, `ntfy:` and `serial:`.
- Per-session state files with stale-session expiry (`stale_after_secs`) and aggregate state
  folding (waiting > working > error > done > idle).
- Per-session debounce of repeated identical events (`debounce_ms`, default 1500).
- Bundled chimes for `done`, `error`, `waiting` and `working` embedded in the binary.
- `tring init` integration snippets and `--apply` for Claude Code hooks (`~/.claude/settings.json`)
  and the OpenCode V2 plugin (`~/.config/opencode/plugins/tring/index.ts` + `opencode.jsonc`),
  both with backups and idempotent merges.
- `tring doctor`, `tring status [--json]`, `tring test`, `tring sounds`.
- ESP32/NeoPixel firmware example for the USB-serial output.
- npm/Bun launcher package (`npm/`) with per-platform packages (`@oxamila/tring-<os>-<arch>`) and a staging
  script (`scripts/stage-npm.mjs`).
- CI on Linux, Windows and macOS: secret scan, `rustfmt`, `clippy -D warnings`, release-mode tests;
  tag-driven release workflow producing archives and `SHA256SUMS.txt`.

[Unreleased]: https://github.com/oxamila/tring/compare/v0.2.2...HEAD
[0.2.2]: https://github.com/oxamila/tring/releases/tag/v0.2.2
[0.2.1]: https://github.com/oxamila/tring/releases/tag/v0.2.1
[0.2.0]: https://github.com/oxamila/tring/releases/tag/v0.2.0
[0.1.4]: https://github.com/oxamila/tring/releases/tag/v0.1.4
[0.1.3]: https://github.com/oxamila/tring/releases/tag/v0.1.3
[0.1.2]: https://github.com/oxamila/tring/releases/tag/v0.1.2
[0.1.1]: https://github.com/oxamila/tring/releases/tag/v0.1.1
[0.1.0]: https://github.com/oxamila/tring/releases/tag/v0.1.0
