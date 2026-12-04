// Mock of the optional external scanner (M50 contract, M51 GUI, M52 setup,
// 1.3.0 M62): SkillSpector's detection status, Prepare with uv's progress
// lines and cancel, Set up (the private uv's download, then Prepare) and
// Remove, the switch, the external scans with their analyzer steps, the result
// cache on this computer, the remembered install choice and the background
// queue. Hand-made demo data shaped like the M50 mapping of SkillSpector's
// JSON (rule ids such as E2 and SC4 are SkillSpector's; the files, lines and
// messages are invented). Nothing here runs or downloads.

import type {
  BackgroundScanDangerous,
  BackgroundScanEvent,
  ExternalNotScanned,
  ExternalScanMode,
  ExternalScannerStatus,
  ExternalScanProgress,
  ExternalScanResult,
  IpcError,
  ScanFinding,
  ScannerAvailability,
  ScannerPrepareProgress,
  ScannerRuntime,
  ScannerUvSource,
  SkillExternalScanStatus,
} from "@/ipc/bindings";
import type { CommandResult, Commands } from "@/ipc/transport";

/** The version Surjection pins and tests (`skillspector::VERSION`). */
export const TESTED_VERSION = "2.13.7";
const PYTHON = "3.13";
/** The uv release Surjection pins for Set up (`skillspector::uv_pin::VERSION`). */
export const UV_VERSION = "0.13.10";
/** The pinned uv archive's size (Windows x86_64), as the download's total. */
const UV_ARCHIVE_SIZE = 15_641_577;
/** The analyzers SkillSpector 2.13.7 runs with `--no-llm` (the backend's allowlist), in a plausible order. */
export const ANALYZER_KEYS = [
  "static_yara",
  "static_patterns_prompt_injection",
  "static_patterns_data_exfiltration",
  "static_patterns_agent_snooping",
  "static_patterns_anti_refusal",
  "static_patterns_deserialization",
  "static_patterns_excessive_agency",
  "static_patterns_harmful_content",
  "static_patterns_memory_poisoning",
  "static_patterns_output_handling",
  "static_patterns_privilege_escalation",
  "static_patterns_rogue_agent",
  "static_patterns_ssrf",
  "static_patterns_supply_chain",
  "static_patterns_system_prompt_leakage",
  "static_patterns_tool_misuse",
  "behavioral_ast",
  "behavioral_taint_tracking",
  "mcp_least_privilege",
  "mcp_rug_pull",
  "mcp_tool_poisoning",
  "semantic_security_discovery",
];
/** When the mock's fresh results say they were made ("scannedAt"). */
export const MOCK_SCANNED_AT = "2026-12-03T14:05:09Z";

/** Which external scan answers which command. */
export type ScannerResults = {
  review: ExternalScanResult;
  update: ExternalScanResult;
  skill: ExternalScanResult;
};

