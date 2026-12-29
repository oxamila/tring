# Summary

<!-- What does this PR change, and why? Link the issue: "Fixes #123" -->

## Type of change

- [ ] Bug fix
- [ ] New output / agent integration
- [ ] Documentation
- [ ] CI / repository tooling
- [ ] Refactor (no behavior change)

## How it was tested

<!-- Commands you ran, OS you used, and anything you could not test (e.g. no ESP32 at hand). -->

```text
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

Read [CONTRIBUTING.md](CONTRIBUTING.md) for the full contributor workflow and review rules.

## Checklist

- [ ] Tests added or updated for behavior changes (in `tests/cli.rs` or unit tests)
- [ ] `CHANGELOG.md` updated under `[Unreleased]` for user-visible changes
- [ ] `README.md` / `tring init` help updated for new commands, outputs, config keys or agents
- [ ] Works cross-platform (no unguarded OS-specific code; no new `unwrap()` on user input)
- [ ] **No secrets, tokens, `.env` files, personal data, machine paths, or private network details**
      are in this PR, its commits, or its screenshots
- [ ] **No weakening of security controls** (CODEOWNERS, branch protection, `.gitleaks.toml`,
      the `secrets` CI job, workflow `permissions`)
- [ ] I understand that only the maintainer (`@oxamila`) reviews and merges PRs
