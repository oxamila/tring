#!/usr/bin/env node
// Thin launcher for the native tring binary. No logic, one process spawn.
// Runs unchanged under Node (npx / npm i -g / pnpm / yarn) and Bun (bunx / bun add -g).
"use strict";

import { spawnSync } from "node:child_process";
import path from "node:path";
import fs from "node:fs";

const PKG_BY_PLATFORM: Record<string, string> = {
  "win32-x64": "@oxamila/tring-win32-x64",
  "win32-arm64": "@oxamila/tring-win32-arm64",
  "darwin-x64": "@oxamila/tring-darwin-x64",
  "darwin-arm64": "@oxamila/tring-darwin-arm64",
  "linux-x64": "@oxamila/tring-linux-x64",
  "linux-arm64": "@oxamila/tring-linux-arm64",
};

const key = `${process.platform}-${process.arch}`;
const pkg = PKG_BY_PLATFORM[key];
const exe = process.platform === "win32" ? "tring.exe" : "tring";
const isBun = Boolean(process.versions.bun);

function resolveBinary(name: string): string | null {
  // 1) Direct subpath. Platform packages ship without an "exports" map, so this works in
  //    Node and Bun alike.
  try {
    return require.resolve(`${name}/bin/${exe}`);
  } catch {}
  // 2) Via package.json: handles loaders that only honor an "." export or resolve differently.
  try {
    return path.join(path.dirname(require.resolve(`${name}/package.json`)), "bin", exe);
  } catch {}
  // 3) Manual walk up from this file. Covers layouts where the platform package sits as a
  //    sibling in the global node_modules (Bun global installs, pnpm virtual store hoisting).
  let dir = __dirname;
  for (let i = 0; i < 10; i++) {
    const candidate = path.join(dir, "node_modules", ...name.split("/"), "bin", exe);
    if (fs.existsSync(candidate)) return candidate;
    const parent = path.dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return null;
}

if (!pkg) {
  console.error(
    `tring: unsupported platform ${key}.\n` +
      `Build from source instead: cargo build --release --features http,serial,overlay,tray,update`
  );
  process.exit(1);
}

const binary = resolveBinary(pkg);
if (!binary) {
  console.error(
    `tring: the ${pkg} package is missing for ${key}.\n` +
      (isBun
        ? `Bun installs optional dependencies by default; if you used --no-optional, reinstall:\n  bun add -g @oxamila/tring`
        : `This usually means optional dependencies were skipped. Reinstall:\n  npm i -g @oxamila/tring --include=optional`) +
      `\nIf the problem persists, your platform/arch may not have a prebuilt binary yet.`
  );
  process.exit(1);
}

// Some published Unix tarballs lose the executable bit (for example when packed on Windows).
// Restore it when permitted so the install still runs without a manual `chmod +x`.
if (process.platform !== "win32") {
  try {
    if ((fs.statSync(binary).mode & 0o111) === 0) {
      fs.chmodSync(binary, 0o755);
    }
  } catch {
    // Read-only installs: let spawn report the real error below.
  }
}

// Let the binary report the right manual upgrade command (`tring -v` / `tring update`).
const userAgent = process.env.npm_config_user_agent ?? "";
const manager = ["bun", "pnpm", "yarn", "npm"].find((m) => userAgent.startsWith(`${m}/`));
const childEnv = manager ? { ...process.env, TRING_INSTALL_METHOD: manager } : process.env;

const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit", env: childEnv });
if (result.error) {
  console.error(`tring: failed to launch ${binary}: ${result.error.message}`);
  process.exit(1);
}
if (result.signal) {
  process.exit(1);
}
process.exit(result.status === null ? 1 : result.status);
