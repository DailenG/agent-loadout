import { screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { renderWithProviders } from "@/test/renderWithProviders";
import { SettingsPage } from "./SettingsPage";

describe("SettingsPage", () => {
  it("keeps Stop managing last and the only section set apart", async () => {
    const { container } = renderWithProviders(
      <SettingsPage theme="system" onThemeChange={vi.fn()} onOpenPending={vi.fn()} onOpenImport={vi.fn()} />,
    );
    const stop = await screen.findByRole("region", { name: "Stop managing" });
    const groups = [...container.querySelectorAll(".settings-group")];
    expect(groups.at(-1)).toBe(stop);
    expect(container.querySelectorAll(".settings-group--danger")).toHaveLength(1);
  });
});
