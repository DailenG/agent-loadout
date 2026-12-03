// What the capture injects into every page before the app loads:
// - a fixed clock, so "2 days ago" and dates read the same on every run;
// - `window.__capture.find`, the element lookup `Page` uses;
// - a drawn mouse pointer for clips (headless browsers draw none);
// - for screenshots, a style that stops animations, transitions and the
//   text caret.

/** The demo's "now": the day after its newest history entry. */
export const FROZEN_NOW = "2026-11-22T10:00:00Z";

export function pageSetupScript({ still }) {
  return `(() => {
  const frozen = ${JSON.stringify(Date.parse(FROZEN_NOW))};
  const started = performance.now();
  const RealDate = Date;
  // The clock starts at the demo's "now" and runs from there, so timers and
  // spinners still work.
  const now = () => frozen + Math.floor(performance.now() - started);
  class FrozenDate extends RealDate {
    constructor(...args) {
      if (args.length === 0) {
        super(now());
      } else {
        super(...args);
      }
    }
    static now() {
      return now();
    }
  }
  window.Date = FrozenDate;

  const STILL = ${still ? "true" : "false"};
  const style = STILL
    ? "*, *::before, *::after { animation-duration: 0s !important; animation-delay: 0s !important; " +
      "transition-duration: 0s !important; transition-delay: 0s !important; caret-color: transparent !important; }"
    : "* { caret-color: transparent !important; }";

  const pointerSvg =
    '<svg xmlns="http://www.w3.org/2000/svg" width="22" height="26" viewBox="0 0 22 26">' +
    '<path d="M2 2 L2 21 L7 16.5 L10.5 24 L14 22.5 L10.5 15 L17 15 Z" fill="#111" stroke="#fff" stroke-width="1.6" stroke-linejoin="round"/></svg>';

  function install() {
    const element = document.createElement("style");
    element.dataset.capture = "";
    element.textContent = style +
      " #__capture-pointer { position: fixed; left: 0; top: 0; width: 22px; height: 26px; z-index: 2147483647;" +
      " pointer-events: none; transform: translate(-100px, -100px); }" +
      " #__capture-pointer.is-down::before { content: ''; position: absolute; left: -12px; top: -12px; width: 24px; height: 24px;" +
      " border-radius: 50%; background: rgba(90, 63, 208, 0.35); }";
    document.head.appendChild(element);
    if (STILL) {
      return;
    }
    const pointer = document.createElement("div");
    pointer.id = "__capture-pointer";
    pointer.innerHTML = pointerSvg;
    document.documentElement.appendChild(pointer);
    const move = (event) => {
      pointer.style.transform = "translate(" + (event.clientX - 2) + "px, " + (event.clientY - 2) + "px)";
    };
    window.addEventListener("mousemove", move, true);
    window.addEventListener("mousedown", (event) => { move(event); pointer.classList.add("is-down"); }, true);
    window.addEventListener("mouseup", () => setTimeout(() => pointer.classList.remove("is-down"), 180), true);
  }
  if (document.head) {
    install();
  } else {
    document.addEventListener("DOMContentLoaded", install, { once: true });
  }

  const CLICKABLE = 'button, a, [role="tab"], [role="menuitem"], [role="option"], [role="radio"], [role="checkbox"], [role="switch"], label, summary, h1, h2, h3, h4, legend, input[type="button"]';

  function visible(element) {
    const rect = element.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) {
      return false;
    }
    const style = getComputedStyle(element);
    return style.visibility !== "hidden" && style.display !== "none";
  }

  const normalize = (text) => (text ?? "").replace(/\\s+/g, " ").trim();

  window.__capture = {
    find(target) {
      let index = 0;
      const indexed = target.match(/^(.*?)\\s*>>\\s*(\\d+)$/);
      if (indexed) {
        target = indexed[1];
        index = Number(indexed[2]);
      }
      // "<css> >>> <target>": look only inside the first element matching <css>.
      let scope = document.body;
      const scoped = target.match(/^(.*?)\\s+>>>\\s+(.*)$/);
      if (scoped) {
        scope = document.querySelector(scoped[1]);
        target = scoped[2];
        if (!scope) {
          return null;
        }
      }
      let matches;
      if (target.startsWith("text=")) {
        const wanted = normalize(target.slice(5));
        matches = [...scope.querySelectorAll(CLICKABLE)].filter(
          (element) =>
            visible(element) &&
            (normalize(element.textContent) === wanted || normalize(element.getAttribute("aria-label")) === wanted),
        );
        // Innermost first: a label inside a button names the button once.
        matches = matches.filter((element) => !matches.some((other) => other !== element && element.contains(other)));
      } else if (target.startsWith("label=")) {
        // A form control by its label text, aria-label or placeholder.
        const wanted = normalize(target.slice(6));
        matches = [...scope.querySelectorAll("input, textarea, select, [role='combobox'], [contenteditable='true']")].filter((element) => {
          if (!visible(element)) {
            return false;
          }
          const names = [element.getAttribute("aria-label"), element.getAttribute("placeholder")];
          for (const label of element.labels ?? []) {
            names.push(label.textContent);
          }
          const labelledBy = element.getAttribute("aria-labelledby");
          if (labelledBy) {
            names.push(labelledBy.split(" ").map((id) => document.getElementById(id)?.textContent ?? "").join(" "));
          }
          return names.some((name) => normalize(name) === wanted);
        });
      } else if (target.startsWith("has=")) {
        // The clickable element around a piece of text (a row's summary line).
        const wanted = normalize(target.slice(4));
        const leaves = [...scope.querySelectorAll("*")].filter(
          (element) => normalize(element.textContent) === wanted && ![...element.children].some((child) => normalize(child.textContent) === wanted),
        );
        matches = [...new Set(leaves.map((element) => element.closest(CLICKABLE)).filter((element) => element && visible(element)))];
      } else if (target.startsWith("closest=")) {
        // closest=<selector>|<text>: the nearest <selector> around an element whose own text is <text>.
        const [selector, ...rest] = target.slice(8).split("|");
        const wanted = normalize(rest.join("|"));
        const leaves = [...scope.querySelectorAll("*")].filter(
          (element) => normalize(element.textContent) === wanted && ![...element.children].some((child) => normalize(child.textContent) === wanted),
        );
        matches = [...new Set(leaves.map((element) => element.closest(selector)).filter((element) => element && visible(element)))];
      } else {
        matches = [...scope.querySelectorAll(target)].filter(visible);
      }
      return matches[index] ?? null;
    },
    /**
     * Scrolls the element into view inside its scrolling containers only
     * (scrollIntoView would also shift overflow-hidden panels). "start" puts it
     * at the top of its container.
     */
    reveal(element, block) {
      for (let scroller = element.parentElement; scroller; scroller = scroller.parentElement) {
        const style = getComputedStyle(scroller);
        if (!/(auto|scroll)/.test(style.overflowY) || scroller.scrollHeight <= scroller.clientHeight) {
          continue;
        }
        const inner = element.getBoundingClientRect();
        const outer = scroller.getBoundingClientRect();
        if (block === "start") {
          scroller.scrollTop += inner.top - outer.top - 12;
        } else if (inner.top < outer.top) {
          scroller.scrollTop += inner.top - outer.top - 12;
        } else if (inner.bottom > outer.bottom) {
          scroller.scrollTop += Math.min(inner.bottom - outer.bottom + 12, inner.top - outer.top - 12);
        }
      }
    },
  };
})();`;
}
