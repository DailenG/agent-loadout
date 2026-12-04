// The optional external scanner's part of a review (M50, M51): SkillSpector's
// result beside the built-in findings. It runs only when the user turned it
// on in Settings > Security and it is ready (uvx prepared, or a skillspector
// on PATH), on this computer, as soon as an install or update review opens
// (local folders too: nothing is uploaded) and on a library skill on request.
// One run per review, cancelable; a result cached on this computer for the
// same content and version is shown at once with its date and Scan again
// (1.3.0), and a run shows its checks done. On but not ready: "Not scanned (<reason>)"
// without running anything. A scan that didn't run never blocks; output the
// app can't read is "not understood" and a partial scan "not fully scanned",
// never clean. A dangerous verdict needs the same "... anyway" as the
// built-in scan.

import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { errorMessage, t, type MessageKey } from "@/i18n/en";
import type {
  ExternalNotScanned,
  ExternalScanMode,
  ExternalScanner,
  ExternalScannerStatus,
  ExternalScanProgress,
  ExternalScanResult,
  ScannerAvailability,
} from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport, type CommandResult } from "@/ipc/transport";
import { SEVERITY_LABELS, SEVERITY_TONES, VERDICT_LABELS, VERDICT_TONES } from "./ScanFindings";

export const scannerStatusKey = ["scanner_status"] as const;

/** Settings > Security's scanner state: detection runs `--version` probes, never the network. */
export function useScannerStatus() {
  const { commands } = useTransport();
  return useQuery({
    queryKey: scannerStatusKey,
    queryFn: async () => unwrap(await commands.scannerStatus()),
  });
}

export const SCANNER_NAMES: Record<ExternalScanner, string> = {
  skillspector: "SkillSpector",
};

/** True when the external scan ran and rated the content dangerous: it needs "... anyway". */
export function isExternalDangerous(result: ExternalScanResult | null | undefined): boolean {
  return result?.status === "scanned" && result.verdict === "dangerous";
}

/** The "... anyway" box's sentence, naming which scanner(s) rated the content dangerous (M49 review F11). */
export function gateDescription(builtin: boolean, external: boolean, kind: "install" | "update"): string {
  if (builtin && external) {
    return t(kind === "install" ? "scan.gate.bothDescription" : "scan.gate.bothUpdateDescription");
  }
  if (external) {
    return t(kind === "install" ? "scan.gate.externalDescription" : "scan.gate.externalUpdateDescription");
  }
  return t(kind === "install" ? "scan.gate.description" : "scan.gate.updateDescription");
}

const NOT_SCANNED_KEYS: Record<ExternalNotScanned, MessageKey> = {
  not_available: "external.reason.notAvailable",
  not_prepared: "external.reason.notPrepared",
  timeout: "external.reason.timeout",
  canceled: "external.reason.canceled",
  failed: "external.reason.failed",
};

/** "Not scanned (timed out)." for a reason, or the generic failure. */
export function notScannedText(reason: ExternalNotScanned | null): string {
  return t("external.notScanned", { reason: t(NOT_SCANNED_KEYS[reason ?? "failed"]) });
}

/** Why a scanner that is on can't run: what `external_scan_*` would answer without running anything. */
const UNAVAILABLE_REASONS: Record<Exclude<ScannerAvailability, "ready">, ExternalNotScanned> = {
  needs_prepare: "not_prepared",
  not_available: "not_available",
};

export type ExternalRun = {
  running: boolean;
  /** The run in flight (its progress events carry it); null while none runs. */
  runId: string | null;
  /** Asking the result cache before the first run (no scan runs yet). */
  looking: boolean;
  result: ExternalScanResult | null;
  /** A command failure (not a not-scanned result), as a sentence. */
  error: string | null;
  /** Runs SkillSpector again, past the result cache ("Scan again"). */
  run: () => void;
  cancel: () => void;
  /** Cancels the run in flight and resolves once it settled (Install now: the review's lock is free again). */
  cancelAndWait: () => Promise<void>;
};

