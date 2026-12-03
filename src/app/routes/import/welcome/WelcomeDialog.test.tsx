import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { t } from "@/i18n/en";
import type {
  ImportApplied,
  ImportCandidate,
  ImportChoices,
  ImportSource,
  ImportVariant,
  ServerDraft,
  SkillAdoptChoice,
  UnmanagedSkills,
} from "@/ipc/bindings";
import {
  MOCK_CHANGE,
  MOCK_REMOTES,
  mockAdoptResult,
  mockIpcError,
  ok,
  type MockTransport,
  type MockTransportOptions,
} from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";
import { FirstRunWelcome } from "./FirstRunWelcome";
import { WelcomeDialog } from "./WelcomeDialog";

function draft(id: string, fields: Partial<ServerDraft>): ServerDraft {
  return {
    id,
    displayName: null,
    description: null,
    transport: "stdio",
    command: null,
    args: [],
    url: null,
    cwd: null,
    env: [],
    headers: [],
    clients: { allDetected: false, clients: [] },
    delivery: null,
    toolsAllow: [],
    toolsDeny: [],
    ...fields,
  };
}

function source(client: string, name: string): ImportSource {
  return {
    key: client,
    id: `${client}/${name}`,
    client,
    scope: "user",
    projectId: null,
    trusted: null,
    file: `~/.${client}/mcp.json`,
    readOnly: null,
  };
}

function variant(fields: Partial<ImportVariant> & Pick<ImportVariant, "key" | "suggestedId" | "sources">): ImportVariant {
  return { draft: null, error: null, enables: true, secrets: [], ...fields };
}

/** The same definition in two clients, with a literal secret (the store holds only its reference). */
const GITHUB: ImportCandidate = {
  name: "github",
  inStore: false,
  conflict: false,
  variants: [
    variant({
      key: "claude-code",
      suggestedId: "github",
      draft: draft("github", {
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-github"],
        env: [{ key: "GITHUB_TOKEN", value: "${secret:GITHUB_GITHUB_TOKEN}" }],
      }),
      secrets: [{ field: "env.GITHUB_TOKEN", suggestedAlias: "GITHUB_GITHUB_TOKEN", reason: "sensitive_key" }],
      sources: [source("claude-code", "github"), source("codex", "github")],
    }),
  ],
};

/** Two different definitions under one name. */
const DOCS: ImportCandidate = {
  name: "docs",
  inStore: false,
  conflict: true,
  variants: [
    variant({
      key: "claude-code",
      suggestedId: "docs",
      draft: draft("docs", { transport: "http", url: "https://docs.example.dev/mcp" }),
      sources: [source("claude-code", "docs")],
    }),
    variant({
      key: "codex",
      suggestedId: "docs-codex",
      draft: draft("docs-codex", { command: "docs-mcp", args: ["--stdio"] }),
      sources: [source("codex", "docs")],
    }),
  ],
};

const FETCH: ImportCandidate = {
  name: "fetch",
  inStore: false,
  conflict: false,
  variants: [
    variant({
      key: "codex",
      suggestedId: "fetch",
      draft: draft("fetch", { command: "uvx", args: ["mcp-server-fetch"] }),
      sources: [source("codex", "fetch")],
    }),
  ],
};

/** A name the store already has: it waits for the user, and Select all leaves it alone. */
const KNOWN: ImportCandidate = {
  name: "known",
  inStore: true,
  conflict: false,
  variants: [
    variant({
      key: "codex",
      suggestedId: "known-codex",
      draft: draft("known-codex", { command: "known-mcp" }),
      sources: [source("codex", "known")],
    }),
  ],
};

const SKILLS: UnmanagedSkills = {
  candidates: [
    {
      name: "pdf-tools",
      conflict: false,
      variants: [
        {
          hash: "h-pdf",
          folders: [
            { client: "claude-code", path: "~/.claude/skills/pdf-tools" },
            { client: "codex", path: "~/.codex/skills/pdf-tools" },
          ],
          inStore: false,
          description: "Fill and split PDF files.",
          bytes: 4096,
        },
      ],
    },
  ],
  problems: [],
};

const APPLIED: ImportApplied = {
  imported: ["github", "docs"],
  definitionOnly: [],
  skipped: [],
  secrets: [{ alias: "GITHUB_GITHUB_TOKEN", server: "github", field: "env.GITHUB_TOKEN", destination: "onepassword" }],
  change: MOCK_CHANGE,
  backupsWithOldValues: [],
  oldValuesInFiles: [],
};

const REFERENCE = "op://Private/GitHub/token";

