# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

[Unreleased]: https://github.com/oxamila/tring/compare/v0.1.3...HEAD
[0.1.3]: https://github.com/oxamila/tring/releases/tag/v0.1.3
[0.1.2]: https://github.com/oxamila/tring/releases/tag/v0.1.2
[0.1.1]: https://github.com/oxamila/tring/releases/tag/v0.1.1
[0.1.0]: https://github.com/oxamila/tring/releases/tag/v0.1.0
