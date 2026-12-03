#!/usr/bin/env node
// mdBook preprocessor for the docs website (site/book/book.toml). The Markdown
// in docs/ is written for GitHub; this makes the same files work as website
// pages without changing them:
//
// - A link that leaves the website goes to GitHub: files outside docs/
//   (../SPEC.md), the folders that are not published (internal/, milestones/,
//   perf/, verify/, schema/) and docs pages not listed in docs/SUMMARY.md.
//   Fragments are kept.
// - A link to a README.md page or to a folder with one points to its
//   index page, the name mdBook gives README.md.
// - A clip, written as ![alt](../media/<id>.webp) (an animated WebP that
//   GitHub plays), becomes a <video> of media/<id>.mp4 when that exists,
//   with <id>.poster.webp as the poster. The alt text becomes the video's
//   label. site/book/theme/surjection.js decides about playing; docs.mjs leaves
//   the animated WebP out of the website.
// - A raw <img> (the <picture> embeds of screenshots) gets loading="lazy",
//   decoding="async" and a width and height read from the image file where
//   the Markdown leaves them out.
// - <!-- github-only --> ... <!-- /github-only --> is removed (for notes
//   such as "these pages are also on the website").
//
// Code blocks and inline code are left alone. No dependencies, Node 18+.

import { closeSync, existsSync, openSync, readFileSync, readSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { posix } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const DOCS = join(ROOT, "docs");
const UNPUBLISHED = new Set(["internal", "milestones", "perf", "verify", "schema"]);
const { repo } = JSON.parse(readFileSync(join(ROOT, "site/data/site.json"), "utf8"));
const GITHUB = `https://github.com/${repo}`;

if (process.argv[2] === "supports") process.exit(process.argv[3] === "html" ? 0 : 1);

const isDir = (p) => existsSync(p) && statSync(p).isDirectory();
const isFile = (p) => existsSync(p) && statSync(p).isFile();
const esc = (s) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const unescapeAlt = (s) => s.replace(/\\([\\`*_{}[\]()#+\-.!])/g, "$1");

function githubUrl(repoPath, fragment) {
  const kind = isDir(join(ROOT, repoPath)) ? "tree" : "blob";
  return `${GITHUB}/${kind}/main/${repoPath}${fragment}`;
}

// Returns the target to use on the website for a link written in `page`
// (a path relative to docs/), or the target unchanged.
function rewrite(target, page, pages) {
  if (!target || /^[a-z][a-z0-9+.-]*:/i.test(target) || target.startsWith("#") || target.startsWith("/")) return target;
  const hash = target.indexOf("#");
  const path = hash >= 0 ? target.slice(0, hash) : target;
  const fragment = hash >= 0 ? target.slice(hash) : "";
  if (!path) return target;
  const inDocs = posix.normalize(posix.join(posix.dirname(page), decodeURI(path))).replace(/\/$/, "");
  if (inDocs === ".." || inDocs.startsWith("../")) return githubUrl(posix.normalize(posix.join("docs", inDocs)), fragment);
  if (UNPUBLISHED.has(inDocs.split("/")[0])) return githubUrl(`docs/${inDocs}`, fragment);
  if (inDocs.endsWith(".md")) {
    if (!pages.has(inDocs)) return githubUrl(`docs/${inDocs}`, fragment);
    return /(^|\/)README\.md$/.test(path) ? path.replace(/README\.md$/, "index.md") + fragment : target;
  }
  if (isDir(join(DOCS, inDocs))) {
    const readme = inDocs === "." ? "README.md" : `${inDocs}/README.md`;
    if (pages.has(readme)) return `${path.replace(/\/?$/, "/")}index.md${fragment}`;
    return githubUrl(`docs/${inDocs}`, fragment);
  }
  return target;
}

// ![alt](dir/id.webp) (or .gif) with dir/id.mp4 next to it becomes a video;
// the animated image is GitHub's fallback and is not deployed (docs.mjs).
function clip(alt, target, page) {
  const match = target.match(/^(.*)\.(webp|gif)$/i);
  if (!match || /^[a-z][a-z0-9+.-]*:/i.test(target)) return null;
  const base = match[1];
  const onDisk = join(DOCS, posix.dirname(page), decodeURI(base));
  if (!isFile(`${onDisk}.mp4`)) return null;
  const label = esc(unescapeAlt(alt));
  const posterExt = ["webp", "png"].find((ext) => isFile(`${onDisk}.poster.${ext}`));
  const poster = posterExt ? ` poster="${esc(base)}.poster.${posterExt}" preload="none"` : ` preload="metadata"`;
  return `<video class="lo-clip" controls muted playsinline loop${poster} aria-label="${label}">`
    + `<source src="${esc(base)}.mp4" type="video/mp4">`
    + `<a href="${esc(base)}.mp4">${label}</a></video>`;
}

// Width and height in pixels of a PNG, GIF or WebP (lossy, lossless or
// extended), or null.
function imageSize(file) {
  if (!isFile(file)) return null;
  const b = Buffer.alloc(32);
  const fd = openSync(file, "r");
  let n;
  try { n = readSync(fd, b, 0, 32, 0); } finally { closeSync(fd); }
  if (n >= 24 && b.readUInt32BE(0) === 0x89504e47) return [b.readUInt32BE(16), b.readUInt32BE(20)];
  if (n >= 10 && b.toString("latin1", 0, 3) === "GIF") return [b.readUInt16LE(6), b.readUInt16LE(8)];
  if (n >= 30 && b.toString("latin1", 0, 4) === "RIFF" && b.toString("latin1", 8, 12) === "WEBP") {
    const chunk = b.toString("latin1", 12, 16);
    if (chunk === "VP8X") return [b.readUIntLE(24, 3) + 1, b.readUIntLE(27, 3) + 1];
    if (chunk === "VP8L") {
      const bits = b.readUInt32LE(21);
      return [(bits & 0x3fff) + 1, ((bits >>> 14) & 0x3fff) + 1];
    }
    if (chunk === "VP8 ") return [b.readUInt16LE(26) & 0x3fff, b.readUInt16LE(28) & 0x3fff];
  }
  return null;
}

// A raw <img> (the screenshots' <picture> embeds) loads lazily and gets a
// width and height, so the page does not jump as images arrive. Values in
// the Markdown win; a missing one comes from the image file (a missing
// height keeps the file's aspect ratio for the given width).
function sizeImg(tag, page) {
  const attr = (name) => tag.match(new RegExp(`\\s${name}\\s*=\\s*"([^"]*)"`, "i"))?.[1];
  let extra = "";
  if (!attr("loading")) extra += ` loading="lazy"`;
  if (!attr("decoding")) extra += ` decoding="async"`;
  const width = attr("width");
  const src = attr("src");
  if (!(width && attr("height")) && src && !/^[a-z][a-z0-9+.-]*:/i.test(src)) {
    const size = imageSize(join(DOCS, posix.dirname(page), decodeURI(src)));
    if (size) {
      if (width) extra += ` height="${Math.round((Number(width) * size[1]) / size[0])}"`;
      else if (attr("height")) extra += ` width="${Math.round((Number(attr("height")) * size[0]) / size[1])}"`;
      else extra += ` width="${size[0]}" height="${size[1]}"`;
    }
  }
  return extra ? tag.replace(/\s*\/?>$/, (end) => `${extra}${end.trim() === "/>" ? " />" : ">"}`) : tag;
}

const LINK = /(!?)\[((?:[^\]\\]|\\.)*)\]\((<[^>]*>|[^)\s]+)(\s+"[^"]*")?\)/g;
const ATTR = /\b(href|src|srcset|poster)="([^"]*)"/g;
const IMG = /<img\b[^>]*>/gi;
const CODE_SPAN = /(`+)[\s\S]*?[^`]\1(?!`)|(`+)\2/g;

