import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { SecretsSection } from "@/app/routes/settings/secrets/SecretsSection";
import { t } from "@/i18n/en";
import type { AliasCheck, ProviderEntry, SecretsOverview } from "@/ipc/bindings";
import { MOCK_CHANGE, MOCK_PROVIDERS, mockIpcError, ok, type MockTransportOptions } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";

const OVERVIEW: SecretsOverview = {
  aliases: [
    {
      alias: "GITHUB_PAT",
      reference: "keyring://surjection/GITHUB_PAT",
      source: "machine",
      storeReference: "op://Dev/GitHub/token",
      description: null,
      envName: "GITHUB_PAT",
      servers: ["github"],
      userVariable: null,
    },
    {
      alias: "SLACK_TOKEN",
      reference: "env:SLACK_TOKEN",
      source: "store",
      storeReference: null,
      description: null,
      envName: "SLACK_TOKEN",
      servers: [],
      userVariable: null,
    },
  ],
  undefined: ["LINEAR_KEY"],
  environment: null,
  opAccount: null,
  serviceAccountSet: false,
  userEnvSupported: false,
};

const CHECK: AliasCheck = {
  alias: "GITHUB_PAT",
  reference: "keyring://surjection/GITHUB_PAT",
  source: "machine",
  status: "missing",
  message: null,
  checkedAs: null,
  neededBy: [{ server: "github", clients: ["claude-code"] }],
  blocking: true,
};

function renderSection(options: MockTransportOptions = {}) {
  return renderWithProviders(<SecretsSection />, {
    commands: { secretsOverview: async () => ok(OVERVIEW), ...options.commands },
  });
}

