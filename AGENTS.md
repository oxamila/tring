# AGENTS.md — rules for AI coding agents and automation

This file applies to every coding agent (Claude Code, Codex, OpenCode, Cursor, Copilot, Aider, …)
and every automated script working in this repository. Read it before changing anything.

## Project in one paragraph

`tring` is a tiny, daemonless status indicator for coding agents. Hooks (or the `run` wrapper, or
`watch`) call the `tring` binary; it fans the event out to sound, desktop notifications, phone push,
files, webhooks and a serial port. Core is Rust (`src/`), the npm/Bun launcher is `npm/`, hardware
example is `firmware/`. There is no server, no telemetry, and no network call unless the user
configures one.

## Hard rules — NEVER violate

1. **Never commit or push secrets.** This includes API keys, access tokens, passwords, private keys,
   signing certificates, `.env` files, credential files, CI secrets, webhook URLs containing tokens,
   and real `ntfy` topics. Use `${{ secrets.NAME }}` in workflows and document only the variable name.
2. **Never commit personal or machine-identifying data.** No real names, personal email addresses,
   machine-specific home paths (a path containing a real username), private IPs, internal hostnames,
   SSH fingerprints, or screenshots containing any of these. Use `~`, `%APPDATA%`, `<name>` etc.
3. **Never commit "structure information" from a private machine.** No absolute paths, private
   directory listings, internal URLs, org-internal repository names, or config dumps from a real
   setup. Examples in docs and tests must be generic or use `tring`'s own temp-dir helpers.
4. **Never weaken the security controls.** Do not edit or delete `.github/CODEOWNERS`, branch
   protection, `.gitleaks.toml`, the `secrets` CI job, or workflow `permissions:` to broaden access.
   Do not add `pull_request_target` workflows that check out or execute PR code. Do not add
   `write` permissions beyond what a job actually needs (releases: `contents: write` only).
5. **Never run destructive git operations on shared history**: no force-push to `main` or other
   shared branches, no rewriting published tags, no deleting releases.
6. **Never add telemetry, analytics, auto-updaters, or hidden network calls.** Every outbound
   request must happen because the user configured that output in their own `config.toml`.
7. **Never hardcode user-specific behavior** in the binary (paths, agent names as special cases,
   editor assumptions). Agents are data, not code branches.
8. **If you find a committed secret**, stop, do not push, and tell the user. Rotation is the only
   real fix; deleting the commit is not enough. If it already reached GitHub, report it through
   GitHub's private vulnerability reporting as described in `SECURITY.md`.

## Before you open a pull request

Run and make pass (CI runs these on Linux, Windows and macOS, plus the minimal default build):

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features http,serial,overlay,tray,update -- -D warnings
cargo test --release --features http,serial,overlay,tray,update
cargo test --release
```

Also, when changing `npm/` or `scripts/`:

```bash
npm ci
npm run typecheck
npm run build
```

Repo-wide rules:

- Update `CHANGELOG.md` under `[Unreleased]` for user-visible changes.
- Update `README.md` (and `tring init <agent>` help text) when adding a command, output, config
  key or agent target.
- Bump versions in **both** `Cargo.toml` and `npm/package.json` together when releasing. Never
  commit a `v*` tag whose version differs from those two files.
- Add or extend tests in `tests/cli.rs` for behavior changes. Tests must use isolated
  `TRING_CONFIG_DIR` / `TRING_STATE_DIR` temp dirs and must not touch the real home directory.
- Tests are for development only, never a user-facing feature. Keep them in `#[cfg(test)]` modules
  and `tests/`, out of the published crate (`Cargo.toml` excludes `/tests`) and the npm package
  (`files: ["bin/"]`). Do not add test-only CLI flags, commands, env vars, fixtures or docs; normal
  commands must not depend on test scaffolding.
- Keep `git diff` free of formatting noise (`cargo fmt`).

## Code conventions

- **Binary size and startup time are features.** The default build (no features) is under 1 MB and
  must stay dependency-light: `serde`, `serde_json`, `toml`, `clap` only. Anything heavier goes
  behind a cargo feature (`http`, `serial`, …) and is listed in `[features]`.
- No daemon in the core. Events are one-shot process invocations. State lives as per-session JSON
  files (`event.rs`); aggregate state is computed on read.
- No audio/notification libraries. Play sound through platform tools (`winmm` FFI on Windows,
  `afplay`, `pw-play`/`paplay`/`aplay`) and notify through `osascript` / `notify-send` / PowerShell.
- Never panic on user input: config errors, missing files, failed outputs and bad hook JSON must
  print a short message and exit gracefully. Hook runs must never fail the agent (exit code 0 from
  `emit`).
- Cross-platform: gate OS-specific code with `#[cfg(...)]`, keep `cargo clippy` clean on all three
  OSes, and do not use `unwrap()` on paths derived from config or environment.
- Output specs are `kind:value` strings (`sound:`, `notify:`, `file:`, `exec:`, `osc:`, `webhook:`,
  `ntfy:`, `serial:`). `exec:` and `osc:` are the only places that touch a shell or escape codes;
  `osc:` must stay gated on `stdout().is_terminal()`.
