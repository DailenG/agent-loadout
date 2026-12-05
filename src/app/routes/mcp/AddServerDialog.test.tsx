import { screen, waitFor, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { errorMessage, t } from "@/i18n/en";
import type { AddressCheck, AnalyzedInput, ClientInfo, ConvertedServer, PastedSecrets, ServerDraft } from "@/ipc/bindings";
import { mockIpcError, ok, type MockTransportOptions } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";
import { AddServerDialog, type AddServerDialogProps } from "./AddServerDialog";

const CLIENTS: ClientInfo[] = [
  { id: "claude-code", name: "Claude Code", detected: true, supported: true },
  { id: "codex", name: "Codex", detected: true, supported: true },
  { id: "cursor", name: "Grok Build", detected: false, supported: true },
  { id: "windsurf", name: "Windsurf", detected: false, supported: true },
  { id: "claude-desktop", name: "Claude Desktop", detected: true, supported: false },
];

const LIST = { servers: [], clients: CLIENTS, warnings: [] };

const N8N_DRAFT: ServerDraft = {
  id: "n8n-mcp",
  displayName: null,
  description: null,
  transport: "http",
  command: null,
  args: [],
  url: "https://n8n.example.test/mcp-server/http",
  cwd: null,
  env: [],
  headers: [{ key: "Authorization", value: "Bearer ${secret:N8N_MCP_AUTHORIZATION}" }],
  clients: { allDetected: false, clients: [] },
  delivery: null,
  toolsAllow: [],
  toolsDeny: [],
};
const FIELD = "n8n-mcp headers.Authorization";

function n8n(placeholder: boolean, token = "paste-1"): ConvertedServer {
  return {
    name: "n8n-mcp",
    sourceClient: "claude-code",
    problem: null,
    draft: N8N_DRAFT,
    secrets: [{ field: "headers.Authorization", alias: "N8N_MCP_AUTHORIZATION", reason: "sensitive_key", placeholder }],
    token: placeholder ? null : token,
  };
}

function renderDialog(props: Partial<AddServerDialogProps> = {}, commands: MockTransportOptions["commands"] = {}) {
  const onClose = vi.fn();
  const onHandOff = vi.fn();
  const view = renderWithProviders(
    <AddServerDialog clients={CLIENTS} takenIds={["github"]} onClose={onClose} onHandOff={onHandOff} {...props} />,
    { commands: { listServers: async () => ok(LIST), ...commands } },
  );
  return { onClose, onHandOff, ...view };
}

function lastArgs(transport: { invocations: { command: string; args: unknown[] }[] }, command: string) {
  return transport.invocations.filter((item) => item.command === command).at(-1)?.args;
}

const input = () => screen.getByLabelText(t("mcp.add.input.label"));
const dialog = () => screen.getByRole("dialog", { name: t("mcp.add.title") });

/** Pastes `text` into the input (a paste is detected at once). */
async function paste(user: UserEvent, text: string) {
  await user.click(input());
  await user.paste(text);
}

describe("AddServerDialog: input", () => {
  it("detects a URL, a command and text it cannot read, in a polite live region", async () => {
    const { user } = renderDialog();
    expect(input()).toHaveFocus();
    await paste(user, "https://n8n.example.test/mcp-server/http");
    const status = await screen.findByRole("status");
    await waitFor(() => expect(status).toHaveTextContent(t("mcp.add.detected", { what: "Remote server (Streamable HTTP)" })));

    await user.clear(input());
    await user.type(input(), "npx -y @acme/weather-mcp");
    await waitFor(() => expect(status).toHaveTextContent(t("mcp.add.detected", { what: "Local command (stdio)" })));

    await user.clear(input());
    await user.type(input(), "hello there");
    // The not-recognized hint shows but is not announced while typing.
    expect(await within(dialog()).findByText(t("mcp.add.detected.unknown"))).toBeInTheDocument();
    expect(status).toHaveTextContent("");
    await user.keyboard("{Enter}");
    expect(input()).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByText(t("mcp.add.unknown")).closest("[aria-live]")).not.toBeNull();
  });

  it("waits for the detection under way when Enter comes right after a paste", async () => {
    let release: () => void = () => {};
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const url: AnalyzedInput = {
      kind: "url",
      draft: { ...N8N_DRAFT, headers: [] },
      snippet: null,
      repository: null,
      folder: null,
      existing: [],
      message: "Remote server (Streamable HTTP)",
    };
    const { user } = renderDialog({}, {
      analyzeServerInput: async () => {
        await gate;
        return ok(url);
      },
    });
    await paste(user, "https://n8n.example.test/mcp-server/http");
    await user.keyboard("{Enter}");
    release();
    expect(await screen.findByLabelText("ID")).toHaveValue("n8n-mcp");
  });

  it("continues on Enter to the review: ID suggested, detected clients preselected, the rest collapsed", async () => {
    const { user } = renderDialog();
    await paste(user, "https://mcp.n8n-pes.test/mcp-server/http");
    await user.keyboard("{Enter}");
    const name = await screen.findByLabelText(t("mcp.add.name"));
    expect(name).toHaveFocus();
    expect(screen.getByLabelText("ID")).toHaveValue("n8n-pes");
    expect(screen.getByLabelText(t("mcp.dialog.url"))).toHaveValue("https://mcp.n8n-pes.test/mcp-server/http");
    expect(screen.getByRole("checkbox", { name: "Claude Code" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Codex" })).toBeChecked();
    // Not installed and no-config clients wait behind "Show N more".
    expect(screen.queryByRole("checkbox", { name: t("mcp.dialog.clientNotInstalled", { name: "Windsurf" }) })).toBeNull();
    await user.click(screen.getByRole("button", { name: t("mcp.dialog.clientsMore", { count: 3 }) }));
    expect(screen.getByRole("checkbox", { name: t("mcp.dialog.clientNotInstalled", { name: "Windsurf" }) })).toBeDisabled();
    // Advanced fields wait under More options.
    expect(screen.queryByLabelText(t("mcp.dialog.delivery"))).toBeNull();
    expect(screen.getByRole("button", { name: new RegExp(t("mcp.dialog.moreOptions")) })).toHaveAttribute("aria-expanded", "false");
  });

  it("hands a repository and a folder to From Git or folder", async () => {
    const folder: AnalyzedInput = {
      kind: "folder",
      draft: null,
      snippet: null,
      repository: null,
      folder: { token: "folder-1", placeholder: "~/code/weather-mcp" },
      existing: [],
      message: "Folder",
    };
    const first = renderDialog();
    await paste(first.user, "https://github.com/acme/weather-mcp");
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Git repository"));
    await first.user.click(screen.getByRole("button", { name: t("mcp.add.continue") }));
    expect(first.onHandOff).toHaveBeenCalledWith({ kind: "source", source: { kind: "git", url: "https://github.com/acme/weather-mcp" } });
    first.unmount();

    const second = renderDialog({}, { analyzeServerInput: async () => ok(folder) });
    await paste(second.user, "~/code/weather-mcp");
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Folder"));
    await second.user.keyboard("{Enter}");
    expect(second.onHandOff).toHaveBeenCalledWith({
      kind: "source",
      source: { kind: "folder", folder: { token: "folder-1", path: "~/code/weather-mcp", name: "weather-mcp" } },
    });
  });

  it("offers Import when a client already has the server, and the other ways in", async () => {
    const existing: AnalyzedInput = {
      kind: "url",
      draft: { ...N8N_DRAFT, headers: [], clients: { allDetected: false, clients: ["claude-code"] } },
      snippet: null,
      repository: null,
      folder: null,
      existing: [{ client: "claude-code", clientName: "Claude Code", entryName: "n8n", scope: "user" }],
      message: "Remote server (Streamable HTTP)",
    };
    const { user, onHandOff } = renderDialog({ importCount: 7 }, { analyzeServerInput: async () => ok(existing) });
    await paste(user, "https://n8n.example.test/mcp-server/http");
    expect(await screen.findByText(t("mcp.add.existing", { client: "Claude Code", entry: "n8n" }))).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t("mcp.add.existing.import") }));
    expect(onHandOff).toHaveBeenLastCalledWith({ kind: "import", target: { name: "n8n" } });

    const others = screen.getByRole("navigation", { name: t("mcp.add.others.aria") });
    await user.click(within(others).getByRole("button", { name: t("mcp.add.browse") }));
    expect(onHandOff).toHaveBeenLastCalledWith({ kind: "browse" });
    await user.click(within(others).getByRole("button", { name: t("mcp.add.importCount", { count: 7 }) }));
    expect(onHandOff).toHaveBeenLastCalledWith({ kind: "import" });
    await user.click(within(others).getByRole("button", { name: t("mcp.add.localCommand") }));
    expect(await screen.findByLabelText(t("mcp.dialog.command"))).toHaveValue("");
  });

  it("asks before Escape drops what was typed, and closes at once when nothing was", async () => {
    const empty = renderDialog();
    await empty.user.keyboard("{Escape}");
    expect(empty.onClose).toHaveBeenCalledTimes(1);
    empty.unmount();

    // An untouched Local command review closes at once too.
    const command = renderDialog({ start: "command" });
    await screen.findByLabelText(t("mcp.dialog.command"));
    await command.user.keyboard("{Escape}");
    expect(command.onClose).toHaveBeenCalledTimes(1);
    command.unmount();

    const { user, onClose } = renderDialog();
    await user.type(input(), "npx -y @acme/weather-mcp");
    await user.keyboard("{Escape}");
    const ask = await screen.findByRole("alertdialog", { name: t("mcp.add.discard.title") });
    await user.click(within(ask).getByRole("button", { name: t("mcp.add.discard.keep") }));
    expect(onClose).not.toHaveBeenCalled();
    expect(input()).toHaveValue("npx -y @acme/weather-mcp");
    await user.keyboard("{Escape}");
    await user.click(await screen.findByRole("button", { name: t("mcp.add.discard.confirm") }));
    expect(onClose).toHaveBeenCalled();
  });
});

