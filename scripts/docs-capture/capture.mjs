// Screenshots and clips for the docs, from the app's demo mode (never real
// data). Builds the mock app (`vite build --mode mock`), serves it on
// localhost and drives it in a headless Edge or Chrome over the DevTools
// protocol; `shots.mjs` lists what to capture.
//
//   npm run docs:capture                    every shot (light and dark) and clip
//   npm run docs:capture -- --only ID,ID    only these shots or clips
//   npm run docs:capture -- --no-build      reuse the last mock build
//   npm run docs:capture -- --no-clips      screenshots only
//   npm run docs:capture -- --force         record clips again even when unchanged
//   npm run docs:capture -- --check         check the docs' media references
//
// Screenshots are lossless WebP (see webp.mjs), checked pixel by pixel
// against the browser's screenshot. A clip is recorded again only when its definition, the mock build or
// ffmpeg changed (the fingerprint is kept in `<id>.clip.sha256`), since
// recordings follow the wall clock and never come out byte-identical.
// Before capturing, layout checks open long dialogs in a short window and
// fail when their buttons are off screen.
//
// Clips need ffmpeg (libx264 and libwebp_anim encoders): on PATH, in
// SURJECTION_FFMPEG, or in a common install location. Without it, clips are
// skipped with a message and the screenshots are still captured. Set
// SURJECTION_BROWSER to a browser executable to skip the browser lookup. Render
// on Windows so the app's system font (Segoe UI) matches the real app.

import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir, hostname, tmpdir, userInfo } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { launchBrowser } from "./browser.mjs";
import { openApp, serveStatic } from "./session.mjs";
import { CLIPS, LAYOUT_CHECKS, SHOTS, THEMES, VIEWPORT } from "./shots.mjs";
import { pngToLosslessWebp, webpSize } from "./webp.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const docsDir = join(root, "docs");
const mediaDir = join(docsDir, "media");
const buildDir = join(root, "target", "docs-capture", "app");

/** Screenshots are taken at twice the CSS size, for high-density screens. */
const SCALE = 2;
/** An animated WebP fallback above this size is encoded again smaller. */
const ANIMATION_LIMIT = 3 * 1024 * 1024;
/** Bump when the clip encoding changes, so every clip is recorded again. */
const CLIP_FORMAT = "mp4 libx264 crf26 30fps; webp libwebp_anim q75 960px 10fps; poster lossless webp (libwebp level 6)";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function parseArgs(argv) {
  const args = { check: false, build: true, clips: true, force: false, only: null };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--check") {
      args.check = true;
    } else if (arg === "--no-build") {
      args.build = false;
    } else if (arg === "--no-clips") {
      args.clips = false;
    } else if (arg === "--force") {
      args.force = true;
    } else if (arg === "--only") {
      args.only = new Set(argv[++i].split(","));
    } else if (arg.startsWith("--only=")) {
      args.only = new Set(arg.slice(7).split(","));
    } else {
      throw new Error(`docs-capture: unknown argument ${arg}`);
    }
  }
  return args;
}

// --- Building and checking ----------------------------------------------------

function buildMockApp() {
  console.log("Building the mock app (vite build --mode mock)...");
  execFileSync(
    process.execPath,
    [join(root, "node_modules", "vite", "bin", "vite.js"), "build", "--mode", "mock", "--outDir", buildDir, "--emptyOutDir", "--logLevel", "warn"],
    { cwd: root, stdio: "inherit" },
  );
}

/** Words that must never appear in a captured page: this machine's user, host and home folder. */
function privateWords() {
  const words = new Set();
  const user = userInfo().username;
  if (user.length >= 3) {
    words.add(user.toLowerCase());
  }
  const host = hostname();
  if (host.length >= 3) {
    words.add(host.toLowerCase());
  }
  words.add(homedir().toLowerCase());
  words.add(homedir().replaceAll("\\", "/").toLowerCase());
  return [...words];
}

