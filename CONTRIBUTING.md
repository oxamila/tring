# Contributing to tring

Thanks for wanting to improve tring. Issues and pull requests from anyone are welcome. The
maintainer (`@oxamila`) is the only reviewer and the only person who merges.

## Ground rules

- **Never post secrets or personal data** in an issue, PR, commit, or discussion. That means API
  keys, tokens, `.env` contents, real `ntfy` topics, private keys, your real name or email if you
  do not want it public, and machine paths that contain your username. Redact config snippets
  (`~`, `<topic>`, `sk-…`) before sharing them.
- Be decent to each other — see [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
- Security issues go through [SECURITY.md](SECURITY.md), never a public issue.
- AI coding agents must follow [AGENTS.md](AGENTS.md).

## Development setup

- Rust 1.75 or newer (stable toolchain).
- Optional: Node 18+ and/or Bun 1.1+ (only for the `npm/` wrapper and its staging script).
- On Linux, the `serial` feature needs `pkg-config` and `libudev-dev`; audio needs `pw-play`,
  `paplay` or `aplay`; notifications need `notify-send`.

```bash
git clone https://github.com/oxamila/tring.git
cd tring
cargo build --release --features http,serial,overlay
cargo test --release --features http,serial,overlay
```

To try your build without touching your real setup, point the binary at a sandbox:

```bash
export TRING_CONFIG_DIR=/tmp/tring-dev/config   # PowerShell: $env:TRING_CONFIG_DIR = ...
export TRING_STATE_DIR=/tmp/tring-dev/state
cargo run -- init --apply
cargo run -- event done --agent demo --dry-run
```

## Before opening a pull request

CI runs these on Linux, Windows and macOS; run them locally first:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --features http,serial,overlay -- -D warnings
cargo test --release --features http,serial,overlay
```

- One focused change per PR; link the issue it fixes if there is one.
- Add a test in `tests/cli.rs` for behavior changes and list user-visible changes in
  `CHANGELOG.md` under `[Unreleased]`.
- Update `README.md` and `tring init <agent>` text when you add a command, output, or agent target.
- Keep the core dependency-light: new crates need a good reason, and anything heavy belongs behind
  a cargo feature.

## Review and merging

1. Fork the repository and push your branch to your fork.
2. Open a pull request against `main` and fill in the template (including the no-secrets checklist).
3. The `ci` check must be green: secret scan, `rustfmt`, `clippy`, and tests on all three OSes.
4. `@oxamila` reviews. Address feedback by pushing more commits to the same branch.
5. `@oxamila` squash-merges. Only the maintainer can approve and merge; approvals from other
   accounts do not satisfy the branch protection rules.

## Releases

Releases are cut by the maintainer from a `v*` tag matching the version in `Cargo.toml` and
`npm/package.json` (see [docs/DISTRIBUTION.md](docs/DISTRIBUTION.md)). Contributors do not need to
create releases or tags.
