import { EditorView } from "@codemirror/view";
import { screen, waitFor, within } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { errorMessage, t } from "@/i18n/en";
import type { ClientPreview, ServerDraft } from "@/ipc/bindings";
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
    <ServerEditDialog serverId="demo" clients={MOCK_CLIENTS} onClose={onClose} {...props} />,
    { commands: { getServer: async () => ok({ draft: DRAFT, invalid: null, toml: 'id = "demo"\n' }), ...commands } },
  );
  return { onClose, ...view };
}

function lastArgs(transport: { invocations: { command: string; args: unknown[] }[] }, command: string) {
  return transport.invocations.filter((item) => item.command === command).at(-1)?.args;
}

describe("ServerEditDialog", () => {
  it("switches between the Form, TOML and Preview tabs", async () => {
    const { user, transport } = renderDialog({}, { previewServer: async () => ok(PREVIEWS) });
    expect(await screen.findByRole("tablist")).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Form" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByLabelText("ID")).toHaveValue("demo");

    await user.click(screen.getByRole("tab", { name: "TOML" }));
    expect(screen.getByRole("tab", { name: "TOML" })).toHaveAttribute("aria-selected", "true");
    await waitFor(() => expect(document.querySelector(".cm-editor")).not.toBeNull());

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
    await user.click(await screen.findByRole("tab", { name: "Preview" }));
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
      { initialTab: "toml" },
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
      {},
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
      { initialTab: "toml" },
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
      {},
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

  it("inserts an env reference into a value", async () => {
    const { user } = renderDialog();
    await user.click(await screen.findByRole("button", { name: "Add variable" }));
    await user.click(screen.getByRole("combobox", { name: "Insert a reference into value 1" }));
    await user.click(screen.getByRole("option", { name: "Environment variable…" }));
    await user.type(screen.getByLabelText("Variable name"), "HOME_DIR");
    await user.click(screen.getByRole("button", { name: "Insert" }));
    expect(screen.getByLabelText("Value 1")).toHaveValue("${env:HOME_DIR}");
  });

  it("puts a missing command at its field: message, aria-invalid, summary, focus (UX review 2)", async () => {
    const { user, transport, onClose } = renderDialog();
    const command = await screen.findByLabelText("Command");
    await user.clear(command);
    await user.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() => expect(command).toHaveFocus());
    expect(command).toHaveAttribute("aria-invalid", "true");
    const message = document.getElementById(command.getAttribute("aria-describedby") ?? "");
    expect(message).toHaveTextContent(t("mcp.dialog.error.commandMissing"));
    expect(screen.getByText(t("form.problems.one"))).toBeInTheDocument();
    expect(transport.calls).not.toContain("saveServer");

    // The summary's link goes back to the field; typing clears the message.
    command.blur();
    await user.click(screen.getByRole("button", { name: t("form.goToField", { field: "Command" }) }));
    expect(command).toHaveFocus();
    await user.type(command, "demo-server");
    expect(command).not.toHaveAttribute("aria-invalid");
    expect(onClose).not.toHaveBeenCalled();
  });

  it("shows a failure no field owns in the footer, with the backend's detail", async () => {
    const { user, onClose } = renderDialog({}, {
      saveServer: async () => mockIpcError({ code: "io_error", message: "store/servers/demo.toml: access is denied" }),
    });
    await user.click(await screen.findByRole("button", { name: "Save" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(errorMessage("io_error"));
    expect(alert).toHaveTextContent("store/servers/demo.toml: access is denied");
    expect(onClose).not.toHaveBeenCalled();
  });

  it("closes on Escape and on the backdrop", async () => {
    const { user, onClose } = renderDialog();
    await screen.findByLabelText("Command");
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
    const backdrop = document.querySelector<HTMLElement>(".dialog-backdrop");
    if (backdrop) {
      await user.click(backdrop);
    }
    expect(onClose).toHaveBeenCalledTimes(2);
  });
});