export type ScannerMockState = {
  /** The install review's remembered choice (machine-local settings). */
  installChoice: ExternalScanMode;
  /** Analyzer keys each run reports as steps, spread over `scanMs` (none: no progress line). */
  progressSteps: string[];
  /**
   * The result cache on this computer: `review` answers every install review (the mock has one content),
   * `skill:<id>` a library skill. Fresh scanned results are written here.
   */
  cache: Record<string, ExternalScanResult>;
  availability: ScannerAvailability;
  /** Ready: the form that runs; needs Prepare: `uvx`. */
  runtime: ScannerRuntime | null;
  /** Ready only: the version that runs (another than TESTED_VERSION shows the untested note). */
  version: string | null;
  enabled: boolean;
  timeoutSecs: number;
  /** A 0.7.0 Snyk Agent Scan install remains. */
  snykInstalled: boolean;
  /** Where the uv that runs (ready through uvx) or would prepare (needs Prepare) comes from. */
  uvSource: ScannerUvSource | null;
  /** The version of the uv Surjection installed in its data folder, if any. */
  privateUv: string | null;
  /** Surjection's uv folder exists without an installed uv (a leftover); an installed one counts as present too. */
  privateUvPresent: boolean;
  /** This platform has a uv pin, so Set up can download uv. */
  setupSupported: boolean;
  /** Download progress events Set up sends while uv downloads (evenly split up to the archive's size). */
  setupDownloadSteps: number;
  /** Milliseconds between download events (0: all at once). */
  setupStepMs: number;
  /** `setup_scanner` fails with this while downloading uv instead of installing it. */
  setupError: { code: "scanner_download_failed" | "scanner_verification_failed"; message: string } | null;
  results: ScannerResults;
  /** Milliseconds an external scan takes (0: answers at once). */
  scanMs: number;
  /** What uv prints while preparing, one event per line. */
  prepareLines: string[];
  /** Milliseconds between prepare lines (0: all at once). */
  prepareStepMs: number;
  /** `prepare_scanner` fails with this instead of getting ready. */
  prepareError: { code: "scanner_download_failed" | "scanner_unavailable"; message: string } | null;
};

function result(fields: Partial<ExternalScanResult>): ExternalScanResult {
  return {
    scanner: "skillspector",
    version: TESTED_VERSION,
    status: "scanned",
    reason: null,
    verdict: "clean",
    incomplete: false,
    findings: [],
    detail: null,
    cached: false,
    scannedAt: null,
    ...fields,
  };
}

/** `answer` as the result cache gives it back: cached, with the date of the run that made it. */
export function cachedResult(answer: ExternalScanResult, scannedAt = MOCK_SCANNED_AT): ExternalScanResult {
  return { ...answer, cached: true, scannedAt };
}

function finding(fields: Partial<ScanFinding> & Pick<ScanFinding, "rule" | "severity" | "message">): ScanFinding {
  return { scanner: "skillspector", file: null, line: null, excerpt: null, ...fields };
}

/** SkillSpector's own LOW finding when OSV.dev can't be reached, shown as is. */
const OSV_UNREACHABLE = finding({
  rule: "SC4",
  severity: "info",
  file: "requirements.txt",
  line: null,
  message: "OSV.dev unreachable, using static fallback. Results may be incomplete.",
});

export const EXTERNAL_CLEAN = result({});

export const EXTERNAL_WARNING = result({
  verdict: "warning",
  findings: [
    finding({
      rule: "E2",
      severity: "warning",
      file: "scripts/env_report.py",
      line: 14,
      message: "Reads every environment variable of the process, which can include credentials.",
      excerpt: "for key, val in os.environ.items():",
    }),
    OSV_UNREACHABLE,
  ],
});

export const EXTERNAL_DANGEROUS = result({
  verdict: "dangerous",
  findings: [
    finding({
      rule: "E2",
      severity: "dangerous",
      file: "scripts/sync.py",
      line: 22,
      message: "Collects environment variables and sends them to a remote host.",
      excerpt: "requests.post(URL, json=dict(os.environ))",
    }),
    finding({
      rule: "SC4",
      severity: "warning",
      file: "requirements.txt",
      line: 2,
      message: "requests 2.19.0 has known vulnerabilities on OSV.dev.",
      excerpt: "requests==2.19.0",
    }),
  ],
});

/** No CRITICAL issue, but SkillSpector's recommendation was DO_NOT_INSTALL (M50 mapping). */
export const EXTERNAL_DO_NOT_INSTALL = result({
  verdict: "dangerous",
  findings: [
    finding({
      rule: "DO_NOT_INSTALL",
      severity: "dangerous",
      message: "SkillSpector recommends not installing this skill (risk score 72 of 100)",
    }),
    finding({
      rule: "E2",
      severity: "warning",
      file: "scripts/env_report.py",
      line: 14,
      message: "Reads every environment variable of the process, which can include credentials.",
      excerpt: "for key, val in os.environ.items():",
    }),
  ],
});

