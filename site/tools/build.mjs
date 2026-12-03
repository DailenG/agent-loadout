#!/usr/bin/env node
// Builds the deployable site from site/ (no dependencies, Node 18+; the docs
// need the pinned mdBook, which site/tools/mdbook.mjs downloads once).
//
//   node site/tools/build.mjs --out <dir>   copy site/ to <dir>, minus design/,
//                                           tools/, previews/ and book/, with the
//                                           site URL and the package channels
//                                           filled in, and build the docs website
//                                           from docs/ into <dir>/docs, checking
//                                           every link (site/tools/docs.mjs)
//   node site/tools/build.mjs --sync        render the channel blocks into
//                                           site/index.html itself
//
// The site URL lives in one place: site/data/site.json ("url"). Text files may
// use %SITE_URL% (absolute, with a trailing slash) and %SITE_PATH% (the path
// part, for pages served at other depths such as 404.html).
// Package channels come from site/data/channels.json and are rendered between
// <!-- channels:OS --> and <!-- /channels --> markers.

import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, extname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { buildDocs, checkSite } from "./docs.mjs";

const SITE = resolve(dirname(fileURLToPath(import.meta.url)), "..");
// wrangler.jsonc configures the deploy (Cloudflare Workers static assets) and
// is not served, nor is .wrangler (local `wrangler dev` state); _headers and
// _redirects are copied and read by Workers.
const EXCLUDE = new Set(["design", "tools", "previews", "book", "wrangler.jsonc", ".wrangler"]);
const TEXT = new Set([".html", ".xml", ".txt", ".webmanifest"]);

const args = process.argv.slice(2);
const outIndex = args.indexOf("--out");
const out = outIndex >= 0 ? resolve(args[outIndex + 1] || "") : null;
const sync = args.includes("--sync");
if (!out && !sync) {
  console.error("usage: build.mjs --out <dir> | --sync");
  process.exit(2);
}

const config = JSON.parse(readFileSync(join(SITE, "data/site.json"), "utf8"));
const siteUrl = new URL(config.url);
if (!siteUrl.pathname.endsWith("/")) throw new Error("site.json url must end with /");
const channels = JSON.parse(readFileSync(join(SITE, "data/channels.json"), "utf8")).channels;

const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

function renderChannel(c, indent) {
  if (!["pending", "live"].includes(c.status)) throw new Error(`channel ${c.id}: status must be pending or live`);
  const live = c.status === "live";
  const label = live ? "Available" : "Pending";
  const note = live
    ? (c.url ? `<p class="note"><a href="${esc(c.url)}">${esc(c.name)} package page</a></p>` : "")
    : `<p class="note">${esc(c.pending)}</p>`;
  return [
    `<li class="chan" data-channel="${esc(c.id)}" data-status="${c.status}">`,
    `  <div class="chan__head"><b>${esc(c.name)}</b><span class="status status--${c.status}">${label}</span></div>`,
    `  <div class="term"><span class="prompt" aria-hidden="true">${esc(c.prompt)}</span><code>${esc(c.command)}</code><button class="copy" type="button" data-copy="${esc(c.command)}" hidden>Copy</button></div>`,
    note ? `  ${note}` : null,
    `</li>`,
  ].filter((line) => line !== null).map((line) => indent + line).join("\n");
}

function renderChannels(html) {
  return html.replace(/([ \t]*)<!-- channels:(\w+) -->[\s\S]*?<!-- \/channels -->/g, (_, indent, os) => {
    const rows = channels.filter((c) => c.os === os).map((c) => renderChannel(c, indent));
    return [`${indent}<!-- channels:${os} -->`, ...rows, `${indent}<!-- /channels -->`].join("\n");
  });
}

function fill(text, file) {
  const result = renderChannels(text)
    .replaceAll("%SITE_URL%", siteUrl.href)
    .replaceAll("%SITE_PATH%", siteUrl.pathname);
  const left = result.match(/%SITE_[A-Z]+%/);
  if (left) throw new Error(`${file}: unknown placeholder ${left[0]}`);
  return result;
}

if (sync) {
  const index = join(SITE, "index.html");
  const before = readFileSync(index, "utf8");
  const after = renderChannels(before);
  if (after !== before) writeFileSync(index, after);
  console.log(after === before ? "index.html: channels up to date" : "index.html: channels updated");
}

if (out) {
  if (out === SITE || out.startsWith(SITE + "\\") || out.startsWith(SITE + "/")) throw new Error("--out must be outside site/");
  if (existsSync(out)) rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  for (const name of readdirSync(SITE)) {
    if (EXCLUDE.has(name)) continue;
    if (name === "docs") throw new Error("site/docs would clash with the docs website; the docs are built from docs/");
    cpSync(join(SITE, name), join(out, name), { recursive: true });
  }
  const docs = join(out, "docs");
  await buildDocs(out, siteUrl, config.repo);
  let files = 0;
  let bytes = 0;
  const walk = (dir) => {
    for (const name of readdirSync(dir)) {
      const path = join(dir, name);
      if (statSync(path).isDirectory()) { walk(path); continue; }
      // The docs pages are mdBook output, not templates.
      if (TEXT.has(extname(name)) && !path.startsWith(docs)) writeFileSync(path, fill(readFileSync(path, "utf8"), relative(out, path)));
      files++;
      bytes += statSync(path).size;
    }
  };
  walk(out);
  fillDocsCsp(out, docs);
  checkSite(out, siteUrl, config.repo);
  console.log(`built ${files} files, ${(bytes / 1024).toFixed(1)} KiB, for ${siteUrl.href} into ${out}`);
}

// The docs CSP in _headers allows mdBook's inline scripts and style attributes
// by SHA-256 instead of 'unsafe-inline'; the hashes come from the built pages.
function fillDocsCsp(outDir, docsDir) {
  const headers = join(outDir, "_headers");
  const scripts = new Set();
  const styles = new Set();
  const hash = (text) => `'sha256-${createHash("sha256").update(text, "utf8").digest("base64")}'`;
  const scan = (dir) => {
    for (const name of readdirSync(dir)) {
      const path = join(dir, name);
      if (statSync(path).isDirectory()) { scan(path); continue; }
      if (extname(name) !== ".html") continue;
      const html = readFileSync(path, "utf8");
      for (const m of html.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)) {
        if (/\bsrc\s*=/i.test(m[1]) || /\btype\s*=\s*"application\/(ld\+)?json"/i.test(m[1])) continue;
        scripts.add(hash(m[2]));
      }
      for (const m of html.matchAll(/\sstyle\s*=\s*"([^"]*)"/gi)) styles.add(hash(m[1].replace(/&quot;/g, '"').replace(/&amp;/g, "&")));
    }
  };
  scan(docsDir);
  const text = readFileSync(headers, "utf8")
    .replaceAll("%DOCS_SCRIPT_HASHES%", [...scripts].sort().join(" "))
    .replaceAll("%DOCS_STYLE_ATTR_HASHES%", styles.size ? [...styles].sort().join(" ") : "'none'");
  if (/%[A-Z_]+%/.test(text)) throw new Error("_headers: unfilled placeholder");
  writeFileSync(headers, text);
}
