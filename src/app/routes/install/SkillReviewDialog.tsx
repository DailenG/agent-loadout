// The install review (M40, M42, M49, M51): what a git repository or a picked
// folder would install, before anything reaches the store. It shows the
// source and its trust state, the files, the built-in scan's findings and,
// when the user turned it on, SkillSpector's. Install asks the trust question
// when the source needs it (M39), and a dangerous verdict of either scan is
// installed only through "Install anyway" (M40, M47). With SkillSpector on
// and ready, Install is a split button (1.3.0): wait for both scans, or
// install now and let SkillSpector check the installed skill in the
// background. The choice is remembered on this computer.

import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState, type ReactNode } from "react";
import {
  ExternalScanSection,
  gateDescription,
  isExternalDangerous,
  scannerStatusKey,
  useReviewScan,
} from "@/app/components/ExternalScan";
import { PlaceholderPath } from "@/app/components/PlaceholderPath";
import { DangerousGate, isDangerous, ScanFindings } from "@/app/components/ScanFindings";
import { TrustSummary } from "@/app/components/TrustDialog";
import { SettingsDialog } from "@/app/routes/settings/SettingsDialog";
import { errorMessage, t } from "@/i18n/en";
import type { ExternalScanMode, ExternalScannerStatus, SkillInstallReview } from "@/ipc/bindings";
import { useTransport } from "@/ipc/transport";
import { formatSize } from "../skills/labels";
import { InstallChoiceButton } from "./InstallChoiceButton";

export type SkillReviewDialogProps = {
  review: SkillInstallReview;
  /** Where the review came from, above the source facts (a catalog entry, M45). */
  origin?: ReactNode;
  isInstalling: boolean;
  /** `allowDangerous` is true only through "Install anyway"; `external` says whether to wait for SkillSpector. */
  onInstall: (allowDangerous: boolean, external: ExternalScanMode) => void;
  onClose: () => void;
};

