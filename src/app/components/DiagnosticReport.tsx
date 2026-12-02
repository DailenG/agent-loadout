// Copy diagnostic report (M55, SPEC 4.5): the backend builds a redacted report
// (versions, file sizes, counts, client detection, recent log lines) and puts
// it on the clipboard itself (a web view may refuse `navigator.clipboard`
// once the answer arrives). When that fails, the report is shown in a
// read-only box to copy by hand. Nothing is sent anywhere.

import { useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { Modal } from "@/app/components/Modal";
import { SettingsGroup, SettingsItem } from "@/app/components/SettingsGroup";
import { useNotifications } from "@/app/components/notifications";
import { errorMessage, t } from "@/i18n/en";
import { IpcFailure, unwrap, useTransport } from "@/ipc/transport";

export function CopyDiagnosticReportItem() {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const [shown, setShown] = useState<string | null>(null);
  const copy = useMutation({
    mutationFn: async () => unwrap(await commands.copyDiagnosticReport()),
    onSuccess: (result) => {
      if (result.copied) {
        notify({ tone: "success", message: t("diagnostics.copied") });
      } else {
        setShown(result.report);
      }
    },
    onError: (error) =>
      notify({
        tone: "error",
        message: error instanceof IpcFailure ? errorMessage(error.code) : t("app.error.unknown"),
      }),
  });

  return (
    <SettingsItem label={t("diagnostics.copy.label")} description={t("diagnostics.copy.description")}>
      <button
        className="secondary-button secondary-button--compact"
        type="button"
        disabled={copy.isPending}
        onClick={() => copy.mutate()}
      >
        {copy.isPending ? t("diagnostics.copy.copying") : t("diagnostics.copy.action")}
      </button>
      {shown !== null ? <ReportDialog report={shown} onClose={() => setShown(null)} /> : null}
    </SettingsItem>
  );
}

function ReportDialog(props: { report: string; onClose: () => void }) {
  return (
    <Modal
      className="dialog-card dialog-card--wide"
      backdropClassName="dialog-backdrop"
      element="section"
      labelledBy="diagnostic-report-title"
      describedBy="diagnostic-report-description"
      onClose={props.onClose}
    >
      <div className="dialog-card__header">
        <div>
          <h3 id="diagnostic-report-title">{t("diagnostics.dialog.title")}</h3>
          <p id="diagnostic-report-description">{t("diagnostics.dialog.description")}</p>
        </div>
      </div>
      <div className="dialog-card__body">
        <textarea
          className="mcp-json-editor"
          aria-label={t("diagnostics.dialog.title")}
          readOnly
          rows={16}
          value={props.report}
          onFocus={(event) => event.currentTarget.select()}
          data-autofocus
        />
      </div>
      <div className="dialog-card__footer">
        <span />
        <button className="secondary-button secondary-button--compact" type="button" onClick={props.onClose}>
          {t("diagnostics.dialog.close")}
        </button>
      </div>
    </Modal>
  );
}

/** Settings > Diagnostics, after Updates. */
export function DiagnosticsSection() {
  return (
    <SettingsGroup title={t("diagnostics.title")}>
      <CopyDiagnosticReportItem />
    </SettingsGroup>
  );
}
