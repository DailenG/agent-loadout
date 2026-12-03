// Builds the docs website (docs/*.md through site/book/book.toml) into
// <out>/docs, and checks the links of the whole built website. Called by
// build.mjs; no dependencies, Node 18+.
//
// The build fails on an mdBook warning (for example an unclosed HTML tag in
// a page). The link check, over every HTML file of the website, fails on:
// - a link, image, video, poster or srcset that points to a missing file,
// - a #fragment that names no id on the target page,
// - a link to this repository on GitHub (blob, tree or edit on main) whose
//   file or folder does not exist in the checkout.
// Other external links are not fetched.

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { dirname, extname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { mdbookPath } from "./mdbook.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const BOOK = join(ROOT, "site/book");
// Folders of docs/ that stay on GitHub. mdBook copies every non-Markdown file
// of docs/ (images, JSON), so these are removed from the output again.
const UNPUBLISHED = ["internal", "milestones", "perf", "verify", "schema"];

export async function buildDocs(out, siteUrl, repo) {
  const repoUrl = `https://github.com/${repo}`;
  const toml = readFileSync(join(BOOK, "book.toml"), "utf8");
  if (!toml.includes(`git-repository-url = "${repoUrl}"`)) throw new Error(`site/book/book.toml: git-repository-url must be ${repoUrl} (site/data/site.json repo)`);

  const dest = join(out, "docs");
  const run = spawnSync(await mdbookPath(), ["build", BOOK, "--dest-dir", dest], {
    encoding: "utf8",
    env: { ...process.env, MDBOOK_OUTPUT__HTML__SITE_URL: `${siteUrl.pathname}docs/` },
  });
  const log = `${run.stdout || ""}${run.stderr || ""}`;
  const problems = log.split(/\r?\n/).filter((line) => /\b(WARN|ERROR)\b/.test(line));
  if (run.status !== 0 || problems.length) {
    process.stderr.write(log);
    throw new Error(`mdBook ${run.status !== 0 ? `failed (exit ${run.status})` : "warned"}; fix the docs above`);
  }
  for (const name of UNPUBLISHED) rmSync(join(dest, name), { recursive: true, force: true });
  // A clip's animated WebP (or GIF) is GitHub's fallback; the website plays
  // the MP4 next to it (docs-preprocess.mjs), so the fallback stays out, and
  // so do the capture script's hash files (<id>.clip.sha256).
  const media = join(dest, "media");
  if (existsSync(media)) {
    for (const name of readdirSync(media)) {
      if (name.endsWith(".sha256")) rmSync(join(media, name));
      if (!name.endsWith(".mp4")) continue;
      for (const ext of [".webp", ".gif"]) rmSync(join(media, name.slice(0, -4) + ext), { force: true });
    }
  }
}

export function checkSite(out, siteUrl, repo) {
  const broken = checkLinks(out, siteUrl, `https://github.com/${repo}`);
  if (broken.length) {
    for (const line of broken) console.error(`  ${line}`);
    throw new Error(`${broken.length} broken link(s) in the built website`);
  }
}

function htmlFiles(dir, list = []) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) htmlFiles(path, list);
    else if (extname(name) === ".html") list.push(path);
  }
  return list;
}

const ATTR = /<[a-z][^>]*?\s(?:href|src|poster|srcset)\s*=\s*"[^"]*"[^>]*>/gi;
const VALUE = /\s(href|src|poster|srcset)\s*=\s*"([^"]*)"/gi;
const decode = (s) => s.replace(/&amp;/g, "&").replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&lt;/g, "<").replace(/&gt;/g, ">");

function checkLinks(siteDir, siteUrl, repoUrl) {
  const siteRoot = resolve(siteDir);
  const broken = [];
  const ids = new Map();
  const idsOf = (file) => {
    if (!ids.has(file)) {
      const html = readFileSync(file, "utf8");
      ids.set(file, new Set([...html.matchAll(/\s(?:id|name)\s*=\s*"([^"]+)"/g)].map((m) => decode(m[1]))));
    }
    return ids.get(file);
  };
  const inside = (path, root) => path === root || path.startsWith(root + sep);

  for (const file of htmlFiles(siteRoot)) {
    const html = readFileSync(file, "utf8").replace(/<script\b[\s\S]*?<\/script>/gi, "");
    const where = relative(siteRoot, file).replaceAll("\\", "/");
    const urls = [];
    for (const tag of html.match(ATTR) || []) {
      for (const [, name, raw] of tag.matchAll(VALUE)) {
        const value = decode(raw);
        if (name === "srcset") urls.push(...value.split(",").map((part) => part.trim().split(/\s+/)[0]).filter(Boolean));
        else urls.push(value);
      }
    }
    for (const url of urls) {
      const problem = checkOne(url, file, siteRoot, siteUrl, repoUrl, idsOf, inside);
      if (problem) broken.push(`${where}: ${url} (${problem})`);
    }
  }
  return [...new Set(broken)];
}

function checkOne(url, file, siteRoot, siteUrl, repoUrl, idsOf, inside) {
  if (/^(mailto|javascript|data|tel):/i.test(url)) return null;
  if (/^[a-z][a-z0-9+.-]*:/i.test(url) || url.startsWith("//")) {
    const repoLink = url.match(new RegExp(`^${repoUrl.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}/(?:blob|tree|edit)/main/([^#?]*)`));
    if (!repoLink) return null;
    const path = new URL(url).pathname.split("/").slice(5).join("/");
    return existsSync(join(ROOT, decodeURIComponent(path))) ? null : "not in the repository";
  }
  const hash = url.indexOf("#");
  const pathPart = (hash >= 0 ? url.slice(0, hash) : url).split("?")[0];
  const fragment = hash >= 0 ? decodeURIComponent(url.slice(hash + 1)) : "";
  let target;
  if (!pathPart) target = file;
  else if (pathPart.startsWith("/")) {
    if (!pathPart.startsWith(siteUrl.pathname)) return `outside ${siteUrl.pathname}`;
    target = join(siteRoot, decodeURIComponent(pathPart.slice(siteUrl.pathname.length)));
  } else {
    target = resolve(dirname(file), decodeURIComponent(pathPart));
  }
  if (!inside(target, siteRoot)) return "outside the website";
  if (existsSync(target) && statSync(target).isDirectory()) target = join(target, "index.html");
  if (!existsSync(target)) return "missing file";
  if (fragment && extname(target) === ".html" && !idsOf(target).has(fragment)) return `no id "${fragment}"`;
  return null;
}
