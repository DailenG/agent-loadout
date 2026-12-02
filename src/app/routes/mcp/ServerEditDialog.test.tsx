import { EditorView } from "@codemirror/view";
import { screen, waitFor, within } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { errorMessage } from "@/i18n/en";
import type { ClientPreview, ConvertedServer, PastedSecrets, ServerDraft } from "@/ipc/bindings";
import { MOCK_CLIENTS, mockIpcError, ok, type MockTransportOptions } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";
import { ServerEditDialog, type ServerEditDialogProps } from "./ServerEditDialog";
// The TOML tab loads CodeMirror lazily (React.lazy). Under a loaded test run
// that first import can outlast waitFor's 1 s default and fail the first test
// to open the tab; importing the module here makes the lazy import resolve
// from the module cache.
import "./TomlEditor";

// jsdom has no layout; CodeMirror measures text ranges.
beforeAll(() => {
  const emptyRects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects ??= emptyRects;
  Range.prototype.getBoundingClientRect ??= () => new DOMRect();
});

const DRAFT: ServerDraft = {
  id: "demo",
  displayName: "Demo",
  description: null,
  transport: "stdio",
  command: "demo-server",
  args: ["--flag"],
  url: null,
  cwd: null,
  env: [],
  headers: [],
  clients: { allDetected: false, clients: ["claude-code"] },
  delivery: null,
  toolsAllow: [],
  toolsDeny: [],
};

const PREVIEWS: ClientPreview[] = [
  {
    client: "claude-code",
    name: "demo",
    format: "json",
    text: '"demo": { "env": { "API_KEY": "********" } }',
    delivery: "inline",
    problem: null,
    warnings: [],
  },
  {
    client: "codex",
    name: "demo",
    format: "toml",
    text: null,
    delivery: null,
    problem: { code: "missing_secret", message: "detail" },
    warnings: [],
  },
];

function renderDialog(
  props: Partial<ServerEditDialogProps> = {},
  commands: MockTransportOptions["commands"] = {},
) {
  const onClose = vi.fn();
  const view = renderWithProviders(
    <ServerEditDialog mode="create" clients={MOCK_CLIENTS} onClose={onClose} {...props} />,
    { commands },
  );
  return { onClose, ...view };
}

function lastArgs(transport: { invocations: { command: string; args: unknown[] }[] }, command: string) {
  return transport.invocations.filter((item) => item.command === command).at(-1)?.args;
}

