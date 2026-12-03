// Builds the `surject` CLI and the `loadout` legacy shim (cargo feature
// `legacy-shim`) and stages both where `bundle.externalBin` in
// `src-tauri/tauri.release.conf.json` expects them, so the installers ship them
// next to the app (SPEC 16.1: NSIS puts `surject.exe` and `loadout.exe` on the
// user PATH; the Linux packages install `/usr/bin/surject` and
// `/usr/bin/loadout`). Run by that config's `beforeBuildCommand`; Tauri sets
// TAURI_ENV_DEBUG and TAURI_ENV_TARGET_TRIPLE for it.

import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const debug = process.env.TAURI_ENV_DEBUG === "true";
const bins = ["surject", "loadout"];

const hostTriple = /^host: (.+)$/m.exec(execFileSync("rustc", ["-vV"], { encoding: "utf8" }))?.[1];
if (!hostTriple) {
  throw new Error("stage-cli: cannot read the host triple from `rustc -vV`");
}
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || hostTriple;
const cross = triple !== hostTriple;

const args = ["build", "--locked", "-p", "surjection", ...bins.flatMap((b) => ["--bin", b]), "--features", "legacy-shim"];
if (!debug) {
  args.push("--release");
}
if (cross) {
  args.push("--target", triple);
}
execFileSync("cargo", args, { cwd: root, stdio: "inherit" });

const exe = triple.includes("windows") ? ".exe" : "";
for (const bin of bins) {
  const built = join(root, "target", ...(cross ? [triple] : []), debug ? "debug" : "release", `${bin}${exe}`);
  const staged = join(root, "src-tauri", "binaries", `${bin}-${triple}${exe}`);
  mkdirSync(dirname(staged), { recursive: true });
  copyFileSync(built, staged);
  console.log(`stage-cli: ${built} -> ${staged}`);
}
