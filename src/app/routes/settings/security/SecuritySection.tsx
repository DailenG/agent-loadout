// Settings > Security (M51, M52, #30): the optional external scanner, NVIDIA
// SkillSpector. Off by default. The disclosure says what it does, that it
// runs on this computer and exactly what can leave the machine (dependency
// names and versions to OSV.dev; the one-time PyPI download on Prepare; uv
// from GitHub on Set up). The status says whether uvx (the user's uv, or the
// uv Surjection installed in its data folder) or a skillspector on PATH can run
// it. Prepare downloads the pinned uvx form once (uv's lines as progress,
// Cancel). With neither found, Set up downloads the pinned uv into Surjection's
// data folder (a determinate bar) and then prepares with it; Remove deletes
// that folder. The manual setup instructions stay below. The switch stays off
// until it can run here; it can always be turned off.

import { useIsMutating, useMutation, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { scannerStatusKey, useScannerStatus } from "@/app/components/ExternalScan";
import { SettingsGroup, SettingsItem } from "@/app/components/SettingsGroup";
import { useNotifications } from "@/app/components/notifications";
import { errorMessage, t } from "@/i18n/en";
import type { ExternalScannerStatus, ScannerPrepareProgress } from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport, type CommandResult, type TransportEvents } from "@/ipc/transport";
import { SettingsDialog } from "../SettingsDialog";

function failureText(error: unknown): string {
  return error instanceof IpcFailure ? errorMessage(error.code) : t("app.error.unknown");
}

/** The version and interpreter the disclosure names before the status arrives (the core's constants). */
const FALLBACK = { testedVersion: "2.13.7", python: "3.13" };

/** Prepare's last line from uv, and uv's last line of a failed Prepare, kept in the query cache so they survive leaving Settings. */
const prepareLineKey = ["scanner_prepare_line"] as const;
const prepareFailureKey = ["scanner_prepare_failure"] as const;
const prepareMutationKey = ["prepare_scanner"] as const;
/** Set up's last line from uv, its uv download progress, and the message of a failed Set up, cached likewise. */
const setupLineKey = ["scanner_setup_line"] as const;
const setupDownloadKey = ["scanner_setup_download"] as const;
const setupFailureKey = ["scanner_setup_failure"] as const;
const setupMutationKey = ["setup_scanner"] as const;
/** Whether the user canceled the Prepare or Set up in flight (they share the backend's Prepare slot; cached, so a
 * Cancel clicked after leaving Settings and coming back counts). A canceled answer without it comes from a cancel
 * the backend kept from before (it arrived after an earlier run ended), so the run is asked for once more. */
const slotCancelKey = ["scanner_prepare_cancel"] as const;

type DownloadProgress = { received: number; total: number };

function useCached<T>(key: readonly string[]): T | null {
  return (
    useQuery<T | null>({
      queryKey: key,
      queryFn: () => null,
      enabled: false,
      staleTime: Infinity,
    }).data ?? null
  );
}

/** Prepare or Set up with its progress events: listens before the backend starts, so nothing is missed, and stops
 * when it ends either way. */
async function runInSlot(
  queryClient: QueryClient,
  events: TransportEvents,
  call: () => Promise<CommandResult<ExternalScannerStatus>>,
  onProgress: (progress: ScannerPrepareProgress) => void,
): Promise<ExternalScannerStatus> {
  queryClient.setQueryData(slotCancelKey, false);
  const stop = await events.onScannerPrepareProgress(onProgress);
  try {
    // A Cancel clicked before this call still reaches it: the backend keeps it for the next run.
    let result = await call();
    if (result.status === "error" && result.error.code === "canceled" && queryClient.getQueryData<boolean>(slotCancelKey) !== true) {
      result = await call();
    }
    return unwrap(result);
  } finally {
    stop();
  }
}

/** Bytes as megabytes with one decimal. */
function megabytes(bytes: number): string {
  return (bytes / 1_000_000).toFixed(1);
}

function statusBadge(status: ExternalScannerStatus): { tone: string; label: string; description: string } {
  const values = { version: status.version ?? status.testedVersion, python: status.python };
  const privateUv = status.uvSource === "private";
  if (status.availability === "ready") {
    const description =
      status.runtime === "path"
        ? "settings.security.status.path"
        : privateUv
          ? "settings.security.status.private"
          : "settings.security.status.uvx";
    return { tone: "tone-positive", label: t("settings.security.status.ready"), description: t(description, values) };
  }
  if (status.availability === "needs_prepare") {
    return {
      tone: "tone-warning",
      label: t("settings.security.status.needsPrepare"),
      description: t(privateUv ? "settings.security.status.needsPreparePrivate" : "settings.security.status.needsPrepareDetail", values),
    };
  }
  return {
    tone: "tone-neutral",
    label: t("settings.security.status.notAvailable"),
    description: t("settings.security.status.notAvailableDetail"),
  };
}