function found(commands: MockTransportOptions["commands"] = {}): MockTransportOptions {
  return {
    commands: {
      scanImport: async () => ok({ candidates: [GITHUB, DOCS], warnings: [] }),
      scanUnmanagedSkills: async () => ok(SKILLS),
      applyImport: async () => ok(APPLIED),
      adoptSkills: async (_scope, _client, choices) => ok(mockAdoptResult(SKILLS, choices)),
      remotesOverview: async () => ok({ ...MOCK_REMOTES, offerBackupRemote: true }),
      ...commands,
    },
  };
}

function renderDialog(options: MockTransportOptions = found()) {
  const onClose = vi.fn();
  const onOpenInstall = vi.fn();
  const onOpenPending = vi.fn();
  const onOpenRestore = vi.fn();
  const view = renderWithProviders(
    <WelcomeDialog
      onClose={onClose}
      onOpenInstall={onOpenInstall}
      onOpenPending={onOpenPending}
      onOpenRestore={onOpenRestore}
    />,
    options,
  );
  return { ...view, onClose, onOpenInstall, onOpenPending, onOpenRestore };
}

function argsOf(transport: MockTransport, command: string): unknown[][] {
  return transport.invocations.filter((entry) => entry.command === command).map((entry) => entry.args);
}

async function step(name: string) {
  return screen.findByRole("dialog", { name });
}

