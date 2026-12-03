// The settings dialog shell keeps its buttons in view when its content is
// taller than the window: the shell is a three-row grid (header, scrolling
// body, actions) with tokens.css's rules applied. A dialog that once put the
// body in an `auto` row grew past the window and cut its buttons off.

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { SettingsDialog } from "@/app/routes/settings/SettingsDialog";

// Read from disk (Vitest stubs CSS imports); Vitest runs from the project root.
const css = readFileSync(resolve(process.cwd(), "src/styles/tokens.css"), "utf8");

let style: HTMLStyleElement;

beforeEach(() => {
  style = document.createElement("style");
  style.textContent = css;
  document.head.appendChild(style);
});

afterEach(() => {
  style.remove();
});

it("lays a long settings dialog out as header, scrolling body and actions", () => {
  render(
    <SettingsDialog title="Long dialog" closeLabel="Close" onClose={() => {}} actions={<button type="button">Confirm</button>}>
      {Array.from({ length: 80 }, (_, index) => (
        <p key={index}>Line {index}</p>
      ))}
    </SettingsDialog>,
  );
  const dialog = screen.getByRole("dialog");
  const rows = getComputedStyle(dialog).gridTemplateRows;
  expect(rows).toMatch(/^auto minmax\(0(px)?, 1fr\) auto$/);
  const children = [...dialog.children];
  expect(children).toHaveLength(rows.split(/\s+(?![^(]*\))/).length);
  expect(children[1]).toHaveClass("settings-dialog__body");
  expect(getComputedStyle(children[1]).overflow).toBe("auto");
  expect(children[2]).toContainElement(screen.getByRole("button", { name: "Confirm" }));
});