describe("AddServerDialog: review", () => {
  async function toReview(user: UserEvent, text = "npx -y @acme/weather-mcp") {
    await user.type(input(), text);
    await user.click(screen.getByRole("button", { name: t("mcp.add.continue") }));
    return screen.findByLabelText("ID");
  }

  it("suggests the ID from the name until the ID is edited", async () => {
    const { user } = renderDialog();
    const id = await toReview(user);
    expect(id).toHaveValue("acme-weather-mcp");
    await user.type(screen.getByLabelText(t("mcp.add.name")), "Weather for PES");
    await waitFor(() => expect(id).toHaveValue("weather-for-pes"));
    await user.clear(id);
    await user.type(id, "mine");
    await user.type(screen.getByLabelText(t("mcp.add.name")), " team");
    await new Promise((resolve) => setTimeout(resolve, 400));
    expect(id).toHaveValue("mine");
  });

  it("puts a bad ID at its field with the rule and a fix, sums it up by the button and focuses it (UX review 2)", async () => {
    const { user, transport } = renderDialog();
    const id = await toReview(user);
    await user.clear(id);
    await user.type(id, "n8n MCP for PES");
    await user.tab();
    const rule = await screen.findByText(t("mcp.dialog.error.idRule"));
    expect(id).toHaveAttribute("aria-invalid", "true");
    expect(id.getAttribute("aria-describedby")).toContain(rule.closest("p")?.id ?? "missing");
    expect(await screen.findByRole("button", { name: t("mcp.dialog.error.useId", { id: "n8n-mcp-for-pes" }) })).toBeInTheDocument();

    await user.click(within(dialog()).getByRole("button", { name: t("mcp.add.save") }));
    await waitFor(() => expect(id).toHaveFocus());
    expect(screen.getByText(t("form.problems.one"))).toBeInTheDocument();
    expect(screen.getByRole("button", { name: t("form.goToField", { field: "ID" }) })).toBeInTheDocument();
    expect(transport.calls).not.toContain("saveServer");

    await user.click(screen.getByRole("button", { name: t("mcp.dialog.error.useId", { id: "n8n-mcp-for-pes" }) }));
    expect(id).toHaveValue("n8n-mcp-for-pes");
    expect(id).not.toHaveAttribute("aria-invalid");
    await user.click(within(dialog()).getByRole("button", { name: t("mcp.add.save") }));
    await waitFor(() => expect(transport.calls).toContain("saveServer"));
    const [draft, create] = lastArgs(transport, "saveServer") as [ServerDraft, boolean];
    expect(create).toBe(true);
    expect(draft).toMatchObject({ id: "n8n-mcp-for-pes", transport: "stdio", command: "npx", args: ["-y", "@acme/weather-mcp"] });
  });

  it("says a taken ID at the field before saving, and maps the backend's already_exists there too", async () => {
    const { user, transport } = renderDialog({}, {
      saveServer: async () => mockIpcError({ code: "already_exists", message: "server weather already exists" }),
      suggestServerId: async (text) => ok(`${text}-2`),
    });
    const id = await toReview(user);
    await user.clear(id);
    await user.type(id, "github");
    await user.tab();
    expect(await screen.findByText(t("mcp.dialog.error.idTaken"))).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: t("mcp.dialog.error.useId", { id: "github-2" }) })).toBeInTheDocument();

    await user.clear(id);
    await user.type(id, "weather");
    await user.click(within(dialog()).getByRole("button", { name: t("mcp.add.save") }));
    await waitFor(() => expect(transport.calls).toContain("saveServer"));
    expect(await screen.findByText(t("mcp.dialog.error.idTaken"))).toBeInTheDocument();
    await waitFor(() => expect(id).toHaveFocus());
    expect(await screen.findByRole("button", { name: t("mcp.dialog.error.useId", { id: "weather-2" }) })).toBeInTheDocument();
  });

  it("shows a failure no field owns by the button with the backend's detail", async () => {
    const { user } = renderDialog({}, {
      saveServer: async () => mockIpcError({ code: "io_error", message: "store/servers/weather.toml: access is denied" }),
    });
    await toReview(user);
    await user.keyboard("{Control>}{Enter}{/Control}");
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(errorMessage("io_error"));
    expect(alert).toHaveTextContent("store/servers/weather.toml: access is denied");
  });

  it("Ctrl+Enter saves what was typed in a chip field but not yet added", async () => {
    const { user, transport } = renderDialog();
    await toReview(user);
    await user.type(screen.getByPlaceholderText(t("mcp.dialog.argsPlaceholder")), "--verbose");
    await user.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => expect(transport.calls).toContain("saveServer"));
    const [draft] = lastArgs(transport, "saveServer") as [ServerDraft];
    expect(draft.args).toEqual(["-y", "@acme/weather-mcp", "--verbose"]);
  });

  it("drops the untouched token header when the sign-in changes from Needs a token", async () => {
    const { user, transport } = renderDialog();
    await toReview(user, "https://mcp.weather.test/mcp");
    await user.click(screen.getByRole("radio", { name: t("mcp.add.signIn.token") }));
    await user.click(screen.getByRole("radio", { name: t("mcp.add.signIn.oauth") }));
    await user.click(within(dialog()).getByRole("button", { name: t("mcp.add.save") }));
    await waitFor(() => expect(transport.calls).toContain("saveServer"));
    const [draft] = lastArgs(transport, "saveServer") as [ServerDraft];
    expect(draft.headers).toEqual([]);
  });

  it("requires an https address for a remote server", async () => {
    const { user, transport } = renderDialog();
    await toReview(user, "https://mcp.weather.test/mcp");
    const url = screen.getByLabelText(t("mcp.dialog.url"));
    await user.clear(url);
    await user.type(url, "ftp://weather.test");
    await user.click(within(dialog()).getByRole("button", { name: t("mcp.add.save") }));
    await waitFor(() => expect(url).toHaveFocus());
    expect(url).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByText(t("mcp.dialog.error.urlScheme"))).toBeInTheDocument();
    expect(transport.calls).not.toContain("saveServer");
  });
});

