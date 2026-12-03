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

const openPaste = [
  { click: "text=MCP" },
  { waitFor: "text=Paste config" },
  { click: "text=Paste config" },
  { waitFor: "label=Paste a config snippet" },
  { fill: "label=Paste a config snippet", text: PASTED_SNIPPET },
  { click: "text=Convert" },
  { waitText: "Filled the form from n8n-mcp" },
  { scrollTop: "[role=dialog] textarea", to: 0 },
];

const addRemoteServer = [
  { click: "text=MCP" },
  { waitFor: "text=Paste config" },
  { click: "text=Add" },
  { waitFor: "label=Transport" },
  { click: "label=Transport" },
  { click: "text=Streamable HTTP" },
  { fill: "label=ID", text: "acme-docs" },
  { fill: "label=Display name", text: "Acme Docs" },
  { fill: "label=URL", text: "https://mcp.example.com/mcp" },
  { click: "label=omp" },
  { click: "label=Claude Code" },
  { click: "label=Codex" },
  { scroll: "label=Transport" },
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
    highlight: ["text=Paste config", "text=Add"],
  },
  // Paste a snippet with a token (how-to/paste-token.md).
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
    steps: [...openPaste, { click: "label=omp" }, { click: "label=Claude Code" }, { click: "label=Codex" }, { scroll: "label=URL" }],
    crop: DIALOG,
    pad: 24,
    highlight: "[role=dialog] >>> text=Save",
  },
  // A remote server with only a URL (how-to/oauth-url.md).
  {
    id: "oauth-url-form",
    query: INSTANT,
    steps: addRemoteServer,
    crop: DIALOG,
    pad: 24,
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
    steps: reviewPdf,
    crop: DIALOG,
    pad: 24,
  },
  {
    id: "skill-catalog-review-done",
    query: `${INSTANT}&scanner=clean`,
    steps: [...reviewPdf, { waitGone: "text=Cancel scan", timeout: 15_000 }],
    crop: DIALOG,
    pad: 24,
    highlight: "[role=dialog] >>> text=Install",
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
    steps: [...addRemoteServer, { click: "[role=dialog] >>> text=Save" }, { waitFor: ".app-notification" }],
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
    setup: [{ click: "text=MCP" }, { waitFor: "text=Paste config" }],
    steps: [
      { click: "text=Paste config", pause: 700 },
      { fill: "label=Paste a config snippet", text: PASTED_SNIPPET, pause: 600 },
      { click: "text=Convert", pause: 1_300 },
      { waitText: "Filled the form from n8n-mcp" },
      { scrollTop: "[role=dialog] textarea", to: 0, pause: 300 },
      { click: "label=omp", pause: 250 },
      { click: "label=Claude Code", pause: 250 },
      { click: "label=Codex", pause: 600 },
      { click: "[role=dialog] >>> text=Save", pause: 1_200 },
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
      { hover: "[role=dialog] >>> text=Install", pause: 400 },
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