async function assertNoPrivateText(page, id) {
  const text = (await page.evaluate("document.body.innerText + ' ' + [...document.querySelectorAll('input, textarea')].map((e) => e.value).join(' ')")).toLowerCase();
  const found = privateWords().filter((word) => text.includes(word));
  if (found.length > 0) {
    throw new Error(`docs-capture: ${id} shows this machine's user, host or home folder; the capture must show demo data only`);
  }
}

// --- Steps ----------------------------------------------------------------------

/**
 * Runs a shot's or clip's steps. In a clip, the pointer glides to each
 * target and every step is followed by a short pause, so the motion can be
 * followed.
 */
async function runSteps(page, steps, { clip }) {
  for (const step of steps) {
    if (step.click) {
      await page.click(step.click, { glide: clip ? (step.glide ?? 450) : 0 });
    } else if (step.hover) {
      await page.hover(step.hover, { glide: clip ? (step.glide ?? 450) : 0 });
    } else if (step.fill) {
      if (clip) {
        await page.hover(step.fill, { glide: step.glide ?? 450 });
      }
      await page.fill(step.fill, step.text, { delay: clip ? (step.typing ?? 0) : 0 });
    } else if (step.press) {
      await page.press(step.press);
    } else if (step.waitFor) {
      await page.waitForElement(step.waitFor, step.timeout ?? 10_000);
    } else if (step.waitText) {
      await page.waitFor(`document.body.innerText.includes(${JSON.stringify(step.waitText)})`, {
        timeout: step.timeout ?? 10_000,
        what: JSON.stringify(step.waitText),
      });
    } else if (step.waitGone) {
      await page.waitFor(`!${page.constructor.finder(step.waitGone)}`, { timeout: step.timeout ?? 10_000, what: `${step.waitGone} to go` });
    } else if (step.scroll) {
      await page.waitForElement(step.scroll);
      await page.evaluate(`window.__capture.reveal(${page.constructor.finder(step.scroll)}, ${JSON.stringify(step.block ?? "start")})`);
    } else if (step.scrollTop) {
      await page.evaluate(`document.querySelectorAll(${JSON.stringify(step.scrollTop)}).forEach((element) => { element.scrollTop = ${step.to ?? 0}; })`);
    } else if (step.eval) {
      await page.evaluate(step.eval);
    } else if (step.pause === undefined) {
      throw new Error(`docs-capture: unknown step ${JSON.stringify(step)}`);
    }
    await sleep(step.pause ?? (clip ? 700 : 150));
  }
}

/** The area to capture in CSS pixels: the crop target's box plus padding, inside the viewport. */
async function cropBox(page, shot, viewport) {
  if (!shot.crop) {
    return { x: 0, y: 0, width: viewport.width, height: viewport.height };
  }
  const targets = Array.isArray(shot.crop) ? shot.crop : [shot.crop];
  const boxes = [];
  for (const target of targets) {
    await page.waitForElement(target);
    boxes.push(
      await page.evaluate(`(() => {
        const rect = ${page.constructor.finder(target)}.getBoundingClientRect();
        return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
      })()`),
    );
  }
  const pad = shot.pad ?? 16;
  const left = Math.max(0, Math.floor(Math.min(...boxes.map((box) => box.left)) - pad));
  const top = Math.max(0, Math.floor(Math.min(...boxes.map((box) => box.top)) - pad));
  const right = Math.min(viewport.width, Math.ceil(Math.max(...boxes.map((box) => box.right)) + pad));
  const bottom = Math.min(viewport.height, Math.ceil(Math.max(...boxes.map((box) => box.bottom)) + (shot.padBottom ?? pad)));
  return { x: left, y: top, width: right - left, height: bottom - top };
}

