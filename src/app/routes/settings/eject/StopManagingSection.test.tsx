import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { MOCK_EJECT_PLAN, ok } from "@/test/mockTransport";
import { expectNoExternalToken } from "@/test/noExternal";
import { renderWithProviders } from "@/test/renderWithProviders";
import { StopManagingSection } from "./StopManagingSection";

describe("StopManagingSection", () => {
  it("is set apart as the serious section, without calling it dangerous", async () => {
    renderWithProviders(<StopManagingSection />);
    const section = await screen.findByRole("region", { name: "Stop managing" });
    expect(section).toHaveClass("settings-group", "settings-group--danger");
    expect(within(section).getByRole("heading", { level: 2, name: "Stop managing" })).toBeInTheDocument();
    expect(await within(section).findByRole("button", { name: "Stop managing…" })).toHaveClass("danger-button");
    expect(section.textContent ?? "").not.toMatch(/danger/i);
  });

  it("previews the plan, stops managing on confirmation and shows what is left to do", async () => {
    const { user, transport } = renderWithProviders(<StopManagingSection />);
    expect(
      await screen.findByText(
        "Hand every client file and skill folder back to the clients so they keep working without Surjection. Nothing in Surjection's data folder is deleted.",
      ),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("checkbox", { name: "Keep the Surjection agent skill" }));
    await user.click(screen.getByRole("button", { name: "Stop managing…" }));

    const dialog = await screen.findByRole("alertdialog", { name: "Stop managing?" });
    const plan = await within(dialog).findByRole("list", { name: "Plan by client" });
    expect(within(plan).getByText("Claude Code")).toBeInTheDocument();
    expect(within(plan).getByText("Need environment variables: github")).toBeInTheDocument();
    expect(within(plan).getByText("Need values pasted by hand: github")).toBeInTheDocument();
    // Client display names, not ids.
    expect(within(dialog).getByText("GITHUB_TOKEN (your secret GITHUB_TOKEN, read by Claude Code: github)")).toBeInTheDocument();
    expect(transport.invocations).toContainEqual({
      command: "ejectPreview",
      args: [{ clients: null, keepAgentSkill: true }],
    });
    expect(transport.calls).not.toContain("ejectRun");

    await user.click(within(dialog).getByRole("button", { name: "Stop managing" }));
    const result = await screen.findByRole("dialog", { name: "Surjection stopped managing" });
    expect(transport.invocations).toContainEqual({ command: "ejectRun", args: [{ clients: null, keepAgentSkill: true }] });
    expect(within(result).getByRole("region", { name: "Environment variables to set" })).toHaveTextContent("GITHUB_TOKEN");
    const manual = within(result).getByRole("region", { name: "Values to paste by hand" });
    expect(manual).toHaveTextContent("Claude Desktop: github, env key GITHUB_PERSONAL_ACCESS_TOKEN");
    expect(within(result).getByText(/delete its data folder: %LOCALAPPDATA%\/Surjection/)).toBeInTheDocument();
    expect(within(result).queryByRole("region", { name: "Still need Surjection" })).not.toBeInTheDocument();

    await user.click(within(result).getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(transport.calls).toContain("ejectRollback"));
    expect(await screen.findByText("Undid the eject: restored 2 files.")).toBeInTheDocument();
  });

  it("says the machine is not managed and starts managing again", async () => {
    const { user, transport } = renderWithProviders(<StopManagingSection />, {
      commands: {
        ejectStatus: async () => ok({ since: "2026-11-30T10:00:00Z", all: true, clients: null, clientNames: null, leftOver: 0 }),
      },
    });
    expect(await screen.findByText(/^Surjection stopped managing this machine on /)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Stop managing…" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Start managing again" }));
    await waitFor(() => expect(transport.calls).toContain("ejectResume"));
  });

  it("offers to finish handing back what was left over", async () => {
    const { user, transport } = renderWithProviders(<StopManagingSection />, {
      commands: {
        ejectStatus: async () => ok({ since: "2026-11-30T10:00:00Z", all: true, clients: null, clientNames: null, leftOver: 2 }),
      },
    });
    await user.click(await screen.findByRole("button", { name: "Finish handing back (2 left)" }));
    await screen.findByRole("alertdialog", { name: "Stop managing?" });
    await waitFor(() => expect(transport.calls).toContain("ejectPreview"));
  });

  it("lists what still needs Surjection and warns to keep the data folder", async () => {
    const plan = {
      ...MOCK_EJECT_PLAN,
      clients: MOCK_EJECT_PLAN.clients.map((client) =>
        client.id === "claude-code"
          ? { ...client, left: [{ name: "jira", problem: "cannot rewrite" }], usesDataFolder: ["notes"] }
          : client,
      ),
      conflicts: [{ name: "API_KEY", secrets: ["openai", "anthropic"], entries: ["Codex: a", "Codex: b"] }],
      manual: MOCK_EJECT_PLAN.manual.map((manual) => ({ ...manual, conflictsWith: "openai" })),
      stillNeedSurjection: [
        { client: "claude-code", clientName: "Claude Code", entry: "jira", file: "~/.claude.json", reason: "manual" as const, detail: null },
        { client: "cursor", clientName: "Grok Build", entry: null, file: "~/.cursor/mcp.json", reason: "blocked" as const, detail: null },
      ],
    };
    const { user } = renderWithProviders(<StopManagingSection />, {
      commands: { ejectPreview: async () => ok(plan) },
    });
    await user.click(await screen.findByRole("button", { name: "Stop managing…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Stop managing?" });
    const still = await within(dialog).findByRole("region", { name: "Still need Surjection" });
    expect(still).toHaveTextContent("Claude Code: jira in ~/.claude.json (still runs Surjection)");
    expect(still).toHaveTextContent("Grok Build: ~/.cursor/mcp.json (read-only, not rewritten)");
    expect(within(dialog).getByText("Still run Surjection (cannot be rewritten): jira (cannot rewrite)")).toBeInTheDocument();
    expect(within(dialog).getByText("Use files in Surjection's data folder: notes")).toBeInTheDocument();
    expect(within(dialog).getByRole("region", { name: "Variable names with different secrets" })).toHaveTextContent(
      "API_KEY is used for different secrets: openai, anthropic; the later entries need the value pasted by hand (Codex: a, Codex: b).",
    );
    expect(within(dialog).getByRole("region", { name: "Values to paste by hand" })).toHaveTextContent(
      "its variable name already stands for openai",
    );

    await user.click(within(dialog).getByRole("button", { name: "Stop managing" }));
    const result = await screen.findByRole("dialog", { name: "Surjection stopped managing" });
    expect(within(result).getByRole("alert")).toHaveTextContent("Keep Surjection's data folder (%LOCALAPPDATA%/Surjection)");
    expect(within(result).queryByText(/delete its data folder/)).not.toBeInTheDocument();
  });

  it("names files and folders outside the home folder without %EXTERNAL% (#39)", async () => {
    const plan = {
      ...MOCK_EJECT_PLAN,
      dataFolder: "%EXTERNAL%/Surjection",
      files: [
        { file: "%EXTERNAL%/blocked.json", clients: ["cursor"], project: null, outcome: "blocked" as const, readOnly: { kind: "acl" as const }, error: null },
        { file: "%EXTERNAL%/failed.json", clients: ["cursor"], project: null, outcome: "failed" as const, readOnly: null, error: "denied" },
      ],
      skills: [{ ...MOCK_EJECT_PLAN.skills[0], path: "%EXTERNAL%/code-review", error: "denied" }],
      manual: MOCK_EJECT_PLAN.manual.map((manual) => ({ ...manual, file: "%EXTERNAL%/claude_desktop_config.json" })),
      stillNeedSurjection: [
        { client: "cursor", clientName: "Cursor", entry: null, file: "%EXTERNAL%/blocked.json", reason: "blocked" as const, detail: null },
      ],
    };
    const { user } = renderWithProviders(<StopManagingSection />, {
      commands: {
        ejectPreview: async () => ok(plan),
        ejectRollback: async () =>
          ok({
            ejectId: "e-mock01",
            restored: 0,
            changedSince: ["%EXTERNAL%/blocked.json"],
            errors: [{ file: "%EXTERNAL%/failed.json", message: "denied" }],
          }),
      },
    });
    await user.click(await screen.findByRole("button", { name: "Stop managing…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Stop managing?" });
    const blocked = await within(dialog).findByRole("region", { name: "Blocked files" });
    expect(within(blocked).getByText("…\\blocked.json")).toBeInTheDocument();
    expect(within(dialog).getByRole("region", { name: "Still need Surjection" })).toHaveTextContent("Cursor: …\\blocked.json");
    expectNoExternalToken();

    await user.click(within(dialog).getByRole("button", { name: "Stop managing" }));
    const result = await screen.findByRole("dialog", { name: "Surjection stopped managing" });
    expect(within(result).getByRole("alert")).toHaveTextContent("…\\Surjection");
    expectNoExternalToken();
    await user.click(within(result).getByRole("button", { name: "Undo" }));
    expect(await screen.findByText(/changed since: …\\blocked\.json/)).toBeInTheDocument();
    expectNoExternalToken();
  });

  it("says which files undo left alone because they changed", async () => {
    const { user } = renderWithProviders(<StopManagingSection />, {
      commands: {
        ejectRollback: async () => ok({ ejectId: "e-mock01", restored: 1, changedSince: ["~/.claude.json"], errors: [] }),
      },
    });
    await user.click(await screen.findByRole("button", { name: "Stop managing…" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Stop managing?" });
    await within(dialog).findByRole("list", { name: "Plan by client" });
    await user.click(within(dialog).getByRole("button", { name: "Stop managing" }));
    const result = await screen.findByRole("dialog", { name: "Surjection stopped managing" });
    await user.click(within(result).getByRole("button", { name: "Undo" }));
    expect(
      await screen.findByText(
        "Undid the eject: restored 1 file. Left as they were because they changed since: ~/.claude.json.",
      ),
    ).toBeInTheDocument();
  });

  it("names the clients of a partial eject by their display names", async () => {
    renderWithProviders(<StopManagingSection />, {
      commands: {
        ejectStatus: async () =>
          ok({
            since: "2026-11-30T10:00:00Z",
            all: false,
            clients: ["claude-code", "cursor"],
            clientNames: ["Claude Code", "Grok Build"],
            leftOver: 0,
          }),
      },
    });
    expect(await screen.findByText(/^Surjection stopped managing these clients on .*: Claude Code, Grok Build\.$/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Start managing again" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Stop managing…" })).toBeInTheDocument();
  });
});