/** Starts one run; `rescan` false lets the backend answer from the result cache (1.3.0). */
export type ScanStart = (runId: string, rescan: boolean) => Promise<CommandResult<ExternalScanResult>>;
/** A cached result for exactly this content, or null; never runs SkillSpector. */
export type ScanLookup = () => Promise<CommandResult<ExternalScanResult | null>>;

/**
 * Where the scanner stands for a review: still asking, unknown (the status
 * failed), off, on but not runnable here (`unavailable`: nothing runs), or on.
 */
export type ScannerPhase = "checking" | "unknown" | "off" | "unavailable" | "on";

export function scannerPhase(status: UseQueryResult<ExternalScannerStatus>): ScannerPhase {
  if (status.isPending) {
    return "checking";
  }
  if (status.isError) {
    return "unknown";
  }
  if (!status.data.enabled) {
    return "off";
  }
  return status.data.availability === "ready" ? "on" : "unavailable";
}

let runCounter = 0;

/** A fresh id for one run: `cancel_external_scan(runId)` cancels only that run (M47, M49 review F12). */
function nextRunId(): string {
  runCounter += 1;
  return `run-${Date.now().toString(36)}-${runCounter}`;
}

/**
 * One external scan: started once `autoStart` is true, never otherwise. With
 * a `lookup`, the result cache answers first: a hit is shown at once and
 * nothing runs. The first run may still be answered from the cache; `run`
 * ("Scan again", after a cancel, a timeout, a failure or a cached result)
 * always runs. Leaving the review while it runs cancels that run only.
 */
export function useExternalScan(start: ScanStart, autoStart: boolean, lookup: ScanLookup | null = null): ExternalRun {
  const { commands } = useTransport();
  const [runId, setRunId] = useState<string | null>(null);
  const [looking, setLooking] = useState(false);
  const [result, setResult] = useState<ExternalScanResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const started = useRef(false);
  const current = useRef<string | null>(null);
  const mounted = useRef(true);
  const startRef = useRef(start);
  startRef.current = start;
  const lookupRef = useRef(lookup);
  lookupRef.current = lookup;

  // The run in flight, settled once its answer is on screen (or dropped).
  const settling = useRef<Promise<void> | null>(null);

  const begin = useCallback((rescan: boolean) => {
    if (current.current !== null) {
      return;
    }
    const id = nextRunId();
    started.current = true;
    current.current = id;
    setRunId(id);
    // A new run's outcome replaces the last one: a failure must not leave an older result on screen.
    setResult(null);
    setError(null);
    settling.current = startRef
      .current(id, rescan)
      .then((answer) => {
        if (mounted.current) {
          setResult(unwrap(answer));
        }
      })
      .catch((failure: unknown) => {
        if (mounted.current) {
          setError(failure instanceof IpcFailure ? errorMessage(failure.code) : t("app.error.unknown"));
        }
      })
      .finally(() => {
        current.current = null;
        if (mounted.current) {
          setRunId(null);
        }
      });
  }, []);

  const run = useCallback(() => begin(true), [begin]);

  const cancel = useCallback(() => {
    if (current.current !== null) {
      void commands.cancelExternalScan(current.current);
    }
  }, [commands]);

  const cancelAndWait = useCallback(async () => {
    const pending = settling.current;
    if (current.current === null || !pending) {
      return;
    }
    await commands.cancelExternalScan(current.current);
    await pending;
  }, [commands]);

  useEffect(() => {
    if (!autoStart || started.current) {
      return;
    }
    started.current = true;
    const ask = lookupRef.current;
    if (!ask) {
      begin(false);
      return;
    }
    setLooking(true);
    void ask()
      .then((answer) => unwrap(answer))
      // A failed lookup is only a missed shortcut: the run says what is wrong.
      .catch(() => null)
      .then((cached) => {
        if (!mounted.current) {
          return;
        }
        setLooking(false);
        if (cached) {
          setResult(cached);
        } else {
          begin(false);
        }
      });
  }, [autoStart, begin]);

  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      // Deferred: a remount (React's strict mode) keeps the run; leaving the review cancels it.
      setTimeout(() => {
        if (!mounted.current && current.current !== null) {
          void commands.cancelExternalScan(current.current);
        }
      }, 0);
    };
  }, [commands]);

  return { running: runId !== null, runId, looking, result, error, run, cancel, cancelAndWait };
}