describe("AddServerDialog: a pasted snippet", () => {
  async function pasteN8n(commands: MockTransportOptions["commands"] = {}) {
    const view = renderDialog({}, { convertSnippet: async () => ok([n8n(false)]), ...commands });
    await paste(view.user, '{"mcpServers":{"n8n-mcp":{}}}');
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Config snippet"));
    await view.user.keyboard("{Enter}");
    const group = await screen.findByRole("group", { name: "Secrets of n8n-mcp" });
    async function choose(option: string) {
      await view.user.click(within(group).getByRole("combobox", { name: `Destination of ${FIELD}` }));
      await view.user.click(await screen.findByRole("option", { name: option }));
    }
    async function save() {
      await view.user.click(within(dialog()).getByRole("button", { name: t("mcp.add.save") }));
      await waitFor(() => expect(view.transport.calls).toContain("savePastedServer"));
      expect(view.transport.calls).not.toContain("saveServer");
      return lastArgs(view.transport, "savePastedServer") as [ServerDraft, boolean, PastedSecrets];
    }
    return { ...view, group, choose, save };
  }

  it("fills the review, clears the raw paste and sends the token to the keyring under an alias the draft follows", async () => {
    const { user, group, save } = await pasteN8n();
    expect(screen.getByText(t("mcp.add.filled", { name: "n8n-mcp", client: "Claude Code" }))).toBeInTheDocument();
    expect(screen.getByLabelText("ID")).toHaveValue("n8n-mcp");
    // A header in the paste means a token: the sign-in choice says so and shows the header.
    expect(screen.getByRole("radio", { name: t("mcp.add.signIn.token") })).toBeChecked();
    expect(screen.getByLabelText("Value 1")).toHaveValue("Bearer ${secret:N8N_MCP_AUTHORIZATION}");
    expect(within(group).getByRole("combobox", { name: `Destination of ${FIELD}` })).toHaveTextContent("OS keyring");

    const alias = within(group).getByLabelText(`Alias for ${FIELD}`);
    await user.clear(alias);
    await user.type(alias, "N8N_TOKEN");
    expect(screen.getByLabelText("Value 1")).toHaveValue("Bearer ${secret:N8N_TOKEN}");

    const [draft, create, secrets] = await save();
    expect(create).toBe(true);
    expect(draft.headers).toEqual([{ key: "Authorization", value: "Bearer ${secret:N8N_TOKEN}" }]);
    expect(draft.clients).toEqual({ allDetected: false, clients: ["claude-code", "codex"] });
    expect(secrets).toEqual({ token: "paste-1", server: 0, choices: [{ index: 0, alias: "N8N_TOKEN", target: { kind: "keyring" } }] });

  });

  it("sends an environment variable, a 1Password reference, or nothing for now", async () => {
    const env = await pasteN8n();
    await env.choose("Environment variable");
    await env.user.type(within(env.group).getByLabelText(`Environment variable for ${FIELD}`), "N8N_TOKEN");
    const [, , envSecrets] = await env.save();
    expect(envSecrets.choices).toEqual([{ index: 0, alias: "N8N_MCP_AUTHORIZATION", target: { kind: "env", name: "N8N_TOKEN" } }]);
    env.unmount();

    const later = await pasteN8n();
    await later.choose("Leave empty for now");
    const [, , laterSecrets] = await later.save();
    expect(laterSecrets.choices).toEqual([{ index: 0, alias: "N8N_MCP_AUTHORIZATION", target: null }]);
  });

  it("on Windows, can also set the pasted value as a user variable without it reaching the form", async () => {
    const env = await pasteN8n({
      secretsOverview: async () =>
        ok({ aliases: [], undefined: [], environment: null, opAccount: null, serviceAccountSet: false, userEnvSupported: true }),
    });
    await env.choose("Environment variable");
    await env.user.type(within(env.group).getByLabelText(`Environment variable for ${FIELD}`), "N8N_TOKEN");
    const also = await within(env.group).findByRole("checkbox", { name: t("import.secret.userVariableAria", { field: FIELD }) });
    expect(also).not.toBeChecked();
    await env.user.click(also);
    expect(within(env.group).getByText(t("settings.secrets.userVar.limits"))).toBeInTheDocument();
    // The value stays in the backend under the paste's token: only the name and the choice are sent.
    const [, , secrets] = await env.save();
    expect(secrets).toEqual({
      token: "paste-1",
      server: 0,
      choices: [{ index: 0, alias: "N8N_MCP_AUTHORIZATION", target: { kind: "env", name: "N8N_TOKEN", userVariable: true } }],
    });
  });

  it("offers no user variable where the machine has none", async () => {
    const env = await pasteN8n();
    await env.choose("Environment variable");
    await waitFor(() => expect(env.transport.calls).toContain("secretsOverview"));
    expect(within(env.group).queryByRole("checkbox", { name: t("import.secret.userVariableAria", { field: FIELD }) })).toBeNull();
  });

  it("keeps the save waiting while an alias is unusable", async () => {
    const { user, group, transport } = await pasteN8n();
    await user.clear(within(group).getByLabelText(`Alias for ${FIELD}`));
    await user.click(within(dialog()).getByRole("button", { name: t("mcp.add.save") }));
    expect(await screen.findByText(t("mcp.add.secretsIncomplete"))).toBeInTheDocument();
    expect(transport.calls).not.toContain("savePastedServer");
  });

  it("drops the kept values when the dialog closes or another paste replaces them", async () => {
    let next = 0;
    const { user, transport, unmount } = renderDialog({}, {
      convertSnippet: async () => ok([n8n(false, `paste-${++next}`)]),
    });
    await paste(user, '{"mcpServers":{"a":{}}}');
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Config snippet"));
    await user.keyboard("{Enter}");
    await screen.findByRole("group", { name: "Secrets of n8n-mcp" });
    await user.click(screen.getByRole("button", { name: t("mcp.add.pasteAnother") }));
    // The raw paste (which held the token) was cleared once converted.
    expect(input()).toHaveValue("");
    await paste(user, '{"mcpServers":{"b":{}}}');
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Config snippet"));
    await user.keyboard("{Enter}");
    await waitFor(() => expect(lastArgs(transport, "discardPaste")).toEqual(["paste-1"]));
    unmount();
    expect(lastArgs(transport, "discardPaste")).toEqual(["paste-2"]);
  });

  it("lets the user pick one of several servers, and says when none can be used", async () => {
    const results: ConvertedServer[] = [
      { name: "one", sourceClient: "codex", problem: null, draft: { ...N8N_DRAFT, id: "one", headers: [] }, secrets: [], token: null },
      { name: "two", sourceClient: "codex", problem: null, draft: { ...N8N_DRAFT, id: "two", headers: [] }, secrets: [], token: null },
    ];
    const { user } = renderDialog({}, { convertSnippet: async () => ok(results) });
    await paste(user, '{"mcpServers":{"one":{},"two":{}}}');
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Config snippet"));
    await user.keyboard("{Enter}");
    await user.click(await screen.findByRole("button", { name: "Use two" }));
    expect(await screen.findByLabelText("ID")).toHaveValue("two");
  });

  it("shows a result that cannot be converted and goes nowhere", async () => {
    const odd: ConvertedServer = {
      name: "odd",
      sourceClient: "cursor",
      draft: null,
      problem: { code: "unsupported_field", message: "detail" },
      secrets: [],
      token: null,
    };
    const { user } = renderDialog({}, { convertSnippet: async () => ok([odd]) });
    await paste(user, '{"mcpServers":{"odd":{}}}');
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("Config snippet"));
    await user.keyboard("{Enter}");
    expect(await screen.findByText(errorMessage("unsupported_field"))).toBeInTheDocument();
    expect(screen.getByText("From Grok Build")).toBeInTheDocument();
    expect(screen.getByText(t("mcp.add.snippetUnusable"))).toBeInTheDocument();
    expect(screen.queryByLabelText("ID")).toBeNull();
  });
});

