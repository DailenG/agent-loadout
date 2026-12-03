// Serves the mock build and opens it in a configured page: viewport, scale,
// theme (prefers-color-scheme), reduced motion for stills, US English,
// a fixed time zone and the page setup script.

import { createReadStream, existsSync, statSync } from "node:fs";
import { createServer } from "node:http";
import { extname, join, normalize, sep } from "node:path";
import { Page } from "./browser.mjs";
import { pageSetupScript } from "./pageSetup.mjs";

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".woff2": "font/woff2",
  ".json": "application/json",
  ".ico": "image/x-icon",
};

/** A static server for `dir` on a free localhost port; unknown paths get index.html. */
export async function serveStatic(dir) {
  const server = createServer((request, response) => {
    const path = decodeURIComponent(new URL(request.url ?? "/", "http://localhost").pathname);
    let file = normalize(join(dir, path));
    if (!file.startsWith(dir + sep) || !existsSync(file) || statSync(file).isDirectory()) {
      file = join(dir, "index.html");
    }
    response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream", "cache-control": "no-store" });
    createReadStream(file).pipe(response);
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  return { url: `http://127.0.0.1:${port}/`, close: () => new Promise((resolve) => server.close(resolve)) };
}

/**
 * Opens the app at `baseUrl` + `query` in a new page.
 * `still`: screenshots (no animations, reduced motion); otherwise a clip
 * (motion kept, pointer drawn).
 */
export async function openApp(browser, baseUrl, { theme, query = "", viewport, scale, still }) {
  const page = await Page.open(browser);
  await page.send("Emulation.setDeviceMetricsOverride", {
    width: viewport.width,
    height: viewport.height,
    deviceScaleFactor: scale,
    mobile: false,
  });
  await page.send("Emulation.setEmulatedMedia", {
    media: "screen",
    features: [
      { name: "prefers-color-scheme", value: theme },
      { name: "prefers-reduced-motion", value: still ? "reduce" : "no-preference" },
    ],
  });
  await page.send("Emulation.setTimezoneOverride", { timezoneId: "America/Chicago" });
  await page.send("Emulation.setLocaleOverride", { locale: "en-US" });
  await page.send("Page.addScriptToEvaluateOnNewDocument", { source: pageSetupScript({ still }) });
  await page.navigate(`${baseUrl}${query}`);
  await page.waitFor(`document.querySelector(".app-shell") || document.querySelector("[role='dialog']")`, {
    timeout: 20_000,
    what: "the app shell",
  });
  await page.evaluate("document.fonts.ready.then(() => true)");
  return page;
}