- `exec:` substitutes event fields (including a message that can come from an agent) into a shell
  command. Do not make that worse — never route network input or another agent's stdout into a
  command, and keep the warning in the docs.
- Node-side sources are TypeScript (`npm/src/`, `scripts/`). Do not commit compiled outputs
  (`npm/bin/`, `scripts/*.js`); run `npm run build` to generate them.
- The OpenCode plugin (`init.rs`, `apply_opencode`) must stay a plain `{ id, setup }` object with
  no imports from OpenCode packages, spawn the binary detached, and never block the event loop.
- Accessibility and plain language: docs are user-facing; keep them accurate and free of hype.

## Rust style and clean code

Write code a person can read and maintain without extra context. Boring, explicit code wins over
clever shortcuts.

- **Readable first.** Use clear names, small focused functions, early returns and shallow nesting.
  Keep control flow obvious; avoid dense one-liners and premature abstractions. Extract a helper
  when a function gets long or logic repeats, not just to shorten it.
- **Borrow before cloning.** Take `&str`, `&[T]`, `&Path`, `&T` when ownership is not needed; clone
  only when the value must be stored or moved. Pass small `Copy` values by value. Use `Cow` when
  ownership is genuinely conditional.
- **Errors, not panics.** Return `Result<T, E>` for fallible work, propagate with `?`, and add
  context where a user sees the message. Never use `unwrap()` / `expect()` / `panic!` outside
  tests unless a failed invariant makes continuing impossible (document why). Keep user-facing
  errors short and actionable.
- **Stay dependency-light.** Prefer the existing `Result<T, String>` style and small enums over
  adding `anyhow` / `thiserror` to the default binary. Do not add an async runtime (Tokio, etc.);
  the event path is synchronous and one-shot. Any new dependency must be behind a cargo feature
  and justified by a concrete capability.
- **Model states explicitly.** Use enums instead of `String`/boolean combinations, use exhaustive
  `match` for domain logic, and avoid `_ =>` catch-alls that would silently swallow a new variant.
  Make invalid states unrepresentable where practical.
- **Minimal public surface.** Keep types, functions and modules private unless another module
  needs them; group related code in the same module. Prefer reusable pure helpers for platform
  logic so tests run everywhere.
- **Comments explain why.** `//` comments cover rationale, quirks and safety notes; `///` covers
  public behavior and usage. Do not restate the code, leave commented-out code behind, or add
  noise. Link open work as `TODO(#issue): ...`.
- **Lints with intent.** Keep `cargo clippy -- -D warnings` clean. Avoid `#[allow(...)]`; when a
  platform or test helper truly needs it, keep it narrow and add a short reason comment.
- **Tests describe behavior.** Use descriptive test names, cover success, edge and error cases,
  and keep each test focused. Tests remain development-only (see repo-wide rules).

## Repo map

| Path | What |
| --- | --- |
| `src/main.rs` | CLI, `run` wrapper, `watch` wiring, `emit` + debounce |
| `src/config.rs` | TOML config, rules, built-in default config |
| `src/event.rs` | Event/State model, session store, aggregate folding |
| `src/output.rs` | Output dispatch: sound, notify, file, exec, osc, webhook, ntfy, serial |
| `src/overlay.rs` | Overlay state snapshot, colors, layout model; Windows backend in `src/overlay/win.rs` |
| `src/init.rs` | `init` snippets, Claude settings merge, OpenCode plugin install |
| `src/watch.rs` | Process-table polling (`tring watch`) |
| `tests/cli.rs` | End-to-end tests against the compiled binary |
| `npm/` | Wrapper package (`package.json`, TypeScript launcher in `src/tring.ts`; compiled `bin/tring.js` is git-ignored) |
| `scripts/stage-npm.ts` | Stage a built binary as `@oxamila/tring-<platform>` (compiled to git-ignored `scripts/stage-npm.js`) |
| `package.json`, `tsconfig.*.json` | Build-only TypeScript tooling for the npm launcher and staging script |
| `firmware/esp32_serial/` | ESP32 NeoPixel example for the `serial:` output |
| `.github/` | CI, release workflow, templates, CODEOWNERS |
| `docs/` | Distribution notes |

## Git and PR etiquette

- Work on a branch, never directly on `main`. Open a PR; the maintainer (`@oxamila`) is the only
  reviewer and the only person who merges.
- Squash-merge is the only merge method.
- Commit messages must follow the Conventional Commits specification:
  `<type>[optional scope]: <description>` (for example `fix(npm): keep Unix binaries executable`).
  Use the common types (`feat`, `fix`, `docs`, `test`, `refactor`, `build`, `ci`, `chore`), keep
  the description imperative and short, and mark breaking changes with `!` or a
  `BREAKING CHANGE:` footer. This keeps history readable and supports automated changelogs and
  versioning. No secrets, tokens, or personal data in commit messages, branch names, or tags.
- Do not add third-party actions without a pinned major version and a clear need; prefer the
  GitHub-maintained (`actions/*`) and well-known (`dtolnay/rust-toolchain`, `Swatinem/rust-cache`,
  `gitleaks/gitleaks-action`) actions already in use.
- Do not commit generated artifacts (`target/`, `npm/platforms/`, `node_modules/`).