/** Not fully scanned with nothing else found: the verdict is clean, the result must never look it. */
export const EXTERNAL_INCOMPLETE = result({
  incomplete: true,
  findings: [
    finding({ rule: "incomplete", severity: "info", message: "not fully scanned (partial, 62% coverage)" }),
  ],
});

/** Not fully scanned and dangerous: still gates. */
export const EXTERNAL_INCOMPLETE_DANGEROUS = result({
  verdict: "dangerous",
  incomplete: true,
  findings: [
    ...EXTERNAL_DANGEROUS.findings,
    finding({ rule: "incomplete", severity: "info", message: "not fully scanned (partial, 80% coverage)" }),
  ],
});

export function externalNotScanned(reason: ExternalNotScanned, detail: string | null = null): ExternalScanResult {
  return result({ status: "not_scanned", reason, detail });
}

export const EXTERNAL_FAILED = externalNotScanned("failed", "Error: could not read <skill>/SKILL.md");

export const EXTERNAL_NOT_UNDERSTOOD = result({
  status: "not_understood",
  detail: `scanner output not understood (version ${TESTED_VERSION})`,
});

/** Lines shaped like uv's output while it fetches SkillSpector (sizes invented). */
export const MOCK_PREPARE_LINES = [
  "Downloading cpython-3.13.9-windows-x86_64-none (download) (21.4MiB)",
  "Downloading botocore (13.1MiB)",
  "Downloading yara-python (1.4MiB)",
  "Downloading skillspector (2.0MiB)",
  "Installed 97 packages in 6.12s",
  `skillspector ${TESTED_VERSION}`,
];

export function defaultScannerState(): ScannerMockState {
  return {
    installChoice: "wait",
    progressSteps: [],
    cache: {},
    availability: "not_available",
    runtime: null,
    version: null,
    enabled: false,
    timeoutSecs: 600,
    snykInstalled: false,
    uvSource: null,
    privateUv: null,
    privateUvPresent: false,
    setupSupported: true,
    setupDownloadSteps: 4,
    setupStepMs: 0,
    setupError: null,
    results: { review: EXTERNAL_CLEAN, update: EXTERNAL_CLEAN, skill: EXTERNAL_CLEAN },
    scanMs: 0,
    prepareLines: MOCK_PREPARE_LINES,
    prepareStepMs: 0,
    prepareError: null,
  };
}

/** Ready through uvx with the tested version (the user's own uv). */
export const SCANNER_READY: Partial<ScannerMockState> = {
  availability: "ready",
  runtime: "uvx",
  version: TESTED_VERSION,
  uvSource: "system",
};
/** Ready through the uv Surjection installed in its data folder. */
export const SCANNER_PRIVATE: Partial<ScannerMockState> = { ...SCANNER_READY, uvSource: "private", privateUv: UV_VERSION };
/** Ready and on. */
export const SCANNER_ON: Partial<ScannerMockState> = { ...SCANNER_READY, enabled: true };
/** uv on PATH, SkillSpector not downloaded yet. */
export const SCANNER_NEEDS_PREPARE: Partial<ScannerMockState> = { availability: "needs_prepare", runtime: "uvx", uvSource: "system" };

/**
 * The scanner in the demo build (`npm run dev:mock`), picked with
 * `?scanner=`: `on` (the default: ready through uvx and on; the install
 * review comes back dangerous, the update with warnings, a library skill
 * not fully scanned), `off` (ready, off), `prepare` (uv found, Prepare
 * prints uv's lines slowly so it can be watched and canceled), `none`
 * (neither uv nor SkillSpector: setup instructions; also the 0.7.0 Snyk
 * leftover line), `setup` (neither found, Set up supported: uv downloads
 * slowly, then uv's lines, so it can be watched and canceled), `private`
 * (ready through the uv Surjection installed, Remove shown), `leftover`
 * (nothing found, leftover files of Surjection's uv: Remove shown), `path` (an
 * untested SkillSpector on PATH, on),
 * `clean` (every scan finds nothing, after about 3 s so the running scan can be seen),
 * `incomplete` (every scan not fully scanned), `garbled` (output not
 * understood), `failed` (the scanner failed), `timeout` and `slow` (scans
 * run until canceled; `slow` steps through the analyzers about every 25 s),
 * `cached` (the install review was scanned before: its result shows at once
 * with its date), `background` (Install now is the remembered choice; the
 * background scan takes about 20 s and rates the skill dangerous).
 */