/** Draws a ring around `target` (a decision point) until the next navigation. */
async function highlight(page, target, theme) {
  const box = await page.box(target);
  const color = theme === "dark" ? "#a99bff" : "#5a3fd0";
  await page.evaluate(`(() => {
    const ring = document.createElement("div");
    ring.dataset.captureRing = "";
    Object.assign(ring.style, {
      position: "fixed", left: "${box.x - 5}px", top: "${box.y - 5}px", width: "${box.width + 10}px", height: "${box.height + 10}px",
      border: "3px solid ${color}", borderRadius: "10px", zIndex: "2147483646", pointerEvents: "none", boxSizing: "border-box",
    });
    document.body.appendChild(ring);
  })()`);
}

/** A screenshot of the page where a step failed, for debugging: target/docs-capture/failed-<name>.png. */
async function saveFailure(page, name) {
  try {
    const file = join(root, "target", "docs-capture", `failed-${name}.png`);
    writeFileSync(file, await page.screenshot());
    console.error(`  the page at the failure: ${relative(root, file)}`);
  } catch {
    // The page is gone.
  }
}

// --- Screenshots ----------------------------------------------------------------

async function captureShot(browser, baseUrl, shot, theme, binary) {
  const viewport = shot.viewport ?? VIEWPORT;
  const page = await openApp(browser, baseUrl, { theme, query: shot.query ?? "", viewport, scale: SCALE, still: true });
  try {
    try {
      await runSteps(page, shot.steps ?? [], { clip: false });
    } catch (error) {
      await saveFailure(page, `${shot.id}.${theme}`);
      throw error;
    }
    // Programmatic focus (a dialog focuses its heading) draws a focus ring a reader would not see.
    await page.evaluate("document.activeElement?.blur?.()");
    for (const target of [shot.highlight ?? []].flat()) {
      await highlight(page, target, theme);
    }
    await sleep(250);
    await assertNoPrivateText(page, shot.id);
    if (page.errors.length > 0) {
      throw new Error(`docs-capture: ${shot.id} (${theme}): the page threw: ${page.errors[0]}`);
    }
    const box = await cropBox(page, shot, viewport);
    const webp = await pngToLosslessWebp(page, await page.screenshot(box), binary);
    const size = webpSize(webp);
    if (size.width !== Math.round(box.width * SCALE) || size.height !== Math.round(box.height * SCALE)) {
      throw new Error(`docs-capture: ${shot.id} (${theme}) is ${size.width}x${size.height}, expected ${box.width * SCALE}x${box.height * SCALE}`);
    }
    const file = join(mediaDir, `${shot.id}.${theme}.webp`);
    writeFileSync(file, webp);
    return { file, box, bytes: webp.length };
  } finally {
    await page.send("Page.close").catch(() => {});
  }
}

// --- Clips ----------------------------------------------------------------------

function findFfmpeg() {
  const candidates = [];
  // LOADOUT_FFMPEG: the name before the rename to Surjection.
  const configured = process.env.SURJECTION_FFMPEG || process.env.LOADOUT_FFMPEG;
  if (configured) {
    candidates.push(configured);
  }
  const exe = process.platform === "win32" ? "ffmpeg.exe" : "ffmpeg";
  for (const dir of (process.env.PATH ?? "").split(process.platform === "win32" ? ";" : ":")) {
    if (dir) {
      candidates.push(join(dir, exe));
    }
  }
  if (process.platform === "win32") {
    candidates.push(
      join(process.env.LOCALAPPDATA ?? "", "Microsoft", "WinGet", "Links", exe),
      join(homedir(), "scoop", "shims", exe),
      join(process.env.ProgramData ?? "C:\\ProgramData", "chocolatey", "bin", exe),
      join(process.env.ProgramFiles ?? "", "ffmpeg", "bin", exe),
      // ShareX bundles a full ffmpeg build.
      join(process.env.ProgramFiles ?? "", "ShareX", exe),
    );
  } else {
    candidates.push("/usr/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/opt/homebrew/bin/ffmpeg");
  }
  return candidates.find((path) => path && existsSync(path)) ?? null;
}

