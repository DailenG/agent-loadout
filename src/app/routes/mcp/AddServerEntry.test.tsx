import { screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { t } from "@/i18n/en";
import { renderWithProviders } from "@/test/renderWithProviders";
import { AddServerDialog } from "./AddServerDialog";
import { AddServerField, AddServerMenu } from "./AddServerEntry";

function MenuWithDialog() {
  const [open, setOpen] = useState(false);
  const show = () => setOpen(true);
  return (
    <>
      <AddServerMenu onAdd={show} onLocalCommand={show} onSource={show} onBrowse={show} onImport={show} />
      {open ? <AddServerDialog clients={[]} takenIds={[]} onHandOff={() => {}} onClose={() => setOpen(false)} /> : null}
    </>
  );
}

describe("AddServerMenu", () => {
  it("returns focus to the Add button after Cancel when the dialog was opened from the menu", async () => {
    const { user } = renderWithProviders(<MenuWithDialog />);
    const toggle = screen.getByRole("button", { name: t("mcp.addMenu.aria") });
    await user.click(toggle);
    await user.click(screen.getByRole("menuitem", { name: t("mcp.addMenu.paste") }));
    const dialog = await screen.findByRole("dialog", { name: t("mcp.add.title") });
    await user.click(within(dialog).getByRole("button", { name: t("mcp.dialog.cancel") }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(toggle).toHaveFocus();
  });
});

describe("AddServerField", () => {
  it("clears the field on Continue: a pasted secret does not stay on screen", async () => {
    const onContinue = vi.fn();
    const { user } = renderWithProviders(<AddServerField onContinue={onContinue} />);
    const field = screen.getByLabelText(t("mcp.add.input.label"));
    const snippet = '{"mcpServers":{"n8n":{"url":"https://n8n.test/mcp","headers":{"Authorization":"Bearer abc"}}}}';
    await user.click(field);
    await user.paste(snippet);
    await user.click(screen.getByRole("button", { name: t("mcp.add.continue") }));
    expect(onContinue).toHaveBeenCalledWith(snippet);
    expect(field).toHaveValue("");
  });
});
