// View on the toast after adding a server (1.2.0): the page shows the new card even when the search
// hides it and the windowed list (#17) has not rendered it.

import { screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { t } from "@/i18n/en";
import type { ServerDraft, ServerRow } from "@/ipc/bindings";
import { FakeIntersectionObserver as Fake } from "@/test/fakeIntersectionObserver";
import { MOCK_CHANGE, MOCK_CLIENTS, ok } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";
import { McpPage } from "./McpPage";

function row(id: string, fields: Partial<ServerRow> = {}): ServerRow {
  return {
    id,
    displayName: null,
    description: null,
    transport: "stdio",
    launch: `${id}-server`,
    origin: null,
    tags: [],
    clients: { allDetected: false, clients: [] },
    pills: [],
    problems: [],
    invalid: null,
    ...fields,
  };
}

describe("View after adding a server", () => {
  beforeEach(() => {
    vi.stubGlobal("IntersectionObserver", Fake);
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    Fake.last = null;
  });

  it("clears the hiding search, renders, expands and focuses the new card, and highlights it", async () => {
    let servers = Array.from({ length: 40 }, (_, index) => row(`server-${index}`));
    const saveServer = vi.fn(async (draft: ServerDraft) => {
      servers = [...servers, row(draft.id, { transport: "http", launch: draft.url ?? "" })];
      return ok(MOCK_CHANGE);
    });
    const onOpenPage = vi.fn();
    const { user } = renderWithProviders(
      <McpPage onOpenPending={vi.fn()} onOpenInstall={vi.fn()} onOpenImport={vi.fn()} />,
      {
        onOpenPage,
        commands: {
          listServers: async () => ok({ clients: MOCK_CLIENTS, warnings: [], servers }),
          saveServer,
        },
      },
    );
    await screen.findByRole("article", { name: "server-0" });
    // Every card scrolls out of view: the list keeps placeholders only.
    Fake.last!.report(() => false);
    const search = screen.getByRole("searchbox", { name: "Search MCP" });
    await user.type(search, "server-1");

    await user.click(within(screen.getByTestId("header-toolbar")).getByRole("button", { name: t("mcp.toolbar.add") }));
    await user.type(screen.getByLabelText(t("mcp.add.input.label")), "https://mcp.weather.test/mcp");
    await screen.findByText(t("mcp.add.detected", { what: "Remote server (Streamable HTTP)" }));
    await user.keyboard("{Enter}");
    expect(await screen.findByLabelText("ID")).toHaveValue("weather");
    await user.keyboard("{Control>}{Enter}{/Control}");

    await waitFor(() => expect(saveServer).toHaveBeenCalled());
    expect(saveServer.mock.calls[0][0].clients).toEqual({ allDetected: false, clients: ["claude-code", "codex"] });
    expect(await screen.findByText("Added weather. Enabled in Claude Code, Codex.")).toBeInTheDocument();
    // The toast offers View only: undo stays in History.
    expect(screen.queryByRole("button", { name: "Undo this apply" })).toBeNull();
    expect(screen.queryByRole("article", { name: "weather" })).toBeNull();

    await user.click(screen.getByRole("button", { name: t("apply.view") }));
    expect(onOpenPage).toHaveBeenCalledWith("server");
    const card = await screen.findByRole("article", { name: "weather" });
    expect(search).toHaveValue("");
    const header = within(card).getByRole("button", { name: t("mcp.card.collapseAria", { name: "weather" }) });
    expect(header).toHaveAttribute("aria-expanded", "true");
    await waitFor(() => expect(header).toHaveFocus());
    expect(card).toHaveClass("is-revealed");
  });

  it("says when no client gets the server, and offers Open Pending changes when the apply left work", async () => {
    const onOpenPending = vi.fn();
    const { user } = renderWithProviders(
      <McpPage onOpenPending={vi.fn()} onOpenInstall={vi.fn()} onOpenImport={vi.fn()} />,
      {
        onOpenPending,
        commands: {
          listServers: async () => ok({ clients: MOCK_CLIENTS, warnings: [], servers: [row("files")] }),
          saveServer: async () =>
            ok({ ...MOCK_CHANGE, apply: { ...MOCK_CHANGE.apply!, status: "needs_decision" } }),
        },
      },
    );
    await screen.findByRole("article", { name: "files" });
    await user.click(within(screen.getByTestId("header-toolbar")).getByRole("button", { name: t("mcp.toolbar.add") }));
    await user.type(screen.getByLabelText(t("mcp.add.input.label")), "npx -y @acme/weather-mcp");
    await user.click(screen.getByRole("button", { name: t("mcp.add.continue") }));
    const none = await screen.findByRole("checkbox", { name: "Claude Code" });
    await user.click(none);
    await user.click(screen.getByRole("checkbox", { name: "Codex" }));
    expect(screen.getByText(t("mcp.dialog.clientsNone"))).toBeInTheDocument();
    const dialog = screen.getByRole("dialog", { name: t("mcp.add.title") });
    await user.click(within(dialog).getByRole("button", { name: t("mcp.add.save") }));

    expect(await screen.findByText(/Added acme-weather-mcp\. Not enabled in any client yet\./)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t("apply.openPending") }));
    expect(onOpenPending).toHaveBeenCalled();
  });
});