/** What SkillSpector does and what can leave this computer, before anything is turned on. */
function Disclosure({ version, python }: { version: string; python: string }) {
  const { commands } = useTransport();
  return (
    <div className="settings-form-item settings-form-item--readonly scanner-disclosure">
      <div className="settings-form-item__copy">
        <span className="settings-form-item__title">{t("settings.security.skillspector")}</span>
        <div className="scanner-disclosure__text">
          <p>{t("settings.security.what")}</p>
          <p>{t("settings.security.local")}</p>
          <p>{t("settings.security.download", { version, python })}</p>
          <p>{t("settings.security.setupDownload")}</p>
          <p>{t("settings.security.noAccount")}</p>
          <p className="scanner-disclosure__links">
            {/* Fixed help topics: `open_help` opens only the URLs in its table. */}
            <button className="ghost-button" type="button" onClick={() => void commands.openHelp("skillspector")}>
              {t("settings.security.project", { version })}
            </button>
          </p>
        </div>
      </div>
    </div>
  );
}

/** Neither uv nor SkillSpector found: how to get either yourself, in plain words (below Set up when it's offered). */
function SetupInstructions({ version, python, alternative }: { version: string; python: string; alternative: boolean }) {
  const { commands } = useTransport();
  return (
    <div className="settings-form-item settings-form-item--readonly scanner-disclosure">
      <div className="settings-form-item__copy">
        <span className="settings-form-item__title">
          {t(alternative ? "settings.security.setup.manualTitle" : "settings.security.setup.title")}
        </span>
        <div className="scanner-disclosure__text">
          <p>{t("settings.security.setup.intro")}</p>
          <ul>
            <li>
              {t("settings.security.setup.uv")}{" "}
              <button className="ghost-button" type="button" onClick={() => void commands.openHelp("uv_install")}>
                {t("settings.security.setup.uvLink")}
              </button>
            </li>
            <li>
              {t("settings.security.setup.pipx", { version, python })}{" "}
              <code>{`pipx install skillspector==${version} --python ${python}`}</code>
            </li>
          </ul>
          <p>{t("settings.security.setup.python", { python })}</p>
        </div>
      </div>
    </div>
  );
}

/** Asks before deleting the private uv (or what's left of it). When SkillSpector runs through it, says it stops
 * working, and that scans will read Not scanned when the switch is on. */