export type ReviewScan = {
  phase: ScannerPhase;
  scan: ExternalRun;
  /** The configured run timeout, shown as the limit beside the elapsed time. */
  timeoutSecs: number | null;
  /** The version that will run (ready only), named before a result arrives. */
  version: string | null;
  /** While `unavailable`: why nothing runs. */
  unavailableReason: ExternalNotScanned | null;
  /** Install / Update waits: the status is still loading, the cache is asked or the scan runs. */
  busy: boolean;
  /** On and ready but no result to carry (the run failed): the backend refuses Install / Update until Scan again. */
  needsScan: boolean;
  /** The result on screen (none while a run is in flight). */
  shown: ExternalScanResult | null;
  /** The install review's remembered choice on this computer ("wait" until known). */
  installChoice: ExternalScanMode;
};

/**
 * The external scan of a review or a library skill: the scanner's phase,
 * then the result cache (`lookup`) and one run as soon as it is on and
 * ready. While the status loads, Install waits; while it is off or not
 * ready, nothing is called.
 */
export function useReviewScan(start: ScanStart, lookup: ScanLookup | null = null): ReviewScan {
  const status = useScannerStatus();
  const phase = scannerPhase(status);
  const scan = useExternalScan(start, phase === "on", lookup);
  const availability = status.data?.availability;
  return {
    phase,
    scan,
    timeoutSecs: status.data?.timeoutSecs ?? null,
    version: status.data?.version ?? null,
    unavailableReason: phase === "unavailable" && availability && availability !== "ready" ? UNAVAILABLE_REASONS[availability] : null,
    busy: phase === "checking" || scan.running || scan.looking,
    needsScan: phase === "on" && !scan.running && !scan.looking && scan.result === null,
    shown: scan.running ? null : scan.result,
    installChoice: status.data?.installChoice ?? "wait",
  };
}

