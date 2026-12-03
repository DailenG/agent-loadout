// Settings > Address checks (#47, 1.2.0).

import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { t } from "@/i18n/en";
import type { AddressCheckHost } from "@/ipc/bindings";
import { ok } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";
import { AddressChecksSection } from "./AddressChecksSection";

describe("AddressChecksSection", () => {
  it("lists the answers per host and forgets one", async () => {
    let hosts: AddressCheckHost[] = [
      { host: "mcp.weather.test", allowed: true },
      { host: "n8n.example.test", allowed: false },
    ];
    const clearAddressCheckHost = vi.fn(async (host: string) => {
      hosts = hosts.filter((entry) => entry.host !== host);
      return ok(null);
    });
    const { user } = renderWithProviders(<AddressChecksSection />, {
      commands: { addressCheckHosts: async () => ok(hosts), clearAddressCheckHost },
    });
    const list = await screen.findByRole("list", { name: t("settings.addressChecks.listAria") });
    expect(within(list).getByText("mcp.weather.test")).toBeInTheDocument();
    expect(within(list).getByText(t("settings.addressChecks.allowed"))).toBeInTheDocument();
    expect(within(list).getByText(t("settings.addressChecks.denied"))).toBeInTheDocument();

    await user.click(within(list).getByRole("button", { name: t("settings.addressChecks.forgetAria", { host: "n8n.example.test" }) }));
    expect(clearAddressCheckHost).toHaveBeenCalledWith("n8n.example.test");
    await waitFor(() => expect(within(list).queryByText("n8n.example.test")).toBeNull());
  });

  it("says when nothing was answered yet", async () => {
    renderWithProviders(<AddressChecksSection />);
    expect(await screen.findByText(t("settings.addressChecks.none"))).toBeInTheDocument();
  });
});
