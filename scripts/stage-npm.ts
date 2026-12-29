#!/usr/bin/env node
// Stage a release binary as the npm platform package for the host (or --target <rust-triple>).
//
//   node scripts/stage-npm.js                 # uses target/release/tring[.exe]
//   node scripts/stage-npm.js --target x86_64-unknown-linux-gnu
//   node scripts/stage-npm.js --out dist/npm  # default: npm/platforms
//
// Output layout (each directory is independently publishable with `npm publish <dir>`):
//   npm/platforms/win32-x64/package.json   -> name: @oxamila/tring-win32-x64, os: [win32], cpu: [x64]
//   npm/platforms/win32-x64/bin/tring.exe
//
// Publishing order: all @oxamila/tring-<platform> packages first, then npm/.
// Works with node or bun; no dependencies.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

interface Target {
  triple: string;
  os: string;
  cpu: string;
  exe: string;
}

interface PackageJson {
  version: string;
  optionalDependencies?: Record<string, string>;
}

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

const TARGETS: Record<string, Target> = {
  "win32-x64": { triple: "x86_64-pc-windows-msvc", os: "win32", cpu: "x64", exe: "tring.exe" },
  "win32-arm64": { triple: "aarch64-pc-windows-msvc", os: "win32", cpu: "arm64", exe: "tring.exe" },
  "darwin-x64": { triple: "x86_64-apple-darwin", os: "darwin", cpu: "x64", exe: "tring" },
  "darwin-arm64": { triple: "aarch64-apple-darwin", os: "darwin", cpu: "arm64", exe: "tring" },
  "linux-x64": { triple: "x86_64-unknown-linux-gnu", os: "linux", cpu: "x64", exe: "tring" },
  "linux-arm64": { triple: "aarch64-unknown-linux-gnu", os: "linux", cpu: "arm64", exe: "tring" },
};

const args = process.argv.slice(2);
const opt = (name: string, fallback: string): string => {
  const i = args.indexOf(name);
  const value = i >= 0 ? args[i + 1] : undefined;
  return value ? value : fallback;
};
const targetArgIndex = args.indexOf("--target");
const targetArg = targetArgIndex >= 0 ? args[targetArgIndex + 1] : undefined;
const targetTriple = targetArg ? targetArg : null;

const hostKey = `${process.platform}-${process.arch}`;
let key: string;
if (targetTriple) {
  const found = Object.keys(TARGETS).find(
    (k) => TARGETS[k]?.triple === targetTriple || k === targetTriple
  );
  if (!found) {
    console.error(
      `Unknown --target ${targetTriple}. Known: ${Object.values(TARGETS)
        .map((t) => t.triple)
        .join(", ")}`
    );
    process.exit(1);
  }
  key = found;
} else {
  key = hostKey;
  if (!TARGETS[key]) {
    console.error(`No npm platform mapping for host ${key}.`);
    process.exit(1);
  }
}

const t = TARGETS[key];
if (!t) {
  console.error(`No npm platform mapping for ${key}.`);
  process.exit(1);
}

const rootPkg = JSON.parse(
  fs.readFileSync(path.join(root, "npm", "package.json"), "utf8")
) as PackageJson;
const version = rootPkg.version;
const mismatched = Object.entries(rootPkg.optionalDependencies || {}).filter(
  ([, v]) => v !== version
);
if (mismatched.length) {
  console.error(
    `npm/package.json optionalDependencies must match version ${version}: ` +
      mismatched.map(([name, v]) => `${name}@${v}`).join(", ")
  );
  process.exit(1);
}
const built = path.join(root, "target", t.triple, "release", t.exe);
const builtFallback = path.join(root, "target", "release", t.exe); // host build without --target
const isHostTarget = TARGETS[hostKey]?.triple === t.triple;
const src = fs.existsSync(built)
  ? built
  : isHostTarget && fs.existsSync(builtFallback)
    ? builtFallback
    : null;
if (!src) {
  console.error(
    `Missing binary. Build it first:\n  cargo build --release --features http,serial,overlay,tray,update --target ${t.triple}`
  );
  process.exit(1);
}

const outRoot = path.resolve(root, opt("--out", path.join("npm", "platforms")));
const pkgDir = path.join(outRoot, key);
const binDir = path.join(pkgDir, "bin");
fs.mkdirSync(binDir, { recursive: true });

const dest = path.join(binDir, t.exe);
fs.copyFileSync(src, dest);
if (t.os !== "win32") {
  fs.chmodSync(dest, 0o755);
  if (process.platform !== "win32" && (fs.statSync(dest).mode & 0o111) === 0) {
    console.error(
      `Staged ${dest} is not executable. Stage Unix packages on Linux or macOS (the release workflow does this).`
    );
    process.exit(1);
  }
}

// Ship license and a short README so every registry page is self-explanatory.
fs.copyFileSync(path.join(root, "LICENSE"), path.join(pkgDir, "LICENSE"));
fs.writeFileSync(
  path.join(pkgDir, "README.md"),
  `# @oxamila/tring-${key}\n\nPrebuilt \`tring\` binary for \`${key}\`. Install the launcher package instead:\n\n\`\`\`bash\nbun add -g @oxamila/tring\n# or: npm i -g @oxamila/tring\n\`\`\`\n\nSee https://github.com/oxamila/tring for documentation and the license (MIT).\n`
);

const pkg = {
  name: `@oxamila/tring-${key}`,
  version,
  description: `Native tring binary for ${key}`,
  license: "MIT",
  author: "oxamila",
  homepage: "https://github.com/oxamila/tring",
  repository: {
    type: "git",
    url: "git+https://github.com/oxamila/tring.git",
  },
  bugs: {
    url: "https://github.com/oxamila/tring/issues",
  },
  os: [t.os],
  cpu: [t.cpu],
  files: ["bin/"],
};
fs.writeFileSync(path.join(pkgDir, "package.json"), JSON.stringify(pkg, null, 2) + "\n");

const kb = Math.round(fs.statSync(dest).size / 1024);
console.log(`staged @oxamila/tring-${key}@${version}`);
console.log(`  ${path.relative(root, dest)} (${kb} KB)`);
console.log(`  publish: npm publish ${path.relative(root, pkgDir)} --access public`);