function ffmpeg(binary, args) {
  const result = spawnSync(binary, ["-hide_banner", "-loglevel", "error", "-y", ...args], { encoding: "utf8" });
  if (result.status !== 0) {
    throw new Error(`docs-capture: ffmpeg failed:\n${result.stderr}`);
  }
}

async function recordClip(browser, baseUrl, clip, binary) {
  const viewport = clip.viewport ?? VIEWPORT;
  const page = await openApp(browser, baseUrl, { theme: clip.theme ?? "light", query: clip.query ?? "", viewport, scale: 1, still: false });
  const work = mkdtempSync(join(tmpdir(), "surjection-docs-clip-"));
  try {
    await runSteps(page, clip.setup ?? [], { clip: false });
    await page.moveTo(clip.pointer?.x ?? viewport.width * 0.6, clip.pointer?.y ?? viewport.height * 0.55);
    await sleep(400);
    await page.evaluate("document.activeElement?.blur?.()");
    const poster = await pngToLosslessWebp(page, await page.screenshot(), binary);

    const frames = [];
    let pendingFrames = 0;
    const previous = page.onEvent;
    page.onEvent = (message) => {
      previous?.(message);
      if (message.method === "Page.screencastFrame") {
        const { data, metadata, sessionId } = message.params;
        frames.push({ data: Buffer.from(data, "base64"), time: metadata.timestamp });
        pendingFrames += 1;
        page.send("Page.screencastFrameAck", { sessionId }).finally(() => {
          pendingFrames -= 1;
        });
      }
    };
    await page.send("Page.startScreencast", { format: "jpeg", quality: 92, maxWidth: viewport.width, maxHeight: viewport.height, everyNthFrame: 1 });
    // Hold the first frame a moment before anything moves.
    await sleep(900);
    try {
      await runSteps(page, clip.steps, { clip: true });
    } catch (error) {
      await page.send("Page.stopScreencast").catch(() => {});
      await saveFailure(page, clip.id);
      throw error;
    }
    await sleep(clip.hold ?? 1_500);
    const end = Date.now() / 1000;
    await page.send("Page.stopScreencast");
    while (pendingFrames > 0) {
      await sleep(20);
    }
    page.onEvent = previous;
    await assertNoPrivateText(page, clip.id);
    if (frames.length < 2) {
      throw new Error(`docs-capture: clip ${clip.id} recorded no motion`);
    }

    // Each frame lasts until the next one (screencast frames come only on change).
    const first = frames[0].time;
    // The last frame stays until the recording stopped (frame times are seconds since the epoch).
    const lastTime = frames.at(-1).time + Math.min(4, Math.max(0.8, end - frames.at(-1).time));
    const lines = [];
    frames.forEach((frame, index) => {
      const name = `f${String(index).padStart(5, "0")}.jpg`;
      writeFileSync(join(work, name), frame.data);
      const next = index + 1 < frames.length ? frames[index + 1].time : lastTime;
      lines.push(`file '${name}'`, `duration ${Math.max(0.001, next - frame.time).toFixed(4)}`);
    });
    lines.push(`file 'f${String(frames.length - 1).padStart(5, "0")}.jpg'`);
    writeFileSync(join(work, "frames.txt"), `${lines.join("\n")}\n`);
    const seconds = lastTime - first;

    const mp4 = join(mediaDir, `${clip.id}.mp4`);
    ffmpeg(binary, [
      "-f", "concat", "-safe", "0", "-i", join(work, "frames.txt"),
      "-vf", `fps=30,scale=${viewport.width}:${viewport.height}:flags=lanczos,format=yuv420p`,
      "-c:v", "libx264", "-preset", "slow", "-crf", "26", "-tune", "animation", "-movflags", "+faststart", "-an", mp4,
    ]);

    // The fallback GitHub plays (the website links the mp4 instead): animated WebP.
    const animated = join(mediaDir, `${clip.id}.webp`);
    for (const [width, fps, quality] of [
      [960, 10, 75],
      [880, 8, 65],
      [800, 8, 55],
    ]) {
      ffmpeg(binary, [
        "-i", mp4,
        "-vf", `fps=${fps},scale=${width}:-1:flags=lanczos`,
        "-c:v", "libwebp_anim", "-lossless", "0", "-quality", String(quality), "-compression_level", "6", "-loop", "0", "-an", animated,
      ]);
      if (statSync(animated).size <= ANIMATION_LIMIT) {
        break;
      }
    }
    if (statSync(animated).size > ANIMATION_LIMIT) {
      console.warn(`  warning: ${clip.id}.webp is still ${(statSync(animated).size / 1048576).toFixed(1)} MB; shorten the clip`);
    }
    const posterFile = join(mediaDir, `${clip.id}.poster.webp`);
    writeFileSync(posterFile, poster);
    return { seconds, files: [mp4, animated, posterFile] };
  } finally {
    await page.send("Page.close").catch(() => {});
    rmSync(work, { recursive: true, force: true });
  }
}

