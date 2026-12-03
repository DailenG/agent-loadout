import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App, createQueryClient } from "@/app/App";
import { t } from "@/i18n/en";
import { createMockTransport, ok } from "@/test/mockTransport";

// M56: a data folder written by a newer Surjection blocks the whole window.
describe("a data folder written by a newer Surjection", () => {
  it("shows only the blocking screen, with the versions and the file", async () => {
    const transport = createMockTransport({
      appInfo: { version: "1.0.0", platform: "windows" },
      commands: {
        dataFolderCheck: async () => ok({ file: "store/servers/github.toml", found: 2, supported: 1 }),
      },
    });
    render(<App transport={transport} queryClient={createQueryClient()} />);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(t("app.newerData.title"));
    expect(alert).toHaveTextContent(
      "This data folder was written by a newer Surjection (schema 2; this version reads up to 1). Update Surjection.",
    );
    expect(alert).toHaveTextContent("store/servers/github.toml");
    expect(screen.queryByRole("navigation", { name: t("app.nav.primary") })).not.toBeInTheDocument();
    // The window can still be closed (custom controls on Windows).
    expect(await screen.findByRole("button", { name: t("app.window.close") })).toBeInTheDocument();
  });

  it("leaves the shell alone when the folder can be used", async () => {
    const transport = createMockTransport();
    render(<App transport={transport} queryClient={createQueryClient()} />);

    expect(await screen.findByRole("navigation", { name: t("app.nav.primary") })).toBeInTheDocument();
    expect(screen.queryByText(t("app.newerData.title"))).not.toBeInTheDocument();
  });

  it("renders nothing and calls nothing else until the check settles", async () => {
    let settle: (() => void) | undefined;
    const transport = createMockTransport({
      commands: {
        dataFolderCheck: () =>
          new Promise((resolve) => {
            settle = () => resolve(ok(null));
          }),
      },
    });
    const { container } = render(<App transport={transport} queryClient={createQueryClient()} />);

    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole("navigation", { name: t("app.nav.primary") })).not.toBeInTheDocument();
    // Only the providers' own layers (tooltip, notifications) are there: no shell, no blocking screen.
    expect(container.querySelector(".app-shell, .app-blocked")).toBeNull();
    expect(transport.calls.filter((name) => name !== "dataFolderCheck")).toEqual([]);

    settle?.();
    expect(await screen.findByRole("navigation", { name: t("app.nav.primary") })).toBeInTheDocument();
  });
});
