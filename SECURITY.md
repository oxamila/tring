# Security Policy

## Supported versions

Only the latest release on `main` (currently the `0.2.x` line) receives security fixes.

## Reporting a vulnerability

**Do not open a public issue for security problems.**

Use GitHub's private vulnerability reporting:

1. Go to the [Security tab](https://github.com/oxamila/tring/security) of this repository.
2. Click **Report a vulnerability**.
3. Describe the impact, the affected version/commit, and the smallest reproduction you can share.

Please remove real secrets, tokens, personal paths and machine names from anything you paste; use
redacted placeholders (`sk-…`, `~`, `<topic>`). You can expect an initial response within about a
week. Once a fix ships, you are welcome to publish a write-up; credit is given unless you prefer
otherwise.

## What counts as a vulnerability

Good candidates:

- A crafted hook payload, config value, event field or file name that leads to command execution
  or data disclosure beyond what the user's own `config.toml` already grants.
- Terminal escape output reaching a non-terminal stream (hook stdout captured by an agent).
- The `init` commands modifying files they should not touch, writing outside the documented paths,
  or losing user data without a backup.
- Secret leakage in logs, status files, the release pipeline, or published artifacts.
- Workflow/CI weaknesses: untrusted PR code running with secrets or write permissions, or
  `pull_request_target` misuse.

## By-design behavior (not a vulnerability)

- **`exec:` / `shell:` outputs execute the user's own shell commands.** A config file is a trusted,
  user-owned file. However, note that `exec:` substitutes event fields, including `{message}`
  which can originate from an agent or hook; do not place untrusted values into `{message}` if
  your `exec:` command quotes them into a shell.
- **`tring run -- <command>` executes whatever you pass on the command line.** That is its purpose.
- **Files written by `file:`** go to the path the user configured, with the user's permissions.
- **The ESP32 serial output** writes plain text lines to the configured port.

## What the project does to keep you safe

- No telemetry, analytics, auto-updater, or unconfigured network calls. Every outbound connection
  is an output the user added to `config.toml`.
- CI runs a gitleaks secret scan on every pull request and push, plus tests on Linux, Windows and
  macOS with dependencies compiled from `Cargo.lock`.
- Repository secret scanning and push protection are enabled on GitHub; actions run with a
  read-only default token, and only the release job receives `contents: write`.
- `init` writes backups (`<file>.bak`) before modifying existing agent configuration files.