// --- Check ----------------------------------------------------------------------

function markdownFiles(dir) {
  const files = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name !== "media" && entry.name !== "book" && entry.name !== "node_modules") {
        files.push(...markdownFiles(path));
      }
    } else if (entry.name.endsWith(".md")) {
      files.push(path);
    }
  }
  return files;
}

/** Every media file the docs reference: `src`, `srcset`, `poster` and Markdown image targets under docs/media. */
function referencedMedia() {
  const references = new Map();
  const images = [];
  for (const file of [...markdownFiles(docsDir), join(root, "README.md")]) {
    const text = readFileSync(file, "utf8");
    const targets = [
      ...text.matchAll(/(?:src|srcset|poster)="([^"]+)"/g),
      ...text.matchAll(/!\[[^\]]*\]\(([^)\s]+)/g),
    ].map((match) => match[1]);
    for (const target of targets) {
      if (/^[a-z]+:/i.test(target)) {
        continue;
      }
      const path = resolve(dirname(file), target.split("#")[0]);
      if (path.startsWith(mediaDir + sep)) {
        const list = references.get(path) ?? [];
        list.push(relative(root, file));
        references.set(path, list);
      }
    }
    for (const match of text.matchAll(/<img\b[^>]*>/g)) {
      const attribute = (name) => match[0].match(new RegExp(`\\b${name}="([^"]*)"`))?.[1];
      const src = attribute("src");
      if (src && !/^[a-z]+:/i.test(src)) {
        images.push({ page: relative(root, file), path: resolve(dirname(file), src), width: attribute("width"), height: attribute("height") });
      }
    }
  }
  return { references, images };
}