describe("AddServerDialog: Check this address (#47)", () => {
  const OAUTH: AddressCheck = {
    outcome: "oauth",
    host: "mcp.weather.test",
    status: 401,
    oauth: { authorizationServer: "https://auth.weather.test", registrationKnown: true, registrationSupported: true, dynamicRegistration: true, clientIdMetadataDocument: false },
    detail: "",
  };

  it("asks once per host before contacting it, then shows the outcome and picks the sign-in", async () => {
    let allowed = false;
    const checkServerAddress = vi.fn(async () =>
      ok(allowed ? OAUTH : { ...OAUTH, outcome: "host_waiting" as const, oauth: null, status: null }),
    );
    const answerAddressCheckHost = vi.fn(async (_host: string, allow: boolean) => {
      allowed = allow;
      return ok(null);
    });
    const { user } = renderDialog({}, { checkServerAddress, answerAddressCheckHost });
    await user.type(input(), "https://mcp.weather.test/mcp");
    await user.click(screen.getByRole("button", { name: t("mcp.add.continue") }));
    expect(await screen.findByText(t("mcp.check.hint", { host: "mcp.weather.test" }))).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: t("mcp.check.button") }));

    const ask = await screen.findByRole("alertdialog", { name: t("mcp.check.consent.title", { host: "mcp.weather.test" }) });
    expect(within(ask).getByText(t("mcp.check.consent.body", { host: "mcp.weather.test" }))).toBeInTheDocument();
    await user.click(within(ask).getByRole("button", { name: t("mcp.check.consent.allow", { host: "mcp.weather.test" }) }));

    expect(answerAddressCheckHost).toHaveBeenCalledWith("mcp.weather.test", true);
    expect(await screen.findByText(/Signs in with OAuth \(sign-in server: https:\/\/auth\.weather\.test\)/)).toBeInTheDocument();
    expect(screen.getByText(new RegExp(t("mcp.check.oauth.registration")))).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: t("mcp.add.signIn.oauth") })).toBeChecked();
    expect(checkServerAddress).toHaveBeenCalledTimes(2);
  });

  it("does not contact a host the user said no to", async () => {
    const checkServerAddress = vi.fn(async () =>
      ok({ ...OAUTH, outcome: "host_waiting" as const, oauth: null, status: null }),
    );
    const answerAddressCheckHost = vi.fn(async () => ok(null));
    const { user } = renderDialog({}, { checkServerAddress, answerAddressCheckHost });
    await user.type(input(), "https://mcp.weather.test/mcp");
    await user.click(screen.getByRole("button", { name: t("mcp.add.continue") }));
    await user.click(await screen.findByRole("button", { name: t("mcp.check.button") }));
    await user.click(await screen.findByRole("button", { name: t("mcp.check.consent.deny") }));
    expect(answerAddressCheckHost).toHaveBeenCalledWith("mcp.weather.test", false);
    expect(await screen.findByText(t("mcp.check.notAllowed", { host: "mcp.weather.test" }))).toBeInTheDocument();
    expect(checkServerAddress).toHaveBeenCalledTimes(1);
  });

  it("shows a token outcome as the token choice with its header row", async () => {
    const { user } = renderDialog({}, {
      checkServerAddress: async () => ok({ outcome: "token", host: "mcp.weather.test", status: 401, oauth: null, detail: "" }),
    });
    await user.type(input(), "https://mcp.weather.test/mcp");
    await user.click(screen.getByRole("button", { name: t("mcp.add.continue") }));
    await user.click(await screen.findByRole("button", { name: t("mcp.check.button") }));
    expect(await screen.findByText(t("mcp.check.token", { status: 401 }))).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: t("mcp.add.signIn.token") })).toBeChecked();
    expect(screen.getByLabelText("Name 1")).toHaveValue("Authorization");
  });
});
