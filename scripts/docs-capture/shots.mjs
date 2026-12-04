// What `capture.mjs` captures from the demo app, for docs/media.
//
// A shot is captured in both themes as `<id>.light.webp` and `<id>.dark.webp`;
// a clip once (light theme) as `<id>.mp4`, an animated `<id>.webp` (the
// fallback GitHub plays) and `<id>.poster.webp`.
//
//   id         file name
//   query      the demo's URL options (main.tsx): `apply=instant` is the
//              default apply mode with nothing pending, `firstrun=1` shows the
//              welcome, `scanner=clean` makes SkillSpector finish clean
//   steps      what to do first (see below)
//   crop       target(s) whose box, plus `pad` CSS px, is the image; none:
//              the whole window
//   highlight  target(s) to ring, for the decision a step asks for
//   viewport   CSS size of the window (default VIEWPORT)
//
// Targets: a CSS selector; `text=Label` (a button, link, tab, label or
// heading with exactly that text or aria-label); `label=Name` (a form field
// by its label, aria-label or placeholder); `has=Text` (the clickable element
// around that text, such as a list row); `closest=<selector>|Text` (the
// nearest <selector> around that text). Append `>> n` for the n-th match.
//
// Steps: { click }, { hover }, { fill, text }, { press: "Enter" },
// { waitFor: target }, { waitText: "..." }, { waitGone: target },
// { scroll: target, block: "start" }, { scrollTop: selector, to },
// { eval: "js" }, { pause: ms }; any step takes `pause` (ms after it).

/** The window size: close to the app's default window. */
export const VIEWPORT = { width: 1280, height: 800 };

export const THEMES = ["light", "dark"];

const INSTANT = "?apply=instant";
const DIALOG = "[role=dialog], [role=alertdialog]";

/** A setup page's snippet with a token in it (the demo converts any snippet to this one). */
export const PASTED_SNIPPET = `{
  "mcpServers": {
    "n8n-mcp": {
      "type": "http",
      "url": "https://n8n.example.test/mcp-server/http",
      "headers": { "Authorization": "Bearer n8n_api_EXAMPLE0000000000" }
    }
  }
}`;

const ADD_INPUT = "label=Paste a server URL, a config snippet, or a command";

/** MCP, Add server: the dialog's input state. */
const openAdd = [
  { click: "text=MCP" },
  { waitFor: "text=Add server" },
  { click: "text=Add server" },
  { waitFor: ADD_INPUT },
];

const pasteSnippet = [...openAdd, { fill: ADD_INPUT, text: PASTED_SNIPPET }, { waitText: "Detected: Config snippet" }];

const openPaste = [
  ...pasteSnippet,
  { click: "[role=dialog] >>> text=Continue" },
  { waitText: "Filled in from n8n-mcp" },
];

/** A hosted server from its address; the demo allowed mcp.linear.app already, so the check runs at once. */
const REMOTE_URL = "https://mcp.linear.app/mcp";

const pasteRemote = [...openAdd, { fill: ADD_INPUT, text: REMOTE_URL }, { waitText: "Detected: Remote server (Streamable HTTP)" }];

const addRemoteServer = [
  ...pasteRemote,
  { click: "[role=dialog] >>> text=Continue" },
  { waitFor: "text=Check this address" },
  { click: "text=Check this address" },
  { waitText: "Signs in with OAuth (sign-in server" },
  // The demo has a server "linear" already: a name of its own keeps the ID free.
  { fill: "label=Name", text: "Linear Docs" },
  { scroll: "label=Name" },
];

const openCatalogs = [
  { click: "text=Install" },
  { waitFor: "text=Browse" },
  { click: "text=Browse" },
  { waitFor: "text=Turn on online catalogs" },
  { click: "text=Turn on online catalogs" },
  { waitFor: "label=Search catalogs" },
  { fill: "label=Search catalogs", text: "pdf" },
  { click: "text=Search" },
  { waitText: "Read, fill and create PDF files." },
];

const reviewPdf = [
  ...openCatalogs,
  { click: "text=Details >> 0" },
  { waitFor: "text=Review skill" },
  { click: "text=Review skill" },
  { waitText: "Scanning with SkillSpector" },
];

