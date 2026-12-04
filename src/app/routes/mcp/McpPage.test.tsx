import { act, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { ApplyDrawer } from "@/app/apply/ApplyDrawer";
import { expectModalKeyboard } from "@/app/components/modalKeyboard";
import { errorMessage, t } from "@/i18n/en";
import type { ServerDraft, ServerList, ServerRow } from "@/ipc/bindings";
import { MOCK_APPLY_RUN, MOCK_CLIENTS, ok } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";
import { McpPage } from "./McpPage";

function makeRow(overrides: Partial<ServerRow>): ServerRow {
  return {
    id: "demo",
    displayName: null,
    description: null,
    transport: "stdio",
    launch: "demo-server",
    origin: null,
    tags: [],
    clients: { allDetected: false, clients: [] },
    pills: [
      { client: "claude-code", selected: false, state: "disabled", reason: null, readOnly: null },
      { client: "codex", selected: false, state: "disabled", reason: null, readOnly: null },
    ],
    problems: [],
    invalid: null,
    ...overrides,
  };
}

const LIST: ServerList = {
  clients: MOCK_CLIENTS,
  warnings: [],
  servers: [
    makeRow({
      id: "issues",
      displayName: "Issue Tracker",
      description: "Issues and pull requests",
      launch: "issue-server --token ${secret:issue-token}",
      clients: { allDetected: false, clients: ["claude-code"] },
      pills: [
        {
          client: "claude-code",
          selected: true,
          state: "blocked",
          reason: { code: "missing_secret", message: "detail" },
          readOnly: null,
        },
        { client: "codex", selected: false, state: "disabled", reason: null, readOnly: null },
      ],
      problems: [{ code: "missing_secret", message: "detail" }],
    }),
    makeRow({ id: "files", launch: "files-server /tmp/fake-root" }),
    makeRow({
      id: "broken",
      transport: null,
      launch: "",
      pills: [],
      invalid: { code: "parse_error", message: "detail" },
    }),
  ],
};

const FILES_DRAFT: ServerDraft = {
  id: "files",
  displayName: null,
  description: null,
  transport: "stdio",
  command: "files-server",
  args: ["/tmp/fake-root"],
  url: null,
  cwd: null,
  env: [],
  headers: [],
  clients: { allDetected: false, clients: [] },
  delivery: null,
  toolsAllow: [],
  toolsDeny: [],
};

function renderPage() {
  const onOpenPending = vi.fn();
  const onOpenInstall = vi.fn();
  const view = renderWithProviders(<McpPage onOpenPending={onOpenPending} onOpenInstall={onOpenInstall} onOpenImport={vi.fn()} />, {
    commands: { listServers: async () => ok(LIST) },
  });
  return { onOpenPending, onOpenInstall, ...view };
}

describe("McpPage", () => {
  it("lists servers with problems and invalid rows", async () => {
    renderPage();
    const issues = await screen.findByRole("article", { name: "Issue Tracker" });
    expect(within(issues).getByText(errorMessage("missing_secret"))).toBeInTheDocument();
    expect(within(issues).getByText("1 enabled")).toBeInTheDocument();
    expect(within(issues).getByText("STDIO")).toBeInTheDocument();
    expect(within(issues).getByText(t("scope.user"))).toBeInTheDocument();

    const broken = screen.getByRole("article", { name: "broken" });
    expect(within(broken).getByText(errorMessage("parse_error"))).toBeInTheDocument();
    expect(within(broken).getByText("Invalid")).toBeInTheDocument();
    expect(within(broken).getByRole("button", { name: "Edit broken" })).toBeInTheDocument();
    expect(within(broken).getByRole("button", { name: "Delete broken" })).toBeInTheDocument();
    expect(within(broken).getAllByRole("button")).toHaveLength(2);
  });

  it("filters by id, display name and launch text", async () => {
    const { user } = renderPage();
    await screen.findByRole("article", { name: "Issue Tracker" });
    const search = screen.getByRole("searchbox", { name: "Search MCP" });

    await user.type(search, "fake-root");
    expect(screen.getByRole("article", { name: "files" })).toBeInTheDocument();
    expect(screen.queryByRole("article", { name: "Issue Tracker" })).toBeNull();

    await user.clear(search);
    await user.type(search, "tracker");
    expect(screen.getByRole("article", { name: "Issue Tracker" })).toBeInTheDocument();
    expect(screen.queryByRole("article", { name: "files" })).toBeNull();

    await user.clear(search);
    await user.type(search, "nothing-matches");
    expect(screen.getByText("No matching MCP")).toBeInTheDocument();
  });

  it("deletes a server only on the second click", async () => {
    const { user, transport } = renderPage();
    const files = await screen.findByRole("article", { name: "files" });
    await user.click(within(files).getByRole("button", { name: "Delete files" }));
    expect(transport.calls).not.toContain("removeServers");

    await user.click(within(files).getByRole("button", { name: "Confirm files" }));
    await waitFor(() => expect(transport.calls).toContain("removeServers"));
    const call = transport.invocations.find((item) => item.command === "removeServers");
    expect(call?.args[0]).toEqual(["files"]);
  });

  it("shows the pills of an expanded row and enables all ready clients", async () => {
    const { user, transport, onOpenPending } = renderPage();
    await screen.findByRole("article", { name: "Issue Tracker" });
    await user.click(screen.getByRole("button", { name: "Expand Issue Tracker" }));
    expect(screen.getByText("issue-server --token ${secret:issue-token}")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Claude Code: blocked" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Codex: disabled" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Cursor:/ })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Enable Issue Tracker in all tools" }));
    await waitFor(() => expect(transport.calls).toContain("setServerClients"));
    const call = transport.invocations.find((item) => item.command === "setServerClients");
    expect(call?.args.slice(0, 2)).toEqual(["issues", { allDetected: false, clients: ["claude-code", "codex"] }]);
    expect(onOpenPending).not.toHaveBeenCalled();
  });

  it("offers Undo this apply after an edit and undoes that run", async () => {
    const { user, transport } = renderWithProviders(
      <McpPage onOpenPending={vi.fn()} onOpenInstall={vi.fn()} onOpenImport={vi.fn()} />,
      {
        commands: {
          listServers: async () => ok(LIST),
          getServer: async () => ok({ draft: FILES_DRAFT, invalid: null, toml: 'id = "files"\n' }),
        },
      },
    );
    const files = await screen.findByRole("article", { name: "files" });
    await user.click(within(files).getByRole("button", { name: t("mcp.card.edit", { name: "files" }) }));
    await user.click(await screen.findByRole("button", { name: "Save" }));

    const undo = await screen.findByRole("button", { name: "Undo this apply" });
    expect(screen.getByText("Saved files.")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
    await user.click(undo);
    await waitFor(() => expect(transport.calls).toContain("undoApply"));
    const call = transport.invocations.find((item) => item.command === "undoApply");
    expect(call?.args.slice(0, 2)).toEqual([MOCK_APPLY_RUN.applyId, false]);
  });

  it("has one Add server entry: the split button and its menu, no Paste config or Install button (UX review 1, 4)", async () => {
    const { user, onOpenInstall } = renderPage();
    await screen.findByRole("article", { name: "Issue Tracker" });
    const toolbar = screen.getByTestId("header-toolbar");
    expect(within(toolbar).queryByRole("button", { name: "Paste config" })).toBeNull();
    expect(within(toolbar).queryByRole("button", { name: t("toolbar.goInstall") })).toBeNull();

    await user.click(within(toolbar).getByRole("button", { name: t("mcp.addMenu.aria") }));
    const menu = screen.getByRole("menu", { name: t("mcp.addMenu.aria") });
    expect(within(menu).getAllByRole("menuitem")[0]).toHaveFocus();
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(within(menu).getByRole("menuitem", { name: t("mcp.addMenu.source") })).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(onOpenInstall).toHaveBeenCalledWith({ category: "mcp", mcpTab: "source", source: undefined });

    await user.click(within(toolbar).getByRole("button", { name: t("mcp.addMenu.aria") }));
    await user.click(screen.getByRole("menuitem", { name: t("mcp.addMenu.browse") }));
    expect(onOpenInstall).toHaveBeenLastCalledWith({ category: "browse", browseFilter: "server" });

    await user.click(within(toolbar).getByRole("button", { name: t("mcp.toolbar.add") }));
    expect(await screen.findByRole("dialog", { name: t("mcp.add.title") })).toBeInTheDocument();
    expect(screen.getByLabelText(t("mcp.add.input.label"))).toHaveFocus();
  });

  it("opens Add server with Ctrl+N, and with Ctrl+V outside a text field prefilled (#47)", async () => {
    const { user } = renderPage();
    await screen.findByRole("article", { name: "Issue Tracker" });
    await user.keyboard("{Control>}n{/Control}");
    expect(await screen.findByRole("dialog", { name: t("mcp.add.title") })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    // A paste into the search field stays there.
    const search = screen.getByRole("searchbox", { name: "Search MCP" });
    await user.click(search);
    await user.paste("tracker");
    expect(search).toHaveValue("tracker");
    expect(screen.queryByRole("dialog")).toBeNull();

    const event = new Event("paste", { bubbles: true, cancelable: true }) as ClipboardEvent;
    Object.defineProperty(event, "clipboardData", { value: { getData: () => "https://mcp.example.test/mcp" } });
    act(() => {
      document.body.dispatchEvent(event);
    });
    expect(await screen.findByRole("dialog", { name: t("mcp.add.title") })).toBeInTheDocument();
    expect(screen.getByLabelText(t("mcp.add.input.label"))).toHaveValue("https://mcp.example.test/mcp");
    expect(await screen.findByText(t("mcp.add.detected", { what: "Remote server (Streamable HTTP)" }))).toBeInTheDocument();
  });

  it("shows the empty state with the inline field and Import (UX review 4)", async () => {
    const { user } = renderWithProviders(<McpPage onOpenPending={vi.fn()} onOpenInstall={vi.fn()} onOpenImport={vi.fn()} />);
    expect(await screen.findByText("No MCP servers yet")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Paste config" })).toBeNull();
    await user.type(screen.getByRole("textbox", { name: t("mcp.add.input.label") }), "npx -y @acme/weather-mcp");
    await user.click(screen.getByRole("button", { name: t("mcp.add.continue") }));
    const dialog = await screen.findByRole("dialog", { name: t("mcp.add.title") });
    expect(within(dialog).getByLabelText(t("mcp.add.input.label"))).toHaveValue("npx -y @acme/weather-mcp");
  });

  it("moves focus into the edit dialog and back to Edit (#11)", async () => {
    const { user } = renderPage();
    const files = await screen.findByRole("article", { name: "files" });
    await expectModalKeyboard(user, {
      trigger: within(files).getByRole("button", { name: t("mcp.card.edit", { name: "files" }) }),
      name: t("mcp.dialog.editTitle"),
    });
  });

  it("moves focus into the grid detail modal and back to its card (#11)", async () => {
    const { user } = renderPage();
    await screen.findByRole("article", { name: "files" });
    await user.click(screen.getByRole("button", { name: t("skills.view.grid") }));
    const files = screen.getByRole("article", { name: "files" });
    await expectModalKeyboard(user, {
      trigger: within(files).getByRole("button", { name: t("mcp.card.expandAria", { name: "files" }) }),
      name: `${t("mcp.card.basicInfo")} files`,
      initial: (dialog) => dialog,
    });
  });

  it("closes the grid detail modal before a drifted pill opens Pending changes (#11 review)", async () => {
    function PageWithDrawer() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <McpPage onOpenPending={() => setOpen(true)} onOpenInstall={vi.fn()} onOpenImport={vi.fn()} />
          <ApplyDrawer open={open} onClose={() => setOpen(false)} />
        </>
      );
    }
    const drifted = makeRow({
      id: "drifty",
      pills: [{ client: "codex", selected: true, state: "drift", reason: null, readOnly: null }],
      clients: { allDetected: false, clients: ["codex"] },
    });
    const { user } = renderWithProviders(<PageWithDrawer />, {
      commands: { listServers: async () => ok({ ...LIST, servers: [drifted] }) },
    });
    await screen.findByRole("article", { name: "drifty" });
    await user.click(screen.getByRole("button", { name: t("skills.view.grid") }));
    const expand = screen.getByRole("button", { name: t("mcp.card.expandAria", { name: "drifty" }) });
    expand.focus();
    await user.keyboard("{Enter}");
    const detail = await screen.findByRole("dialog", { name: `${t("mcp.card.basicInfo")} drifty` });
    await user.click(within(detail).getByRole("button", { name: /^Codex:/ }));

    const drawer = await screen.findByRole("dialog", { name: t("apply.drawer.title") });
    expect(detail).not.toBeInTheDocument();
    expect(drawer).toContainElement(document.activeElement as HTMLElement);
    // No dialog is left on screen under an inert shell.
    for (const dialog of document.querySelectorAll('[aria-modal="true"]')) {
      expect(dialog.closest("[inert]")).toBeNull();
    }
    await user.keyboard("{Escape}");
    await waitFor(() => expect(drawer).not.toBeInTheDocument());
    expect(expand).toHaveFocus();
  });

  it("names the clients blocked for want of a secret-free delivery and links what to do", async () => {
    const remote = makeRow({
      id: "remote",
      transport: "http",
      launch: "https://mcp.example.test/mcp",
      clients: { allDetected: false, clients: ["claude-code", "codex"] },
      pills: [
        {
          client: "claude-code",
          selected: true,
          state: "blocked",
          reason: { code: "no_secret_free_delivery", message: "detail" },
          readOnly: null,
        },
        {
          client: "codex",
          selected: true,
          state: "blocked",
          reason: { code: "missing_secret", message: "detail" },
          readOnly: null,
        },
      ],
    });
    const { user, transport } = renderWithProviders(
      <McpPage onOpenPending={vi.fn()} onOpenInstall={vi.fn()} onOpenImport={vi.fn()} />,
      { commands: { listServers: async () => ok({ ...LIST, servers: [remote] }) } },
    );
    await screen.findByRole("article", { name: "remote" });
    await user.click(screen.getByRole("button", { name: t("mcp.card.expandAria", { name: "remote" }) }));
    // Only the client blocked for delivery is named; a missing secret is another problem.
    const note = await screen.findByText(t("mcp.card.noSecretFreeDelivery", { clients: "Claude Code" }), {
      exact: false,
    });
    await user.click(within(note).getByRole("button", { name: t("mcp.card.noSecretFreeDelivery.help") }));
    expect(transport.invocations.find((call) => call.command === "openHelp")?.args).toEqual(["secret_delivery"]);
  });
});