describe("ServerEditDialog", () => {
  it("switches between the Form, TOML and Preview tabs", async () => {
    const { user, transport } = renderDialog({}, { previewServer: async () => ok(PREVIEWS) });
    expect(screen.getByRole("tablist")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Form" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByLabelText("ID")).toBeInTheDocument();
    // New servers start with no client; the preview needs one.
    await user.click(screen.getByLabelText("Claude Code"));

    await user.click(screen.getByRole("tab", { name: "TOML" }));
    expect(screen.getByRole("tab", { name: "TOML" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByText(/exists once the server is saved/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();

    await user.click(screen.getByRole("tab", { name: "Preview" }));
    const claude = await screen.findByRole("region", { name: "Claude Code" });
    expect(within(claude).getByText(/\*\*\*\*\*\*\*\*/)).toBeInTheDocument();
    const codex = screen.getByRole("region", { name: "Codex" });
    expect(within(codex).getByText(errorMessage("missing_secret"))).toBeInTheDocument();
    expect(transport.calls).toContain("previewServer");

    await user.click(screen.getByRole("tab", { name: "Form" }));
    expect(screen.getByLabelText("ID")).toBeInTheDocument();
  });

  it("refetches the preview each time the tab opens", async () => {
    const { user, transport } = renderDialog({}, { previewServer: async () => ok(PREVIEWS) });
    await user.click(screen.getByLabelText("Claude Code"));
    await user.click(screen.getByRole("tab", { name: "Preview" }));
    await screen.findByRole("region", { name: "Codex" });
    await user.click(screen.getByRole("tab", { name: "Form" }));
    await user.click(screen.getByRole("tab", { name: "Preview" }));
    await screen.findByRole("region", { name: "Codex" });
    expect(transport.calls.filter((call) => call === "previewServer")).toHaveLength(2);
  });

  it("saves the edited TOML with saveServerToml", async () => {
    const original = 'display_name = "Demo"\n';
    const edited = 'display_name = "Demo edited"\n';
    const { user, transport, onClose } = renderDialog(
      { mode: "edit", serverId: "demo", initialTab: "toml" },
      { getServer: async () => ok({ draft: DRAFT, invalid: null, toml: original }) },
    );
    await waitFor(() => expect(document.querySelector(".cm-editor")).not.toBeNull());
    const editorRoot = document.querySelector<HTMLElement>(".cm-editor");
    const view = editorRoot ? EditorView.findFromDOM(editorRoot) : null;
    expect(view?.state.doc.toString()).toBe(original);
    view?.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: edited } });

    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(lastArgs(transport, "saveServerToml")?.slice(0, 2)).toEqual(["demo", edited]));
    expect(transport.calls).not.toContain("saveServer");
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("writes Form edits into the TOML text and saves them from the TOML tab", async () => {
    const original = 'schema = 1\nid = "demo"\n# kept\ncommand = "demo-server"\n';
    const synced = 'schema = 1\nid = "demo"\n# kept\ncommand = "demo-edited"\n';
    const serverDraftToToml = vi.fn(async () => ok(synced));
    const { user, transport } = renderDialog(
      { mode: "edit", serverId: "demo" },
      { getServer: async () => ok({ draft: DRAFT, invalid: null, toml: original }), serverDraftToToml },
    );
    const command = await screen.findByLabelText("Command");
    await user.clear(command);
    await user.type(command, "demo-edited");

    await user.click(screen.getByRole("tab", { name: "TOML" }));
    await waitFor(() => expect(document.querySelector(".cm-editor")).not.toBeNull());
    const [sentDraft, sentText] = lastArgs(transport, "serverDraftToToml") as [ServerDraft, string];
    expect(sentDraft.command).toBe("demo-edited");
    expect(sentText).toBe(original);
    const editorRoot = document.querySelector<HTMLElement>(".cm-editor");
    const view = editorRoot ? EditorView.findFromDOM(editorRoot) : null;
    expect(view?.state.doc.toString()).toBe(synced);

    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(lastArgs(transport, "saveServerToml")?.slice(0, 2)).toEqual(["demo", synced]));
    expect(transport.calls).not.toContain("saveServer");
  });

  it("reads TOML edits into the Form, and a text that does not parse keeps the TOML tab", async () => {
    const original = 'schema = 1\nid = "demo"\ncommand = "demo-server"\n';
    const edited = 'schema = 1\nid = "demo"\ncommand = "from-toml"\n';
    let parses = false;
    const serverTomlToDraft = vi.fn(async () =>
      parses
        ? ok({ ...DRAFT, command: "from-toml" })
        : mockIpcError({ code: "parse_error", message: "detail" }),
    );
    const { user, transport } = renderDialog(
      { mode: "edit", serverId: "demo", initialTab: "toml" },
      { getServer: async () => ok({ draft: DRAFT, invalid: null, toml: original }), serverTomlToDraft },
    );
    await waitFor(() => expect(document.querySelector(".cm-editor")).not.toBeNull());
    const editorRoot = document.querySelector<HTMLElement>(".cm-editor");
    const view = editorRoot ? EditorView.findFromDOM(editorRoot) : null;
    view?.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: "not = [toml" } });

    await user.click(screen.getByRole("tab", { name: "Form" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(errorMessage("parse_error"));
    expect(screen.getByRole("tab", { name: "TOML" })).toHaveAttribute("aria-selected", "true");

    parses = true;
    view?.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: edited } });
    await user.click(screen.getByRole("tab", { name: "Form" }));
    expect(await screen.findByLabelText("Command")).toHaveValue("from-toml");
    expect(lastArgs(transport, "serverTomlToDraft")).toEqual(["demo", edited]);

    // Back on the TOML tab, the editor shows the edited text, not the file.
    await user.click(screen.getByRole("tab", { name: "TOML" }));
    await waitFor(() => expect(document.querySelector(".cm-editor")).not.toBeNull());
    const reopened = document.querySelector<HTMLElement>(".cm-editor");
    expect(reopened ? EditorView.findFromDOM(reopened)?.state.doc.toString() : null).toBe(edited);

    await user.click(screen.getByRole("tab", { name: "Form" }));
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(transport.calls).toContain("saveServer"));
    expect((lastArgs(transport, "saveServer") as [ServerDraft, boolean])[0].command).toBe("from-toml");
  });

  it("opens a file that does not load on the TOML tab only", async () => {
    const broken = "schema = 1\ntransport = 7\n";
    renderDialog(
      { mode: "edit", serverId: "demo" },
      {
        getServer: async () =>
          ok({ draft: null, invalid: { code: "invalid_value", message: "detail" }, toml: broken }),
      },
    );
    await waitFor(() => expect(document.querySelector(".cm-editor")).not.toBeNull());
    expect(screen.getByRole("alert")).toHaveTextContent(errorMessage("invalid_value"));
    expect(screen.getByRole("tab", { name: "Form" })).toBeDisabled();
    expect(screen.getByRole("tab", { name: "Preview" })).toBeDisabled();
    expect(screen.getByRole("tab", { name: "TOML" })).toHaveAttribute("aria-selected", "true");
  });

  it("fills the form from a pasted snippet and keeps the client selection", async () => {
    const snippet = '{"mcpServers":{"demo":{"command":"npx"}}}';
    const converted: ConvertedServer = {
      name: "demo",
      sourceClient: "claude-code",
      problem: null,
      draft: {
        ...DRAFT,
        displayName: null,
        command: "npx",
        args: ["-y", "demo-server"],
        env: [{ key: "API_KEY", value: "${secret:demo-key}" }],
        clients: { allDetected: true, clients: [] },
      },
      secrets: [],
      token: null,
    };
    const { user, transport } = renderDialog({ focusPaste: true }, { convertSnippet: async () => ok([converted]) });
    const pasteBox = screen.getByLabelText("Paste a config snippet");
    expect(pasteBox).toHaveFocus();

    // New servers start with no client; pick one before pasting.
    expect(screen.getByLabelText("All detected clients")).not.toBeChecked();
    await user.click(screen.getByLabelText("Claude Code"));

    await user.click(pasteBox);
    await user.paste(snippet);
    await waitFor(() => expect(lastArgs(transport, "convertSnippet")?.[0]).toBe(snippet));

    await waitFor(() => expect(screen.getByLabelText("Command")).toHaveValue("npx"));
    expect(screen.getByText("-y")).toBeInTheDocument();
    expect(screen.getByText("demo-server")).toBeInTheDocument();
    expect(screen.getByLabelText("Name 1")).toHaveValue("API_KEY");
    expect(screen.getByLabelText("Value 1")).toHaveValue("${secret:demo-key}");
    expect(screen.getByRole("status")).toHaveTextContent("Filled the form from demo (Claude Code).");

    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(transport.calls).toContain("saveServer"));
    const [draft, create] = lastArgs(transport, "saveServer") as [ServerDraft, boolean];
    expect(create).toBe(true);
    expect(draft.clients).toEqual({ allDetected: false, clients: ["claude-code"] });
    expect(draft.command).toBe("npx");
  });

  it("shows a result that cannot be converted and fills nothing", async () => {
    const converted: ConvertedServer = {
      name: "odd",
      sourceClient: "cursor",
      draft: null,
      problem: { code: "unsupported_field", message: "detail" },
      secrets: [],
      token: null,
    };
    const { user } = renderDialog({}, { convertSnippet: async () => ok([converted]) });
    await user.type(screen.getByLabelText("Paste a config snippet"), "odd snippet");
    await user.click(screen.getByRole("button", { name: "Convert" }));

    expect(await screen.findByText(errorMessage("unsupported_field"))).toBeInTheDocument();
    expect(screen.getByText("From Grok Build")).toBeInTheDocument();
    expect(screen.getByLabelText("Command")).toHaveValue("");
    expect(screen.getByLabelText("ID")).toHaveValue("");
    expect(screen.queryByRole("button", { name: "Use odd" })).toBeNull();
  });

  describe("a pasted snippet with a secret (#45)", () => {
    const N8N_DRAFT: ServerDraft = {
      ...DRAFT,
      id: "n8n-mcp",
      displayName: null,
      transport: "http",
      command: null,
      args: [],
      url: "https://n8n.example.test/mcp-server/http",
      headers: [{ key: "Authorization", value: "Bearer ${secret:N8N_MCP_AUTHORIZATION}" }],
      clients: { allDetected: false, clients: [] },
    };
    const FIELD = "n8n-mcp headers.Authorization";

    function n8n(placeholder: boolean): ConvertedServer {
      return {
        name: "n8n-mcp",
        sourceClient: "claude-code",
        problem: null,
        draft: N8N_DRAFT,
        secrets: [{ field: "headers.Authorization", alias: "N8N_MCP_AUTHORIZATION", reason: "sensitive_key", placeholder }],
        token: placeholder ? null : "paste-1",
      };
    }

    /** Pastes n8n's snippet; `choose` picks a destination, `save` saves and returns what `savePastedServer` got. */
    async function pasteN8n(placeholder = false) {
      const { user, transport } = renderDialog({}, { convertSnippet: async () => ok([n8n(placeholder)]) });
      await user.type(screen.getByLabelText("Paste a config snippet"), "n8n snippet");
      await user.click(screen.getByRole("button", { name: "Convert" }));
      const group = await screen.findByRole("group", { name: "Secrets of n8n-mcp" });
      async function choose(option: string) {
        await user.click(within(group).getByRole("combobox", { name: `Destination of ${FIELD}` }));
        await user.click(await screen.findByRole("option", { name: option }));
      }
      async function save() {
        await user.click(screen.getByRole("button", { name: "Save" }));
        await waitFor(() => expect(transport.calls).toContain("savePastedServer"));
        expect(transport.calls).not.toContain("saveServer");
        return lastArgs(transport, "savePastedServer") as [ServerDraft, boolean, PastedSecrets];
      }
      return { user, transport, group, choose, save };
    }

    it("sends the token to the keyring by default, under an alias the draft follows", async () => {
      const { user, group, save } = await pasteN8n();
      expect(screen.getByLabelText("Value 1")).toHaveValue("Bearer ${secret:N8N_MCP_AUTHORIZATION}");
      expect(within(group).getByRole("combobox", { name: `Destination of ${FIELD}` })).toHaveTextContent("OS keyring");
      expect(within(group).getByText("The pasted value goes to the OS keyring when you save. It is never shown again.")).toBeInTheDocument();

      const alias = within(group).getByLabelText(`Alias for ${FIELD}`);
      expect(alias).toHaveValue("N8N_MCP_AUTHORIZATION");
      await user.clear(alias);
      expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
      await user.type(alias, "N8N_TOKEN");
      expect(screen.getByLabelText("Value 1")).toHaveValue("Bearer ${secret:N8N_TOKEN}");

      const [draft, create, secrets] = await save();
      expect(create).toBe(true);
      expect(draft.headers).toEqual([{ key: "Authorization", value: "Bearer ${secret:N8N_TOKEN}" }]);
      expect(secrets).toEqual({
        token: "paste-1",
        server: 0,
        choices: [{ index: 0, alias: "N8N_TOKEN", target: { kind: "keyring" } }],
      });
    });

    it("sends an environment variable once its name is valid", async () => {
      const { user, group, choose, save } = await pasteN8n();
      await choose("Environment variable");
      const variable = within(group).getByLabelText(`Environment variable for ${FIELD}`);
      expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
      await user.type(variable, "1BAD");
      expect(within(group).getByRole("alert")).toHaveTextContent("Use letters, digits and underscores");
      await user.clear(variable);
      await user.type(variable, "N8N_TOKEN");

      const [, , secrets] = await save();
      expect(secrets.choices).toEqual([{ index: 0, alias: "N8N_MCP_AUTHORIZATION", target: { kind: "env", name: "N8N_TOKEN" } }]);
    });

    it("sends a 1Password reference", async () => {
      const { user, group, choose, save } = await pasteN8n();
      await choose("1Password reference");
      await user.type(within(group).getByLabelText(`1Password reference for ${FIELD}`), "op://Private/n8n/token");

      const [, , secrets] = await save();
      expect(secrets.choices).toEqual([
        { index: 0, alias: "N8N_MCP_AUTHORIZATION", target: { kind: "onepassword", reference: "op://Private/n8n/token" } },
      ]);
    });

    it("leaves the alias empty for now", async () => {
      const { group, choose, save } = await pasteN8n();
      await choose("Leave empty for now");
      expect(within(group).getByText("Set its value in Settings > Secrets.")).toBeInTheDocument();

      const [, , secrets] = await save();
      expect(secrets.choices).toEqual([{ index: 0, alias: "N8N_MCP_AUTHORIZATION", target: null }]);
    });

    it("turns a placeholder into an alias without a value and saves with saveServer", async () => {
      const { user, transport, group } = await pasteN8n(true);
      expect(within(group).getByText("A placeholder, not a secret. Set its value in Settings > Secrets.")).toBeInTheDocument();
      expect(within(group).queryByRole("combobox")).toBeNull();
      expect(screen.getByLabelText("Value 1")).toHaveValue("Bearer ${secret:N8N_MCP_AUTHORIZATION}");

      await user.click(screen.getByRole("button", { name: "Save" }));
      await waitFor(() => expect(transport.calls).toContain("saveServer"));
      expect(transport.calls).not.toContain("savePastedServer");
    });

    it("drops the kept values when the dialog closes or a new paste replaces them", async () => {
      let next = 0;
      const { user, transport, unmount } = renderDialog(
        {},
        { convertSnippet: async () => ok([{ ...n8n(false), token: `paste-${++next}` }]) },
      );
      const box = screen.getByLabelText("Paste a config snippet");
      await user.type(box, "n8n snippet");
      await user.click(screen.getByRole("button", { name: "Convert" }));
      await screen.findByRole("group", { name: "Secrets of n8n-mcp" });
      expect(transport.calls).not.toContain("discardPaste");

      await user.click(screen.getByRole("button", { name: "Convert" }));
      await waitFor(() => expect(lastArgs(transport, "discardPaste")).toEqual(["paste-1"]));
      unmount();
      expect(lastArgs(transport, "discardPaste")).toEqual(["paste-2"]);
    });

    it("renames only a secret's own reference when two share the URL", async () => {
      const converted: ConvertedServer = {
        ...n8n(false),
        draft: { ...N8N_DRAFT, headers: [], url: "https://${secret:N8N_MCP_URL1}@n8n.example.test/?token=${secret:N8N_MCP_URL2}" },
        secrets: [
          { field: "url", alias: "N8N_MCP_URL1", reason: "url_userinfo", placeholder: false },
          { field: "url", alias: "N8N_MCP_URL2", reason: "url_token_parameter", placeholder: false },
        ],
      };
      const { user } = renderDialog({}, { convertSnippet: async () => ok([converted]) });
      await user.type(screen.getByLabelText("Paste a config snippet"), "two url secrets");
      await user.click(screen.getByRole("button", { name: "Convert" }));
      const group = await screen.findByRole("group", { name: "Secrets of n8n-mcp" });
      const [first, second] = within(group).getAllByLabelText("Alias for n8n-mcp url");

      await user.clear(first);
      await user.clear(second);
      expect(screen.getByLabelText("URL")).toHaveValue("https://${secret:}@n8n.example.test/?token=${secret:}");
      await user.type(second, "B");
      await user.type(first, "A");
      expect(screen.getByLabelText("URL")).toHaveValue("https://${secret:A}@n8n.example.test/?token=${secret:B}");

      await user.clear(second);
      await user.type(second, "A");
      expect(within(group).getAllByText("Another value of this server already uses this alias.")).toHaveLength(2);
      expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    });
  });

  it("lets the user pick one of several converted servers", async () => {
    const results: ConvertedServer[] = [
      { name: "one", sourceClient: "codex", problem: null, draft: { ...DRAFT, id: "one", command: "one-cmd" }, secrets: [], token: null },
      { name: "two", sourceClient: "codex", problem: null, draft: { ...DRAFT, id: "two", command: "two-cmd" }, secrets: [], token: null },
    ];
    const { user } = renderDialog({}, { convertSnippet: async () => ok(results) });
    await user.type(screen.getByLabelText("Paste a config snippet"), "two servers");
    await user.click(screen.getByRole("button", { name: "Convert" }));
    expect(screen.getByLabelText("Command")).toHaveValue("");
    await user.click(await screen.findByRole("button", { name: "Use two" }));
    expect(screen.getByLabelText("Command")).toHaveValue("two-cmd");
    expect(screen.getByLabelText("ID")).toHaveValue("two");
  });

  it("saves the form with saveServer and the create flag", async () => {
    const { user, transport, onClose } = renderDialog();
    await user.type(screen.getByLabelText("ID"), "demo");
    await user.type(screen.getByLabelText("Display name"), "Demo");
    await user.type(screen.getByLabelText("Command"), "demo-server");
    await user.type(screen.getByLabelText("Arguments"), "--flag{Enter}");
    await user.click(screen.getByRole("button", { name: "Add variable" }));
    await user.type(screen.getByLabelText("Name 1"), "LOG_LEVEL");
    await user.type(screen.getByLabelText("Value 1"), "debug");

    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(transport.calls).toContain("saveServer"));
    expect(lastArgs(transport, "saveServer")?.slice(0, 2)).toEqual([
      {
        id: "demo",
        displayName: "Demo",
        description: null,
        transport: "stdio",
        command: "demo-server",
        args: ["--flag"],
        url: null,
        cwd: null,
        env: [{ key: "LOG_LEVEL", value: "debug" }],
        headers: [],
        clients: { allDetected: false, clients: [] },
        delivery: null,
        toolsAllow: [],
        toolsDeny: [],
      },
      true,
    ]);
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("inserts an env reference into a value", async () => {
    const { user } = renderDialog();
    await user.click(screen.getByRole("button", { name: "Add variable" }));
    await user.click(screen.getByRole("combobox", { name: "Insert a reference into value 1" }));
    await user.click(screen.getByRole("option", { name: "Environment variable…" }));
    await user.type(screen.getByLabelText("Variable name"), "HOME_DIR");
    await user.click(screen.getByRole("button", { name: "Insert" }));
    expect(screen.getByLabelText("Value 1")).toHaveValue("${env:HOME_DIR}");
  });

  it("shows a save failure inline from its error code", async () => {
    const { user, onClose } = renderDialog({}, {
      saveServer: async () => ({ status: "error", error: { code: "already_exists", message: "detail" } }),
    });
    await user.type(screen.getByLabelText("ID"), "demo");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(errorMessage("already_exists"));
    expect(onClose).not.toHaveBeenCalled();
  });

  it("closes on Escape and on the backdrop", async () => {
    const { user, onClose } = renderDialog();
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
    const backdrop = document.querySelector<HTMLElement>(".dialog-backdrop");
    if (backdrop) {
      await user.click(backdrop);
    }
    expect(onClose).toHaveBeenCalledTimes(2);
  });
});
