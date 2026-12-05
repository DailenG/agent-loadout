// Review and result of an MCP import (#3): what will be imported, enabled for
// which clients and where each secret goes; then the one `apply_import` and
// what it did (`useImportResult`, shared with the first-run welcome).

import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { useChangeNotice, useInvalidateImports } from "@/app/apply/changeNotice";
import { Modal } from "@/app/components/Modal";
import { errorMessage, t } from "@/i18n/en";
import type { ImportApplied } from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport } from "@/ipc/transport";
import { useImportResult } from "./ImportResult";
import { enabledClients, IMPORT_SCAN_KEY, type ImportNames, type ImportPlan, type SecretAnswer } from "./model";

function failureText(error: unknown): string {
  return error instanceof IpcFailure ? errorMessage(error.code) : t("app.error.unknown");
}

function answerText(answer: SecretAnswer): string {
  switch (answer.choice) {
    case "keyring":
      return t("import.destination.keyring");
    case "onepassword":
      return t("import.destination.onepasswordRef", { reference: answer.text.trim() });
    case "env":
      return t(answer.userVariable ? "import.destination.envUserVariable" : "import.destination.envName", {
        name: answer.text.trim(),
      });
    case "skip":
      return t("import.secret.skip");
  }
}

export type ImportReviewDialogProps = {
  plan: ImportPlan;
  names: ImportNames;
  onClose: () => void;
  /** The import committed: the section clears its choices. */
  onImported: () => void;
  onOpenPending: () => void;
};

export function ImportReviewDialog({ plan, names, onClose, onImported, onOpenPending }: ImportReviewDialogProps) {
  const { commands } = useTransport();
  const queryClient = useQueryClient();
  const invalidateImports = useInvalidateImports();
  const changeNotice = useChangeNotice();
  const titleId = useId();
  const descriptionId = useId();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ImportApplied | null>(null);
  // The plan as reviewed: the section's choices clear once it is imported.
  const [reviewed] = useState(plan);
  const view = useImportResult(result, reviewed, names, descriptionId);
  const resultHeadingRef = useRef<HTMLHeadingElement | null>(null);

  // The Import button is gone with the review: focus moves to the result's title, never the page.
  useEffect(() => {
    if (result) {
      resultHeadingRef.current?.focus();
    }
  }, [result]);

  async function runImport() {
    setBusy(true);
    setError(null);
    try {
      const applied = unwrap(await commands.applyImport(reviewed.request));
      setResult(applied);
      onImported();
      void invalidateImports();
      changeNotice(applied.change, t("import.result.toast", { count: applied.imported.length + applied.definitionOnly.length }));
    } catch (failure) {
      // Nothing was committed: the choices stay for another try.
      setError(failureText(failure));
    } finally {
      setBusy(false);
      await queryClient.invalidateQueries({ queryKey: IMPORT_SCAN_KEY });
    }
  }

  let body: JSX.Element;
  let actions: JSX.Element;
  if (!result) {
    body = (
      <>
        <p id={descriptionId} className="migrate-note">
          {t("import.review.intro", { count: reviewed.picks.length })}
        </p>
        <ul className="migrate-items" aria-label={t("import.review.listAria")}>
          {reviewed.picks.map((pick) => {
            const clients = enabledClients(pick.variant).map(names.client);
            return (
              <li key={`${pick.candidate.name}-${pick.variant.key}`} className="migrate-item">
                <div className="migrate-item__head">
                  <strong>{pick.id}</strong>
                  {pick.id !== pick.candidate.name ? (
                    <span className="status-badge tone-neutral">{t("import.review.from", { name: pick.candidate.name })}</span>
                  ) : null}
                </div>
                <p className="migrate-item__detail">
                  {clients.length > 0
                    ? t("import.review.enables", { clients: clients.join(", ") })
                    : t("import.review.definitionOnly")}
                </p>
                {pick.secrets.length > 0 ? (
                  <ul className="migrate-item__offers">
                    {pick.secrets.map((secret) => (
                      <li key={secret.field}>
                        {t("import.review.secret", { field: secret.field, destination: answerText(secret.answer) })}
                      </li>
                    ))}
                  </ul>
                ) : null}
              </li>
            );
          })}
        </ul>
        {reviewed.skippedForSecrets.length > 0 ? (
          <p className="migrate-note">{t("import.review.skippedSecrets", { names: reviewed.skippedForSecrets.join(", ") })}</p>
        ) : null}
        <p className="migrate-note">{t("import.review.oneCommit")}</p>
        {error ? (
          <p className="migrate-note" role="alert">
            {t("import.review.failed", { error })}
          </p>
        ) : null}
      </>
    );
    actions = (
      <>
        <button className="secondary-button" type="button" disabled={busy} onClick={onClose}>
          {t("import.review.cancel")}
        </button>
        <button className="primary-button" type="button" disabled={busy} onClick={() => void runImport()}>
          {busy ? t("import.review.importing") : t("import.review.confirm", { count: reviewed.picks.length })}
        </button>
      </>
    );
  } else {
    body = view.body ?? <></>;
    actions = (
      <>
        <button className="secondary-button" type="button" onClick={onClose}>
          {t("import.result.close")}
        </button>
        {view.needsPending ? (
          <button
            className="primary-button"
            type="button"
            onClick={() => {
              onClose();
              onOpenPending();
            }}
          >
            {t("import.result.openPending")}
          </button>
        ) : null}
      </>
    );
  }

  return (
    <>
      <Modal
        className="tool-manage-dialog project-dialog settings-dialog settings-dialog--wide import-review"
        labelledBy={titleId}
        describedBy={descriptionId}
        dismissible={!busy}
        initialFocus="dialog"
        onClose={onClose}
      >
        <div className="tool-manage-dialog__header">
          <div className="tool-manage-dialog__title">
            <h3 id={titleId} ref={resultHeadingRef} tabIndex={-1}>
              {result ? t("import.result.title") : t("import.review.title")}
            </h3>
          </div>
          <button
            className="tool-manage-dialog__close"
            type="button"
            disabled={busy}
            onClick={onClose}
            aria-label={t("import.result.close")}
          >
            ×
          </button>
        </div>
        <div className="project-dialog__body settings-dialog__body">
          {/* Mounted with the dialog, so the result is announced when it arrives. */}
          <p className="sr-only" role="status" aria-live="polite">
            {view.announcement}
          </p>
          {body}
        </div>
        <div className="tool-manage-dialog__actions">{actions}</div>
      </Modal>
      {view.dialogs}
    </>
  );
}
