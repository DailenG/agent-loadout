// A minimal Chrome DevTools Protocol client for the docs capture: it starts
// an installed Chromium-family browser (Edge ships with Windows) headless and
// drives one page over Node's built-in WebSocket, so the capture needs no npm
// dependency. Only the few CDP domains the capture uses are wrapped.

import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

export function findBrowser() {
  // LOADOUT_BROWSER: the name before the rename to Surjection.
  const configured = process.env.SURJECTION_BROWSER || process.env.LOADOUT_BROWSER;
  if (configured) {
    return configured;
  }
  const candidates =
    process.platform === "win32"
      ? [
          join(process.env["ProgramFiles(x86)"] ?? "", "Microsoft", "Edge", "Application", "msedge.exe"),
          join(process.env.ProgramFiles ?? "", "Microsoft", "Edge", "Application", "msedge.exe"),
          join(process.env.ProgramFiles ?? "", "Google", "Chrome", "Application", "chrome.exe"),
          join(process.env.LOCALAPPDATA ?? "", "Google", "Chrome", "Application", "chrome.exe"),
        ]
      : process.platform === "darwin"
        ? [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
          ]
        : ["/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/microsoft-edge"];
  const found = candidates.find((path) => path && existsSync(path));
  if (!found) {
    throw new Error("docs-capture: no Edge or Chrome found; set SURJECTION_BROWSER to a browser executable");
  }
  return found;
}