function check() {
  const { references, images } = referencedMedia();
  const expected = new Set();
  const problems = [];
  const clipIds = new Set(CLIPS.map((clip) => clip.id));
  for (const [path, pages] of references) {
    const name = relative(mediaDir, path);
    expected.add(name);
    if (!existsSync(path)) {
      problems.push(`${name} is referenced by ${pages.join(", ")} but does not exist`);
      continue;
    }
    const themed = name.match(/^(.*)\.(light|dark)\.webp$/);
    if (themed) {
      const other = `${themed[1]}.${themed[2] === "light" ? "dark" : "light"}.webp`;
      expected.add(other);
      const otherPath = join(mediaDir, other);
      if (!existsSync(otherPath)) {
        problems.push(`${name} has no ${other}`);
      } else {
        const a = webpSize(readFileSync(path));
        const b = webpSize(readFileSync(otherPath));
        if (a.width !== b.width || a.height !== b.height) {
          problems.push(`${name} (${a.width}x${a.height}) and ${other} (${b.width}x${b.height}) differ in size`);
        }
      }
    }
    const clip = name.match(/^([^.]+)\.webp$/);
    if (clip && clipIds.has(clip[1])) {
      for (const sibling of [`${clip[1]}.mp4`, `${clip[1]}.poster.webp`, `${clip[1]}.clip.sha256`]) {
        expected.add(sibling);
        if (!existsSync(join(mediaDir, sibling))) {
          problems.push(`${name} has no ${sibling} (run npm run docs:capture with ffmpeg available)`);
        }
      }
    }
  }
  // Width and height in CSS pixels on every screenshot, so the page doesn't jump while it loads.
  for (const image of images) {
    if (!image.path.startsWith(mediaDir + sep) || !existsSync(image.path) || !image.path.endsWith(".webp")) {
      continue;
    }
    const size = webpSize(readFileSync(image.path));
    const want = { width: String(size.width / SCALE), height: String(size.height / SCALE) };
    if (image.width !== want.width || image.height !== want.height) {
      problems.push(
        `${image.page}: ${relative(mediaDir, image.path)} needs width="${want.width}" height="${want.height}" (has ${image.width ?? "none"} x ${image.height ?? "none"})`,
      );
    }
  }
  const present = existsSync(mediaDir) ? readdirSync(mediaDir) : [];
  const unreferenced = present.filter((name) => !expected.has(name));
  const total = present.reduce((sum, name) => sum + statSync(join(mediaDir, name)).size, 0);
  console.log(`docs/media: ${present.length} files, ${(total / 1048576).toFixed(1)} MB; ${references.size} referenced from the docs.`);
  if (unreferenced.length > 0) {
    console.log(`Not referenced by any page (${unreferenced.length}):`);
    for (const name of unreferenced) {
      console.log(`  ${name}`);
    }
  }
  if (problems.length > 0) {
    console.error(`Problems (${problems.length}):`);
    for (const problem of problems) {
      console.error(`  ${problem}`);
    }
    process.exitCode = 1;
  } else {
    console.log("Every referenced media file exists, with its sizes.");
  }
}

// --- Layout checks --------------------------------------------------------------

/** Opens each long dialog in a short window and fails unless its buttons are fully on screen. */
async function checkLayout(browser, baseUrl) {
  for (const layout of LAYOUT_CHECKS) {
    const page = await openApp(browser, baseUrl, { theme: "light", query: layout.query ?? "", viewport: layout.viewport, scale: 1, still: true });
    try {
      try {
        await runSteps(page, layout.steps, { clip: false });
      } catch (error) {
        await saveFailure(page, `layout-${layout.id}`);
        throw error;
      }
      await page.waitForElement(layout.target);
      const box = await page.evaluate(`(() => {
        const rect = window.__capture.find(${JSON.stringify(layout.target)}).getBoundingClientRect();
        return { top: rect.top, bottom: rect.bottom, innerHeight };
      })()`);
      if (box.top < 0 || box.bottom > box.innerHeight) {
        await saveFailure(page, `layout-${layout.id}`);
        throw new Error(
          `docs-capture: layout check ${layout.id}: ${layout.target} spans ${box.top.toFixed(0)}-${box.bottom.toFixed(0)} px in a ${box.innerHeight} px window; its buttons are cut off`,
        );
      }
      console.log(`layout ${layout.id}: ${layout.target} ends at ${box.bottom.toFixed(0)} of ${box.innerHeight} px`);
    } finally {
      await page.send("Page.close").catch(() => {});
    }
  }
}

// --- Clip fingerprints ------------------------------------------------------------

/**
 * Everything a recording depends on: the clip's definition, the mock build, ffmpeg, the encoding, and
 * the harness files that shape what the browser draws (its flags, the page setup and pointer).
 */
function clipFingerprint(clip, buildHash, ffmpegVersion) {
  const harness = ["browser.mjs", "pageSetup.mjs", "session.mjs"].map((name) => readFileSync(join(dirname(fileURLToPath(import.meta.url)), name), "utf8").replaceAll("\r\n", "\n"));
  return createHash("sha256")
    .update(JSON.stringify({ clip, buildHash, ffmpegVersion, format: CLIP_FORMAT, viewport: VIEWPORT, harness }))
    .digest("hex");
}

