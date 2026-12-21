# Distribution and releases

Two channels, one binary: GitHub Releases (automatic) and npm/Bun wrappers (staged in `npm/`).

## 1. GitHub Releases — automated

Pushing a tag `vX.Y.Z` runs `.github/workflows/release.yml`, which:

1. Builds `tring` with `--features http,serial,overlay,tray,update` for
   `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`,
   `x86_64-apple-darwin` and `x86_64-pc-windows-msvc` (the overlay and tray use native backends on
   each released platform: Win32/AppKit/X11 and `tray-icon`/`ksni`).
2. Refuses to continue unless `Cargo.toml`, `npm/package.json` (including all
   `optionalDependencies` versions) and the tag all carry the same version.
3. Packages `tring-X.Y.Z-<target>.tar.gz` (or `.zip` on Windows) plus per-artifact checksums.
4. In the release job (the only job with `contents: write`), merges the checksums into
   `SHA256SUMS.txt`, verifies every archive with `sha256sum --check`, then creates the GitHub
   Release with notes taken from the matching `CHANGELOG.md` section (falling back to
   generated notes if the section is missing) and attaches all files. Prerelease tags
   (`vX.Y.Z-beta.N`, `vX.Y.Z-alpha.N`, `vX.Y.Z-rc.N`) are marked `--prerelease`, so
   `/releases/latest` and `tring update` stable stay on final releases while the `beta` and
   `alpha` channels can see them.

Dry run without publishing: **Actions → Release → Run workflow** on `main` builds every target and
uploads the archives as workflow artifacts only.

### Cutting a release

1. Update versions in **both** `Cargo.toml` and `npm/package.json` — the launcher version and
   every `optionalDependencies` entry must match (the release workflow checks this).
2. Move `[Unreleased]` notes in `CHANGELOG.md` under `[X.Y.Z] - YYYY-MM-DD`.
3. Commit on a branch, open a PR, let `ci` pass, and merge (squash).
4. Tag the merge commit and push the tag:

   ```bash
   git tag -a v0.2.0 -m "tring v0.2.0"
   git push origin v0.2.0
   ```

5. Watch **Actions → Release**. The workflow fails fast if the tag and manifests disagree or if a
   checksum does not verify.
6. Verify the release page: five archives + `SHA256SUMS.txt`, plus notes copied from the matching
   `CHANGELOG.md` section (or generated from commits if that section is missing).

Never move or re-push an existing tag; cut a new patch version instead.

## 2. npm / Bun wrapper — staged, published manually

npm/ is the launcher package (`@oxamila/tring`), and each platform gets its own tiny package
`@oxamila/tring-<os>-<arch>` carrying only the binary. The launcher source is TypeScript
(`npm/src/tring.ts`), compiled to `npm/bin/tring.js`; the staging script source is
`scripts/stage-npm.ts`, compiled to `scripts/stage-npm.js`. Both compiled files are git-ignored.
The launcher has no logic of its own, so it cannot drift from the binary. `optionalDependencies`
in `npm/package.json` let npm, pnpm and Bun install only the package matching the user's platform.

| Runtime | Install | One-off |
| --- | --- | --- |
| npm | `npm i -g @oxamila/tring` | `npx @oxamila/tring init` |
| Bun | `bun add -g @oxamila/tring` | `bunx @oxamila/tring init` |
| pnpm | `pnpm add -g @oxamila/tring` | `pnpm dlx @oxamila/tring init` |

The launcher runs unchanged under Node and Bun. It resolves the binary three ways (direct subpath,
via `package.json`, manual `node_modules` walk) to cover npm, Bun global installs and pnpm's
virtual store, and prints runtime-appropriate reinstall hints when the platform package is
missing.

### Staging and publishing

```bash
# One-time dev setup: compiles the TypeScript launcher and staging script.
npm ci
npm run build
npm run typecheck

# For each target you have built (host build needs no --target):
cargo build --release --locked --features http,serial,overlay,tray,update --target x86_64-unknown-linux-gnu
node scripts/stage-npm.js --target x86_64-unknown-linux-gnu     # -> npm/platforms/linux-x64/
# Host build: node scripts/stage-npm.js

# Publish every platform package FIRST, then the wrapper:
npm publish npm/platforms/<platform> --access public             # @oxamila/tring-<platform>
(cd npm && npm publish --access public)                          # @oxamila/tring
```

For prerelease versions, publish with the matching dist-tag so `latest` keeps pointing at the
current stable release: `--tag beta` for `X.Y.Z-beta.N`/`-rc.N` and `--tag alpha` for
`X.Y.Z-alpha.N` (platform packages and the wrapper). Stable publishes without `--tag` (or with
`--tag latest`).

`scripts/stage-npm.js` stamps the version from `npm/package.json`, sets `os`/`cpu` so npm filters
by platform, and marks the binary executable on Unix. `npm/platforms/` is git-ignored. Publishing
the wrapper runs its `prepack` hook, which rebuilds `npm/bin/tring.js` from TypeScript and packs
only the compiled launcher (never the `.ts` source).

Platform keys: `win32-x64`, `win32-arm64`, `darwin-x64`, `darwin-arm64`, `linux-x64`,
`linux-arm64`. The release workflow currently builds the five targets above (everything except
`win32-arm64`), so `npm/package.json` only lists those five in `optionalDependencies`; add
`win32-arm64` there once that target is added to the release matrix.

## 3. Local installs

- **cargo**: `cargo install --git https://github.com/oxamila/tring --features http,serial,overlay,tray,update`
- **From a release archive**: download the archive for your target from the Releases page, unpack
  `tring` (or `tring.exe`), verify it against `SHA256SUMS.txt`, and put it on your `PATH`.

## Required secrets and settings

None are stored in the repository. The workflows only use the automatically provided
`GITHUB_TOKEN`, scoped to what each job needs (`contents: read` by default; `contents: write` and
`actions: read` only for the release job).

Repository settings that back this up (configured on GitHub, not in git):

- Branch protection on `main`: pull request required, review from Code Owners (`@oxamila`) required,
  stale reviews dismissed, last push approval required, conversation resolution required, linear
  history, no force pushes, no deletions, required check `ci`, admin bypass allowed so the owner
  can merge their own PRs.
- Merge methods: squash only; branch deleted after merge.
- Secret scanning + push protection and private vulnerability reporting enabled.
- Dependabot alerts, security updates and the grouped weekly `.github/dependabot.yml`.
- Actions: default token read-only, workflows cannot approve PR reviews.
