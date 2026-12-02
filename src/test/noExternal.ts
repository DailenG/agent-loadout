// #39: the GUI never shows the backend's `%EXTERNAL%` / `$EXTERNAL`
// placeholder, in text or in the attributes people read (tooltips and
// accessible names).

import { expect } from "vitest";

const READ_ATTRIBUTES = ["title", "aria-label", "data-tooltip", "placeholder", "alt"];

/** Fails when `root` (default: the whole document, portals included) shows an EXTERNAL token. */
export function expectNoExternalToken(root: Element = document.body) {
  expect(root.textContent ?? "").not.toMatch(/EXTERNAL/);
  for (const element of [root, ...root.querySelectorAll("*")]) {
    for (const name of READ_ATTRIBUTES) {
      expect(element.getAttribute(name) ?? "", `${element.tagName} ${name}`).not.toMatch(/EXTERNAL/);
    }
  }
}
