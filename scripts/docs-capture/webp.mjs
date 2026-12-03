// Lossless WebP for the docs capture, without npm dependencies. With ffmpeg
// (libwebp, the slowest and smallest lossless setting) when it is there,
// otherwise the browser's own encoder (OffscreenCanvas, quality 1), which
// is faster but writes files about two thirds larger. Either way the browser
// decodes the result again and compares every pixel with the screenshot, so
// an encoder that is not lossless fails the capture.

import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const toBase64 = (buffer) => JSON.stringify(buffer.toString("base64"));

/** Encodes a PNG screenshot as lossless WebP; `ffmpeg` is the ffmpeg executable or null. */
export async function pngToLosslessWebp(page, png, ffmpeg) {
  const webp = ffmpeg ? encodeWithFfmpeg(ffmpeg, png) : await encodeInBrowser(page, png);
  const same = await page.evaluate(`(async () => {
    const pixels = async (text, type) => {
      const bitmap = await createImageBitmap(new Blob([Uint8Array.from(atob(text), (c) => c.charCodeAt(0))], { type }));
      const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext("2d");
      context.drawImage(bitmap, 0, 0);
      return context.getImageData(0, 0, bitmap.width, bitmap.height).data;
    };
    const a = await pixels(${toBase64(png)}, "image/png");
    const b = await pixels(${toBase64(webp)}, "image/webp");
    if (a.length !== b.length) {
      return false;
    }
    for (let i = 0; i < a.length; i += 1) {
      if (a[i] !== b[i]) {
        return false;
      }
    }
    return true;
  })()`);
  if (!same) {
    throw new Error(`docs-capture: the ${ffmpeg ? "ffmpeg" : "browser"} WebP encoder did not keep every pixel`);
  }
  return webp;
}

function encodeWithFfmpeg(ffmpeg, png) {
  const work = mkdtempSync(join(tmpdir(), "surjection-docs-webp-"));
  try {
    writeFileSync(join(work, "in.png"), png);
    const result = spawnSync(
      ffmpeg,
      ["-hide_banner", "-loglevel", "error", "-y", "-i", join(work, "in.png"), "-c:v", "libwebp", "-lossless", "1", "-compression_level", "6", "-quality", "100", join(work, "out.webp")],
      { encoding: "utf8" },
    );
    if (result.status !== 0) {
      throw new Error(`docs-capture: ffmpeg could not write WebP:\n${result.stderr}`);
    }
    return readFileSync(join(work, "out.webp"));
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

async function encodeInBrowser(page, png) {
  const text = await page.evaluate(`(async () => {
    const bitmap = await createImageBitmap(new Blob([Uint8Array.from(atob(${toBase64(png)}), (c) => c.charCodeAt(0))], { type: "image/png" }));
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    canvas.getContext("2d").drawImage(bitmap, 0, 0);
    const blob = await canvas.convertToBlob({ type: "image/webp", quality: 1 });
    if (blob.type !== "image/webp") {
      return null;
    }
    const bytes = new Uint8Array(await blob.arrayBuffer());
    let text = "";
    for (let i = 0; i < bytes.length; i += 0x8000) {
      text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    }
    return btoa(text);
  })()`);
  if (!text) {
    throw new Error("docs-capture: this browser cannot encode WebP; use a current Edge or Chrome, or install ffmpeg");
  }
  return Buffer.from(text, "base64");
}

/** Width and height of a WebP file (simple lossy, lossless or extended format). */
export function webpSize(buffer) {
  if (buffer.toString("latin1", 0, 4) !== "RIFF" || buffer.toString("latin1", 8, 12) !== "WEBP") {
    throw new Error("not a WebP file");
  }
  const chunk = buffer.toString("latin1", 12, 16);
  if (chunk === "VP8X") {
    return { width: 1 + buffer.readUIntLE(24, 3), height: 1 + buffer.readUIntLE(27, 3) };
  }
  if (chunk === "VP8L") {
    const bits = buffer.readUInt32LE(21);
    return { width: 1 + (bits & 0x3fff), height: 1 + ((bits >>> 14) & 0x3fff) };
  }
  if (chunk === "VP8 ") {
    return { width: buffer.readUInt16LE(26) & 0x3fff, height: buffer.readUInt16LE(28) & 0x3fff };
  }
  throw new Error(`unknown WebP chunk ${chunk}`);
}
