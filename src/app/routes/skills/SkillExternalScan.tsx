// SkillSpector on a library skill. "Scan with SkillSpector" (M50
// `external_scan_skill`, M51) scans the store copy on this computer on
// request and shows the result; a result cached for the same content shows at
// once with its date and Scan again (1.3.0). The card shows where the
// background queue stands (1.3.0, M62): waiting, scanning with its checks done, the
// verdict, or not scanned with Scan now. Report only: nothing changes.
// Offered only while SkillSpector is on and ready.

import { useQueryClient } from "@tanstack/react-query";
import { storeQueryKeys } from "@/app/apply/changeNotice";
import {
  ExternalScanSection,
  scannedOnText,
  notScannedText,
  scannerPhase,
  scanStepText,
  stateBadges,
  useReviewScan,
  useScannerStatus,
  useScanProgress,
} from "@/app/components/ExternalScan";
import { useNotifications } from "@/app/components/notifications";
import { SettingsDialog } from "@/app/routes/settings/SettingsDialog";
import { t } from "@/i18n/en";
import type { ExternalScanResult, SkillExternalScanStatus, SkillInfo } from "@/ipc/bindings";
import { unwrap, useTransport } from "@/ipc/transport";
import { failureText } from "./labels";

/** The verdict a status carries: its cached result, or the last background run's outcome. */
function shownResult(status: SkillExternalScanStatus): ExternalScanResult | null {
  return status.state === "scanned" || status.state === "not_scanned" ? status.result : null;
}

/** The card summary's SkillSpector badge: waiting, scanning (with the checks done), or the verdict. */
export function SkillScanBadge({ status }: { status: SkillExternalScanStatus }) {
  const progress = useScanProgress(status.state === "scanning" ? status.runId : null);
  if (status.state === "queued") {
    return <span className="status-badge tone-neutral">{t("external.card.queuedBadge")}</span>;
  }
  if (status.state === "scanning") {
    return (
      <span className="skill-card__scan-status">
        <span className="status-badge tone-info">{t("external.card.scanning")}</span>
        {progress ? <span>{t("external.stepCount", { done: Math.min(progress.done, progress.total), total: progress.total })}</span> : null}
      </span>
    );
  }
  const result = shownResult(status);
  if (!result) {
    return null;
  }
  return (
    <>
      {stateBadges(result).map((badge) => (
        <span key={badge.label} className={`status-badge ${badge.tone}`}>
          {t("external.card.badge", { label: badge.label })}
        </span>
      ))}
    </>
  );
}

/** One sentence for the details: where SkillSpector stands for this skill. */
function statusText(status: SkillExternalScanStatus): string {
  const result = shownResult(status);
  switch (status.state) {
    case "queued":
      return t("external.card.queued");
    case "scanning":
      return t("external.card.scanning");
    case "scanned":
      return (result && scannedOnText(result)) ?? t("external.card.scanned");
    case "not_scanned":
      return result?.status === "not_understood"
        ? t("external.notUnderstood", { version: result.version })
        : result?.status === "not_scanned"
          ? notScannedText(result.reason)
          : t("external.card.notScanned");
  }
}

export type SkillExternalScanPanelProps = {
  skill: SkillInfo;
  /** Where the background queue stands; undefined until known. */
  status: SkillExternalScanStatus | undefined;
  /** Opens "Scan with SkillSpector". */
  onOpen: () => void;
};

/** The details' SkillSpector part; nothing while SkillSpector is off or can't run here. */
export function SkillExternalScanPanel({ skill, status, onOpen }: SkillExternalScanPanelProps) {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const scanner = useScannerStatus();
  const progress = useScanProgress(status?.state === "scanning" ? status.runId : null);
  if (scannerPhase(scanner) !== "on" || !skill.hasContent) {
    return null;
  }
  // In the queue or scanning: the run to cancel.
  const activeRun = status?.state === "queued" || status?.state === "scanning" ? status.runId : null;
  const busy = activeRun !== null;
  // One button that turns from Scan now into Cancel scan and back, so the focus stays on it.
  const action = !status
    ? null
    : activeRun !== null
      ? { label: t("external.cancel"), aria: t("external.card.cancelAria", { name: skill.name }), onClick: () => void commands.cancelExternalScan(activeRun) }
      : status.state === "scanned"
        ? { label: t("external.runAgain"), aria: t("external.card.scanAgainAria", { name: skill.name }), onClick: () => queue(true) }
        : { label: t("external.card.scanNow"), aria: t("external.card.scanNowAria", { name: skill.name }), onClick: () => queue(false) };

  function queue(rescan: boolean) {
    // The queue's events move the card along (queued, scanning, the verdict).
    void commands
      .queueExternalScan(skill.id, rescan)
      .then(unwrap)
      .catch((error: unknown) => notify({ tone: "error", message: failureText(error) }));
  }

  return (
    <div className="external-scan__card">
      {status ? (
        <p className="external-scan__detail">
          {statusText(status)}
          {status.state === "scanning" && progress ? ` ${scanStepText(progress)}` : ""}
        </p>
      ) : null}
      <div className="external-scan__running">
        {action ? (
          <button className="secondary-button secondary-button--compact" type="button" aria-label={action.aria} onClick={action.onClick}>
            {action.label}
          </button>
        ) : null}
        {busy ? null : (
          <button
            className="secondary-button secondary-button--compact"
            type="button"
            aria-label={t("external.skill.actionAria", { name: skill.name })}
            onClick={onOpen}
          >
            {t("external.skill.action")}
          </button>
        )}
      </div>
    </div>
  );
}

export type SkillExternalScanDialogProps = {
  skill: SkillInfo;
  /** A result cached for the skill's current content: shown at once, nothing runs until Scan again. */
  cached: ExternalScanResult | null;
  onClose: () => void;
};

/** Runs the scan once when opened (or shows the cached result); closing it while it runs cancels the run. */
export function SkillExternalScanDialog({ skill, cached, onClose }: SkillExternalScanDialogProps) {
  const { commands } = useTransport();
  const queryClient = useQueryClient();
  const external = useReviewScan(
    (runId, rescan) => commands.externalScanSkill(skill.id, runId, rescan),
    cached ? async () => ({ status: "ok", data: cached }) : null,
  );

  function close() {
    // A finished run wrote the cache: the card shows the new result.
    void queryClient.invalidateQueries({ queryKey: storeQueryKeys.externalScans });
    onClose();
  }

  return (
    <SettingsDialog
      wide
      portal
      title={t("external.skill.title", { name: skill.name })}
      closeLabel={t("trust.close")}
      initialFocus="dialog"
      onClose={close}
      actions={
        <button className="secondary-button secondary-button--compact" type="button" onClick={close}>
          {t("external.skill.close")}
        </button>
      }
    >
      <ExternalScanSection review={external} note={t("external.skill.note")} />
    </SettingsDialog>
  );
}