const openHistoryApply = [
  { click: "text=History" },
  { waitFor: "has=apply: 3 files (omp, claude-code)" },
  { click: "has=apply: 3 files (omp, claude-code)" },
  { waitFor: "text=Undo this apply" },
];

const openSettingsSection = (title) => [
  { click: "text=Settings" },
  { waitFor: `text=${title}` },
  { scroll: `closest=section.settings-group|${title}` },
];

export const SHOTS = [
  // First run (how-to/first-run.md, getting-started.md, user-guide.md).
  {
    id: "first-run-welcome",
    query: "?firstrun=1&apply=instant",
    steps: [{ waitText: "Step 1 of 3" }],
    crop: DIALOG,
    pad: 24,
  },
  {
    id: "first-run-import",
    query: "?firstrun=1&apply=instant",
    steps: [{ waitText: "Step 1 of 3" }, { click: "text=Next" }, { waitText: "Step 2 of 3" }, { waitText: "Servers selected" }],
    crop: DIALOG,
    pad: 24,
  },
  {
    id: "first-run-done",
    query: "?firstrun=1&apply=instant",
    steps: [
      { waitText: "Step 1 of 3" },
      { click: "text=Next" },
      { waitText: "Step 2 of 3" }, { waitText: "Servers selected" },
      { click: "text=Import selected" },
      { waitText: "Step 3 of 3" },
      // The notification about the same import would cover the dialog's title.
      { click: ".app-notification__close" },
    ],
    crop: DIALOG,
    pad: 24,
  },
  // Import page (user-guide.md, Importing in the app).
  {
    id: "import-page",
    query: INSTANT,
    steps: [{ click: "text=Import" }, { waitText: "Guided import" }, { waitText: "Selected for import" }],
  },
  // MCP page (getting-started.md, Add a server).
  {
    id: "mcp-page",
    query: INSTANT,
    steps: [{ click: "text=MCP" }, { waitText: "Issues, pull requests and code search" }],
    highlight: "text=Add server",
  },
  // Paste a snippet with a token (how-to/paste-token.md).
  {
    id: "add-server-input",
    query: INSTANT,
    steps: pasteSnippet,
    crop: DIALOG,
    pad: 24,
    highlight: "[role=dialog] >>> text=Continue",
  },
  {
    id: "paste-token-convert",
    query: INSTANT,
    steps: openPaste,
    crop: DIALOG,
    pad: 24,
  },
  {
    id: "paste-token-clients",
    query: INSTANT,
    steps: [...openPaste, { scroll: "[role=dialog] .mcp-form-apps" }],
    crop: DIALOG,
    pad: 24,
    highlight: "[role=dialog] >>> text=Add server",
  },
  // The error summary next to the main button (user-guide.md, Adding a server).
  {
    id: "add-server-errors",
    query: INSTANT,
    steps: [
      ...openAdd,
      { click: "[role=dialog] >>> text=Local command" },
      { waitFor: "label=Name" },
      { click: "[role=dialog] >>> text=Add server" },
      { waitText: "problem" },
    ],
    crop: DIALOG,
    pad: 24,
    highlight: "[role=dialog] >>> .error-summary",
  },
  // A remote server with only a URL (how-to/oauth-url.md).
  {
    id: "oauth-url-detect",
    query: INSTANT,
    steps: pasteRemote,
    crop: DIALOG,
    pad: 24,
  },
  {
    id: "oauth-url-consent",
    query: INSTANT,
    steps: [
      ...openAdd,
      { fill: ADD_INPUT, text: "https://mcp.example.com/mcp" },
      { waitText: "Detected: Remote server" },
      { click: "[role=dialog] >>> text=Continue" },
      { waitFor: "text=Check this address" },
      { click: "text=Check this address" },
      { waitText: "Contact mcp.example.com?" },
    ],
    crop: "[role=alertdialog]",
    pad: 24,
  },
  {
    id: "oauth-url-form",
    query: INSTANT,
    steps: addRemoteServer,
    crop: DIALOG,
    pad: 24,
  },
  {
    id: "add-server-toast",
    query: INSTANT,
    steps: [...addRemoteServer, { click: "[role=dialog] >>> text=Add server" }, { waitFor: ".app-notification" }],
    crop: ".app-notification",
    pad: 14,
  },
  {
    id: "oauth-url-sign-in",
    query: INSTANT,
    steps: [
      { click: "text=MCP" },
      { waitFor: "[aria-label='Expand Context7']" },
      { click: "[aria-label='Expand Context7']" },
      { waitText: "Sign in with Codex" },
      { scroll: "closest=section|Sign in with Codex" },
    ],
    crop: "closest=section|Sign in with Codex",
    pad: 16,
    highlight: "text=Sign in with Codex",
  },
  // Settings > Address checks (user-guide.md, security.md).
  {
    id: "address-checks",
    query: INSTANT,
    steps: openSettingsSection("Address checks"),
    crop: "closest=section.settings-group|Address checks",
  },
  // Catalogs and the review (how-to/skill-catalog.md, getting-started.md, user-guide.md).
  {
    id: "skill-catalog-browse",
    query: `${INSTANT}&scanner=clean`,
    steps: openCatalogs,
    highlight: "text=Details >> 0",
  },
  {
    id: "skill-catalog-review-running",
    query: `${INSTANT}&scanner=clean`,
    steps: [...reviewPdf, { waitText: "checks done" }],
    crop: DIALOG,
    pad: 24,
  },
  {
    id: "skill-catalog-review-done",
    query: `${INSTANT}&scanner=clean`,
    steps: [...reviewPdf, { waitGone: "text=Cancel scan", timeout: 15_000 }],
    crop: DIALOG,
    pad: 24,
    highlight: "[role=dialog] >>> text=Install after both scans",
  },
  // The split Install button's menu (1.3.0, user-guide.md "Install without waiting").
  {
    id: "skill-review-install-menu",
    query: `${INSTANT}&scanner=slow`,
    steps: [...reviewPdf, { click: "text=When to install" }, { waitFor: "[role=menu]" }],
    crop: DIALOG,
    pad: 24,
  },
  // A result SkillSpector made before, shown at once (user-guide.md "Results are remembered").
  {
    id: "skill-review-cached",
    query: `${INSTANT}&scanner=cached`,
    steps: [
      ...openCatalogs,
      { click: "text=Details >> 0" },
      { waitFor: "text=Review skill" },
      { click: "text=Review skill" },
      { waitText: "Scanned with SkillSpector" },
    ],
    crop: DIALOG,
    pad: 24,
  },
  // Secrets (how-to/secrets.md, user-guide.md).
  {
    id: "secrets-providers",
    query: INSTANT,
    viewport: { width: 1280, height: 1000 },
    steps: openSettingsSection("Secrets"),
    crop: "closest=section.settings-group|Secrets",
  },
  {
    id: "secrets-checklist",
    query: INSTANT,
    viewport: { width: 1280, height: 900 },
    steps: [
      ...openSettingsSection("Secrets"),
      { click: "text=Check all" },
      { waitText: "Secrets checklist" },
      { click: "text=Enter value into keyring" },
      { waitFor: "label=Value" },
      { scroll: "closest=.settings-secrets-block|Secrets checklist" },
    ],
    crop: "closest=.settings-secrets-block|Secrets checklist",
  },
  // Undo (how-to/undo.md, getting-started.md, user-guide.md).
  {
    id: "undo-notification",
    query: INSTANT,
    steps: [
      { click: "text=MCP" },
      { waitFor: "[aria-label='Edit Context7']" },
      { click: "[aria-label='Edit Context7']" },
      { waitFor: "label=Description" },
      { fill: "label=Description", text: "Library documentation for prompts." },
      { click: "[role=dialog] >>> text=Save" },
      { waitFor: ".app-notification" },
    ],
    crop: ".app-notification",
    pad: 14,
  },
  {
    id: "undo-history",
    query: INSTANT,
    steps: openHistoryApply,
    highlight: "text=Undo this apply",
  },
  {
    id: "undo-file-backups",
    query: INSTANT,
    steps: [{ click: "text=History" }, { click: "text=Client file backups" }, { waitFor: "text=Restore all" }],
    crop: ["text=Changes", "closest=.panel-card|Restore all"],
  },
  // Pending changes (user-guide.md, Clients and apply): the demo's review mode.
  {
    id: "apply-drawer",
    query: "",
    steps: [{ click: ".apply-pending-pill" }, { waitFor: ".apply-drawer" }, { waitText: "Apply all" }],
  },
  // Stop managing (user-guide.md).
  {
    id: "stop-managing",
    query: INSTANT,
    steps: [...openSettingsSection("Stop managing"), { click: "text=Stop managing…" }, { waitText: "Still need Surjection" }],
    crop: DIALOG,
    pad: 24,
  },
];