/** Starts the browser headless and returns the WebSocket URL of its DevTools endpoint. */
export async function launchBrowser() {
  const executable = findBrowser();
  const profileDir = mkdtempSync(join(tmpdir(), "surjection-docs-capture-"));
  const child = spawn(
    executable,
    [
      "--headless=new",
      "--remote-debugging-port=0",
      `--user-data-dir=${profileDir}`,
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-extensions",
      "--disable-sync",
      "--disable-background-networking",
      "--disable-component-update",
      "--disable-features=Translate,msEdgeShopping,EdgeCollections,msUndersideButton",
      "--hide-scrollbars",
      // Software raster in one color space: GPU raster left gradients and
      // shadows one level off from run to run.
      "--disable-gpu",
      "--force-color-profile=srgb",
      "--mute-audio",
      "--font-render-hinting=none",
      "--lang=en-US",
      "about:blank",
    ],
    { stdio: ["ignore", "ignore", "pipe"] },
  );
  const endpoint = await new Promise((resolve, reject) => {
    let output = "";
    const timer = setTimeout(() => reject(new Error(`docs-capture: the browser did not start:\n${output}`)), 30_000);
    child.stderr.on("data", (chunk) => {
      output += chunk.toString();
      const match = output.match(/DevTools listening on (ws:\/\/\S+)/);
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
    child.on("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`docs-capture: the browser exited (${code}):\n${output}`));
    });
  });
  const connection = await Connection.open(endpoint);
  return {
    connection,
    async close() {
      try {
        await connection.send("Browser.close");
      } catch {
        // Already gone.
      }
      connection.close();
      await new Promise((resolve) => {
        if (child.exitCode !== null) {
          resolve();
        } else {
          child.once("exit", resolve);
          setTimeout(() => {
            child.kill();
            resolve();
          }, 5_000);
        }
      });
      rmSync(profileDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
    },
  };
}

class Connection {
  static open(url) {
    return new Promise((resolve, reject) => {
      const socket = new WebSocket(url);
      socket.addEventListener("open", () => resolve(new Connection(socket)), { once: true });
      socket.addEventListener("error", () => reject(new Error(`docs-capture: cannot connect to ${url}`)), { once: true });
    });
  }

  constructor(socket) {
    this.socket = socket;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Set();
    socket.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (message.id !== undefined) {
        const call = this.pending.get(message.id);
        if (call) {
          this.pending.delete(message.id);
          if (message.error) {
            call.reject(new Error(`${call.method}: ${message.error.message}`));
          } else {
            call.resolve(message.result);
          }
        }
        return;
      }
      for (const listener of this.listeners) {
        listener(message);
      }
    });
  }

  send(method, params = {}, sessionId = undefined) {
    const id = this.nextId++;
    this.socket.send(JSON.stringify({ id, method, params, sessionId }));
    return new Promise((resolve, reject) => this.pending.set(id, { resolve, reject, method }));
  }

  close() {
    this.socket.close();
  }
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * One page (tab) of the browser. Element lookups take a CSS selector, or
 * `text=Label` for the innermost visible button, link, tab, menu item,
 * label or heading whose text (or aria-label) is exactly `Label`; append
 * `>> n` to pick the n-th match (0-based).
 */
export class Page {
  static async open(browser) {
    const { targetId } = await browser.connection.send("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await browser.connection.send("Target.attachToTarget", { targetId, flatten: true });
    const page = new Page(browser.connection, sessionId);
    await page.send("Page.enable");
    await page.send("Runtime.enable");
    return page;
  }

  constructor(connection, sessionId) {
    this.connection = connection;
    this.sessionId = sessionId;
    this.errors = [];
    this.mouse = { x: 0, y: 0 };
    connection.listeners.add((message) => {
      if (message.sessionId !== sessionId) {
        return;
      }
      if (message.method === "Runtime.exceptionThrown") {
        this.errors.push(message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text);
      }
      this.onEvent?.(message);
    });
  }

  send(method, params = {}) {
    return this.connection.send(method, params, this.sessionId);
  }

  async evaluate(expression) {
    const result = await this.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (result.exceptionDetails) {
      throw new Error(`evaluate failed: ${result.exceptionDetails.exception?.description ?? result.exceptionDetails.text}`);
    }
    return result.result.value;
  }

  async navigate(url) {
    const loaded = new Promise((resolve) => {
      const previous = this.onEvent;
      this.onEvent = (message) => {
        previous?.(message);
        if (message.method === "Page.loadEventFired") {
          this.onEvent = previous;
          resolve();
        }
      };
    });
    await this.send("Page.navigate", { url });
    await loaded;
  }

  /** Waits until `predicate` (a JavaScript expression) is truthy in the page. */
  async waitFor(predicate, { timeout = 10_000, what = predicate } = {}) {
    const deadline = Date.now() + timeout;
    for (;;) {
      if (await this.evaluate(`Boolean(${predicate})`)) {
        return;
      }
      if (Date.now() > deadline) {
        throw new Error(`docs-capture: timed out waiting for ${what}`);
      }
      await sleep(50);
    }
  }

  /** The page-side lookup for `target` as a JavaScript expression returning an element or null. */
  static finder(target) {
    return `window.__capture.find(${JSON.stringify(target)})`;
  }

  async waitForElement(target, timeout = 10_000) {
    await this.waitFor(Page.finder(target), { timeout, what: JSON.stringify(target) });
  }

  /** The element's box in CSS pixels, after scrolling it into view and once it stops moving. */
  async box(target) {
    await this.waitForElement(target);
    const measure = () =>
      this.evaluate(`(() => {
        const element = ${Page.finder(target)};
        if (!element) {
          return null;
        }
        window.__capture.reveal(element);
        const rect = element.getBoundingClientRect();
        return { x: rect.x, y: rect.y, width: rect.width, height: rect.height };
      })()`);
    let previous = await measure();
    for (let attempt = 0; attempt < 40; attempt += 1) {
      await sleep(60);
      const current = await measure();
      if (current && previous && JSON.stringify(current) === JSON.stringify(previous)) {
        return current;
      }
      previous = current;
    }
    throw new Error(`docs-capture: ${JSON.stringify(target)} kept moving or went away`);
  }

  /** Moves the mouse in `steps` events (a visible glide in clips). */
  async moveTo(x, y, steps = 1, stepDelay = 0) {
    const from = { ...this.mouse };
    for (let step = 1; step <= steps; step += 1) {
      const t = step / steps;
      const ease = t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2;
      this.mouse = { x: from.x + (x - from.x) * ease, y: from.y + (y - from.y) * ease };
      await this.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: this.mouse.x, y: this.mouse.y });
      if (stepDelay) {
        await sleep(stepDelay);
      }
    }
  }

  async click(target, { glide = 0 } = {}) {
    const box = await this.box(target);
    const x = box.x + box.width / 2;
    const y = box.y + box.height / 2;
    await this.moveTo(x, y, glide ? Math.max(8, Math.round(glide / 16)) : 1, glide ? 16 : 0);
    await this.send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: 1 });
    await this.send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: 1 });
  }

  async hover(target, { glide = 0 } = {}) {
    const box = await this.box(target);
    await this.moveTo(box.x + box.width / 2, box.y + box.height / 2, glide ? Math.max(8, Math.round(glide / 16)) : 1, glide ? 16 : 0);
  }

  /** Focuses `target`, selects its content and types `text` (one key at a time when `delay` is set). */
  async fill(target, text, { delay = 0 } = {}) {
    await this.click(target);
    await this.evaluate(`(() => { const element = ${Page.finder(target)}; element.focus(); element.select?.(); })()`);
    await this.press("Delete");
    if (!delay) {
      await this.send("Input.insertText", { text });
      return;
    }
    for (const character of text) {
      if (character === "\n") {
        await this.press("Enter");
      } else {
        await this.send("Input.insertText", { text: character });
      }
      await sleep(delay);
    }
  }

  async press(key) {
    const codes = {
      Enter: { code: "Enter", keyCode: 13, text: "\r" },
      Escape: { code: "Escape", keyCode: 27 },
      Tab: { code: "Tab", keyCode: 9 },
      Delete: { code: "Delete", keyCode: 46 },
      ArrowDown: { code: "ArrowDown", keyCode: 40 },
      ArrowUp: { code: "ArrowUp", keyCode: 38 },
    };
    const info = codes[key];
    if (!info) {
      throw new Error(`docs-capture: unknown key ${key}`);
    }
    const base = { key, code: info.code, windowsVirtualKeyCode: info.keyCode, nativeVirtualKeyCode: info.keyCode };
    await this.send("Input.dispatchKeyEvent", { type: info.text ? "keyDown" : "rawKeyDown", ...base, text: info.text });
    await this.send("Input.dispatchKeyEvent", { type: "keyUp", ...base });
  }

  async screenshot(clip) {
    const { data } = await this.send("Page.captureScreenshot", {
      format: "png",
      captureBeyondViewport: false,
      ...(clip ? { clip: { ...clip, scale: 1 } } : {}),
    });
    return Buffer.from(data, "base64");
  }
}
