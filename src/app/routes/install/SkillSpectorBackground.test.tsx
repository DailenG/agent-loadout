// No waiting for SkillSpector (1.3.0, M62): the review's split Install
// button and its remembered choice, Install now with the scan going on in
// the background, the card following the queue, the dangerous warning with
// Disable everywhere, cached results with their date and Scan again, and the
// checks done under the elapsed time.

import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { BackgroundScanWatcher } from "@/app/components/BackgroundScans";
import { formatScanDate } from "@/app/components/ExternalScan";
import { SkillExternalScanDialog } from "@/app/routes/skills/SkillExternalScan";
import { SkillsPage } from "@/app/routes/skills/SkillsPage";
import type { SkillInfo } from "@/ipc/bindings";
import { t } from "@/i18n/en";
import { MOCK_SKILL_LIST, MOCK_SKILL_REVIEW, ok } from "@/test/mockTransport";
import { renderWithProviders, type RenderOptions } from "@/test/renderWithProviders";
import {
  ANALYZER_KEYS,
  cachedResult,
  EXTERNAL_CLEAN,
  EXTERNAL_DANGEROUS,
  EXTERNAL_WARNING,
  SCANNER_NEEDS_PREPARE,
  SCANNER_ON,
  SCANNER_READY,
  type ScannerMockState,
} from "@/test/scannerData";
import { InstallPage } from "./InstallPage";
import { SkillReviewDialog } from "./SkillReviewDialog";

const WAIT = "Install after both scans";
const NOW = "Install now; SkillSpector checks in the background";
const MENU = "When to install";
const CACHED_AT = "2026-11-28T09:30:00Z";

const SKILL: SkillInfo = {
  id: "repo-notes",
  name: "repo-notes",
  description: null,
  fields: [],
  tags: [],
  source: { kind: "git", url: "https://github.com/acme/skills", path: null, gitRef: null, commit: "1111111" },
  allDetected: true,
  clients: [],
  method: "link",
  projectEnabled: false,
  projectShared: false,
  links: [],
  bytes: 100,
  hasContent: true,
  problems: [],
};

function scannerOn(extra: Partial<ScannerMockState> = {}): Partial<ScannerMockState> {
  return { ...SCANNER_ON, results: { review: EXTERNAL_CLEAN, update: EXTERNAL_CLEAN, skill: EXTERNAL_CLEAN }, ...extra };
}

function renderReview(options: RenderOptions = {}) {
  const onInstall = vi.fn();
  const view = renderWithProviders(
    <SkillReviewDialog review={MOCK_SKILL_REVIEW} isInstalling={false} onInstall={onInstall} onClose={() => undefined} />,
    options,
  );
  return { onInstall, ...view };
}

function args(transport: { invocations: { command: string; args: unknown[] }[] }, command: string) {
  return transport.invocations.filter((call) => call.command === command).map((call) => call.args);
}

/** The library with one skill, the queue watcher and (optionally) the Install page, as in the shell. */
function renderLibrary(options: RenderOptions, withInstall = false) {
  return renderWithProviders(
    <>
      {/* The shell's page heading: where focus goes when a closed dialog's opener can't take it. */}
      <h1 tabIndex={-1} data-focus-fallback>
        Page
      </h1>
      <BackgroundScanWatcher />
      {withInstall ? <InstallPage onOpenSkills={() => undefined} /> : null}
      <SkillsPage onOpenInstall={() => undefined} />
    </>,
    { ...options, commands: { listSkills: async () => ok({ ...MOCK_SKILL_LIST, skills: [SKILL] }), ...options.commands } },
  );
}