export function SkillReviewDialog({ review, origin = null, isInstalling, onInstall, onClose }: SkillReviewDialogProps) {
  const { commands } = useTransport();
  const queryClient = useQueryClient();
  // SkillSpector runs on this computer, so every review is scanned as soon as it opens, local folders too;
  // a result cached for exactly this content answers first.
  const external = useReviewScan(
    (runId, rescan) => commands.externalScanReview(review.token, runId, rescan),
    () => commands.cachedExternalScanReview(review.token),
  );
  const shown = external.shown;
  const [acknowledged, setAcknowledged] = useState(false);
  // The acknowledgement covers the scans shown: a new external result asks again.
  useEffect(() => setAcknowledged(false), [shown]);
  // The choice made in this review, until the status carries it.
  const [picked, setPicked] = useState<ExternalScanMode | null>(null);
  const choice = picked ?? external.installChoice;
  const split = external.phase === "on";
  const background = split && choice === "background";
  const builtinDangerous = isDangerous(review.scan);
  const externalDangerous = isExternalDangerous(shown);
  const dangerous = builtinDangerous || externalDangerous;
  const actionLabel = dangerous
    ? t("install.review.installAnyway")
    : split
      ? t(background ? "install.review.mode.backgroundShort" : "install.review.mode.wait")
      : t("install.review.install");
  const actionNote = external.needsScan && !background
    ? t("external.live.needsScan", { action: actionLabel })
    : dangerous
      ? t("external.live.confirm", { action: actionLabel })
      : t("external.live.available", { action: actionLabel });
  const blocked = review.trust?.state.kind === "blocked" || review.movedTrust?.state.kind === "blocked";
  // Install now goes ahead while SkillSpector still runs or failed; Install after both scans waits for it.
  const waiting = background ? external.scan.looking : external.busy || external.needsScan;
  // Install now first stops the review's own scan: the backend holds the review while it runs.
  const [stopping, setStopping] = useState(false);
  const busyInstalling = isInstalling || stopping;
  const installDisabled = busyInstalling || blocked || waiting || (dangerous && !acknowledged);
  const source = review.source;
  const commit = source.commit?.slice(0, 7) ?? null;

  function changeChoice(next: ExternalScanMode) {
    setPicked(next);
    // Remembered on this computer only (never the synced store); the install remembers it too.
    void commands.setScannerInstallChoice(next).then((answer) => {
      if (answer.status === "ok") {
        queryClient.setQueryData<ExternalScannerStatus>(scannerStatusKey, (status) =>
          status ? { ...status, installChoice: next } : status,
        );
      }
    });
  }

  // Without the split button the remembered choice stays as it is.
  async function install() {
    const mode = split ? choice : external.installChoice;
    // Decided now: the canceled run's "not scanned" result must not change what was confirmed.
    const allowDangerous = dangerous;
    if (background && external.scan.running) {
      setStopping(true);
      try {
        // The background scan checks the installed copy instead (also after a cancel).
        await external.scan.cancelAndWait();
      } finally {
        setStopping(false);
      }
    }
    onInstall(allowDangerous, mode);
  }

  return (
    <SettingsDialog
      wide
      title={t("install.review.title", { name: review.name })}
      subtitle={source.url ?? t("install.review.localSource")}
      closeLabel={t("trust.close")}
      initialFocus="dialog"
      dismissible={!busyInstalling}
      onClose={onClose}
      actions={
        <>
          <button
            className="secondary-button secondary-button--compact"
            type="button"
            disabled={busyInstalling}
            onClick={onClose}
          >
            {t("install.review.cancel")}
          </button>
          {split ? (
            <InstallChoiceButton
              mode={choice}
              onModeChange={changeChoice}
              label={busyInstalling ? t("install.review.installing") : actionLabel}
              danger={dangerous}
              disabled={installDisabled}
              menuDisabled={busyInstalling}
              onInstall={() => void install()}
            />
          ) : (
            <button
              className={
                dangerous
                  ? "secondary-button secondary-button--compact danger-button"
                  : "primary-button primary-button--compact"
              }
              type="button"
              disabled={installDisabled}
              onClick={() => void install()}
            >
              {busyInstalling ? t("install.review.installing") : actionLabel}
            </button>
          )}
        </>
      }
    >
      <div className="source-review">
        {origin}
        <dl className="source-review__facts">
          {source.path ? (
            <div>
              <dt>{t("install.review.path")}</dt>
              <dd><code><PlaceholderPath path={source.path} /></code></dd>
            </div>
          ) : null}
          {source.gitRef ? (
            <div>
              <dt>{t("install.review.ref")}</dt>
              <dd><code>{source.gitRef}</code></dd>
            </div>
          ) : null}
          {commit ? (
            <div>
              <dt>{t("install.review.commit")}</dt>
              <dd><code>{commit}</code></dd>
            </div>
          ) : null}
        </dl>
        {review.trust ? <TrustSummary info={review.trust} /> : null}
        {review.movedTrust ? <TrustSummary info={review.movedTrust} label={t("trust.summary.moved")} /> : null}
        {blocked ? <p className="dialog-error" role="alert">{errorMessage("source_blocked")}</p> : null}
        <ScanFindings scan={review.scan} />
        {external.phase !== "off" ? <ExternalScanSection review={external} actionNote={actionNote} /> : null}
        {dangerous ? (
          <DangerousGate
            acknowledged={acknowledged}
            onChange={setAcknowledged}
            description={gateDescription(builtinDangerous, externalDangerous, "install")}
          />
        ) : null}
        <section className="source-review__files" aria-label={t("install.review.files")}>
          <h4>{t("install.review.filesCount", { count: review.files.length })}</h4>
          <ul>
            {review.files.map((file) => (
              <li key={file.path}>
                <code>{file.path}</code>
                <span>{formatSize(file.bytes)}</span>
              </li>
            ))}
          </ul>
        </section>
      </div>
    </SettingsDialog>
  );
}
