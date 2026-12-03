// Sign-in in a remote server's details (#47, 1.2.0).

import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { t } from "@/i18n/en";
import type { ClientSignIn } from "@/ipc/bindings";
import { ok } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";
import { useInvalidateStore } from "@/app/apply/changeNotice";
import { SignInSection } from "./SignInSection";

function Refetch() {
  const invalidate = useInvalidateStore();
  return (
    <button type="button" onClick={() => void invalidate()}>
      refetch
    </button>
  );
}

const STEPS: ClientSignIn[] = [
  {
    client: "codex",
    clientName: "Codex",
    kind: "command",
    command: "codex mcp login weather",
    steps: "Run the login command; Codex opens the sign-in in your browser.",
    docsUrl: "https://developers.openai.com/codex/mcp",
    verified: true,
  },
  {
    client: "claude-code",
    clientName: "Claude Code",
    kind: "in_client",
    command: null,
    steps: "In Claude Code, run /mcp and pick weather to sign in.",
    docsUrl: null,
    verified: false,
  },
];

function renderSection(runClientSignIn = vi.fn(async () => ok({ started: true, detail: "" }))) {
  const view = renderWithProviders(<SignInSection serverId="weather" name="Weather" />, {
    commands: { clientSignIn: async () => ok(STEPS), runClientSignIn },
  });
  return { runClientSignIn, ...view };
}

describe("SignInSection", () => {
  it("lists each client's steps; only a client with a login command gets a button", async () => {
    renderSection();
    expect(await screen.findByText(STEPS[0].steps)).toBeInTheDocument();
    expect(screen.getByText(STEPS[1].steps)).toBeInTheDocument();
    expect(screen.getByText(t("mcp.signIn.unverified"))).toBeInTheDocument();
    expect(screen.getByRole("button", { name: t("mcp.signIn.run", { client: "Codex" }) })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: t("mcp.signIn.run", { client: "Claude Code" }) })).toBeNull();
  });

  it("says what runs and runs it only after the confirmation", async () => {
    const { user, runClientSignIn } = renderSection();
    await user.click(await screen.findByRole("button", { name: t("mcp.signIn.run", { client: "Codex" }) }));
    const ask = await screen.findByRole("alertdialog", { name: t("mcp.signIn.confirm.title", { client: "Codex" }) });
    expect(within(ask).getByText("codex mcp login weather")).toBeInTheDocument();
    expect(within(ask).getByText(t("mcp.signIn.confirm.noSecrets"))).toBeInTheDocument();
    await user.click(within(ask).getByRole("button", { name: t("mcp.dialog.cancel") }));
    expect(runClientSignIn).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: t("mcp.signIn.run", { client: "Codex" }) }));
    await user.click(await screen.findByRole("button", { name: t("mcp.signIn.confirm.run") }));
    await waitFor(() => expect(runClientSignIn).toHaveBeenCalledWith("weather", "codex"));
    expect(await screen.findByText(t("mcp.signIn.started", { client: "Codex" }))).toBeInTheDocument();
  });

  it("reports a sign-in that did not start", async () => {
    const { user } = renderSection(vi.fn(async () => ok({ started: false, detail: "codex is not on PATH" })));
    await user.click(await screen.findByRole("button", { name: t("mcp.signIn.run", { client: "Codex" }) }));
    await user.click(await screen.findByRole("button", { name: t("mcp.signIn.confirm.run") }));
    expect(
      await screen.findByText(t("mcp.signIn.notStarted", { client: "Codex", detail: "codex is not on PATH" })),
    ).toBeInTheDocument();
  });

  it("follows the server's clients: a store change refetches the steps", async () => {
    const clientSignIn = vi.fn(async () => ok(STEPS.slice(0, 1)));
    const { user } = renderWithProviders(
      <>
        <SignInSection serverId="weather" name="Weather" />
        <Refetch />
      </>,
      { commands: { clientSignIn } },
    );
    expect(await screen.findByText(STEPS[0].steps)).toBeInTheDocument();
    clientSignIn.mockImplementation(async () => ok(STEPS));
    await user.click(screen.getByRole("button", { name: "refetch" }));
    expect(await screen.findByText(STEPS[1].steps)).toBeInTheDocument();
  });
});