const smoothScroll = (selector, top) => ({
  eval: `document.querySelector(${JSON.stringify(selector)}).scrollBy({ top: ${top}, behavior: "smooth" })`,
  pause: 1_400,
});

export const CLIPS = [
  {
    id: "first-run",
    query: "?firstrun=1&apply=instant",
    setup: [{ waitText: "Step 1 of 3" }],
    steps: [
      { pause: 1_200 },
      { click: "text=Next", pause: 1_000 },
      { waitText: "Step 2 of 3" }, { waitText: "Servers selected" },
      smoothScroll("[role=dialog] .settings-dialog__body", 420),
      smoothScroll("[role=dialog] .settings-dialog__body", -420),
      { click: "text=Import selected", pause: 1_200 },
      { waitText: "Step 3 of 3" },
      smoothScroll("[role=dialog] .settings-dialog__body", 360),
      { click: "text=Finish", pause: 1_000 },
    ],
  },
  {
    id: "paste-token",
    query: INSTANT,
    setup: [{ click: "text=MCP" }, { waitFor: "text=Add server" }],
    steps: [
      { click: "text=Add server", pause: 700 },
      { fill: ADD_INPUT, text: PASTED_SNIPPET, pause: 900 },
      { waitText: "Detected: Config snippet" },
      { click: "[role=dialog] >>> text=Continue", pause: 1_300 },
      { waitText: "Filled in from n8n-mcp" },
      { scroll: "[role=dialog] .mcp-form-apps", pause: 900 },
      { click: "[role=dialog] >>> text=Add server", pause: 1_000 },
      { waitFor: ".app-notification" },
      // The demo does not list a saved server, so the clip ends on the notification instead of following View.
      { hover: ".app-notification >>> text=View", pause: 1_800 },
    ],
  },
  {
    id: "skill-catalog",
    query: `${INSTANT}&scanner=clean`,
    // Online catalogs are already on: the clip starts at Browse.
    setup: [
      { click: "text=Install" },
      { click: "text=Browse" },
      { click: "text=Turn on online catalogs" },
      { waitFor: "label=Search catalogs" },
    ],
    steps: [
      { fill: "label=Search catalogs", text: "pdf", typing: 110, pause: 200 },
      { click: "text=Search", pause: 900 },
      { click: "text=Details >> 0", pause: 800 },
      { click: "text=Review skill", pause: 400 },
      { waitGone: "text=Cancel scan", timeout: 15_000, pause: 1_200 },
      { hover: "[role=dialog] >>> text=Install after both scans", pause: 400 },
    ],
  },
  {
    id: "undo",
    query: INSTANT,
    steps: [
      { click: "text=History", pause: 900 },
      { click: "has=apply: 3 files (omp, claude-code)", pause: 900 },
      { click: "text=Undo this apply", pause: 1_800 },
      { click: "text=Client file backups", pause: 1_000 },
      { click: "text=Restore >> 0", pause: 1_800 },
    ],
  },
];

/**
 * Real-browser layout checks, run before every capture: long dialogs opened in a short window must keep
 * their buttons on screen (the bottom of `target` within the window).
 */
export const LAYOUT_CHECKS = [
  {
    id: "add-server-review",
    query: INSTANT,
    viewport: VIEWPORT,
    steps: [...addRemoteServer],
    target: "[role=dialog] >>> .mcp-edit-dialog__footer",
  },
  {
    id: "welcome-import",
    query: "?firstrun=1&apply=instant",
    viewport: { width: 1280, height: 600 },
    steps: [{ waitText: "Step 1 of 3" }, { click: "text=Next" }, { waitText: "Step 2 of 3" }, { waitText: "Servers selected" }],
    target: "[role=dialog] >>> .tool-manage-dialog__actions",
  },
  {
    id: "stop-managing",
    query: INSTANT,
    viewport: { width: 1280, height: 600 },
    steps: [...openSettingsSection("Stop managing"), { click: "text=Stop managing…" }, { waitText: "Still need Surjection" }],
    target: "[role=alertdialog], [role=dialog] >>> .tool-manage-dialog__actions",
  },
];
