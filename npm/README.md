# tring

Thin launcher for the native **tring** binary — a tiny status indicator for any coding agent.

Install:

```bash
npm i -g tring        # or: npx tring init
bun add -g tring      # or: bunx tring init
pnpm add -g tring     # or: pnpm dlx tring init
```

The launcher picks the prebuilt binary for your OS/architecture from an optional
platform package (`@oxamila/tring-<os>-<arch>`) and executes it. No logic lives in the wrapper.

- Source, docs and configuration: https://github.com/oxamila/tring
- Releases and checksums: https://github.com/oxamila/tring/releases
- License: MIT
