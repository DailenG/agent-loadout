import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { CopyDiagnosticReportItem, DiagnosticsSection } from "@/app/components/DiagnosticReport";
import { errorMessage, t } from "@/i18n/en";
import { MOCK_DIAGNOSTIC_REPORT, mockIpcError, ok } from "@/test/mockTransport";
import { renderWithProviders } from "@/test/renderWithProviders";

describe("Copy diagnostic report", () => {
  it("says what the report holds and that nothing is sent, then has the backend copy it", async () => {
    const { transport, user } = renderWithProviders(<DiagnosticsSection />);
    expect(screen.getByText(t("diagnostics.title"))).toBeInTheDocument();
    expect(screen.getByText(t("diagnostics.copy.description"))).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: t("diagnostics.copy.action") }));

    expect(await screen.findByText(t("diagnostics.copied"))).toBeInTheDocument();
    expect(transport.calls).toContain("copyDiagnosticReport");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows the report to copy by hand when the clipboard refused it", async () => {
    const { user } = renderWithProviders(<CopyDiagnosticReportItem />, {
      commands: { copyDiagnosticReport: async () => ok({ copied: false, report: MOCK_DIAGNOSTIC_REPORT }) },
    });

    await user.click(screen.getByRole("button", { name: t("diagnostics.copy.action") }));

    const dialog = await screen.findByRole("dialog", { name: t("diagnostics.dialog.title") });
    expect(dialog).toHaveTextContent(t("diagnostics.dialog.description"));
    const box = screen.getByRole("textbox", { name: t("diagnostics.dialog.title") });
    expect(box).toHaveValue(MOCK_DIAGNOSTIC_REPORT);
    expect(box).toHaveAttribute("readonly");
    expect(screen.queryByText(t("diagnostics.copied"))).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: t("diagnostics.dialog.close") }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("reports a failed report", async () => {
    const { user } = renderWithProviders(<CopyDiagnosticReportItem />, {
      commands: { copyDiagnosticReport: async () => mockIpcError({ code: "io_error", message: "disk" }) },
    });

    await user.click(screen.getByRole("button", { name: t("diagnostics.copy.action") }));

    expect(await screen.findByText(errorMessage("io_error"))).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