describe("WelcomeDialog", () => {
  it("says what it found, read only, and imports the selection with a conflict choice and a secret reference", async () => {
    const { user, transport, onClose } = renderDialog();
    let dialog = await step(t("welcome.title.welcome"));
    expect(dialog).toHaveAccessibleDescription(t("welcome.step", { step: 1 }));
    expect(
      await within(dialog).findByText("Surjection found 2 MCP servers in 2 clients and 1 skill on this machine."),
    ).toBeInTheDocument();
    expect(within(dialog).getByText(t("welcome.readOnly"))).toBeInTheDocument();
    expect(transport.calls).not.toContain("applyImport");
    expect(transport.calls).not.toContain("adoptSkills");

    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.next") }));
    dialog = await step(t("welcome.title.import"));
    // The Import page's own cards: one row for the identical entry, a choice for the conflict.
    const github = within(dialog).getByRole("article", { name: "github" });
    expect(within(github).getByText(t("import.candidate.identical", { count: 2 }))).toBeInTheDocument();
    expect(within(github).getByRole("checkbox", { name: t("import.candidate.include", { name: "github" }) })).toBeChecked();
    const docs = within(dialog).getByRole("article", { name: "docs" });
    expect(within(docs).getByRole("radio", { name: t("import.choice.skip") })).toBeChecked();
    await user.click(within(docs).getByRole("radio", { name: "Use the definition from Codex" }));
    expect(within(dialog).getByRole("checkbox", { name: /pdf-tools/ })).toBeChecked();

    // The secret goes to a 1Password reference; a bad one blocks the import.
    await user.click(within(github).getByRole("combobox", { name: "Destination of github env.GITHUB_TOKEN" }));
    await user.click(await screen.findByRole("option", { name: t("import.secret.onepassword") }));
    const reference = within(github).getByLabelText("1Password reference for github env.GITHUB_TOKEN");
    await user.click(reference);
    await user.paste("op://Private");
    expect(within(dialog).getByRole("button", { name: t("welcome.action.import") })).toBeDisabled();
    await user.clear(reference);
    await user.click(reference);
    await user.paste(REFERENCE);
    expect(within(dialog).getByText("Servers selected: 2. Skills selected: 1.")).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.import") }));
    dialog = await step(t("welcome.title.done"));
    const [[sent]] = argsOf(transport, "applyImport") as [[ImportChoices]];
    expect(sent.picks).toEqual([
      { name: "github", source: "claude-code", id: "github" },
      { name: "docs", source: "codex", id: "docs" },
    ]);
    expect(sent.secrets).toEqual([
      { name: "github", field: "env.GITHUB_TOKEN", target: { kind: "onepassword", reference: REFERENCE } },
    ]);
    const [[, , choices]] = argsOf(transport, "adoptSkills") as [[unknown, unknown, SkillAdoptChoice[]]];
    expect(choices).toEqual([{ name: "pdf-tools", action: { kind: "pick", variant: "h-pdf" } }]);

    // Done: what was imported, that the client files were updated, the skills adopted.
    expect(within(dialog).getByText("Imported: 2. Definitions only: 0. Skipped: 0.", { selector: ".migrate-note" })).toBeInTheDocument();
    expect(within(dialog).getByText(t("welcome.done.adopted"))).toBeInTheDocument();
    expect(within(dialog).getByText(t("import.result.applied"))).toBeInTheDocument();
    expect(within(dialog).getByRole("region", { name: t("adopt.result.adopted") })).toHaveTextContent("pdf-tools");
    // The live region announces both results.
    const live = dialog.querySelector("[aria-live='polite']");
    expect(live).toHaveTextContent("Imported: 2. Definitions only: 0. Skipped: 0.");
    expect(live).toHaveTextContent(/\d+ adopted, 0 kept, 0 skipped\./);
    expect(dialog).toHaveAccessibleDescription(/Step 3 of 3.*Imported: 2/);

    // The backup remote is optional and secondary here.
    await user.click(within(dialog).getByRole("button", { name: t("welcome.done.backupAction") }));
    const backup = await step(t("firstRun.backupRemote.title"));
    await user.click(within(backup).getByRole("button", { name: t("firstRun.backupRemote.notNow") }));
    await waitFor(() => expect(within(dialog).queryByRole("button", { name: t("welcome.done.backupAction") })).toBeNull());
    expect(onClose).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.finish") }));
    expect(onClose).toHaveBeenCalledWith(true);
  });

  it("Select all servers clears and restores the selection; a conflict still waits for its choice", async () => {
    const { user } = renderDialog(
      found({ scanImport: async () => ok({ candidates: [GITHUB, FETCH, DOCS], warnings: [] }) }),
    );
    let dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found 3 MCP servers/);
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.next") }));
    dialog = await step(t("welcome.title.import"));
    const all = within(dialog).getByRole("checkbox", { name: t("welcome.import.selectAllServers") });
    expect(all).toBeChecked();
    await user.click(all);
    expect(within(dialog).getByText("Servers selected: 0. Skills selected: 1.")).toBeInTheDocument();
    await user.click(all);
    expect(within(dialog).getByText("Servers selected: 2. Skills selected: 1.")).toBeInTheDocument();
    expect(within(within(dialog).getByRole("article", { name: "docs" })).getByRole("radio", { name: t("import.choice.skip") })).toBeChecked();
  });

  it("keeps the choices when the import fails: nothing was committed", async () => {
    const { user, transport } = renderDialog(
      found({ applyImport: async () => mockIpcError({ code: "locked", message: "busy" }) }),
    );
    let dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found/);
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.next") }));
    dialog = await step(t("welcome.title.import"));
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.import") }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/Nothing was imported/);
    expect(screen.getByRole("dialog", { name: t("welcome.title.import") })).toBeInTheDocument();
    expect(transport.calls).not.toContain("adoptSkills");
  });

  it("says when nothing was found and offers Add a server, Browse catalogs and Finish", async () => {
    const { user, onClose, onOpenInstall } = renderDialog({});
    const dialog = await step(t("welcome.title.welcome"));
    expect(await within(dialog).findByText(t("welcome.nothing"))).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: t("welcome.action.next") })).toBeNull();
    expect(within(dialog).getByRole("button", { name: t("welcome.action.browse") })).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: t("welcome.action.finish") })).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.addServer") }));
    expect(onClose).toHaveBeenCalledWith(true);
    expect(onOpenInstall).toHaveBeenCalledWith("mcp");
  });

  it("offers the SkillDock migration when SkillDock data is found", async () => {
    const { user } = renderDialog(
      found({
        firstRunState: async () => ok({ showWelcome: true, skilldockFound: true }),
        planSkilldockMigration: async () => mockIpcError({ code: "not_found", message: "none" }),
      }),
    );
    const dialog = await step(t("welcome.title.welcome"));
    expect(await within(dialog).findByText(t("welcome.skilldock"))).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: t("migrate.section.open") }));
    expect(await step(t("migrate.title"))).toBeInTheDocument();
  });

  it("has no SkillDock offer without SkillDock data", async () => {
    renderDialog();
    const dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found/);
    expect(within(dialog).queryByText(t("welcome.skilldock"))).toBeNull();
  });

  it("Skip closes without importing anything", async () => {
    const { user, transport, onClose } = renderDialog();
    const dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found/);
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.skip") }));
    expect(onClose).toHaveBeenCalledWith(false);
    expect(transport.calls).not.toContain("applyImport");
    expect(transport.calls).not.toContain("adoptSkills");
  });

  it("Select all starts checked and skips a name the store has, so it never blocks the import", async () => {
    const { user, transport } = renderDialog(
      found({ scanImport: async () => ok({ candidates: [FETCH, KNOWN, GITHUB], warnings: [] }) }),
    );
    let dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found 3 MCP servers/);
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.next") }));
    dialog = await step(t("welcome.title.import"));
    const all = within(dialog).getByRole("checkbox", { name: t("welcome.import.selectAllServers") });
    expect(all).toBeChecked();
    await user.click(all);
    await user.click(all);
    expect(within(dialog).getByText("Servers selected: 2. Skills selected: 1.")).toBeInTheDocument();
    const importButton = within(dialog).getByRole("button", { name: t("welcome.action.import") });
    expect(importButton).toBeEnabled();
    await user.click(importButton);
    await step(t("welcome.title.done"));
    const [[sent]] = argsOf(transport, "applyImport") as [[ImportChoices]];
    expect(sent.picks.map((pick) => pick.name)).toEqual(["fetch", "github"]);
  });

  it("stays on Import with the error when only skills were chosen and the adopt fails", async () => {
    const { user } = renderDialog(
      found({
        scanImport: async () => ok({ candidates: [], warnings: [] }),
        adoptSkills: async () => mockIpcError({ code: "locked", message: "busy" }),
      }),
    );
    let dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found 0 MCP servers/);
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.next") }));
    dialog = await step(t("welcome.title.import"));
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.import") }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/Nothing was imported/);
    expect(screen.getByRole("dialog", { name: t("welcome.title.import") })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: t("welcome.title.done") })).toBeNull();
  });

  it("shows the servers' result and the skills' error when the adopt fails after the import", async () => {
    const { user } = renderDialog(
      found({ adoptSkills: async () => mockIpcError({ code: "locked", message: "busy" }) }),
    );
    let dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found/);
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.next") }));
    dialog = await step(t("welcome.title.import"));
    await user.click(within(dialog).getByRole("radio", { name: "Use the definition from Codex" }));
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.import") }));
    dialog = await step(t("welcome.title.done"));
    expect(within(dialog).getByRole("alert")).toHaveTextContent(/the skills were not/);
    expect(dialog.querySelector("[aria-live='polite']")).toHaveTextContent(/the skills were not/);
  });

  it("Restore from remote closes the welcome as Skip and hands over to the restore flow", async () => {
    const { user, onClose, onOpenRestore } = renderDialog();
    const dialog = await step(t("welcome.title.welcome"));
    expect(within(dialog).getByText(t("welcome.restore.question"))).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: t("settings.versioning.restoreFrom") }));
    expect(onClose).toHaveBeenCalledWith(false);
    expect(onOpenRestore).toHaveBeenCalledTimes(1);
  });
});

