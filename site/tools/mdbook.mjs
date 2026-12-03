#!/usr/bin/env node
// Finds or downloads the pinned mdBook that builds the docs (no dependencies,
// Node 18+). The release archive is checked against the SHA-256 below and
// unpacked into a cache folder outside the repository:
//
//   Windows        %LOCALAPPDATA%\agent-loadout-build\mdbook-<version>
//   Linux, macOS   $XDG_CACHE_HOME/agent-loadout-build/mdbook-<version>
//                  (~/.cache when XDG_CACHE_HOME is unset)
//
// LOADOUT_BUILD_CACHE overrides the cache folder. MDBOOK=<path> uses that
// binary instead of downloading one; it must report the pinned version.
//
//   node site/tools/mdbook.mjs            print the binary's path
//   node site/tools/mdbook.mjs <args>     run mdBook with <args>, for example
//                                         serve site/book --open
//
// To move to a new mdBook release, change VERSION and every hash in ASSETS
// (each release asset lists its sha256 digest on the GitHub release page).

import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const VERSION = "0.5.4";

const ASSETS = {
  "win32-x64": ["x86_64-pc-windows-msvc.zip", "8a6b2421aa522de06d746871d2b8fff9c8d71773467e310a4516d2566e7f2de4"],
  "linux-x64": ["x86_64-unknown-linux-musl.tar.gz", "5222beabd3e37dc5be0d18ff99b79058469354db5c220153a1b92db5ba12be89"],
  "linux-arm64": ["aarch64-unknown-linux-musl.tar.gz", "753e5c5c363ee8a56972344dcf91466f005a51db84a7aeffe427ae3ef83d6d44"],
  "darwin-x64": ["x86_64-apple-darwin.tar.gz", "a47d7bf0d5d670cff9ee6cce95537cbeb62dc10704d9e7131ffbd13e2b59a5de"],
  "darwin-arm64": ["aarch64-apple-darwin.tar.gz", "03e8a6d8b13a2971e0b3280affd03b388373c1485e26f73407c3a76b0b1838df"],
};

function cacheRoot() {
  if (process.env.LOADOUT_BUILD_CACHE) return process.env.LOADOUT_BUILD_CACHE;
  if (process.platform === "win32") {
    return join(process.env.LOCALAPPDATA || join(homedir(), "AppData", "Local"), "agent-loadout-build");
  }
  return join(process.env.XDG_CACHE_HOME || join(homedir(), ".cache"), "agent-loadout-build");
}

function reportedVersion(bin) {
  const out = execFileSync(bin, ["--version"], { encoding: "utf8" }).trim();
  return out.replace(/^mdbook\s+v?/, "");
}

export async function mdbookPath() {
  if (process.env.MDBOOK) {
    const found = reportedVersion(process.env.MDBOOK);
    if (found !== VERSION) throw new Error(`MDBOOK is mdBook ${found}; the docs need ${VERSION}`);
    return process.env.MDBOOK;
  }
  const key = `${process.platform}-${process.arch}`;
  const asset = ASSETS[key];
  if (!asset) throw new Error(`no pinned mdBook for ${key}; set MDBOOK to an mdBook ${VERSION} binary`);
  const [suffix, sha256] = asset;
  const dir = join(cacheRoot(), `mdbook-${VERSION}`);
  const bin = join(dir, process.platform === "win32" ? "mdbook.exe" : "mdbook");
  if (existsSync(bin)) {
    // The folder is per version, so another version (or a binary that does
    // not run) means a damaged cache: download it again.
    let found;
    try { found = reportedVersion(bin); } catch (error) { found = `unusable (${error.message})`; }
    if (found === VERSION) return bin;
    console.error(`${bin} is ${found}, expected ${VERSION}; downloading it again`);
  }

  const name = `mdbook-v${VERSION}-${suffix}`;
  const url = `https://github.com/rust-lang/mdBook/releases/download/v${VERSION}/${name}`;
  console.error(`downloading ${url}`);
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  const actual = createHash("sha256").update(bytes).digest("hex");
  if (actual !== sha256) throw new Error(`${name}: SHA-256 is ${actual}, expected ${sha256}`);

  const staging = `${dir}.partial-${process.pid}`;
  rmSync(staging, { recursive: true, force: true });
  mkdirSync(staging, { recursive: true });
  const archive = join(staging, name);
  writeFileSync(archive, bytes);
  // Windows 10 and later ship bsdtar, which unpacks .zip too. Call it by its
  // full path so a GNU tar from Git for Windows earlier on PATH is not used.
  const tar = process.platform === "win32" ? join(process.env.SystemRoot || "C:\\Windows", "System32", "tar.exe") : "tar";
  execFileSync(tar, ["-xf", archive, "-C", staging], { stdio: "inherit" });
  rmSync(archive);
  rmSync(dir, { recursive: true, force: true });
  renameSync(staging, dir);
  if (!existsSync(bin)) throw new Error(`${name} has no ${bin}`);
  const found = reportedVersion(bin);
  if (found !== VERSION) throw new Error(`${bin} reports ${found}, expected ${VERSION}`);
  return bin;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === resolve(process.argv[1])) {
  const bin = await mdbookPath();
  const args = process.argv.slice(2);
  if (!args.length) {
    console.log(bin);
  } else {
    const run = spawnSync(bin, args, { stdio: "inherit" });
    process.exit(run.status ?? 1);
  }
}