/** The result of one external scan: verdict and findings, or why it didn't scan. */
export function ExternalScanFindings({ result }: { result: ExternalScanResult }) {
  const scanner = SCANNER_NAMES[result.scanner];
  if (result.status === "not_scanned") {
    return (
      <>
        <p className="external-scan__state">{notScannedText(result.reason)}</p>
        {result.detail ? <p className="external-scan__detail">{result.detail}</p> : null}
        <p className="external-scan__detail">{t("external.notScannedNote")}</p>
      </>
    );
  }
  if (result.status === "not_understood") {
    return (
      <>
        <p className="external-scan__state">{t("external.notUnderstood", { version: result.version })}</p>
        <p className="external-scan__detail">{t("external.notUnderstoodNote")}</p>
      </>
    );
  }
  return (
    <>
      {result.incomplete ? <p className="external-scan__state">{t("external.incompleteNote", { scanner })}</p> : null}
      {result.findings.length === 0 ? (
        result.incomplete ? null : <p className="scan-findings__empty">{t("external.none", { scanner })}</p>
      ) : (
        <ul className="scan-findings__list">
          {result.findings.map((finding, index) => (
            <li key={`${finding.rule}-${finding.file ?? ""}-${finding.line ?? ""}-${index}`} className="scan-finding">
              <div className="scan-finding__head">
                <span className={`status-badge ${SEVERITY_TONES[finding.severity]}`}>{t(SEVERITY_LABELS[finding.severity])}</span>
                <code className="scan-finding__rule">{finding.rule}</code>
                {finding.file ? (
                  <span className="scan-finding__location">
                    {finding.line === null ? finding.file : `${finding.file}:${finding.line}`}
                  </span>
                ) : null}
              </div>
              <p className="scan-finding__message">{finding.message}</p>
              {finding.excerpt ? <code className="scan-finding__excerpt">{finding.excerpt}</code> : null}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

/** The header's badges: the state, or the verdict; a partial scan never shows "Clean". */
export function stateBadges(result: ExternalScanResult): { tone: string; label: string }[] {
  if (result.status === "not_scanned") {
    return [{ tone: "tone-neutral", label: t("external.badge.notScanned") }];
  }
  if (result.status === "not_understood") {
    return [{ tone: "tone-warning", label: t("external.badge.notUnderstood") }];
  }
  const verdict = { tone: VERDICT_TONES[result.verdict], label: t(VERDICT_LABELS[result.verdict]) };
  if (!result.incomplete) {
    return [verdict];
  }
  const incomplete = { tone: "tone-warning", label: t("external.badge.incomplete") };
  return result.verdict === "clean" ? [incomplete] : [verdict, incomplete];
}

/** One line for the live region: what the scan ended with. */
function resultSummary(result: ExternalScanResult): string {
  if (result.status === "not_scanned") {
    return notScannedText(result.reason);
  }
  if (result.status === "not_understood") {
    return t("external.notUnderstood", { version: result.version });
  }
  const count = result.findings.length;
  const parts = [
    result.incomplete && result.verdict === "clean" ? null : t(VERDICT_LABELS[result.verdict]),
    result.incomplete ? t("external.incomplete") : null,
    count === 1 ? t("scan.count.one") : t("scan.count.many", { count }),
  ];
  return t("external.live.result", { scanner: SCANNER_NAMES[result.scanner], summary: parts.filter(Boolean).join(", ") });
}

/** `mm:ss` for a number of seconds ("01:05", "10:00"). */
export function formatClock(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const minutes = Math.floor(whole / 60);
  return `${String(minutes).padStart(2, "0")}:${String(whole % 60).padStart(2, "0")}`;
}

/** Whole seconds since `running` last turned true, updated each second; 0 while not running. */
export function useElapsedSeconds(running: boolean): number {
  const [elapsed, setElapsed] = useState(0);
  useEffect(() => {
    if (!running) {
      return;
    }
    const started = Date.now();
    const timer = setInterval(() => setElapsed(Math.floor((Date.now() - started) / 1000)), 1000);
    return () => {
      clearInterval(timer);
      // The next run starts again at 00:00.
      setElapsed(0);
    };
  }, [running]);
  return elapsed;
}

/** SkillSpector 2.13.7's analyzers (the backend's allowlist) and their names in the progress line. */
const ANALYZER_NAMES: Record<string, MessageKey> = {
  behavioral_ast: "external.analyzer.behavioral_ast",
  behavioral_taint_tracking: "external.analyzer.behavioral_taint_tracking",
  mcp_least_privilege: "external.analyzer.mcp_least_privilege",
  mcp_rug_pull: "external.analyzer.mcp_rug_pull",
  mcp_tool_poisoning: "external.analyzer.mcp_tool_poisoning",
  semantic_security_discovery: "external.analyzer.semantic_security_discovery",
  static_yara: "external.analyzer.static_yara",
  static_patterns_agent_snooping: "external.analyzer.static_patterns_agent_snooping",
  static_patterns_anti_refusal: "external.analyzer.static_patterns_anti_refusal",
  static_patterns_data_exfiltration: "external.analyzer.static_patterns_data_exfiltration",
  static_patterns_deserialization: "external.analyzer.static_patterns_deserialization",
  static_patterns_excessive_agency: "external.analyzer.static_patterns_excessive_agency",
  static_patterns_harmful_content: "external.analyzer.static_patterns_harmful_content",
  static_patterns_memory_poisoning: "external.analyzer.static_patterns_memory_poisoning",
  static_patterns_output_handling: "external.analyzer.static_patterns_output_handling",
  static_patterns_privilege_escalation: "external.analyzer.static_patterns_privilege_escalation",
  static_patterns_prompt_injection: "external.analyzer.static_patterns_prompt_injection",
  static_patterns_rogue_agent: "external.analyzer.static_patterns_rogue_agent",
  static_patterns_ssrf: "external.analyzer.static_patterns_ssrf",
  static_patterns_supply_chain: "external.analyzer.static_patterns_supply_chain",
  static_patterns_system_prompt_leakage: "external.analyzer.static_patterns_system_prompt_leakage",
  static_patterns_tool_misuse: "external.analyzer.static_patterns_tool_misuse",
};

/**
 * How far run `runId` got (1.3.0): SkillSpector logs each check as it
 * finishes, the backend counts them. None until the first one finishes
 * (about 25 s of loading); the count never goes back.
 */
export function useScanProgress(runId: string | null): ExternalScanProgress | null {
  const { events } = useTransport();
  const [progress, setProgress] = useState<ExternalScanProgress | null>(null);
  useEffect(() => {
    setProgress(null);
    if (runId === null) {
      return;
    }
    let disposed = false;
    let unsubscribe: (() => void) | null = null;
    void events
      .onExternalScanProgress((event) => {
        if (event.runId !== runId || event.done < 1 || event.total < 1) {
          return;
        }
        setProgress((current) => (current && current.done >= event.done ? current : event));
      })
      .then((stop) => {
        if (disposed) {
          stop();
        } else {
          unsubscribe = stop;
        }
      });
    return () => {
      disposed = true;
      unsubscribe?.();
    };
  }, [events, runId]);
  return progress;
}

/**
 * "7 of 22 checks done (last: Supply chain)": SkillSpector's
 * checks report when they finish, in no fixed order, so the line counts them
 * and names the last one. A check this build doesn't name shows the count alone.
 */
export function scanStepText(progress: ExternalScanProgress): string {
  const done = Math.min(progress.done, progress.total);
  const key = Object.hasOwn(ANALYZER_NAMES, progress.analyzer) ? ANALYZER_NAMES[progress.analyzer] : undefined;
  return key
    ? t("external.step", { done, total: progress.total, name: t(key) })
    : t("external.stepCount", { done, total: progress.total });
}

/**
 * The progress line under the elapsed time: "Loading SkillSpector…" until
 * the first check finishes (about 20 to 70 s; longest on the first scan after Prepare), then the count. Not
 * live: the status line announces only the start and the end.
 */
export function ScanStepLine({ runId }: { runId: string }) {
  const progress = useScanProgress(runId);
  return <p className="external-scan__step">{progress ? scanStepText(progress) : t("external.starting")}</p>;
}

const SCAN_DATE = new Intl.DateTimeFormat("en-US", { dateStyle: "medium", timeStyle: "short" });

/** When a cached result was made, in local time ("Dec 3, 2026, 2:05 PM"). */
export function formatScanDate(iso: string): string {
  const date = new Date(iso);
  return Number.isNaN(date.getTime()) ? iso : SCAN_DATE.format(date);
}

/** "Scanned with SkillSpector 2.13.7 on <date>." for a result with a date. */
export function scannedOnText(result: ExternalScanResult): string | null {
  return result.scannedAt
    ? t("external.cachedOn", { scanner: SCANNER_NAMES[result.scanner], version: result.version, date: formatScanDate(result.scannedAt) })
    : null;
}

export type ExternalScanSectionProps = {
  review: ReviewScan;
  /**
   * What the review's main button now offers, announced with the result
   * ("Install anyway needs your confirmation."); none for a report.
   */
  actionNote?: string | null;
  /** The sentence under the heading while it runs or has a result. */
  note?: string;
};

/**
 * "External scan": the scanner's name, its run and its result. One status
 * line is always mounted, so screen readers hear the run start and end; one
 * action button switches between Cancel scan and Scan again, so focus stays
 * on it, and goes to the heading when it disappears.
 */
export function ExternalScanSection({ review, actionNote = null, note = t("external.localNote") }: ExternalScanSectionProps) {
  const headingId = useId();
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const actionFocused = useRef(false);
  const { phase, scan, timeoutSecs, unavailableReason } = review;
  const { result, running, error } = scan;
  const elapsed = useElapsedSeconds(running);
  const done = !running && (result !== null || error !== null);
  const unavailable = phase === "unavailable" ? notScannedText(unavailableReason) : null;
  const badges =
    !running && result
      ? stateBadges(result)
      : unavailable
        ? [{ tone: "tone-neutral", label: t("external.badge.notScanned") }]
        : [];
  const count = !running && result?.status === "scanned" ? result.findings.length : null;
  // A cached result offers Scan again too (1.3.0): the cache answers until the user asks for a new run.
  const action = running
    ? { label: t("external.cancel"), onClick: scan.cancel }
    : phase === "on" && done && (error !== null || result?.status !== "scanned" || result.cached)
      ? { label: t("external.runAgain"), onClick: scan.run }
      : null;
  const scannedOn = !running && result?.cached ? scannedOnText(result) : null;
  const version = result?.version ?? review.version ?? "";

  const live =
    phase === "checking"
      ? t("external.checking")
      : phase === "unknown"
        ? t("external.unknown")
        : unavailable
          ? [unavailable, actionNote].filter(Boolean).join(" ")
          : running
            ? t("external.live.running")
            : error
              ? [error, actionNote].filter(Boolean).join(" ")
              : result
                ? [resultSummary(result), actionNote].filter(Boolean).join(" ")
                : "";

  // The action button went away with the result (a scanned verdict has no Scan again): keep focus in the section.
  const hasAction = action !== null;
  useEffect(() => {
    if (!hasAction && actionFocused.current) {
      actionFocused.current = false;
      headingRef.current?.focus();
    }
  }, [hasAction]);

  return (
    <section className="scan-findings external-scan" aria-labelledby={headingId}>
      <div className="scan-findings__header">
        <h4 id={headingId} ref={headingRef} tabIndex={-1}>
          {t("external.title")}
        </h4>
        <span className="external-scan__name">
          {t("external.scanner", { scanner: SCANNER_NAMES[result?.scanner ?? "skillspector"], version }).trim()}
        </span>
        {badges.map((badge) => (
          <span key={badge.label} className={`status-badge ${badge.tone}`}>
            {badge.label}
          </span>
        ))}
        {count !== null ? (
          <span className="scan-findings__count">
            {count === 1 ? t("scan.count.one") : t("scan.count.many", { count })}
          </span>
        ) : null}
      </div>
      <p className="sr-only" role="status">
        {live}
      </p>
      {phase === "checking" ? <p className="external-scan__detail">{t("external.checking")}</p> : null}
      {phase === "unknown" || unavailable ? (
        <>
          <p className="external-scan__state">{unavailable ?? t("external.unknown")}</p>
          <p className="external-scan__detail">{t("external.notScannedNote")}</p>
        </>
      ) : null}
      {phase === "on" && (running || done) ? <p className="external-scan__detail">{note}</p> : null}
      {running ? (
        <>
          <p className="external-scan__running">
            {timeoutSecs
              ? t("external.running", { elapsed: formatClock(elapsed), limit: formatClock(timeoutSecs) })
              : t("external.runningNoLimit", { elapsed: formatClock(elapsed) })}
          </p>
          {scan.runId ? <ScanStepLine runId={scan.runId} /> : null}
          <p className="external-scan__detail">{t("external.runningNote")}</p>
        </>
      ) : null}
      {!running && error ? <p className="dialog-error">{error}</p> : null}
      {scannedOn ? <p className="external-scan__detail">{scannedOn}</p> : null}
      {!running && result ? <ExternalScanFindings result={result} /> : null}
      {action ? (
        <div className="external-scan__running">
          <button
            className="secondary-button secondary-button--compact"
            type="button"
            onClick={action.onClick}
            onFocus={() => {
              actionFocused.current = true;
            }}
            onBlur={() => {
              actionFocused.current = false;
            }}
          >
            {action.label}
          </button>
        </div>
      ) : null}
    </section>
  );
}