describe("FirstRunWelcome", () => {
  it("shows the welcome once: Skip is recorded and it is not shown again", async () => {
    let answered = false;
    const options = found({
      firstRunState: async () => ok({ showWelcome: !answered, skilldockFound: false }),
      dismissWelcome: async () => {
        answered = true;
        return ok(null);
      },
    });
    const first = renderWithProviders(<FirstRunWelcome onOpenInstall={vi.fn()} onOpenPending={vi.fn()} />, options);
    const dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found/);
    await first.user.click(within(dialog).getByRole("button", { name: t("welcome.action.skip") }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(argsOf(first.transport, "dismissWelcome")).toEqual([[false]]);
    first.unmount();

    // The next start asks again and gets "answered".
    const next = renderWithProviders(<FirstRunWelcome onOpenInstall={vi.fn()} onOpenPending={vi.fn()} />, options);
    await waitFor(() => expect(next.transport.calls).toContain("firstRunState"));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("stays open after the import makes the store non-empty, and Finish is recorded", async () => {
    let imported = false;
    const { user, transport, queryClient } = renderWithProviders(
      <FirstRunWelcome onOpenInstall={vi.fn()} onOpenPending={vi.fn()} />,
      found({
        firstRunState: async () => ok({ showWelcome: !imported, skilldockFound: false }),
        applyImport: async () => {
          imported = true;
          return ok(APPLIED);
        },
      }),
    );
    let dialog = await step(t("welcome.title.welcome"));
    await within(dialog).findByText(/Surjection found/);
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.next") }));
    dialog = await step(t("welcome.title.import"));
    await user.click(within(dialog).getByRole("radio", { name: "Use the definition from Codex" }));
    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.import") }));
    dialog = await step(t("welcome.title.done"));
    await queryClient.invalidateQueries();
    await waitFor(() => expect(transport.calls.filter((command) => command === "firstRunState").length).toBeGreaterThan(1));
    expect(screen.getByRole("dialog", { name: t("welcome.title.done") })).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: t("welcome.action.finish") }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(argsOf(transport, "dismissWelcome")).toEqual([[true]]);
  });

  it("Restore from remote records Skip and opens the restore flow after the welcome", async () => {
    const { user, transport } = renderWithProviders(
      <FirstRunWelcome onOpenInstall={vi.fn()} onOpenPending={vi.fn()} />,
      found({ firstRunState: async () => ok({ showWelcome: true, skilldockFound: false }) }),
    );
    const dialog = await step(t("welcome.title.welcome"));
    await user.click(within(dialog).getByRole("button", { name: t("settings.versioning.restoreFrom") }));
    expect(await step(t("settings.versioning.restore.title"))).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: t("welcome.title.welcome") })).toBeNull();
    expect(argsOf(transport, "dismissWelcome")).toEqual([[false]]);
  });
});