function buildFingerprint() {
  const hash = createHash("sha256");
  const walk = (dir) => {
    for (const entry of readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) {
        walk(path);
      } else {
        hash.update(relative(buildDir, path).replaceAll("\\", "/")).update(readFileSync(path));
      }
    }
  };
  walk(buildDir);
  return hash.digest("hex");
}

function ffmpegVersion(binary) {
  return spawnSync(binary, ["-hide_banner", "-version"], { encoding: "utf8" }).stdout.split("\n")[0].trim();
}

// --- Main -----------------------------------------------------------------------

async function capture(args) {
  const known = new Set([...SHOTS.map((shot) => shot.id), ...CLIPS.map((clip) => clip.id)]);
  for (const id of args.only ?? []) {
    if (!known.has(id)) {
      throw new Error(`docs-capture: no shot or clip ${id}`);
    }
  }
  const shots = SHOTS.filter((shot) => !args.only || args.only.has(shot.id));
  const clips = args.clips ? CLIPS.filter((clip) => !args.only || args.only.has(clip.id)) : [];
  if (args.build || !existsSync(join(buildDir, "index.html"))) {
    buildMockApp();
  }
  mkdirSync(mediaDir, { recursive: true });
  // ffmpeg encodes the clips, and the screenshots at libwebp's smallest lossless setting.
  const binary = findFfmpeg();
  if (!binary) {
    console.warn(
      "ffmpeg not found: skipping the clips, and the screenshots use the browser's larger WebP encoder.\n" +
        "  Install it (Windows: winget install Gyan.FFmpeg; macOS: brew install ffmpeg; Linux: your package manager),\n" +
        "  or set SURJECTION_FFMPEG to an ffmpeg executable with the libx264, libwebp and libwebp_anim encoders, then run this again.",
    );
  }
  const buildHash = binary ? buildFingerprint() : null;
  const version = binary ? ffmpegVersion(binary) : null;
  const server = await serveStatic(buildDir);
  const browser = await launchBrowser();
  let bytes = 0;
  try {
    await checkLayout(browser, server.url);
    for (const shot of shots) {
      for (const theme of THEMES) {
        const result = await captureShot(browser, server.url, shot, theme, binary);
        bytes += result.bytes;
        console.log(`${shot.id}.${theme}.webp  ${result.box.width}x${result.box.height} CSS px, ${(result.bytes / 1024).toFixed(0)} KB`);
      }
    }
    if (binary && clips.length > 0) {
      for (const clip of clips) {
        const fingerprint = clipFingerprint(clip, buildHash, version);
        const fingerprintFile = join(mediaDir, `${clip.id}.clip.sha256`);
        const outputs = [`${clip.id}.mp4`, `${clip.id}.webp`, `${clip.id}.poster.webp`].map((name) => join(mediaDir, name));
        const unchanged =
          !args.force &&
          existsSync(fingerprintFile) &&
          readFileSync(fingerprintFile, "utf8").trim() === fingerprint &&
          outputs.every((file) => existsSync(file));
        if (unchanged) {
          console.log(`${clip.id}: unchanged (same definition, mock build and ffmpeg); kept. --force records it again.`);
          continue;
        }
        const result = await recordClip(browser, server.url, clip, binary);
        writeFileSync(fingerprintFile, `${fingerprint}\n`);
        const sizes = result.files.map((file) => `${relative(mediaDir, file)} ${(statSync(file).size / 1024).toFixed(0)} KB`);
        bytes += result.files.reduce((sum, file) => sum + statSync(file).size, 0);
        console.log(`${clip.id}: ${result.seconds.toFixed(1)} s; ${sizes.join(", ")}`);
      }
    }
  } finally {
    await browser.close();
    await server.close();
  }
  console.log(`Wrote ${(bytes / 1048576).toFixed(1)} MB to docs/media.`);
}

const args = parseArgs(process.argv.slice(2));
if (args.check) {
  check();
} else {
  await capture(args);
  check();
}
