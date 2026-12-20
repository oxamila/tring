# @oxamila/tring

Thin launcher for the native **tring** binary — a tiny status indicator for any coding agent.

Install:

```bash
npm i -g @oxamila/tring        # or: npx @oxamila/tring init
bun add -g @oxamila/tring      # or: bunx @oxamila/tring init
pnpm add -g @oxamila/tring     # or: pnpm dlx @oxamila/tring init
```

The launcher picks the prebuilt binary for your OS/architecture from an optional
platform package (`@oxamila/tring-<os>-<arch>`) and executes it. No logic lives in the wrapper.

- Source, docs and configuration: https://github.com/oxamila/tring
- Releases and checksums: https://github.com/oxamila/tring/releases
- License: MIT