function rewriteText(text, page, pages) {
  return text
    .replace(IMG, (tag) => sizeImg(tag, page))
    .replace(LINK, (all, bang, label, rawTarget, title = "") => {
      const angled = rawTarget.startsWith("<");
      const target = angled ? rawTarget.slice(1, -1) : rawTarget;
      if (bang) {
        const video = clip(label, target, page);
        if (video) return video;
      }
      const next = rewrite(target, page, pages);
      return `${bang}[${label}](${angled ? `<${next}>` : next}${title})`;
    })
    .replace(ATTR, (all, name, value) => {
      if (name === "srcset") {
        const parts = value.split(",").map((part) => {
          const [url, ...rest] = part.trim().split(/\s+/);
          return [rewrite(url, page, pages), ...rest].join(" ");
        });
        return `${name}="${parts.join(", ")}"`;
      }
      return `${name}="${rewrite(value, page, pages)}"`;
    });
}

function rewriteLine(line, page, pages) {
  let out = "";
  let last = 0;
  for (const m of line.matchAll(CODE_SPAN)) {
    out += rewriteText(line.slice(last, m.index), page, pages) + m[0];
    last = m.index + m[0].length;
  }
  return out + rewriteText(line.slice(last), page, pages);
}

function processPage(content, page, pages) {
  const lines = content.replace(/<!-- github-only -->[\s\S]*?<!-- \/github-only -->\n?/g, "").split("\n");
  let fence = null;
  for (let i = 0; i < lines.length; i++) {
    const open = lines[i].match(/^\s*(`{3,}|~{3,})/);
    if (fence) {
      if (open && open[1][0] === fence[0] && open[1].length >= fence.length && !lines[i].trim().slice(open[1].length).trim()) fence = null;
      continue;
    }
    if (open) { fence = open[1]; continue; }
    lines[i] = rewriteLine(lines[i], page, pages);
  }
  return lines.join("\n");
}

// mdBook passes [context, book]; chapters are objects with `content` and
// `source_path`, nested under `sub_items`. Walk them without depending on the
// exact shape of the wrapper.
function chapters(node, visit) {
  if (Array.isArray(node)) { node.forEach((n) => chapters(n, visit)); return; }
  if (!node || typeof node !== "object") return;
  if (typeof node.content === "string" && typeof node.source_path === "string") visit(node);
  for (const value of Object.values(node)) if (value && typeof value === "object") chapters(value, visit);
}

const input = readFileSync(0, "utf8");
const [, book] = JSON.parse(input);
const pages = new Set();
chapters(book, (c) => pages.add(c.source_path.replace(/\\/g, "/")));
chapters(book, (c) => { c.content = processPage(c.content, c.source_path.replace(/\\/g, "/"), pages); });
process.stdout.write(JSON.stringify(book));
