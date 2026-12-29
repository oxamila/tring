# Contributing to tring

Thanks for wanting to improve tring. Issues and pull requests from anyone are welcome. The
maintainer ([@oxamila](https://github.com/oxamila)) is the only reviewer and the only person who
merges.

## Ways to contribute

- **Report a bug:** open an issue using the bug report template. Include the `tring --version`
  output, your OS, the steps to reproduce, expected vs. actual behavior, and redacted config or logs.
- **Request a feature:** open an issue using the feature request template and explain the problem
  you want to solve.
- **Send a change:** fix a bug, add an output or agent integration, improve docs, or add tests, then
  open a pull request as described below.
- **Report a security problem:** follow [SECURITY.md](SECURITY.md). Do not open a public issue for
  vulnerabilities.

## Ground rules

- **Never post secrets or personal data** in an issue, PR, commit, branch name, or screenshot. That
  includes API keys, tokens, passwords, `.env` contents, private keys, real `ntfy` topics, your real
  name or email if you do not want it public, and machine paths containing your username. Redact
  examples with placeholders such as `~`, `<topic>`, or `sk-…`.
- **If you accidentally committed a secret**, stop and tell the maintainer privately. Rotate the
  credential; deleting a commit is not enough because history and forks may keep it.
- **Be decent to each other.** Participation is covered by
  [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- **Do not weaken repository security controls:** do not edit `.github/CODEOWNERS`, branch
  protection, `.gitleaks.toml`, the `secrets` CI job, or workflow `permissions` to broaden access.
  Do not add `pull_request_target` workflows that run PR code. Releases receive `contents: write`
  only in the release job.
- **Do not rewrite shared history:** never force-push `main` or shared branches, never rewrite
  published tags, and never delete releases.
- **AI coding agents** must read and follow [AGENTS.md](AGENTS.md) before changing anything.

## Development setup

1. Fork the repository on GitHub, then clone your fork and add the upstream remote:

   ```bash
   git clone https://github.com/<your-account>/tring.git
   cd tring
   git remote add upstream https://github.com/oxamila/tring.git
   ```

2. Install Rust 1.92 or newer (stable toolchain). Node 18+ with npm (and/or Bun 1.1+) is optional
   and only needed for the TypeScript npm launcher (`npm/src/tring.ts`) and staging script
   (`scripts/stage-npm.ts`).
   - On Linux, the `serial` feature needs `pkg-config` and `libudev-dev`, and the `tray` feature
     needs `libdbus-1-dev` at build time (libdbus is linked statically); audio uses
     `pw-play`, `paplay`, or `aplay`; notifications use `notify-send`.
3. Build and test:

   ```bash
   cargo build --release --features http,serial,overlay,tray,update
   cargo test --release --features http,serial,overlay,tray,update
   npm ci
   npm run typecheck
   npm run build
   ```

The npm source files are TypeScript; `npm run build` compiles them into git-ignored
`npm/bin/tring.js` and `scripts/stage-npm.js` for Node 18+ and Bun. Never commit those compiled
outputs.

The `http`, `serial`, `overlay`, `tray`, and `update` features are optional. The default build
must stay small and dependency-light (`cargo test --release` covers it). `update` reuses `ureq`
from `http` and only checks GitHub Releases to print a manual upgrade command; it never downloads
or replaces the binary. The `overlay` backend is native on
Windows (Win32), macOS (AppKit) and Linux/BSD X11 (including XWayland); the `tray` backend is native
on Windows/macOS (`tray-icon`/`muda`) and Linux/BSD (`ksni` StatusNotifierItem). Other platforms
compile them as unavailable stubs and still share the model tests.

### Sandbox your manual tests

Never point a test run at your real home directory or agent configuration. Use isolated directories,
for example:

```bash
export TRING_CONFIG_DIR=/tmp/tring-dev/config
export TRING_STATE_DIR=/tmp/tring-dev/state
```

```powershell
$env:TRING_CONFIG_DIR = "$env:TEMP\tring-dev\config"
$env:TRING_STATE_DIR = "$env:TEMP\tring-dev\state"
```

Then try commands such as:

```bash
cargo run -- init --apply
cargo run -- event done --agent demo --dry-run
```

Integration tests in `tests/cli.rs` must use isolated `TRING_CONFIG_DIR` and `TRING_STATE_DIR`
temp directories (and keep `TRING_NO_OVERLAY=1` so test runs do not spawn a desktop overlay).

## Making a change

1. **Open an issue first** for non-trivial changes so the approach can be agreed before you spend
   time on it.
2. **Create a topic branch from up-to-date `main`:**

   ```bash
   git fetch upstream
   git switch main
   git merge --ff-only upstream/main
   git switch -c fix/short-description
   ```

   Use a short branch name such as `fix/...`, `feat/...`, `docs/...`, or `chore/...`. Do not work
   directly on `main`.
3. **Keep the change focused.** One bug or feature per pull request. Avoid unrelated formatting or
   refactoring noise; run `cargo fmt`.
4. **Conventions:**
   - Cross-platform code: gate OS-specific code with `#[cfg(...)]`, keep `clippy` clean on Linux,
     Windows, and macOS, and never `unwrap()` paths derived from config or environment.
   - Never panic on bad user input: config errors, missing files, failed outputs, and bad hook JSON
     must print a short message and exit gracefully. Hook `event` runs must exit 0.
   - Keep the core binary tiny and dependency-light. New crates need a strong reason and anything
     heavy belongs behind a cargo feature; output kinds are `kind:value` strings.
   - `exec:` and `osc:` are the only places that touch a shell or escape codes; `osc:` stays gated
     on `stdout().is_terminal()`.
   - Agents are data, not code branches. Never add telemetry, analytics, auto-updaters, or hidden
     network calls.
   - Node-side code is TypeScript (`npm/src/`, `scripts/`). Keep `npm/package.json` runtime
     dependency-free; build-only tooling belongs in the root devDependencies. Do not commit
     compiled outputs (`npm/bin/`, `scripts/*.js`).
5. **Tests and docs:**
   - Add or extend tests in `tests/cli.rs` (or unit tests) for behavior changes.
   - Add user-visible changes to `CHANGELOG.md` under `[Unreleased]`.
   - Update `README.md` and `tring init <agent>` help when adding a command, output, config key, or
     agent target.
   - Do not bump versions, create tags, or publish releases in a normal PR; the maintainer handles
     releases from `Cargo.toml` and `npm/package.json`.
   - Do not commit generated artifacts such as `target/`, `npm/platforms/`, `npm/bin/`,
     `scripts/*.js`, or `node_modules/`.

## Before opening a pull request

Run the same checks CI runs and make them pass locally:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features http,serial,overlay,tray,update -- -D warnings
cargo test --release --features http,serial,overlay,tray,update
cargo test --release
npm ci
npm run typecheck
npm run build
```

Check `git diff --check` for whitespace errors and review your diff for secrets or personal paths
before pushing.

## Commit and pull request checklist

- Commit messages follow the Conventional Commits specification:
  `<type>[optional scope]: <description>` (for example `fix(overlay): keep click-through on
  HiDPI`). Use the common types (`feat`, `fix`, `docs`, `test`, `refactor`, `build`, `ci`, `chore`),
  keep the description imperative and short, and mark breaking changes with `!` or a
  `BREAKING CHANGE:` footer. Keep branch names, commit messages, and PR text free of secrets and
  personal data.
- Push your topic branch to your fork and open a pull request against `oxamila/tring:main`. Fill in
  the pull request template and link the issue it fixes (`Fixes #123`) if there is one.
- In the PR description, list the commands you ran, your OS, and anything you could not test (for
  example, no ESP32 or macOS machine).
- Keep the PR branch up to date with `main` when GitHub asks; green CI on an older base is not
  enough because the required check is strict.
- CI must pass. The required `ci` check includes the gitleaks secret scan, `rustfmt`, strict
  `clippy`, tests on Linux, Windows, and macOS for all features and for the minimal default
  build, and the TypeScript typecheck/build/smoke test for the npm launcher and staging script.

## Review, branch protection, and merging

`main` is protected with these rules:

- A pull request is required; reviews from Code Owners are required (currently only `@oxamila`).
- One approving review is required. Approvals from other accounts do not satisfy the Code Owner
  rule.
- Stale reviews are dismissed when new commits are pushed, and the last push must be approved.
- All review conversations must be resolved.
- The `ci` check must pass and the branch must be up to date with `main`.
- Linear history is required; force pushes and branch deletion are blocked.
- Only squash merging is allowed, and merged branches are deleted automatically.
- `@oxamila` has admin bypass for their own PRs and is the only person who merges.

If you are an external contributor, the maintainer is the reviewer. Push follow-up commits to the
same branch and reply to review comments; there is no need to open a new PR. After approval, the
maintainer squash-merges the PR. Do not merge, tag, or release it yourself.

## Releases

Releases are cut by the maintainer from a `v*` tag matching the version in `Cargo.toml` and
`npm/package.json` (see [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md)). Contributors do not need to
create releases, tags, or npm packages.