describe("The split Install button", () => {
  it.each([
    ["off", {}],
    ["off while ready", SCANNER_READY],
    ["on but not prepared", { ...SCANNER_NEEDS_PREPARE, enabled: true }],
  ])("is a single Install while SkillSpector is %s", async (_name, scanner) => {
    const { transport } = renderReview({ scanner });
    await waitFor(() => expect(transport.calls).toContain("scannerStatus"));
    expect(await screen.findByRole("button", { name: "Install" })).toBeEnabled();
    expect(screen.queryByRole("button", { name: MENU })).toBeNull();
  });

  it("is split while SkillSpector is on and ready, and starts from the remembered choice", async () => {
    renderReview({ scanner: scannerOn({ installChoice: "background" }) });
    expect(await screen.findByRole("button", { name: "Install now" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: MENU })).toHaveAttribute("aria-haspopup", "menu");
  });

  it("picks Install now from the keyboard, remembers it on this computer and installs while SkillSpector still runs", async () => {
    const { user, transport, onInstall } = renderReview({ scanner: scannerOn({ scanMs: 5_000 }) });
    const main = await screen.findByRole("button", { name: WAIT });
    await screen.findByRole("button", { name: "Cancel scan" });
    // Install after both scans waits for SkillSpector.
    expect(main).toBeDisabled();

    const toggle = screen.getByRole("button", { name: MENU });
    await user.click(toggle);
    expect(toggle).toHaveAttribute("aria-expanded", "true");
    const menu = screen.getByRole("menu", { name: MENU });
    const items = within(menu).getAllByRole("menuitemradio");
    expect(items.map((item) => item.getAttribute("aria-label"))).toEqual([WAIT, NOW]);
    expect(items[0]).toHaveAttribute("aria-checked", "true");
    expect(items[0]).toHaveFocus();
    expect(items[1]).toHaveAccessibleDescription("The skill is installed and can be in use before SkillSpector answers.");

    // Escape closes the menu only, back on its button.
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(toggle).toHaveFocus();
    expect(screen.getByRole("dialog", { name: "Review repo-notes" })).toBeInTheDocument();

    await user.click(toggle);
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("menuitemradio", { name: NOW })).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("menu")).toBeNull();
    expect(toggle).toHaveFocus();
    await waitFor(() => expect(args(transport, "setScannerInstallChoice")).toEqual([["background"]]));
    expect(await transport.commands.scannerStatus()).toMatchObject({ data: { installChoice: "background" } });

    const now = screen.getByRole("button", { name: "Install now" });
    expect(now).toBeEnabled();
    expect(screen.getByRole("button", { name: "Cancel scan" })).toBeInTheDocument();
    await user.click(now);
    // The review's own run is canceled and settles first.
    await waitFor(() => expect(onInstall).toHaveBeenCalledWith(false, "background"));
    expect(args(transport, "cancelExternalScan")).toHaveLength(1);
  });

  it("still needs Install anyway for a dangerous built-in verdict in background mode", async () => {
    const onInstall = vi.fn();
    const { user } = renderWithProviders(
      <SkillReviewDialog
        review={{ ...MOCK_SKILL_REVIEW, scan: { ...MOCK_SKILL_REVIEW.scan, verdict: "dangerous" } }}
        isInstalling={false}
        onInstall={onInstall}
        onClose={() => undefined}
      />,
      { scanner: scannerOn({ installChoice: "background", scanMs: 5_000 }) },
    );
    await screen.findByRole("button", { name: MENU });
    const anyway = screen.getByRole("button", { name: "Install anyway" });
    expect(anyway).toBeDisabled();
    await user.click(screen.getByRole("checkbox", { name: "I read the findings and want to go ahead anyway" }));
    await user.click(anyway);
    await waitFor(() => expect(onInstall).toHaveBeenCalledWith(true, "background"));
  });
});

