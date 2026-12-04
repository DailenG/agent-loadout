import { screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it } from "vitest";
import { renderWithProviders } from "@/test/renderWithProviders";
import { SCANNER_NEEDS_PREPARE, SCANNER_ON, SCANNER_PRIVATE, SCANNER_READY } from "@/test/scannerData";
import { SecuritySection } from "./SecuritySection";

function invoked(transport: { invocations: { command: string; args: unknown[] }[] }, command: string) {
  return transport.invocations.filter((call) => call.command === command).map((call) => call.args);
}

/** Nothing that runs SkillSpector or downloads it. */
function runCalls(transport: { calls: string[] }) {
  return transport.calls.filter(
    (call) => call.startsWith("externalScan") || call === "prepareScanner" || call === "setupScanner" || call === "removePrivateUv",
  );
}

/** Settings with a way to leave it and come back, as navigating does (the app's caches stay). */
function Leavable() {
  const [shown, setShown] = useState(true);
  return (
    <>
      <button type="button" onClick={() => setShown((value) => !value)}>
        {shown ? "Leave Settings" : "Back to Settings"}
      </button>
      {shown ? <SecuritySection /> : null}
    </>
  );
}

const SWITCH = "Use SkillSpector";

describe("SecuritySection (SkillSpector)", () => {
  it("discloses that it runs here and exactly what can leave the machine, before anything is on, and runs nothing", async () => {
    const { transport, user } = renderWithProviders(<SecuritySection />);
    expect(await screen.findByText("SkillSpector (optional)")).toBeInTheDocument();
    expect(screen.getByText(/runs it in every install and update review as soon as the review opens/)).toBeInTheDocument();
    expect(
      screen.getByText(
        "SkillSpector runs on this computer and never uploads the skill. Nothing leaves this machine except the names and versions of the skill's dependencies, sent to OSV.dev (api.osv.dev) to look up known vulnerabilities, when the skill has a dependency manifest (requirements.txt, package.json, pyproject.toml or Pipfile).",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Preparing the uvx form once downloads SkillSpector 2.13.7 and its dependencies (a few hundred MB) from PyPI, and a Python 3.13 build when uv has none; scans themselves never download anything.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Set up, when uv is missing, also downloads uv (about 16 MB) from GitHub once, checked against SHA-256 values built into Surjection, and keeps it, its cache and the Python it downloads inside Surjection's data folder; Remove deletes them.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "No account, no token, no upload of skill content. Surjection runs it only on skills, never on MCP servers (SkillSpector does not read MCP client configs), and only when you turn it on (or pass --external).",
      ),
    ).toBeInTheDocument();
    // The project through the fixed help topic only.
    await user.click(screen.getByRole("button", { name: "SkillSpector 2.13.7 on GitHub" }));
    expect(invoked(transport, "openHelp")).toEqual([["skillspector"]]);
    expect(await screen.findByText("Not available")).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: SWITCH })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: SWITCH })).not.toBeChecked();
    expect(runCalls(transport)).toEqual([]);
  });

  it("gives setup instructions when neither uv nor SkillSpector is found, Python 3.14 included", async () => {
    const { transport, user } = renderWithProviders(<SecuritySection />);
    expect(await screen.findByText("Neither uv nor SkillSpector was found on PATH.")).toBeInTheDocument();
    expect(screen.getByText("Or set it up yourself")).toBeInTheDocument();
    expect(screen.getByText("Install either one yourself, then choose Check again:")).toBeInTheDocument();
    expect(screen.getByText("pipx install skillspector==2.13.7 --python 3.13")).toBeInTheDocument();
    expect(
      screen.getByText("Python 3.14 is not supported yet: SkillSpector's YARA dependency has no build for it. Use Python 3.13."),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "How to install uv" }));
    expect(invoked(transport, "openHelp")).toEqual([["uv_install"]]);
    expect(screen.queryByRole("button", { name: "Prepare" })).toBeNull();
    expect(screen.getByText("Available once SkillSpector is ready (see Status).")).toBeInTheDocument();
    expect(runCalls(transport)).toEqual([]);
    // Check again asks for the detection again.
    const before = invoked(transport, "scannerStatus").length;
    await user.click(screen.getByRole("button", { name: "Check again" }));
    await waitFor(() => expect(invoked(transport, "scannerStatus").length).toBe(before + 1));
  });

  it("shows the uvx runtime when ready, the timeout, and turns it on and off", async () => {
    const { transport, user } = renderWithProviders(<SecuritySection />, { scanner: SCANNER_READY });
    expect(await screen.findByText("SkillSpector 2.13.7 runs through uvx with Python 3.13.")).toBeInTheDocument();
    expect(screen.getByText("Ready")).toBeInTheDocument();
    expect(screen.getByText("600 s")).toBeInTheDocument();
    expect(screen.getByText(/Each scan stops after 600 seconds and then says Not scanned \(timed out\)/)).toBeInTheDocument();
    expect(screen.queryByText(/is not tested with this Surjection/)).toBeNull();
    expect(screen.queryByText(/Set up SkillSpector/)).toBeNull();
    const enable = screen.getByRole("checkbox", { name: SWITCH });
    expect(enable).toBeEnabled();
    await user.click(enable);
    await waitFor(() => expect(screen.getByRole("checkbox", { name: SWITCH })).toBeChecked());
    await user.click(screen.getByRole("checkbox", { name: SWITCH }));
    await waitFor(() => expect(screen.getByRole("checkbox", { name: SWITCH })).not.toBeChecked());
    expect(invoked(transport, "setScannerEnabled")).toEqual([[true], [false]]);
    expect(runCalls(transport)).toEqual([]);
  });

  it("shows a skillspector on PATH with its version and the untested-version note", async () => {
    renderWithProviders(<SecuritySection />, { scanner: { ...SCANNER_ON, runtime: "path", version: "2.14.0" } });
    expect(await screen.findByText("SkillSpector 2.14.0 on PATH.")).toBeInTheDocument();
    expect(screen.getByText(/^SkillSpector 2\.14\.0 is not tested with this Surjection \(tested: 2\.13\.7\)/)).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: SWITCH })).toBeChecked();
  });

  it("prepares with uv's lines as announced progress, then can be turned on, without turning itself on", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, {
      scanner: { ...SCANNER_NEEDS_PREPARE, prepareStepMs: 60 },
    });
    expect(await screen.findByText("Needs Prepare")).toBeInTheDocument();
    expect(screen.getByText(/uv is on PATH, but SkillSpector 2\.13\.7 isn't downloaded yet/)).toBeInTheDocument();
    expect(screen.getByText(/^Downloads SkillSpector 2\.13\.7 and its dependencies \(a few hundred MB\) from PyPI once/)).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: SWITCH })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Prepare" }));
    const bar = await screen.findByRole("progressbar", { name: "Prepare progress" });
    await waitFor(() => expect(bar.getAttribute("aria-valuetext")).toMatch(/^Downloading /));
    expect(screen.getByText("Preparing SkillSpector. This can take several minutes.")).toHaveAttribute("role", "status");
    expect(await screen.findByText("SkillSpector 2.13.7 is ready. Turn it on when you want it in reviews.", undefined, { timeout: 3_000 })).toBeInTheDocument();
    expect(screen.getByText("SkillSpector 2.13.7 runs through uvx with Python 3.13.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Prepare" })).toBeNull();
    const enable = screen.getByRole("checkbox", { name: SWITCH });
    expect(enable).toBeEnabled();
    expect(enable).not.toBeChecked();
    expect(invoked(transport, "prepareScanner")).toHaveLength(1);
    expect(transport.calls.filter((call) => call.startsWith("externalScan"))).toEqual([]);
  });

  it("keeps Prepare's progress and Cancel across leaving Settings, and never starts a second one", async () => {
    const { user, transport } = renderWithProviders(<Leavable />, { scanner: { ...SCANNER_NEEDS_PREPARE, prepareStepMs: 120 } });
    await user.click(await screen.findByRole("button", { name: "Prepare" }));
    await screen.findByRole("progressbar", { name: "Prepare progress" });
    await user.click(screen.getByRole("button", { name: "Leave Settings" }));
    await user.click(screen.getByRole("button", { name: "Back to Settings" }));
    expect(await screen.findByRole("progressbar", { name: "Prepare progress" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel Prepare" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Prepare" })).toBeNull();
    expect(invoked(transport, "prepareScanner")).toHaveLength(1);
    expect(
      await screen.findByText("SkillSpector 2.13.7 runs through uvx with Python 3.13.", undefined, {
        timeout: 3_000,
      }),
    ).toBeInTheDocument();
  });

  it("cancels a Prepare in progress, keeping focus on the one Prepare / Cancel Prepare button", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, { scanner: { ...SCANNER_NEEDS_PREPARE, prepareStepMs: 200 } });
    await user.click(await screen.findByRole("button", { name: "Prepare" }));
    await screen.findByRole("progressbar", { name: "Prepare progress" });
    expect(screen.getByRole("button", { name: "Cancel Prepare" })).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "Cancel Prepare" }));
    expect(invoked(transport, "cancelExternalScan")).toEqual([[null]]);
    expect(await screen.findByText("Prepare canceled. SkillSpector isn't ready yet.")).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Prepare" })).toHaveFocus();
    expect(screen.getByText("Needs Prepare")).toBeInTheDocument();
  });

  it("moves focus to the Status badge once Prepare succeeds and its row goes away", async () => {
    const { user } = renderWithProviders(<SecuritySection />, { scanner: { ...SCANNER_NEEDS_PREPARE, prepareStepMs: 60 } });
    await user.click(await screen.findByRole("button", { name: "Prepare" }));
    expect(await screen.findByText("SkillSpector 2.13.7 runs through uvx with Python 3.13.", undefined, { timeout: 3_000 })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Prepare/ })).toBeNull();
    expect(screen.getByText("Ready")).toHaveFocus();
  });

  it("cancels a Prepare whose Cancel reached the backend before Prepare itself did", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, { scanner: { ...SCANNER_NEEDS_PREPARE, prepareStepMs: 60 } });
    // The progress subscription takes a while, so Cancel is clicked before `prepareScanner` is called.
    const subscribe = transport.events.onScannerPrepareProgress;
    let release: () => void = () => undefined;
    const subscribed = new Promise<void>((resolve) => {
      release = resolve;
    });
    transport.events.onScannerPrepareProgress = async (handler) => {
      await subscribed;
      return subscribe(handler);
    };
    await user.click(await screen.findByRole("button", { name: "Prepare" }));
    await user.click(await screen.findByRole("button", { name: "Cancel Prepare" }));
    expect(invoked(transport, "prepareScanner")).toHaveLength(0);
    release();
    expect(await screen.findByText("Prepare canceled. SkillSpector isn't ready yet.")).toBeInTheDocument();
    expect(invoked(transport, "prepareScanner")).toHaveLength(1);
    expect(screen.getByText("Needs Prepare")).toBeInTheDocument();
  });

  it("runs Prepare once more when the backend answers with a cancel the user didn't ask for this time", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, { scanner: { ...SCANNER_NEEDS_PREPARE, prepareStepMs: 30 } });
    // A cancel that arrived after an earlier Prepare ended: the backend keeps it for the next one.
    await transport.commands.cancelExternalScan(null);
    await user.click(await screen.findByRole("button", { name: "Prepare" }));
    expect(await screen.findByText("SkillSpector 2.13.7 runs through uvx with Python 3.13.", undefined, { timeout: 3_000 })).toBeInTheDocument();
    expect(invoked(transport, "prepareScanner")).toHaveLength(2);
    expect(screen.queryByText("Prepare canceled. SkillSpector isn't ready yet.")).toBeNull();
  });

  it("can be turned off while Prepare runs", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, {
      scanner: { ...SCANNER_NEEDS_PREPARE, enabled: true, prepareStepMs: 200 },
    });
    await user.click(await screen.findByRole("button", { name: "Prepare" }));
    await screen.findByRole("progressbar", { name: "Prepare progress" });
    const enable = screen.getByRole("checkbox", { name: SWITCH });
    expect(enable).toBeChecked();
    expect(enable).toBeEnabled();
    await user.click(enable);
    await waitFor(() => expect(screen.getByRole("checkbox", { name: SWITCH })).not.toBeChecked());
    expect(invoked(transport, "setScannerEnabled")).toEqual([[false]]);
    // Off, it can't be turned back on until Prepare ends.
    expect(screen.getByRole("checkbox", { name: SWITCH })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Cancel Prepare" }));
  });

  it("says why a Prepare failed, with uv's last line", async () => {
    const { user } = renderWithProviders(<SecuritySection />, {
      scanner: {
        ...SCANNER_NEEDS_PREPARE,
        prepareError: { code: "scanner_download_failed", message: "error: Failed to fetch: `https://pypi.org/simple/skillspector/`" },
      },
    });
    await user.click(await screen.findByRole("button", { name: "Prepare" }));
    expect(
      await screen.findByText("SkillSpector could not be downloaded. Nothing was turned on; check the connection and try Prepare again."),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Last message from uv: error: Failed to fetch: `https://pypi.org/simple/skillspector/`"),
    ).toBeInTheDocument();
    expect(screen.getByText("Needs Prepare")).toBeInTheDocument();
  });

  it("lets a switch left on be turned off when SkillSpector can't run here, and says so", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, { scanner: { enabled: true } });
    expect(await screen.findByText(/^SkillSpector is on but can't run here yet/)).toBeInTheDocument();
    const enable = screen.getByRole("checkbox", { name: SWITCH });
    expect(enable).toBeChecked();
    expect(enable).toBeEnabled();
    await user.click(enable);
    await waitFor(() => expect(screen.getByRole("checkbox", { name: SWITCH })).toBeDisabled());
    expect(invoked(transport, "setScannerEnabled")).toEqual([[false]]);
  });

  it("points a 0.7.0 Snyk Agent Scan leftover to the CLI only", async () => {
    renderWithProviders(<SecuritySection />, { scanner: { snykInstalled: true } });
    const label = await screen.findByText("Snyk Agent Scan (from Surjection 0.7.0)");
    const row = label.closest(".settings-form-item") as HTMLElement;
    expect(within(row).getByText(/It's disabled and never runs/)).toBeInTheDocument();
    expect(within(row).getByText("surject scanner remove")).toBeInTheDocument();
    expect(within(row).queryByRole("button")).toBeNull();
  });

  it("offers Set up only when SkillSpector isn't available and this platform has a uv pin", async () => {
    const first = renderWithProviders(<SecuritySection />);
    expect(await screen.findByRole("button", { name: "Set up SkillSpector" })).toBeEnabled();
    expect(
      screen.getByText(
        "Downloads uv (about 16 MB) from GitHub into Surjection's data folder, then SkillSpector and Python 3.13 (a few hundred MB) from PyPI. Nothing outside Surjection's data folder changes; Remove undoes it.",
      ),
    ).toBeInTheDocument();
    first.unmount();

    // No uv pin for this platform: the manual instructions only, under their own title.
    const second = renderWithProviders(<SecuritySection />, { scanner: { setupSupported: false } });
    expect(await screen.findByText("Neither uv nor SkillSpector was found on PATH.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Set up SkillSpector" })).toBeNull();
    expect(screen.getByText("Set up SkillSpector")).toBeInTheDocument();
    expect(screen.queryByText("Or set it up yourself")).toBeNull();
    second.unmount();

    for (const scanner of [SCANNER_NEEDS_PREPARE, SCANNER_READY, SCANNER_PRIVATE]) {
      const view = renderWithProviders(<SecuritySection />, { scanner });
      expect(await screen.findByText(/^(Ready|Needs Prepare)$/)).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Set up SkillSpector" })).toBeNull();
      expect(screen.queryByText("Or set it up yourself")).toBeNull();
      view.unmount();
    }
  });

  it("sets up with a determinate uv download, then uv's lines, announced, without turning itself on", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, {
      scanner: { setupDownloadSteps: 3, setupStepMs: 150, prepareStepMs: 150 },
    });
    await user.click(await screen.findByRole("button", { name: "Set up SkillSpector" }));
    expect(screen.getByRole("button", { name: "Cancel setup" })).toHaveFocus();
    const download = await screen.findByRole("progressbar", { name: "uv download progress" });
    expect(download).toHaveAttribute("max", "15641577");
    await waitFor(() => expect(download.getAttribute("aria-valuetext")).toMatch(/^Downloading uv: \d+\.\d of 15\.6 MB$/));
    expect(Number(download.getAttribute("value"))).toBeGreaterThan(0);
    expect(screen.getByText("Setting up SkillSpector: downloading uv from GitHub.")).toHaveAttribute("role", "status");
    // uv is in place: its lines under the indeterminate bar.
    const bar = await screen.findByRole("progressbar", { name: "Setup progress" }, { timeout: 3_000 });
    expect(bar).not.toHaveAttribute("value");
    expect(screen.queryByRole("progressbar", { name: "uv download progress" })).toBeNull();
    await waitFor(() => expect(bar.getAttribute("aria-valuetext")).toMatch(/^Downloading /));
    expect(
      screen.getByText("Setting up SkillSpector: downloading SkillSpector with uv. This can take several minutes."),
    ).toHaveAttribute("role", "status");
    expect(screen.getByRole("button", { name: "Cancel setup" })).toHaveFocus();
    expect(
      await screen.findByText("SkillSpector 2.13.7 is set up. Turn it on when you want it in reviews.", undefined, { timeout: 5_000 }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Ready through uv installed by Surjection: SkillSpector 2.13.7 runs with Python 3.13, all inside Surjection's data folder.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("uv 0.13.10, installed by Surjection in its data folder (with its cache and Python)")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Set up SkillSpector|Cancel setup/ })).toBeNull();
    expect(screen.queryByText("Or set it up yourself")).toBeNull();
    expect(screen.getByText("Ready")).toHaveFocus();
    const enable = screen.getByRole("checkbox", { name: SWITCH });
    expect(enable).toBeEnabled();
    expect(enable).not.toBeChecked();
    expect(invoked(transport, "setupScanner")).toHaveLength(1);
    expect(invoked(transport, "prepareScanner")).toHaveLength(0);
  });

  it("cancels a Set up in progress, keeping focus on the one Set up / Cancel setup button", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, { scanner: { setupStepMs: 200 } });
    await user.click(await screen.findByRole("button", { name: "Set up SkillSpector" }));
    await screen.findByRole("progressbar", { name: "uv download progress" });
    expect(screen.getByRole("button", { name: "Cancel setup" })).toHaveFocus();
    // Check again waits for it.
    expect(screen.getByRole("button", { name: "Check again" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Cancel setup" }));
    expect(invoked(transport, "cancelExternalScan")).toEqual([[null]]);
    expect(await screen.findByText("Setup canceled. SkillSpector isn't ready yet.")).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Set up SkillSpector" })).toHaveFocus();
    expect(screen.getByText("Not available")).toBeInTheDocument();
    expect(screen.queryByText(/installed by Surjection in its data folder/)).toBeNull();
  });

  it("says why a Set up failed while downloading uv", async () => {
    const { user } = renderWithProviders(<SecuritySection />, {
      scanner: {
        setupError: { code: "scanner_download_failed", message: "uv 0.13.10 could not be downloaded from github.com" },
      },
    });
    await user.click(await screen.findByRole("button", { name: "Set up SkillSpector" }));
    expect(
      await screen.findByText(
        "uv or SkillSpector could not be downloaded. Nothing was turned on; check the connection (and any proxy) and try Set up again.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Last message: uv 0.13.10 could not be downloaded from github.com")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Set up SkillSpector" })).toBeEnabled();
  });

  it("shows the uv Surjection installed and removes it after a confirm that says scans will read Not scanned", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, { scanner: { ...SCANNER_PRIVATE, enabled: true } });
    expect(
      await screen.findByText(
        "Ready through uv installed by Surjection: SkillSpector 2.13.7 runs with Python 3.13, all inside Surjection's data folder.",
      ),
    ).toBeInTheDocument();
    const label = screen.getByText("uv installed by Surjection");
    const row = label.closest(".settings-form-item") as HTMLElement;
    expect(within(row).getByText("uv 0.13.10, installed by Surjection in its data folder (with its cache and Python)")).toBeInTheDocument();

    // Canceled: nothing removed.
    await user.click(within(row).getByRole("button", { name: "Remove" }));
    let confirm = await screen.findByRole("alertdialog", { name: "Remove uv installed by Surjection?" });
    expect(within(confirm).getByText(/SkillSpector stops working until you set it up again\.$/)).toBeInTheDocument();
    expect(
      within(confirm).getByText("SkillSpector is on: until you set it up again, reviews will read Not scanned."),
    ).toBeInTheDocument();
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(invoked(transport, "removePrivateUv")).toEqual([]);

    await user.click(within(row).getByRole("button", { name: "Remove" }));
    confirm = await screen.findByRole("alertdialog", { name: "Remove uv installed by Surjection?" });
    await user.click(within(confirm).getByRole("button", { name: "Remove" }));
    expect(await screen.findByText("Removed uv installed by Surjection, with its cache and Python.")).toBeInTheDocument();
    expect(invoked(transport, "removePrivateUv")).toEqual([[]]);
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(screen.getByText("Not available")).toHaveFocus();
    expect(screen.queryByText("uv installed by Surjection")).toBeNull();
    expect(screen.getByRole("button", { name: "Set up SkillSpector" })).toBeInTheDocument();
    // The switch is left as is.
    expect(screen.getByRole("checkbox", { name: SWITCH })).toBeChecked();
  });

  it("asks before Remove without the Not scanned note when SkillSpector is off", async () => {
    const { user } = renderWithProviders(<SecuritySection />, { scanner: SCANNER_PRIVATE });
    await user.click(await screen.findByRole("button", { name: "Remove" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Remove uv installed by Surjection?" });
    expect(within(confirm).queryByText(/Not scanned/)).toBeNull();
    expect(within(confirm).getByText("SkillSpector stops working until you set it up again.")).toBeInTheDocument();
  });

  it("doesn't say SkillSpector stops working when it runs through the user's own uv", async () => {
    const { user } = renderWithProviders(<SecuritySection />, {
      scanner: { ...SCANNER_PRIVATE, uvSource: "system", enabled: true },
    });
    expect(await screen.findByText("SkillSpector 2.13.7 runs through uvx with Python 3.13.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Remove" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Remove uv installed by Surjection?" });
    expect(within(confirm).getByText(/^Deletes uv 0\.13\.10, its cache/)).toBeInTheDocument();
    expect(within(confirm).queryByText(/stops working|Not scanned/)).toBeNull();
  });

  it("offers Remove for leftover files of the uv Surjection installed", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, { scanner: { privateUvPresent: true } });
    const label = await screen.findByText("uv installed by Surjection");
    const row = label.closest(".settings-form-item") as HTMLElement;
    expect(
      within(row).getByText(
        "Leftover files from uv installed by Surjection, in its data folder (from an unfinished Set up, or uv's cache)",
      ),
    ).toBeInTheDocument();
    // Set up is offered beside it.
    expect(screen.getByRole("button", { name: "Set up SkillSpector" })).toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Remove" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Remove uv installed by Surjection?" });
    expect(
      within(confirm).getByText(
        "Deletes the leftover files of uv installed by Surjection (its cache and any Python it downloaded) from Surjection's data folder.",
      ),
    ).toBeInTheDocument();
    expect(within(confirm).queryByText(/stops working|Not scanned/)).toBeNull();
    await user.click(within(confirm).getByRole("button", { name: "Remove" }));
    expect(await screen.findByText("Removed the leftover files of uv installed by Surjection.")).toBeInTheDocument();
    expect(invoked(transport, "removePrivateUv")).toEqual([[]]);
    await waitFor(() => expect(screen.queryByText("uv installed by Surjection")).toBeNull());
    expect(screen.getByText("Not available")).toHaveFocus();
  });

  it("says why Remove was refused while a scan runs", async () => {
    const { user, transport } = renderWithProviders(<SecuritySection />, {
      scanner: { ...SCANNER_PRIVATE, enabled: true, scanMs: 5_000 },
    });
    await user.click(await screen.findByRole("button", { name: "Remove" }));
    const confirm = await screen.findByRole("alertdialog", { name: "Remove uv installed by Surjection?" });
    // A review scan starts meanwhile (elsewhere in the app).
    const scan = transport.commands.externalScanSkill("tidy", "run-1", true);
    await user.click(within(confirm).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
    expect(
      await screen.findByText("uv can't be removed while SkillSpector is being prepared, set up or scanning. Try again once that's done."),
    ).toBeInTheDocument();
    expect(screen.getByText("uv 0.13.10, installed by Surjection in its data folder (with its cache and Python)")).toBeInTheDocument();
    await transport.commands.cancelExternalScan("run-1");
    await scan;
  });
});