function ConfirmRemove(props: {
  version: string | null;
  inUse: boolean;
  enabled: boolean;
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const describedBy = useId();
  return (
    <SettingsDialog
      title={t("settings.security.privateUv.confirmTitle")}
      closeLabel={t("trust.close")}
      role="alertdialog"
      describedBy={describedBy}
      dismissible={!props.busy}
      onClose={props.onCancel}
      actions={
        <>
          <button className="secondary-button secondary-button--compact" type="button" disabled={props.busy} onClick={props.onCancel}>
            {t("settings.security.privateUv.cancel")}
          </button>
          <button
            className="secondary-button secondary-button--compact danger-button"
            type="button"
            data-autofocus
            disabled={props.busy}
            onClick={props.onConfirm}
          >
            {t("settings.security.privateUv.remove")}
          </button>
        </>
      }
    >
      <div id={describedBy}>
        <p>
          {props.version === null
            ? t("settings.security.privateUv.confirmLeftover")
            : t("settings.security.privateUv.confirmDescription", { version: props.version })}
        </p>
        {props.inUse ? <p>{t("settings.security.privateUv.confirmStops")}</p> : null}
        {props.inUse && props.enabled ? <p>{t("settings.security.privateUv.confirmOn")}</p> : null}
      </div>
    </SettingsDialog>
  );
}

export function SecuritySection() {
  const { commands, events } = useTransport();
  const { notify } = useNotifications();
  const queryClient = useQueryClient();
  const status = useScannerStatus();
  // A Prepare or Set up in flight outlives this page (the mutation and its progress live in the app's caches), so
  // coming back shows it with Cancel instead of offering a second one.
  const preparing = useIsMutating({ mutationKey: prepareMutationKey }) > 0;
  const settingUp = useIsMutating({ mutationKey: setupMutationKey }) > 0;
  const line = useCached<string>(prepareLineKey);
  const failure = useCached<string>(prepareFailureKey);
  const setupLine = useCached<string>(setupLineKey);
  const download = useCached<DownloadProgress>(setupDownloadKey);
  const setupFailure = useCached<string>(setupFailureKey);
  const [confirmRemove, setConfirmRemove] = useState(false);
  const store = (next: ExternalScannerStatus) => queryClient.setQueryData(scannerStatusKey, next);
  // One button switches between Prepare and Cancel Prepare (Set up and Cancel setup), so focus stays on it; the
  // Status badge takes focus once the run succeeds (the button goes away with its row), and after Remove.
  const prepareButton = useRef<HTMLButtonElement>(null);
  const setupButton = useRef<HTMLButtonElement>(null);
  const statusBadgeRef = useRef<HTMLSpanElement>(null);
  const focusBadgeAfterRemove = useRef(false);
  const focusBadgeFrom = (button: HTMLButtonElement | null) => {
    const active = document.activeElement;
    if (active === null || active === document.body || active === button) {
      statusBadgeRef.current?.focus();
    }
  };

  const prepare = useMutation({
    mutationKey: prepareMutationKey,
    mutationFn: async () => {
      queryClient.setQueryData(prepareLineKey, null);
      queryClient.setQueryData(prepareFailureKey, null);
      return runInSlot(queryClient, events, () => commands.prepareScanner(), (progress) =>
        queryClient.setQueryData(prepareLineKey, progress.line),
      );
    },
    onSuccess: (next) => {
      store(next);
      focusBadgeFrom(prepareButton.current);
      notify({
        tone: "success",
        message: t(next.enabled ? "settings.security.prepare.doneOn" : "settings.security.prepare.done", {
          version: next.version ?? next.testedVersion,
        }),
      });
    },
    onError: (error) => {
      if (error instanceof IpcFailure && error.code === "canceled") {
        notify({ tone: "info", message: t("settings.security.prepare.canceled") });
        return;
      }
      if (error instanceof IpcFailure && error.code === "scanner_download_failed" && error.message) {
        queryClient.setQueryData(prepareFailureKey, error.message);
      }
      notify({ tone: "error", message: failureText(error) });
      // Detection may have changed (uv removed, or SkillSpector found meanwhile).
      void queryClient.invalidateQueries({ queryKey: scannerStatusKey });
    },
    onSettled: () => queryClient.setQueryData(prepareLineKey, null),
  });

  const setup = useMutation({
    mutationKey: setupMutationKey,
    mutationFn: async () => {
      queryClient.setQueryData(setupLineKey, null);
      queryClient.setQueryData(setupDownloadKey, null);
      queryClient.setQueryData(setupFailureKey, null);
      return runInSlot(queryClient, events, () => commands.setupScanner(), (progress) => {
        if (progress.received !== null && progress.total !== null) {
          queryClient.setQueryData<DownloadProgress>(setupDownloadKey, { received: progress.received, total: progress.total });
        } else {
          // uv is in place: its own lines follow, under the indeterminate bar.
          queryClient.setQueryData(setupDownloadKey, null);
          queryClient.setQueryData(setupLineKey, progress.line);
        }
      });
    },
    onSuccess: (next) => {
      store(next);
      focusBadgeFrom(setupButton.current);
      notify({
        tone: "success",
        message: t(next.enabled ? "settings.security.setup.doneOn" : "settings.security.setup.done", {
          version: next.version ?? next.testedVersion,
        }),
      });
    },
    onError: (error) => {
      // uv may be in place even when Prepare then failed or was canceled: detect again either way.
      void queryClient.invalidateQueries({ queryKey: scannerStatusKey });
      if (error instanceof IpcFailure && error.code === "canceled") {
        notify({ tone: "info", message: t("settings.security.setup.canceled") });
        return;
      }
      if (
        error instanceof IpcFailure &&
        (error.code === "scanner_download_failed" || error.code === "scanner_verification_failed")
      ) {
        if (error.message) {
          queryClient.setQueryData(setupFailureKey, error.message);
        }
        notify({
          tone: "error",
          message: t(
            error.code === "scanner_download_failed"
              ? "settings.security.setup.downloadFailed"
              : "settings.security.setup.verificationFailed",
          ),
        });
        return;
      }
      notify({ tone: "error", message: failureText(error) });
    },
    onSettled: () => {
      queryClient.setQueryData(setupLineKey, null);
      queryClient.setQueryData(setupDownloadKey, null);
    },
  });

  const remove = useMutation({
    mutationFn: async () => unwrap(await commands.removePrivateUv()),
    onSuccess: (next) => {
      focusBadgeAfterRemove.current = true;
      setConfirmRemove(false);
      notify({
        tone: "success",
        message: t(privateUv === null ? "settings.security.privateUv.removedLeftover" : "settings.security.privateUv.removed"),
      });
      store(next);
    },
    onError: (error) => {
      setConfirmRemove(false);
      const locked = error instanceof IpcFailure && error.code === "locked";
      notify({ tone: "error", message: locked ? t("settings.security.privateUv.locked") : failureText(error) });
      void queryClient.invalidateQueries({ queryKey: scannerStatusKey });
    },
  });

  const setEnabled = useMutation({
    mutationFn: async (enabled: boolean) => unwrap(await commands.setScannerEnabled(enabled)),
    onSuccess: (next) => store(next),
    onError: (error) => notify({ tone: "error", message: failureText(error) }),
  });

  const data = status.data;
  const privateUv = data?.privateUv ?? null;
  // Surjection's uv folder, installed or a leftover (a failed or canceled Set up, uv's cache).
  const privateUvShown = privateUv !== null || data?.privateUvPresent === true;
  const showSetup = settingUp || (data?.availability === "not_available" && data.setupSupported);

  // After Remove the row with its button is gone: the Status badge takes focus (the dialog gave it back to the
  // page). A Set up that failed or was canceled after uv got in place loses its row too: focus left on nothing
  // goes to the badge.
  const shownBefore = useRef(showSetup);
  useEffect(() => {
    const wasShown = shownBefore.current;
    shownBefore.current = showSetup;
    const active = document.activeElement;
    if (wasShown && !showSetup && (active === null || active === document.body)) {
      statusBadgeRef.current?.focus();
    }
  }, [showSetup]);
  useEffect(() => {
    if (!privateUvShown && focusBadgeAfterRemove.current) {
      focusBadgeAfterRemove.current = false;
      statusBadgeRef.current?.focus();
    }
  }, [privateUvShown]);

  const version = data?.testedVersion ?? FALLBACK.testedVersion;
  const python = data?.python ?? FALLBACK.python;
  const running = preparing || settingUp;
  const recheck = (
    <button
      className="ghost-button"
      type="button"
      disabled={status.isFetching || running}
      onClick={() => void status.refetch()}
    >
      {t("settings.security.recheck")}
    </button>
  );

  if (!data) {
    return (
      <SettingsGroup title={t("settings.security.title")}>
        <Disclosure version={version} python={python} />
        <SettingsItem
          readonly
          label={t("settings.security.status.label")}
          description={status.isError ? failureText(status.error) : t("settings.security.checking")}
        >
          {status.isError ? recheck : null}
        </SettingsItem>
      </SettingsGroup>
    );
  }

  const badge = statusBadge(data);
  const ready = data.availability === "ready";
  const busy = running || setEnabled.isPending || remove.isPending;
  const downloading = settingUp && download !== null;
  const setupText = downloading
    ? t("settings.security.setup.downloading", { received: megabytes(download.received), total: megabytes(download.total) })
    : (setupLine ?? t("settings.security.setup.starting"));
  const live = preparing
    ? t("settings.security.prepare.live")
    : settingUp
      ? t(
          downloading
            ? "settings.security.setup.liveDownload"
            : setupLine !== null
              ? "settings.security.setup.livePrepare"
              : "settings.security.setup.live",
        )
      : "";

  return (
    <SettingsGroup title={t("settings.security.title")}>
      <Disclosure version={version} python={python} />
      <p className="sr-only" role="status">
        {live}
      </p>
      <SettingsItem
        readonly
        label={t("settings.security.status.label")}
        description={
          <span className="sources-meaning">
            <span>{status.isFetching && !running ? t("settings.security.checking") : badge.description}</span>
            {ready && !data.versionTested ? (
              <span>{t("settings.security.status.untested", { version: data.version ?? "", tested: data.testedVersion })}</span>
            ) : null}
            {data.enabled && !ready ? <span>{t("settings.security.status.onNotReady")}</span> : null}
          </span>
        }
      >
        <div className="settings-actions">
          <span ref={statusBadgeRef} tabIndex={-1} className={`status-badge ${badge.tone}`}>
            {badge.label}
          </span>
          {recheck}
        </div>
      </SettingsItem>
      {showSetup ? (
        <SettingsItem
          readonly
          label={t("settings.security.setup.title")}
          description={
            <span className="sources-meaning">
              <span>{t("settings.security.setup.description")}</span>
              {settingUp ? <span className="scanner-prepare__line">{setupText}</span> : null}
              {!settingUp && setupFailure ? (
                <span className="scanner-prepare__line">{t("settings.security.setup.failed", { line: setupFailure })}</span>
              ) : null}
            </span>
          }
        >
          <div className="scanner-install">
            {downloading ? (
              <progress
                key="download"
                className="scanner-install__bar"
                aria-label={t("settings.security.setup.downloadAria")}
                value={download.received}
                max={download.total}
                aria-valuetext={setupText}
              />
            ) : settingUp ? (
              <progress
                key="prepare"
                className="scanner-install__bar"
                aria-label={t("settings.security.setup.progressAria")}
                aria-valuetext={setupText}
              />
            ) : null}
            <button
              ref={setupButton}
              className={settingUp ? "secondary-button secondary-button--compact" : "primary-button primary-button--compact"}
              type="button"
              disabled={!settingUp && busy}
              onClick={() => {
                if (settingUp) {
                  queryClient.setQueryData(slotCancelKey, true);
                  void commands.cancelExternalScan(null);
                } else {
                  setup.mutate();
                }
              }}
            >
              {settingUp ? t("settings.security.setup.cancel") : t("settings.security.setup.action")}
            </button>
          </div>
        </SettingsItem>
      ) : null}
      {data.availability === "not_available" ? (
        <SetupInstructions version={version} python={python} alternative={data.setupSupported} />
      ) : null}
      {(data.availability === "needs_prepare" && !settingUp) || preparing ? (
        <SettingsItem
          readonly
          label={t("settings.security.prepare.label")}
          description={
            <span className="sources-meaning">
              <span>{t("settings.security.prepare.description", { version, python })}</span>
              {preparing ? <span className="scanner-prepare__line">{line ?? t("settings.security.prepare.starting")}</span> : null}
              {!preparing && failure ? (
                <span className="scanner-prepare__line">{t("settings.security.prepare.failed", { line: failure })}</span>
              ) : null}
            </span>
          }
        >
          <div className="scanner-install">
            {preparing ? (
              <progress
                className="scanner-install__bar"
                aria-label={t("settings.security.prepare.progressAria")}
                aria-valuetext={line ?? t("settings.security.prepare.starting")}
              />
            ) : null}
            <button
              ref={prepareButton}
              className="secondary-button secondary-button--compact"
              type="button"
              disabled={!preparing && busy}
              onClick={() => {
                if (preparing) {
                  queryClient.setQueryData(slotCancelKey, true);
                  void commands.cancelExternalScan(null);
                } else {
                  prepare.mutate();
                }
              }}
            >
              {preparing ? t("settings.security.prepare.cancel") : t("settings.security.prepare.action")}
            </button>
          </div>
        </SettingsItem>
      ) : null}
      {privateUvShown ? (
        <SettingsItem
          readonly
          label={t("settings.security.privateUv.label")}
          description={
            privateUv === null
              ? t("settings.security.privateUv.leftover")
              : t("settings.security.privateUv.description", { version: privateUv })
          }
        >
          <button
            className="secondary-button secondary-button--compact danger-button"
            type="button"
            disabled={busy}
            onClick={() => setConfirmRemove(true)}
          >
            {t("settings.security.privateUv.remove")}
          </button>
        </SettingsItem>
      ) : null}
      <SettingsItem
        readonly
        label={t("settings.security.timeout.label")}
        description={t("settings.security.timeout.description", { seconds: data.timeoutSecs })}
      >
        <span className="status-badge tone-neutral">{t("settings.security.timeout.value", { seconds: data.timeoutSecs })}</span>
      </SettingsItem>
      <SettingsItem
        readonly
        label={t("settings.security.enable.label")}
        description={ready ? t("settings.security.enable.description") : t("settings.security.enable.needs")}
      >
        <input
          type="checkbox"
          checked={data.enabled}
          disabled={setEnabled.isPending || (!data.enabled && (!ready || running))}
          aria-label={t("settings.security.enable.label")}
          onChange={(event) => setEnabled.mutate(event.target.checked)}
        />
      </SettingsItem>
      {data.snykInstalled ? (
        <SettingsItem
          readonly
          label={t("settings.security.snyk.label")}
          description={
            <span className="sources-meaning">
              <span>{t("settings.security.snyk.description")}</span>
              <code>surject scanner remove</code>
            </span>
          }
        />
      ) : null}
      {confirmRemove && privateUvShown ? (
        <ConfirmRemove
          version={privateUv}
          inUse={data.uvSource === "private"}
          enabled={data.enabled}
          busy={remove.isPending}
          onCancel={() => setConfirmRemove(false)}
          onConfirm={() => remove.mutate()}
        />
      ) : null}
    </SettingsGroup>
  );
}