describe("Install now", () => {
  it("closes the review once installed, and the card shows SkillSpector scanning, then its verdict", async () => {
    const { user, transport } = renderLibrary(
      {
        scanner: scannerOn({
          installChoice: "background",
          results: { review: EXTERNAL_CLEAN, update: EXTERNAL_CLEAN, skill: EXTERNAL_WARNING },
          scanMs: 600,
          progressSteps: ANALYZER_KEYS.slice(0, 2),
        }),
      },
      true,
    );
    await user.type(screen.getByRole("textbox", { name: "Git repository URL" }), "https://github.com/acme/skills");
    await user.click(screen.getByRole("button", { name: "Review and install" }));
    const review = await screen.findByRole("dialog", { name: "Review repo-notes" });
    await within(review).findByRole("button", { name: "Cancel scan" });
    const [[, reviewRun]] = args(transport, "externalScanReview");
    await user.click(within(review).getByRole("button", { name: "Install now" }));

    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Review repo-notes" })).toBeNull());
    expect(args(transport, "installReviewedSkill")[0].at(-1)).toBe("background");
    // The review's own run was canceled first; SkillSpector checks the installed copy instead.
    expect(args(transport, "cancelExternalScan")).toEqual([[reviewRun]]);
    expect(await screen.findByText("Installed repo-notes as repo-notes. SkillSpector checks it in the background.")).toBeInTheDocument();
    // Focus didn't fall to the page body when the review went away.
    expect(document.activeElement).not.toBe(document.body);

    const card = screen.getByRole("article", { name: "repo-notes" });
    expect(await within(card).findByText("Scanning with SkillSpector…", undefined, { timeout: 3_000 })).toBeInTheDocument();
    expect(await within(card).findByText("SkillSpector: Warnings", undefined, { timeout: 3_000 })).toBeInTheDocument();
    expect(within(card).queryByText("Scanning with SkillSpector…")).toBeNull();
  });

  it("doesn't wait for the review's running scan: it cancels it, installs, and queues the background scan", async () => {
    const { user, transport } = renderLibrary(
      // Long enough that waiting for the review's scan would time the test out.
      { scanner: scannerOn({ installChoice: "background", scanMs: 60_000 }) },
      true,
    );
    await user.type(screen.getByRole("textbox", { name: "Git repository URL" }), "https://github.com/acme/skills");
    await user.click(screen.getByRole("button", { name: "Review and install" }));
    const review = await screen.findByRole("dialog", { name: "Review repo-notes" });
    await within(review).findByRole("button", { name: "Cancel scan" });
    await user.click(within(review).getByRole("button", { name: "Install now" }));

    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Review repo-notes" })).toBeNull());
    const order = transport.calls.filter((call) => call === "cancelExternalScan" || call === "installReviewedSkill");
    expect(order).toEqual(["cancelExternalScan", "installReviewedSkill"]);
    expect(await screen.findByText("Installed repo-notes as repo-notes. SkillSpector checks it in the background.")).toBeInTheDocument();
    const card = screen.getByRole("article", { name: "repo-notes" });
    expect(await within(card).findByText("Scanning with SkillSpector…")).toBeInTheDocument();
  });

  it("doesn't promise a background scan while SkillSpector is on but not prepared", async () => {
    const { user } = renderLibrary(
      { scanner: { ...SCANNER_NEEDS_PREPARE, enabled: true, installChoice: "background" } },
      true,
    );
    await user.type(screen.getByRole("textbox", { name: "Git repository URL" }), "https://github.com/acme/skills");
    await user.click(screen.getByRole("button", { name: "Review and install" }));
    const review = await screen.findByRole("dialog", { name: "Review repo-notes" });
    await user.click(await within(review).findByRole("button", { name: "Install" }));
    expect(await screen.findByText("Installed repo-notes as repo-notes.")).toBeInTheDocument();
    expect(screen.queryByText(/checks it in the background/)).toBeNull();
  });

  it("takes a waiting scan off the queue on Cancel scan, back to Scan now", async () => {
    const { user, transport } = renderLibrary({ scanner: scannerOn({ scanMs: 60_000 }) });
    const card = await screen.findByRole("article", { name: "repo-notes" });
    await user.click(within(card).getByRole("button", { name: /^Expand/ }));
    // Another skill's scan runs first.
    await transport.commands.queueExternalScan("other", false);
    await user.click(await within(card).findByRole("button", { name: "Scan now: repo-notes" }));
    expect(await within(card).findByText("SkillSpector: waiting")).toBeInTheDocument();
    const cancel = within(card).getByRole("button", { name: "Cancel scan: repo-notes" });
    await user.click(cancel);
    expect(await within(card).findByText("Not scanned with SkillSpector yet.")).toBeInTheDocument();
    expect(within(card).queryByText("SkillSpector: waiting")).toBeNull();
    // The same button, so the focus stays on it.
    expect(within(card).getByRole("button", { name: "Scan now: repo-notes" })).toBe(cancel);
  });

  it("shows waiting, then the checks done while it scans; a skill without a result offers Scan now", async () => {
    // The queue is driven by hand here: Scan now only asks for a run id.
    const { user, transport } = renderLibrary({ scanner: scannerOn(), commands: { queueExternalScan: async () => ok("bg-9") } });
    const card = await screen.findByRole("article", { name: "repo-notes" });
    await user.click(within(card).getByRole("button", { name: /^Expand/ }));
    expect(await within(card).findByText("Not scanned with SkillSpector yet.")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "Scan now: repo-notes" }));
    const [[id, rescan]] = args(transport, "queueExternalScan");
    expect([id, rescan]).toEqual(["repo-notes", false]);

    // Another skill's scan runs first: this one waits in the queue.
    act(() => transport.backgroundScan({ id: "repo-notes", runId: "bg-9", state: "queued", result: null, error: null }));
    expect(await within(card).findByText("SkillSpector: waiting")).toBeInTheDocument();
    act(() => transport.backgroundScan({ id: "repo-notes", runId: "bg-9", state: "started", result: null, error: null }));
    // The card follows run bg-9 once it shows the scan.
    expect(await within(card).findAllByText("Scanning with SkillSpector…")).toHaveLength(2);
    await act(async () => {});
    act(() => transport.scanProgress({ runId: "bg-9", done: 4, total: 22, analyzer: "static_patterns_ssrf" }));
    expect(await within(card).findByText("4 of 22 checks done")).toBeInTheDocument();
    expect(within(card).getByText(/4 of 22 checks done \(last: Server-side request forgery\)/)).toBeInTheDocument();
    // An app quit mid-scan: nothing is kept, the card offers Scan now again.
    act(() =>
      transport.backgroundScan({
        id: "repo-notes",
        runId: "bg-9",
        state: "failed",
        result: null,
        error: { code: "canceled", message: "canceled" },
      }),
    );
    expect(await within(card).findByText("Not scanned with SkillSpector yet.")).toBeInTheDocument();
    expect(within(card).getByRole("button", { name: "Scan now: repo-notes" })).toBeInTheDocument();
  });

  it("warns when the background scan rates the skill dangerous; Disable everywhere turns it off in every client", async () => {
    const { user, transport } = renderLibrary({
      scanner: scannerOn({ results: { review: EXTERNAL_CLEAN, update: EXTERNAL_CLEAN, skill: EXTERNAL_DANGEROUS } }),
    });
    const card = await screen.findByRole("article", { name: "repo-notes" });
    await user.click(within(card).getByRole("button", { name: /^Expand/ }));
    await user.click(await within(card).findByRole("button", { name: "Scan now: repo-notes" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("SkillSpector rated repo-notes dangerous. Disable it everywhere unless you trust it.");
    expect(within(alert).getByRole("button", { name: "View" })).toBeInTheDocument();
    expect(await within(card).findByText("SkillSpector: Dangerous")).toBeInTheDocument();
    await user.click(within(alert).getByRole("button", { name: "Disable everywhere" }));
    await waitFor(() => expect(args(transport, "setSkillClients")).toEqual([["repo-notes", [], false, null]]));
  });
});

describe("Cached SkillSpector results", () => {
  it("show at once in the review with their date; Scan again runs SkillSpector", async () => {
    const { user, transport } = renderReview({
      scanner: scannerOn({ results: { review: EXTERNAL_CLEAN, update: EXTERNAL_CLEAN, skill: EXTERNAL_CLEAN }, cache: { review: cachedResult(EXTERNAL_WARNING, CACHED_AT) } }),
    });
    const section = await screen.findByRole("region", { name: "External scan" });
    expect(await within(section).findByText(`Scanned with SkillSpector 2.13.7 on ${formatScanDate(CACHED_AT)}.`)).toBeInTheDocument();
    expect(within(section).getByText("scripts/env_report.py:14")).toBeInTheDocument();
    expect(args(transport, "externalScanReview")).toEqual([]);
    expect(screen.getByRole("button", { name: WAIT })).toBeEnabled();

    await user.click(within(section).getByRole("button", { name: "Scan again" }));
    await waitFor(() => expect(args(transport, "externalScanReview")).toHaveLength(1));
    expect(args(transport, "externalScanReview")[0][2]).toBe(true);
    expect(await within(section).findByText("SkillSpector found nothing to point out. No scan can prove content is safe; review what you install.")).toBeInTheDocument();
    expect(within(section).queryByText(/^Scanned with SkillSpector/)).toBeNull();
  });

  it("show at once for a library skill, with Scan again", async () => {
    const { user, transport } = renderWithProviders(
      <SkillExternalScanDialog skill={SKILL} cached={cachedResult(EXTERNAL_CLEAN, CACHED_AT)} onClose={() => undefined} />,
      { scanner: scannerOn() },
    );
    const dialog = await screen.findByRole("dialog", { name: "SkillSpector: repo-notes" });
    expect(await within(dialog).findByText(`Scanned with SkillSpector 2.13.7 on ${formatScanDate(CACHED_AT)}.`)).toBeInTheDocument();
    expect(args(transport, "externalScanSkill")).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Scan again" }));
    await waitFor(() => expect(args(transport, "externalScanSkill")).toEqual([["repo-notes", expect.any(String), true]]));
  });
});

describe("The progress line", () => {
  it("says SkillSpector is starting, then counts finished checks, ignores other runs and missing counts, and stays out of the live region", async () => {
    const { transport } = renderReview({ scanner: scannerOn({ scanMs: 10_000 }) });
    const section = await screen.findByRole("region", { name: "External scan" });
    await within(section).findByRole("button", { name: "Cancel scan" });
    const [[, runId]] = args(transport, "externalScanReview") as [[string, string, boolean]];
    // SkillSpector loads for about 25 s before its first check finishes.
    expect(within(section).getByText(t("external.starting"))).toBeInTheDocument();

    act(() => transport.scanProgress({ runId, done: 0, total: 22, analyzer: "static_yara" }));
    act(() => transport.scanProgress({ runId: "someone-else", done: 3, total: 22, analyzer: "static_yara" }));
    expect(within(section).getByText(t("external.starting"))).toBeInTheDocument();
    expect(within(section).queryByText(/checks done/)).toBeNull();

    act(() => transport.scanProgress({ runId, done: 7, total: 22, analyzer: "static_patterns_supply_chain" }));
    expect(within(section).getByText("7 of 22 checks done (last: Supply chain)")).toBeInTheDocument();
    expect(within(section).queryByText(t("external.starting"))).toBeNull();
    // A late, lower count never moves it back.
    act(() => transport.scanProgress({ runId, done: 5, total: 22, analyzer: "static_yara" }));
    expect(within(section).getByText("7 of 22 checks done (last: Supply chain)")).toBeInTheDocument();
    // A check this build doesn't name shows the count alone.
    act(() => transport.scanProgress({ runId, done: 8, total: 22, analyzer: "static_patterns_new_thing" }));
    expect(within(section).getByText("8 of 22 checks done")).toBeInTheDocument();

    expect(within(section).getByRole("status")).toHaveTextContent(/^Scanning with SkillSpector…$/);
  });
});