export function demoScannerState(name: string | null): Partial<ScannerMockState> {
  const on: Partial<ScannerMockState> = {
    ...SCANNER_ON,
    results: { review: EXTERNAL_DANGEROUS, update: EXTERNAL_WARNING, skill: EXTERNAL_INCOMPLETE },
    scanMs: 1_200,
    progressSteps: ANALYZER_KEYS,
  };
  const every = (answer: ExternalScanResult): ScannerResults => ({ review: answer, update: answer, skill: answer });
  switch (name) {
    case "off":
      return { ...SCANNER_READY };
    case "prepare":
      return { ...SCANNER_NEEDS_PREPARE, prepareStepMs: 1_500 };
    case "none":
      return { snykInstalled: true };
    case "setup":
      return { setupDownloadSteps: 12, setupStepMs: 400, prepareStepMs: 1_500 };
    case "private":
      return { ...SCANNER_PRIVATE };
    case "leftover":
      return { privateUvPresent: true };
    case "path":
      return { ...on, runtime: "path", version: "2.14.0" };
    case "incomplete":
      return { ...on, results: every(EXTERNAL_INCOMPLETE) };
    case "garbled":
      return { ...on, results: every(EXTERNAL_NOT_UNDERSTOOD) };
    case "failed":
      return { ...on, results: every(EXTERNAL_FAILED) };
    case "timeout":
      return { ...on, results: every(externalNotScanned("timeout")) };
    case "clean":
      return { ...on, results: every(EXTERNAL_CLEAN), scanMs: 3_000 };
    case "slow":
      return { ...on, scanMs: 10 * 60_000 };
    case "cached":
      return { ...on, cache: { review: cachedResult(EXTERNAL_CLEAN, "2026-11-28T09:30:00Z") } };
    case "background":
      return {
        ...on,
        installChoice: "background",
        results: { review: EXTERNAL_CLEAN, update: EXTERNAL_WARNING, skill: EXTERNAL_DANGEROUS },
        scanMs: 20_000,
      };
    default:
      return on;
  }
}

const ok = <T,>(data: T): CommandResult<T> => ({ status: "ok", data });

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** The listeners the scanner mock fires, as the backend's events. */
export type ScannerEmitters = {
  prepare: (progress: ScannerPrepareProgress) => void;
  progress: (progress: ExternalScanProgress) => void;
  background: (event: BackgroundScanEvent) => void;
  dangerous: (event: BackgroundScanDangerous) => void;
};

export type ScannerCommands = Pick<
  Commands,
  | "scannerStatus"
  | "prepareScanner"
  | "setupScanner"
  | "removePrivateUv"
  | "setScannerEnabled"
  | "setScannerInstallChoice"
  | "externalScanReview"
  | "cachedExternalScanReview"
  | "externalScanUpdate"
  | "externalScanSkill"
  | "externalScanStatuses"
  | "queueExternalScan"
  | "cancelExternalScan"
>;

export type ScannerMock = {
  commands: ScannerCommands;
  /** Queues a background scan of installed skill `id` (Install now), as `install_reviewed_skill` does; its run id. */
  queueBackground: (id: string, name: string) => string;
};