describe("SecretsSection", () => {
  it('shows "1Password CLI not found" with install steps', async () => {
    renderWithProviders(<SecretsSection />, { commands: { secretProviders: async () => ok(MOCK_PROVIDERS) } });
    expect(await screen.findByText("1Password CLI not found")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Secrets" })).toBeInTheDocument();
    const steps = screen.getByRole("list", { name: t("settings.secrets.op.installSteps") });
    expect(within(steps).getByText(/yay -S 1password-cli/)).toBeInTheDocument();
    expect(within(steps).getByText(/winget/)).toBeInTheDocument();
    expect(screen.getByText("Mock keyring")).toBeInTheDocument();
  });

  it("shows the 1Password CLI version and features when it is installed", async () => {
    const providers: ProviderEntry[] = [
      {
        kind: "onepassword",
        state: "available",
        version: "2.41.1",
        backend: null,
        features: [
          { feature: "item_read", available: true },
          { feature: "environments", available: true },
          { feature: "environment_listing", available: false },
        ],
      },
    ];
    renderWithProviders(<SecretsSection />, { commands: { secretProviders: async () => ok(providers) } });
    expect(await screen.findByText(t("settings.secrets.op.version", { version: "2.41.1" }))).toBeInTheDocument();
    expect(screen.queryByText("1Password CLI not found")).toBeNull();
    expect(
      screen.getByText(
        t("settings.secrets.op.feature", {
          feature: t("settings.secrets.op.feature.environmentListing"),
          available: t("settings.secrets.no"),
        }),
      ),
    ).toBeInTheDocument();
  });

  it("lists aliases with the machine badge and the undefined ones", async () => {
    renderSection();
    const table = await screen.findByRole("table", { name: t("settings.secrets.aliases.label") });
    const github = within(table).getByRole("row", { name: /GITHUB_PAT/ });
    expect(within(github).getByText(t("settings.secrets.thisMachine"))).toBeInTheDocument();
    expect(within(github).getByText("keyring://surjection/GITHUB_PAT")).toBeInTheDocument();
    expect(within(github).getByText("github")).toBeInTheDocument();
    const slack = within(table).getByRole("row", { name: /SLACK_TOKEN/ });
    expect(within(slack).queryByText(t("settings.secrets.thisMachine"))).toBeNull();
    const undefinedList = screen.getByRole("list", { name: "Used but not defined" });
    expect(within(undefinedList).getByText("LINEAR_KEY")).toBeInTheDocument();
  });

  it("checks secrets only when Check all is clicked", async () => {
    const { user, transport } = renderSection({ commands: { checkSecrets: async () => ok([CHECK]) } });
    const checkAll = await screen.findByRole("button", { name: "Check all" });
    await waitFor(() => expect(transport.calls).toContain("secretProviders"));
    expect(transport.calls).not.toContain("checkSecrets");

    await user.click(checkAll);
    const row = await screen.findByRole("article", { name: "GITHUB_PAT" });
    expect(within(row).getByText(t("settings.secrets.status.missing"))).toBeInTheDocument();
    expect(transport.invocations.filter((call) => call.command === "checkSecrets").map((call) => call.args)).toEqual([
      [[]],
    ]);
  });

  it("sets the service account token through a one-way input", async () => {
    const { user, transport } = renderSection();
    await user.click(await screen.findByRole("button", { name: t("settings.secrets.serviceAccount.setAction") }));
    const dialog = await screen.findByRole("dialog", { name: t("settings.secrets.serviceAccount.label") });
    const input = within(dialog).getByLabelText(t("settings.secrets.serviceAccount.input"));
    expect(input).toHaveAttribute("type", "password");
    await user.type(input, "ops_token");
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.save") }));
    await waitFor(() =>
      expect(transport.invocations.find((call) => call.command === "setOpServiceAccount")?.args).toEqual([
        "ops_token",
      ]),
    );
    // Clear is offered only once a token is stored.
    expect(screen.getByRole("button", { name: t("settings.secrets.serviceAccount.clearAction") })).toBeDisabled();
  });

  it("maps the picked names of a 1Password Environment", async () => {
    const { user, transport } = renderSection({
      commands: {
        listOpEnvironment: async () => ok({ names: ["GITHUB_PAT", "SLACK_TOKEN"] }),
        mapOpEnvironment: async (_id, names) =>
          ok({
            mapped: names.filter((name) => name !== "GITHUB_PAT"),
            kept: ["GITHUB_PAT"],
            replaced: null,
            change: { commit: null, apply: null },
          }),
      },
    });
    await user.click(await screen.findByRole("button", { name: "Map a 1Password Environment…" }));
    const dialog = await screen.findByRole("dialog", { name: t("settings.secrets.map.title") });
    await user.type(within(dialog).getByRole("textbox", { name: t("settings.secrets.map.id") }), "env-1");
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.map.load") }));
    const slack = await within(dialog).findByRole("checkbox", { name: "SLACK_TOKEN" });
    expect(slack).toBeChecked();
    await user.click(within(dialog).getByRole("checkbox", { name: "GITHUB_PAT" }));
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.map.submit") }));
    await waitFor(() =>
      expect(transport.invocations.find((call) => call.command === "mapOpEnvironment")?.args).toEqual([
        "env-1",
        ["SLACK_TOKEN"],
        null,
      ]),
    );
    expect(
      await screen.findByText(t("settings.secrets.map.kept", { aliases: "GITHUB_PAT" })),
    ).toBeInTheDocument();
  });

  it("takes typed names when the CLI cannot list them", async () => {
    const { user, transport } = renderSection({
      commands: { listOpEnvironment: async () => ok({ names: null }) },
    });
    await user.click(await screen.findByRole("button", { name: "Map a 1Password Environment…" }));
    const dialog = await screen.findByRole("dialog", { name: t("settings.secrets.map.title") });
    await user.type(within(dialog).getByRole("textbox", { name: t("settings.secrets.map.id") }), "env-2");
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.map.load") }));
    const names = await within(dialog).findByRole("textbox", { name: t("settings.secrets.map.typeNames") });
    await user.type(names, "A_KEY, B_KEY{enter}C_KEY");
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.map.submit") }));
    await waitFor(() =>
      expect(transport.invocations.find((call) => call.command === "mapOpEnvironment")?.args).toEqual([
        "env-2",
        ["A_KEY", "B_KEY", "C_KEY"],
        null,
      ]),
    );
  });
});

describe("SecretsSection: Windows user variables (#58)", () => {
  const VALUE = "typed-secret-value-0815";
  const WINDOWS: SecretsOverview = {
    ...OVERVIEW,
    userEnvSupported: true,
    aliases: [
      OVERVIEW.aliases[0],
      {
        alias: "SLACK_TOKEN",
        reference: "env:SLACK_TOKEN",
        source: "machine",
        storeReference: "op://Dev/Slack/token",
        description: null,
        envName: "SLACK_TOKEN",
        servers: ["slack", "notify"],
        userVariable: "SLACK_TOKEN",
      },
      {
        alias: "OPENAI_KEY",
        reference: "op://Dev/OpenAI/key",
        source: "store",
        storeReference: null,
        description: null,
        envName: "OPENAI_API_KEY",
        servers: [],
        userVariable: null,
      },
    ],
  };

  function renderWindows(commands: MockTransportOptions["commands"] = {}) {
    return renderWithProviders(<SecretsSection />, {
      commands: { secretsOverview: async () => ok(WINDOWS), ...commands },
    });
  }

  function userVariableCalls(transport: { invocations: { command: string; args: unknown[] }[] }) {
    return transport.invocations.filter((call) => call.command === "setSecretUserVariable").map((call) => call.args);
  }

  it("offers no row actions where the machine has no user variables", async () => {
    renderSection();
    const table = await screen.findByRole("table", { name: t("settings.secrets.aliases.label") });
    expect(within(table).queryByRole("button", { name: /user variable/ })).toBeNull();
    expect(within(table).queryByRole("columnheader", { name: t("settings.secrets.aliases.column.actions") })).toBeNull();
  });

  it("marks rows set as user variables and offers the matching action", async () => {
    renderWindows();
    const table = await screen.findByRole("table", { name: t("settings.secrets.aliases.label") });
    const slack = within(table).getByRole("row", { name: /SLACK_TOKEN/ });
    expect(within(slack).getByText(t("settings.secrets.userVar.badge"))).toHaveAttribute(
      "title",
      t("settings.secrets.userVar.badgeTitle", { name: "SLACK_TOKEN" }),
    );
    expect(within(slack).getByRole("button", { name: t("settings.secrets.userVar.removeAria", { alias: "SLACK_TOKEN" }) })).toBeInTheDocument();
    const github = within(table).getByRole("row", { name: /GITHUB_PAT/ });
    expect(within(github).queryByText(t("settings.secrets.userVar.badge"))).toBeNull();
    expect(within(github).getByRole("button", { name: t("settings.secrets.userVar.setAria", { alias: "GITHUB_PAT" }) })).toBeInTheDocument();
  });

  it("sets a keyring alias from its keyring entry by default, with the limits shown", async () => {
    const { user, transport } = renderWindows();
    await user.click(await screen.findByRole("button", { name: t("settings.secrets.userVar.setAria", { alias: "GITHUB_PAT" }) }));
    const dialog = await screen.findByRole("dialog", { name: t("settings.secrets.userVar.dialogTitle", { alias: "GITHUB_PAT" }) });
    expect(within(dialog).getByText(t("settings.secrets.userVar.limits"))).toBeInTheDocument();
    expect(within(dialog).getByRole("checkbox", { name: t("settings.secrets.userVar.useKeyring") })).toBeChecked();
    expect(within(dialog).queryByLabelText(t("settings.secrets.userVar.value"))).toBeNull();
    const name = within(dialog).getByLabelText(t("settings.secrets.userVar.name"));
    expect(name).toHaveValue("GITHUB_PAT");
    await user.clear(name);
    await user.type(name, "GITHUB_TOKEN");
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.userVar.submit") }));
    await waitFor(() => expect(userVariableCalls(transport)).toEqual([["GITHUB_PAT", "GITHUB_TOKEN", null, true, false]]));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("sends a typed value once through a masked field, and asks before replacing a foreign variable", async () => {
    let calls = 0;
    const { user, transport } = renderWindows({
      setSecretUserVariable: async (alias, name) => {
        calls += 1;
        return calls === 1
          ? mockIpcError({ code: "confirmation_required", message: "OPENAI_API_KEY already exists" })
          : ok({ name: name ?? alias, replaced: true, broadcastFailed: false, change: MOCK_CHANGE });
      },
    });
    await user.click(await screen.findByRole("button", { name: t("settings.secrets.userVar.setAria", { alias: "OPENAI_KEY" }) }));
    const dialog = await screen.findByRole("dialog", { name: t("settings.secrets.userVar.dialogTitle", { alias: "OPENAI_KEY" }) });
    // Not a keyring alias: no keyring choice, the value is typed.
    expect(within(dialog).queryByRole("checkbox", { name: t("settings.secrets.userVar.useKeyring") })).toBeNull();
    expect(within(dialog).getByLabelText(t("settings.secrets.userVar.name"))).toHaveValue("OPENAI_API_KEY");
    const value = within(dialog).getByLabelText(t("settings.secrets.userVar.value"));
    expect(value).toHaveAttribute("type", "password");
    await user.type(value, VALUE);
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.userVar.submit") }));

    const confirm = await screen.findByRole("alertdialog", { name: t("settings.secrets.userVar.replaceTitle", { name: "OPENAI_API_KEY" }) });
    // The field was cleared before the value was sent; it is nowhere on the page.
    expect(value).toHaveValue("");
    expect(document.body.textContent).not.toContain(VALUE);
    await user.click(within(confirm).getByRole("button", { name: t("settings.secrets.userVar.replace") }));
    await waitFor(() =>
      expect(userVariableCalls(transport)).toEqual([
        ["OPENAI_KEY", "OPENAI_API_KEY", VALUE, false, false],
        ["OPENAI_KEY", "OPENAI_API_KEY", VALUE, false, true],
      ]),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(document.body.textContent).not.toContain(VALUE);
  });

  it("warns how many servers need the variable and can move it back to the keyring", async () => {
    const { user, transport } = renderWindows();
    await user.click(await screen.findByRole("button", { name: t("settings.secrets.userVar.removeAria", { alias: "SLACK_TOKEN" }) }));
    const dialog = await screen.findByRole("alertdialog", { name: t("settings.secrets.userVar.removeTitle", { name: "SLACK_TOKEN" }) });
    const warning = t("settings.secrets.userVar.removeServers", { count: 2, alias: "SLACK_TOKEN", name: "SLACK_TOKEN" });
    expect(within(dialog).getByText(warning)).toBeInTheDocument();
    await user.click(within(dialog).getByRole("checkbox", { name: t("settings.secrets.userVar.toKeyring") }));
    // Moving back to the keyring keeps the servers working.
    expect(within(dialog).queryByText(warning)).toBeNull();
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.userVar.removeAction") }));
    await waitFor(() =>
      expect(transport.invocations.filter((call) => call.command === "removeSecretUserVariable").map((call) => call.args)).toEqual([
        ["SLACK_TOKEN", true, false],
      ]),
    );
  });

  it("asks before deleting a variable that changed since it was set", async () => {
    let calls = 0;
    const { user, transport } = renderWindows({
      removeSecretUserVariable: async (alias, toKeyring) => {
        calls += 1;
        return calls === 1
          ? mockIpcError({ code: "confirmation_required", message: "SLACK_TOKEN changed" })
          : ok({ name: alias, deleted: true, movedToKeyring: toKeyring, servers: [], broadcastFailed: false, change: null });
      },
    });
    await user.click(await screen.findByRole("button", { name: t("settings.secrets.userVar.removeAria", { alias: "SLACK_TOKEN" }) }));
    const dialog = await screen.findByRole("alertdialog", { name: t("settings.secrets.userVar.removeTitle", { name: "SLACK_TOKEN" }) });
    await user.click(within(dialog).getByRole("button", { name: t("settings.secrets.userVar.removeAction") }));
    const force = await screen.findByRole("alertdialog", { name: t("settings.secrets.userVar.forceTitle", { name: "SLACK_TOKEN" }) });
    await user.click(within(force).getByRole("button", { name: t("settings.secrets.userVar.forceAction") }));
    await waitFor(() =>
      expect(transport.invocations.filter((call) => call.command === "removeSecretUserVariable").map((call) => call.args)).toEqual([
        ["SLACK_TOKEN", false, false],
        ["SLACK_TOKEN", false, true],
      ]),
    );
  });
});