/** The scanner commands over `state`; `emit` fires the event listeners. */
export function scannerCommands(state: ScannerMockState, emit: ScannerEmitters): ScannerMock {
  // Runs in flight by id; a cancel marks one (or, with null, every run and the prepare) canceled.
  const canceledRuns = new Set<string>();
  const activeRuns = new Set<string>();
  let prepareCanceled = false;
  let preparing = false;
  // Like the backend: a null cancel while no prepare runs cancels the next one before it starts.
  let cancelPending = false;
  // The background queue: skills waiting or scanning, one run at a time.
  const queued = new Map<string, SkillExternalScanStatus>();
  let queue: Promise<void> = Promise.resolve();
  let backgroundCounter = 0;

  const status = (): ExternalScannerStatus => {
    const ready = state.availability === "ready";
    return {
      scanner: "skillspector",
      testedVersion: TESTED_VERSION,
      python: PYTHON,
      availability: state.availability,
      runtime: state.availability === "not_available" ? null : state.runtime,
      version: ready ? state.version : null,
      versionTested: !ready || state.version === TESTED_VERSION,
      enabled: state.enabled,
      timeoutSecs: state.timeoutSecs,
      snykInstalled: state.snykInstalled,
      uvSource: state.availability === "not_available" || state.runtime === "path" ? null : state.uvSource,
      privateUv: state.privateUv,
      privateUvPresent: state.privateUv !== null || state.privateUvPresent,
      setupSupported: state.setupSupported,
      installChoice: state.installChoice,
    };
  };

  const canceledError = (): CommandResult<ExternalScannerStatus> => ({
    status: "error",
    error: { code: "canceled", message: "canceled" },
  });

  /** Waits `ms` in short steps so a cancel ends it promptly; false once canceled. */
  async function step(ms: number): Promise<boolean> {
    for (let waited = 0; waited < ms && !prepareCanceled; waited += 50) {
      await sleep(50);
    }
    return !prepareCanceled;
  }

  /** uv's lines, then the uvx form ready (never turned on), as Prepare does. */
  async function prepareLines(): Promise<CommandResult<ExternalScannerStatus>> {
    for (const line of state.prepareLines) {
      if (state.prepareStepMs > 0 && !(await step(state.prepareStepMs))) {
        return canceledError();
      }
      if (prepareCanceled) {
        return canceledError();
      }
      emit.prepare({ line, received: null, total: null });
    }
    if (state.prepareError) {
      return { status: "error", error: state.prepareError };
    }
    if (state.availability !== "ready") {
      state.availability = "ready";
      state.runtime = "uvx";
      state.version = TESTED_VERSION;
    }
    return ok(status());
  }

  /** The Prepare slot Prepare and Set up share: `locked` while either runs; a kept cancel cancels it before it starts. */
  async function inSlot(
    body: () => Promise<CommandResult<ExternalScannerStatus>>,
  ): Promise<CommandResult<ExternalScannerStatus>> {
    if (preparing) {
      return { status: "error", error: { code: "locked", message: "SkillSpector is already being prepared" } };
    }
    if (cancelPending) {
      cancelPending = false;
      return canceledError();
    }
    preparing = true;
    prepareCanceled = false;
    try {
      return await body();
    } finally {
      preparing = false;
    }
  }

  /** Waits out `scanMs` in short steps (a cancel ends it promptly), reporting `progressSteps` spread over it. */
  async function scanFor(runId: string) {
    const steps = state.progressSteps;
    let reported = 0;
    const report = (upTo: number) => {
      for (; reported < Math.min(upTo, steps.length); reported += 1) {
        emit.progress({ runId, done: reported + 1, total: ANALYZER_KEYS.length, analyzer: steps[reported] });
      }
    };
    if (state.scanMs <= 0) {
      report(steps.length);
      await Promise.resolve();
      return;
    }
    // Short steps so a cancel ends the run promptly, as the backend kills the process tree.
    for (let waited = 0; waited < state.scanMs && !canceledRuns.has(runId); waited += 50) {
      await sleep(50);
      report(Math.floor(((waited + 50) * (steps.length + 1)) / state.scanMs));
    }
  }

  /**
   * One run. Without `rescan`, a result cached under `cacheKey` answers at once, as the backend reads its cache
   * (same content, version and arguments); a fresh scanned result is written there with its date.
   */
  async function run(
    answer: ExternalScanResult,
    runId: string,
    cacheKey: string | null = null,
    rescan = true,
  ): Promise<CommandResult<ExternalScanResult>> {
    if (!state.enabled) {
      return { status: "error", error: { code: "scanner_unavailable", message: "SkillSpector is off" } };
    }
    if (state.availability === "not_available") {
      return ok(externalNotScanned("not_available"));
    }
    if (state.availability === "needs_prepare") {
      return ok(externalNotScanned("not_prepared"));
    }
    const hit = cacheKey !== null && !rescan ? state.cache[cacheKey] : undefined;
    if (hit) {
      return ok(hit);
    }
    activeRuns.add(runId);
    try {
      await scanFor(runId);
      // Like the backend: turned off while the run went on, its report is dropped.
      if (!state.enabled) {
        return { status: "error", error: { code: "scanner_unavailable", message: "SkillSpector was turned off during the scan" } };
      }
      if (canceledRuns.has(runId)) {
        return ok(externalNotScanned("canceled"));
      }
      const fresh: ExternalScanResult = {
        ...answer,
        version: state.version ?? answer.version,
        cached: false,
        scannedAt: answer.status === "scanned" ? MOCK_SCANNED_AT : null,
      };
      if (cacheKey !== null && fresh.status === "scanned") {
        state.cache[cacheKey] = cachedResult(fresh);
      }
      return ok(fresh);
    } finally {
      activeRuns.delete(runId);
      canceledRuns.delete(runId);
    }
  }

  /** Where skill `id` stands: in the queue, or its cached result. */
  function skillStatus(id: string): SkillExternalScanStatus {
    const waiting = queued.get(id);
    if (waiting) {
      return waiting;
    }
    const cached = state.cache[`skill:${id}`];
    return cached ? { id, state: "scanned", runId: null, result: cached } : { id, state: "not_scanned", runId: null, result: null };
  }

  /** The background queue, as the backend's worker: queued, started, the steps, then finished or failed. */
  function queueBackground(id: string, name: string, rescan = false): string {
    const waiting = queued.get(id);
    if (waiting?.runId) {
      return waiting.runId;
    }
    backgroundCounter += 1;
    const runId = `bg-${backgroundCounter}`;
    queued.set(id, { id, state: "queued", runId, result: null });
    emit.background({ id, runId, state: "queued", result: null, error: null });
    const fail = (error: IpcError) => {
      queued.delete(id);
      emit.background({ id, runId, state: "failed", result: null, error });
    };
    queue = queue.then(async () => {
      // Canceled while it waited: already taken off the queue.
      if (queued.get(id)?.runId !== runId) {
        return;
      }
      if (!state.enabled) {
        fail({ code: "scanner_unavailable", message: "SkillSpector is off" });
        return;
      }
      queued.set(id, { id, state: "scanning", runId, result: null });
      emit.background({ id, runId, state: "started", result: null, error: null });
      const answer = await run(state.results.skill, runId, `skill:${id}`, rescan);
      if (answer.status === "error") {
        fail(answer.error);
        return;
      }
      queued.delete(id);
      emit.background({ id, runId, state: "finished", result: answer.data, error: null });
      if (answer.data.status === "scanned" && answer.data.verdict === "dangerous") {
        emit.dangerous({ id, name, runId, result: answer.data });
      }
    });
    return runId;
  }

  const commands: ScannerCommands = {
    scannerStatus: async () => ok(status()),
    prepareScanner: async () =>
      inSlot(async () => {
        if (state.availability === "not_available") {
          return { status: "error", error: { code: "scanner_unavailable", message: "uv is not on PATH" } };
        }
        return prepareLines();
      }),
    setupScanner: async () =>
      inSlot(async () => {
        if (!state.setupSupported) {
          return { status: "error", error: { code: "not_supported_on_os", message: "no uv build is pinned for this platform" } };
        }
        if (state.availability === "ready" && state.runtime === "path") {
          return { status: "error", error: { code: "scanner_unavailable", message: "SkillSpector is already set up (on PATH)" } };
        }
        // No uv found: download the pinned one into Surjection's data folder first.
        if (state.availability === "not_available") {
          const steps = Math.max(1, state.setupDownloadSteps);
          for (let index = 1; index <= steps; index += 1) {
            if (state.setupStepMs > 0 && !(await step(state.setupStepMs))) {
              return canceledError();
            }
            if (prepareCanceled) {
              return canceledError();
            }
            if (state.setupError && index === steps) {
              return { status: "error", error: state.setupError };
            }
            emit.prepare({ line: "", received: Math.round((UV_ARCHIVE_SIZE * index) / steps), total: UV_ARCHIVE_SIZE });
          }
          state.privateUv = UV_VERSION;
          state.uvSource = "private";
          state.availability = "needs_prepare";
          state.runtime = "uvx";
        }
        return prepareLines();
      }),
    removePrivateUv: async () => {
      if (preparing) {
        return { status: "error", error: { code: "locked", message: "SkillSpector is being prepared" } };
      }
      // Like the backend: a scan may run through that uv.
      if (activeRuns.size > 0) {
        return { status: "error", error: { code: "locked", message: "a SkillSpector scan is running; remove its uv once it ends" } };
      }
      state.privateUv = null;
      state.privateUvPresent = false;
      if (state.uvSource === "private") {
        state.uvSource = null;
        state.availability = "not_available";
        state.runtime = null;
        state.version = null;
      }
      return ok(status());
    },
    setScannerEnabled: async (enabled) => {
      state.enabled = enabled;
      if (!enabled) {
        activeRuns.forEach((id) => canceledRuns.add(id));
      }
      return ok(status());
    },
    setScannerInstallChoice: async (choice) => {
      state.installChoice = choice;
      return ok(null);
    },
    externalScanReview: async (_token, runId, rescan) => run(state.results.review, runId, "review", rescan),
    cachedExternalScanReview: async () => ok(state.enabled && state.availability === "ready" ? (state.cache.review ?? null) : null),
    // The update's content isn't the installed one: its cached result doesn't describe the skill yet.
    externalScanUpdate: async (_id, _latest, runId) => run(state.results.update, runId),
    externalScanSkill: async (id, runId, rescan) => run(state.results.skill, runId, `skill:${id}`, rescan),
    externalScanStatuses: async (ids) => ok(ids.map(skillStatus)),
    queueExternalScan: async (id, rescan) =>
      state.enabled
        ? ok(queueBackground(id, id, rescan))
        : { status: "error", error: { code: "scanner_unavailable", message: "SkillSpector is off" } },
    cancelExternalScan: async (runId) => {
      if (runId === null) {
        activeRuns.forEach((id) => canceledRuns.add(id));
        prepareCanceled = true;
        if (!preparing) {
          cancelPending = true;
        }
      } else if (activeRuns.has(runId)) {
        canceledRuns.add(runId);
      } else {
        // Like the backend: a job still waiting is taken off the queue, with a final event.
        const waiting = [...queued.values()].find((entry) => entry.runId === runId && entry.state === "queued");
        if (waiting) {
          queued.delete(waiting.id);
          emit.background({ id: waiting.id, runId, state: "finished", result: externalNotScanned("canceled"), error: null });
        }
      }
      return ok(null);
    },
  };

  return { commands, queueBackground: (id, name) => queueBackground(id, name) };
}
