// Explicit mock transport (SPEC 4.3, 19 item 8): typed against the generated
// bindings, used only by tests and by `npm run dev:mock`. Values are
// synthetic; nothing here reads the real machine. Every command answers with
// a fixed default; a test overrides the commands it cares about through
// `commands`.

import type { AnalyzedInput, ServerDraft } from "@/ipc/bindings";
import type {
  AgentSkillStatus,
  AppInfo,
  ApplyRun,
  ChangeResult,
  ClientInfo,
  DataHome,
  IpcError,
  PendingPlan,
  ProjectRow,
  ProviderEntry,
  RemotesOverview,
  ScanResult,
  ServerList,
  EjectPlanView,
  EjectStatusView,
  SkillAdoptChoice,
  SkillAdoptResult,
  SkillAdoptedFolder,
  SkillChange,
  SkillClient,
  SkillInstalled,
  SkillInstallReview,
  SkillList,
  ToolInfo,
  McpDraft,
  McpSourceReview,
  SourceTrustInfo,
  UnmanagedSkills,
  SkillUpdateCheck,
  McpUpdateCheck,
  TrustGrantArg,
  McpCheckoutReview,
  BackgroundScanDangerous,
  BackgroundScanEvent,
  ExternalScanProgress,
  ExternalScanResult,
  ScannerPrepareProgress,
  ScanVerdict,
} from "@/ipc/bindings";
import type { CommandResult, Commands, Transport } from "@/ipc/transport";
import { catalogCommands, defaultCatalogState, type CatalogMockState } from "@/test/catalogData";
import { defaultScannerState, scannerCommands, type ScannerMockState } from "@/test/scannerData";

export type MockTransportOptions = {
  appInfo?: AppInfo;
  /** What `listProjects` answers (default none). */
  projects?: ProjectRow[];
  dataHome?: CommandResult<DataHome>;
  isMaximized?: boolean;
  /** Replaces the default answer of these commands. */
  commands?: Partial<Commands>;
  /** Seeds the catalog mock (M45): online setting, catalogs, how each answers. */
  catalogs?: Partial<CatalogMockState>;
  /** Seeds the external scanner mock (M50, M51, M52): availability, switch, scan answers, Prepare, Set up, the private uv. */
  scanner?: Partial<ScannerMockState>;
};

export type MockInvocation = {
  command: keyof Commands;
  args: unknown[];
};

export type MockTransport = Transport & {
  /** Command accessors called, in order. */
  readonly calls: (keyof Commands)[];
  /** Commands called with their arguments, in order. */
  readonly invocations: MockInvocation[];
  /** Window controls called, in order. */
  readonly windowCalls: string[];
  /** Fires the resize listeners, as a real window resize would. */
  resize(): void;
  /** Fires the focus listeners, as the window gaining focus would. */
  focus(): void;
  /** Fires the drift watcher's listeners, as an outside file change would. */
  changeTargets(): void;
  /** Fires a SkillSpector progress event, as a run's analyzer step would (1.3.0). */
  scanProgress(progress: ExternalScanProgress): void;
  /** Fires a background queue event (1.3.0). */
  backgroundScan(event: BackgroundScanEvent): void;
  /** Fires the dangerous background result event (1.3.0). */
  backgroundScanDangerous(event: BackgroundScanDangerous): void;
};

export const MOCK_APP_INFO: AppInfo = { version: "0.0.0-mock", platform: "linux" };

// Paths arrive under their placeholder roots, as the backend sends them.
export const MOCK_DATA_HOME: DataHome = { path: "%LOCALAPPDATA%/Surjection", source: "env_var" };

/** A synthetic diagnostic report (the real one comes from the core, redacted). */
export const MOCK_DIAGNOSTIC_REPORT = [
  "# Surjection diagnostic report",
  "",
  "Generated 2026-01-01T00:00:00Z.",
  "",
  "## Version",
  "",
  "- Program: surjection-app/0.0.0-mock",
  "- OS: windows (x86_64)",
  "- Install channel: development build",
  "",
].join("\n");

export const MOCK_CLIENTS: ClientInfo[] = [
  { id: "claude-code", name: "Claude Code", detected: true, supported: true },
  { id: "codex", name: "Codex", detected: true, supported: true },
  { id: "cursor", name: "Grok Build", detected: false, supported: true },
  { id: "claude-desktop", name: "Claude Desktop", detected: false, supported: false },
];

export const MOCK_SERVER_LIST: ServerList = { servers: [], clients: MOCK_CLIENTS, warnings: [] };

/**
 * The mock of core's `suggest_id` (1.2.0): a URL names the server after its host (without `www.`, `mcp.` and the
 * top-level domain), a command after its package (scope and version dropped), anything else after its words;
 * lowercase `a-z0-9._-`, 1 to 64, starting with a letter or digit. `taken` ids get `-2`, `-3`.
 */
export function mockSuggestId(text: string, taken: readonly string[] = []): string {
  const trimmed = text.trim();
  let base = trimmed;
  const url = /^https?:\/\/([^/?#]+)/i.exec(trimmed);
  if (url) {
    const labels = url[1].toLowerCase().replace(/:\d+$/, "").split(".");
    while (labels.length > 1 && (labels[0] === "www" || labels[0] === "mcp")) {
      labels.shift();
    }
    base = (labels.length > 1 ? labels.slice(0, -1) : labels).join("-");
  } else if (/^(npx|uvx|bunx|node|python3?|docker|pnpm|deno)\b/.test(trimmed)) {
    const words = trimmed.split(/\s+/).slice(1).filter((word) => !word.startsWith("-"));
    const pkg = words.find((word) => word !== "dlx" && word !== "run") ?? trimmed.split(/\s+/)[0];
    base = pkg.replace(/^@/, "").replace(/@[^/]*$/, "").replace(/\//g, "-");
  }
  const slug = base
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/-{2,}/g, "-")
    .replace(/^[^a-z0-9]+/, "")
    .replace(/[-._]+$/, "")
    .slice(0, 64) || "server";
  if (!taken.includes(slug)) {
    return slug;
  }
  let n = 2;
  while (taken.includes(`${slug}-${n}`)) {
    n += 1;
  }
  return `${slug}-${n}`;
}

/** Detected clients that have an MCP config here: the mock's `default_clients_for` (every transport fits). */
export function mockDefaultClients(clients: readonly ClientInfo[]): string[] {
  return clients.filter((client) => client.detected && client.supported).map((client) => client.id);
}

function draftOf(fields: Partial<ServerDraft> & Pick<ServerDraft, "id" | "transport">): ServerDraft {
  return {
    displayName: null,
    description: null,
    command: null,
    args: [],
    url: null,
    cwd: null,
    env: [],
    headers: [],
    clients: { allDetected: false, clients: [] },
    delivery: null,
    toolsAllow: [],
    toolsDeny: [],
    ...fields,
  };
}

const NO_ANALYSIS = { draft: null, snippet: null, repository: null, folder: null, existing: [] };

/**
 * The mock of `analyze_server_input` (1.2.0), the detection rules of the review: a repository URL, a remote URL
 * (SSE when the path ends in `/sse`), a snippet (through `convert`, so a test's `convertSnippet` answers), a
 * command line, or nothing usable. `existing` lists client entries already pointing at the same thing.
 */
export async function mockAnalyzeInput(
  text: string,
  convert: Commands["convertSnippet"],
  clients: readonly ClientInfo[],
  existing: (draft: ServerDraft) => AnalyzedInput["existing"] = () => [],
): Promise<CommandResult<AnalyzedInput>> {
  const trimmed = text.trim();
  const defaults = mockDefaultClients(clients);
  if (/^(https?:\/\/)?(www\.)?(github\.com|gitlab\.com)\/[^/\s]+\/[^/\s]+/i.test(trimmed) || /\.git$/i.test(trimmed)) {
    const url = trimmed.startsWith("http") ? trimmed : `https://${trimmed}`;
    return ok({ ...NO_ANALYSIS, kind: "repository", repository: { url }, message: "Git repository" });
  }
  if (/^https?:\/\/\S+$/i.test(trimmed)) {
    const transport = /\/sse\/?$/i.test(trimmed) ? "sse" : "http";
    const draft = draftOf({
      id: mockSuggestId(trimmed),
      transport,
      url: trimmed,
      clients: { allDetected: false, clients: defaults },
    });
    return ok({
      ...NO_ANALYSIS,
      kind: "url",
      draft,
      existing: existing(draft),
      message: transport === "sse" ? "Remote server (SSE)" : "Remote server (Streamable HTTP)",
    });
  }
  if (/^[[{]/.test(trimmed) || /^\[mcp_servers/.test(trimmed) || /^mcpServers\s*:/m.test(trimmed)) {
    const converted = await convert(trimmed);
    if (converted.status === "error") {
      return converted;
    }
    return ok({ ...NO_ANALYSIS, kind: "snippet", snippet: converted.data, message: "Config snippet" });
  }
  if (/^(npx|uvx|bunx|node|python3?|docker|pnpm|deno)\s+\S/.test(trimmed) || /^([.~]|[A-Za-z]:)?[\\/]\S/.test(trimmed)) {
    const [command, ...args] = trimmed.split(/\s+/);
    const draft = draftOf({
      id: mockSuggestId(trimmed),
      transport: "stdio",
      command,
      args,
      clients: { allDetected: false, clients: defaults },
    });
    return ok({ ...NO_ANALYSIS, kind: "command", draft, existing: existing(draft), message: "Local command (stdio)" });
  }
  return ok({ ...NO_ANALYSIS, kind: "unknown", message: "Not recognized" });
}

export const MOCK_APPLY_RUN: ApplyRun = {
  applyId: "01MOCKAPPLY0000000000000000",
  outcome: "ok",
  status: "done",
  recorded: true,
  filesWritten: 1,
  unresolved: 0,
  files: [],
  warnings: [],
};

export const MOCK_CHANGE: ChangeResult = { commit: "0000000000000000000000000000000000000001", apply: MOCK_APPLY_RUN };

export const MOCK_PENDING_PLAN: PendingPlan = {
  applyMode: "instant",
  files: [],
  pending: 0,
  writes: 0,
  unresolved: 0,
  warnings: [],
};

export const MOCK_TOOLS: ToolInfo[] = [
  {
    id: "claude-code",
    name: "Claude Code",
    tier: "a",
    detected: true,
    supported: true,
    readOnly: false,
    userFiles: [{ path: "~/.claude.json", exists: true, readOnly: null }],
    projectFiles: ["<P>/.mcp.json"],
    privateProjectTarget: true,
    transports: { stdio: true, http: true, sse: true },
    envRefs: true,
    restartRequired: false,
    warnings: [],
    homepage: null,
  },
];

/** No remote and the first run's step answered: Settings shows "No backup remote". */
export const MOCK_REMOTES: RemotesOverview = {
  remotes: [],
  offerBackupRemote: false,
  gitFound: true,
  ghFound: false,
  autoTagRetentionDays: 90,
};

export const MOCK_PROVIDERS: ProviderEntry[] = [
  { kind: "env", state: "available", version: null, backend: null, features: [] },
  { kind: "keyring", state: "available", version: null, backend: "Mock keyring", features: [] },
  {
    kind: "onepassword",
    state: "unavailable",
    version: null,
    backend: null,
    features: [
      { feature: "item_read", available: false },
      { feature: "environments", available: false },
      { feature: "environment_listing", available: false },
    ],
  },
];

export function ok<T>(data: T): CommandResult<T> {
  return { status: "ok", data };
}

export function mockIpcError(error: IpcError): CommandResult<never> {
  return { status: "error", error };
}

/** Six clients with skill folders (SPEC 7.6), Claude Code and Codex detected. */
export const MOCK_SKILL_CLIENTS: SkillClient[] = [
  { id: "claude-code", name: "Claude Code", detected: true, readOnly: null },
  { id: "omp", name: "omp", detected: false, readOnly: null },
  { id: "codex", name: "Codex", detected: true, readOnly: null },
  { id: "pi", name: "Pi", detected: false, readOnly: null },
  { id: "copilot", name: "GitHub Copilot", detected: false, readOnly: null },
  { id: "cursor", name: "Grok Build", detected: false, readOnly: null },
];

export const MOCK_SKILL_LIST: SkillList = {
  skills: [],
  clients: MOCK_SKILL_CLIENTS,
  project: null,
  agentsCli: null,
  sizeWarning: null,
};

export const MOCK_SKILL_CHANGE: SkillChange = {
  commit: MOCK_CHANGE.commit,
  links: { notes: [], warnings: [], needsAttention: false },
};

/** Settings > Agent integration (M46): not installed, omp and Claude Code detected. */
export const MOCK_AGENT_SKILL_STATUS: AgentSkillStatus = {
  bundledVersion: "0.0.0-mock",
  copy: null,
  taken: false,
  clients: [
    { id: "omp", name: "oh-my-pi", detected: true, enabled: false },
    { id: "claude-code", name: "Claude Code", detected: true, enabled: false },
    { id: "codex", name: "Codex", detected: false, enabled: false },
  ],
};

/**
 * Settings > Stop managing (M57): the preview of handing everything back. Claude Code's entry is
 * rewritten to read GITHUB_TOKEN, Claude Desktop's needs a value pasted by hand, a skill link
 * becomes a copy and the Surjection agent skill is removed.
 */
export const MOCK_EJECT_PLAN: EjectPlanView = {
  ejectId: null,
  executed: false,
  failed: false,
  all: true,
  clients: [
    {
      id: "claude-code",
      name: "Claude Code",
      kept: ["filesystem"],
      rewritten: ["github"],
      needsEnv: ["github"],
      needsManual: [],
      left: [],
      gone: [],
      usesDataFolder: [],
    },
    {
      id: "claude-desktop",
      name: "Claude Desktop",
      kept: [],
      rewritten: ["github"],
      needsEnv: [],
      needsManual: ["github"],
      left: [],
      gone: [],
      usesDataFolder: [],
    },
  ],
  files: [
    { file: "~/.claude.json", clients: ["claude-code"], project: null, outcome: "planned", readOnly: null, error: null },
    {
      file: "%APPDATA%/Claude/claude_desktop_config.json",
      clients: ["claude-desktop"],
      project: null,
      outcome: "planned",
      readOnly: null,
      error: null,
    },
  ],
  skills: [
    {
      client: "claude-code",
      clientName: "Claude Code",
      skillId: "code-review",
      path: "~/.claude/skills/code-review",
      action: "copy",
      done: false,
      readOnly: null,
      error: null,
    },
    {
      client: "claude-code",
      clientName: "Claude Code",
      skillId: "surjection",
      path: "~/.claude/skills/surjection",
      action: "remove",
      done: false,
      readOnly: null,
      error: null,
    },
  ],
  // Display names, as the app's IPC view has them (the CLI's JSON keeps ids).
  env: [{ name: "GITHUB_TOKEN", secret: "GITHUB_TOKEN", entries: ["Claude Code: github"] }],
  manual: [
    {
      client: "claude-desktop",
      clientName: "Claude Desktop",
      entry: "github",
      file: "%APPDATA%/Claude/claude_desktop_config.json",
      field: "env",
      key: "GITHUB_PERSONAL_ACCESS_TOKEN",
      secret: "GITHUB_TOKEN",
      conflictsWith: null,
    },
  ],
  conflicts: [],
  stillNeedSurjection: [],
  userVariables: [],
  dataFolder: "%LOCALAPPDATA%/Surjection",
};

/** A scan without findings (M40). */
export const MOCK_SCAN_CLEAN: ScanResult = {
  verdict: "clean",
  findings: [],
  rulesVersion: 1,
  cached: false,
  customRules: false,
  warnings: [],
};

export const MOCK_SKILL_INSTALLED: SkillInstalled = {
  id: "repo-notes",
  name: "repo-notes",
  commit: MOCK_CHANGE.commit,
  sourceCommit: null,
  renamedFrom: null,
  links: null,
  warnings: [],
  scan: MOCK_SCAN_CLEAN,
  external: null,
  backgroundScan: null,
};

/** What `review_git_skill` / `review_local_skill` answer by default. */
export const MOCK_SKILL_REVIEW: SkillInstallReview = {
  token: "review-1",
  name: "repo-notes",
  files: [{ path: "SKILL.md", bytes: 120 }],
  source: { kind: "git", url: "https://github.com/acme/skills", path: null, gitRef: "main", commit: "3f2a9c1" },
  scan: MOCK_SCAN_CLEAN,
  trust: null,
  movedTrust: null,
};

/** A first-time git source the trust dialog asks about (M39, M42). */
export const MOCK_TRUST_ASK: SourceTrustInfo = {
  display: "github.com/acme/skills",
  official: false,
  scopes: [
    { scope: "repo", display: "github.com/acme/skills" },
    { scope: "owner", display: "github.com/acme/*" },
  ],
  state: { kind: "ask", reason: "first_time", lapse: null },
  installedSkills: [],
  change: null,
  insecure: false,
};

/** One stdio server drafted from a registry `server.json` (M41, M42). */
export const MOCK_MCP_DRAFT: McpDraft = {
  key: "draft-1",
  trust: null,
  kind: "registry",
  file: "server.json",
  converter: "registry",
  entry: "packages[0]",
  draft: {
    id: "weather",
    displayName: "Weather",
    description: null,
    transport: "stdio",
    command: "npx",
    args: ["-y", "@acme/weather-mcp@1.2.0"],
    url: null,
    cwd: null,
    env: [{ key: "WEATHER_API_KEY", value: "${secret:WEATHER_API_KEY}" }],
    headers: [],
    clients: { allDetected: false, clients: [] },
    delivery: null,
    toolsAllow: [],
    toolsDeny: [],
  },
  launch: "npx -y @acme/weather-mcp@1.2.0",
  launchLines: [{ os: null, line: "npx -y @acme/weather-mcp@1.2.0" }],
  pinned: true,
  inputs: [
    { field: "env.WEATHER_API_KEY", description: null, secret: true, required: true, alias: "WEATHER_API_KEY", valueDropped: false },
  ],
  runsRepoCode: false,
  checkout: false,
  setup: [],
  alsoIn: [],
  scan: MOCK_SCAN_CLEAN,
};

/** What `review_mcp_git_source` / `review_mcp_local_source` answer by default. */
export const MOCK_MCP_REVIEW: McpSourceReview = {
  token: "mcp-review-1",
  source: { kind: "git", url: "https://github.com/acme/weather-mcp", folder: null, path: null, gitRef: null, commit: "3f2a9c1", catalog: null, version: null },
  drafts: [MOCK_MCP_DRAFT],
  skipped: [],
  trust: null,
  movedTrust: null,
  skippedFolders: [],
  scan: MOCK_SCAN_CLEAN,
};

/**
 * What `adopt_skills` answers for `scan` and `choices`, by the core's rules
 * (M32): a picked content is adopted and other contents differ; "both"
 * adopts every content, the others as `name-<client>`; a skip is skipped;
 * a name with several contents and no choice is a conflict, which (like a
 * kept folder) needs attention. Every adopted folder goes to the trash.
 */
export function mockAdoptResult(scan: UnmanagedSkills, choices: SkillAdoptChoice[]): SkillAdoptResult {
  const folders: SkillAdoptedFolder[] = [];
  const added: string[] = [];
  for (const candidate of scan.candidates) {
    const action = choices.find((choice) => choice.name === candidate.name)?.action ?? null;
    const primary = action?.kind === "pick" ? action.variant : action?.kind === "both" ? action.primary : null;
    for (const variant of candidate.variants) {
      const renamed = action?.kind === "both" && variant.hash !== primary && variant.folders[0]
        ? `${candidate.name}-${variant.folders[0].client}`
        : null;
      const skillId = primary === null ? null : variant.hash === primary ? candidate.name : renamed;
      if (skillId && !variant.inStore && !added.includes(skillId)) {
        added.push(skillId);
      }
      for (const folder of variant.folders) {
        const status: SkillAdoptedFolder["status"] = primary === null
          ? action === null && candidate.conflict ? "conflict" : "skipped"
          : skillId ? "adopted" : "differs";
        folders.push({
          client: folder.client,
          name: candidate.name,
          path: folder.path,
          skillId,
          status,
          trash: status === "adopted" ? `%LOCALAPPDATA%/Surjection/backups/trash/20261123T101500Z-${folder.client}-${candidate.name}` : null,
          error: null,
        });
      }
    }
  }
  return {
    commit: added.length > 0 ? MOCK_CHANGE.commit : null,
    added,
    reused: [],
    folders,
    problems: scan.problems,
    links: MOCK_SKILL_CHANGE.links,
    needsAttention: folders.some((folder) => folder.status === "conflict" || folder.status === "kept"),
  };
}

/** A scan the gates read: the built-in scan, or an external one that ran (`scanned`). */
type GateScan = { verdict: ScanVerdict } | null;

/** What a review or an update check asks of the install, save or update that follows it. */
type MockGate = { trust: SourceTrustInfo | null; movedTrust: SourceTrustInfo | null; scans: GateScan[] };

/** An external scan as the gate sees it: only a scan that ran can block (M47). */
function externalGateScan(result: ExternalScanResult): GateScan {
  return result.status === "scanned" ? result : null;
}

/** The commands whose answers the mock remembers for the gates. */
const RECORDED: Record<string, true> = {
  reviewGitSkill: true,
  reviewLocalSkill: true,
  reviewMcpGitSource: true,
  reviewMcpLocalSource: true,
  reviewCatalogSkill: true,
  reviewCatalogMcp: true,
  checkSkillUpdates: true,
  checkMcpSourceUpdate: true,
  reviewMcpCheckout: true,
  externalScanReview: true,
  cachedExternalScanReview: true,
  externalScanUpdate: true,
  setScannerEnabled: true,
};

/**
 * The backend's gates (M39 trust, then M40 scan): a block refuses, an
 * untrusted source needs its own grant, a dangerous verdict needs
 * `allowDangerous`. Null: let through (also for content no review or check
 * of this transport described).
 */
function gateRefusal(
  gate: MockGate | undefined,
  trust: TrustGrantArg | null,
  movedTrust: TrustGrantArg | null,
  allowDangerous: boolean,
): CommandResult<never> | null {
  if (!gate) {
    return null;
  }
  for (const [info, grant] of [
    [gate.trust, trust],
    [gate.movedTrust, movedTrust],
  ] as const) {
    if (info?.state.kind === "blocked") {
      return mockIpcError({ code: "source_blocked", message: `${info.display} is blocked` });
    }
    if (info?.state.kind === "ask" && grant === null) {
      return mockIpcError({ code: "source_trust_required", message: `${info.display} is not trusted` });
    }
  }
  if (!allowDangerous && gate.scans.some((scan) => scan?.verdict === "dangerous")) {
    return mockIpcError({ code: "scan_blocked", message: "found dangerous findings" });
  }
  return null;
}

export function createMockTransport(options: MockTransportOptions = {}): MockTransport {
  const calls: (keyof Commands)[] = [];
  const invocations: MockInvocation[] = [];
  const windowCalls: string[] = [];
  const resizeListeners = new Set<() => void>();
  const focusListeners = new Set<() => void>();
  const targetListeners = new Set<() => void>();
  const scannerListeners = new Set<(progress: ScannerPrepareProgress) => void>();
  const progressListeners = new Set<(progress: ExternalScanProgress) => void>();
  const backgroundListeners = new Set<(event: BackgroundScanEvent) => void>();
  const dangerousListeners = new Set<(event: BackgroundScanDangerous) => void>();
  /** `listen` for one payload type: resolves to the unsubscribe, as Tauri's does. */
  const listen =
    <T,>(listeners: Set<(payload: T) => void>) =>
    async (handler: (payload: T) => void) => {
      listeners.add(handler);
      return () => {
        listeners.delete(handler);
      };
    };
  const fire = <T,>(listeners: Set<(payload: T) => void>, payload: T) => listeners.forEach((listener) => listener(payload));
  const subscribe = (listeners: Set<() => void>) => async (handler: () => void) => {
    listeners.add(handler);
    return () => {
      listeners.delete(handler);
    };
  };
  let isMaximized = options.isMaximized ?? false;
  // Settings > Stop managing (M57): the active eject run, set by `ejectRun`.
  let ejected: EjectStatusView | null = null;
  // What the reviews and update checks this transport answered asked for (whoever answered them: a
  // default or an override), so the default installs, saves and updates refuse like the backend.
  const skillReviews = new Map<string, MockGate>();
  // Like the backend, a review's external scan holds the review until it settles: its install waits for it.
  const reviewLocks = new Map<string, Promise<unknown>>();
  const mcpReviews = new Map<string, McpSourceReview>();
  const skillChecks = new Map<string, MockGate>();
  const mcpChecks = new Map<string, MockGate>();
  const mcpCheckouts = new Map<string, MockGate>();
  const catalogState: CatalogMockState = { ...defaultCatalogState(), ...options.catalogs };
  // The cache is written as scans finish: a copy, so a seeded object stays as the test wrote it.
  const scannerSeed = { ...defaultScannerState(), ...options.scanner };
  const scannerState: ScannerMockState = { ...scannerSeed, cache: { ...scannerSeed.cache } };
  const scanner = scannerCommands(scannerState, {
    prepare: (progress) => fire(scannerListeners, progress),
    progress: (progress) => fire(progressListeners, progress),
    background: (event) => fire(backgroundListeners, event),
    dangerous: (event) => fire(dangerousListeners, event),
  });
  /** The clients `listServers` answers (an override's too), for the add-flow defaults. */
  const listedClients = async (): Promise<ClientInfo[]> => {
    const list = await merged.listServers();
    return list.status === "ok" ? list.data.clients : MOCK_CLIENTS;
  };

  const defaults: Commands = {
    ...catalogCommands(catalogState, { mcp: MOCK_MCP_REVIEW, skill: MOCK_SKILL_REVIEW }),
    ...scanner.commands,
    appInfo: async () => options.appInfo ?? MOCK_APP_INFO,
    dataHome: async () => options.dataHome ?? ok(MOCK_DATA_HOME),
    dataFolderCheck: async () => ok(null),
    copyDiagnosticReport: async () => ok({ copied: true, report: MOCK_DIAGNOSTIC_REPORT }),
    listServers: async () => ok(MOCK_SERVER_LIST),
    getServer: async (id) => mockIpcError({ code: "not_found", message: `server ${id} does not exist` }),
    saveServer: async () => ok(MOCK_CHANGE),
    saveServerToml: async () => ok(MOCK_CHANGE),
    serverDraftToToml: async (_draft, text) => ok(text),
    serverTomlToDraft: async () => mockIpcError({ code: "parse_error", message: "not mocked" }),
    removeServers: async () => ok(MOCK_CHANGE),
    setServerClients: async () => ok(MOCK_CHANGE),
    previewServer: async () => ok([]),
    convertSnippet: async () => ok([]),
    savePastedServer: async () => ok(MOCK_CHANGE),
    discardPaste: async () => ok(null),
    analyzeServerInput: async (text) => mockAnalyzeInput(text, merged.convertSnippet, await listedClients()),
    suggestServerId: async (text) => ok(mockSuggestId(text)),
    defaultClientsFor: async () => ok(mockDefaultClients(await listedClients())),
    checkServerAddress: async (url) => {
      const host = new URL(url).host;
      return ok({ outcome: "open", host, status: 200, oauth: null, detail: `${host} answered as an MCP server without credentials.` });
    },
    answerAddressCheckHost: async () => ok(null),
    addressCheckHosts: async () => ok([]),
    clearAddressCheckHost: async () => ok(null),
    clientSignIn: async () => ok([]),
    runClientSignIn: async () => ok({ started: true, detail: "" }),
    listSecretAliases: async () => ok([]),
    pendingPlan: async () => ok(MOCK_PENDING_PLAN),
    runApply: async () => ok(MOCK_CHANGE),
    listAppliedRuns: async () => ok([]),
    undoApply: async (applyId) =>
      ok({
        applyId,
        restored: [],
        tag: "auto/pre-rollback/mock",
        commit: null,
        apply: MOCK_APPLY_RUN,
        unavailableOriginals: [],
      }),
    pendingStoreChanges: async () => ok([]),
    discardPending: async (entities) =>
      ok({ discarded: entities ?? [], commit: MOCK_CHANGE.commit, tag: "auto/pre-restore/mock" }),
    recheckTargets: async () => ok(null),
    listTools: async () => ok(MOCK_TOOLS),
    revealToolFolder: async () => ok(null),
    openToolHomepage: async () => ok(null),
    openHelp: async () => ok(null),
    scanImport: async () => ok({ candidates: [], warnings: [] }),
    applyImport: async () =>
      ok({
        imported: [],
        definitionOnly: [],
        skipped: [],
        secrets: [],
        change: MOCK_CHANGE,
        backupsWithOldValues: [],
        oldValuesInFiles: [],
      }),
    purgeImportBackups: async (applyId) => ok({ applyId, removed: [], notDeleted: [], failed: [] }),
    unmanagedSummary: async () => ok({ groups: [], total: 0, new: 0 }),
    newUnmanaged: async () => ok({ groups: [], total: 0, new: 0 }),
    acknowledgeUnmanaged: async () => ok(0),
    scanUnmanagedSkills: async () => ok({ candidates: [], problems: [] }),
    adoptSkills: async () =>
      ok({
        commit: null,
        added: [],
        reused: [],
        folders: [],
        problems: [],
        links: { notes: [], warnings: [], needsAttention: false },
        needsAttention: false,
      }),
    discoverProjects: async () => ok({ candidates: [], warnings: [] }),
    addDiscoveredProjects: async () => ok({ commit: null, added: [], failed: [] }),
    listProjects: async () => ok(options.projects ?? []),
    pickProjectFolder: async () => ok(null),
    addProject: async () => ok({ id: "mock-a1b2", trust: "untrusted", commit: MOCK_CHANGE.commit, apply: null }),
    initProject: async () => ok({ id: "mock-a1b2", trust: "trusted", ...MOCK_CHANGE }),
    reviewProject: async (id) => mockIpcError({ code: "not_found", message: `project ${id} is not mocked` }),
    trustProject: async (id) => ok({ id, trust: "trusted", ...MOCK_CHANGE }),
    removeProject: async () => ok(MOCK_CHANGE),
    applyProjectFiles: async () => ok(MOCK_CHANGE),
    revealProjectFolder: async () => ok(null),
    listProjectServers: async (id) => mockIpcError({ code: "not_found", message: `project ${id} is not mocked` }),
    getProjectServer: async (_id, name) => mockIpcError({ code: "not_found", message: `server ${name} is not mocked` }),
    saveProjectServer: async () => ok(MOCK_CHANGE),
    removeProjectServer: async () => ok(MOCK_CHANGE),
    setProjectServerClients: async () => ok(MOCK_CHANGE),
    effectiveMatrix: async (id) => mockIpcError({ code: "not_found", message: `project ${id} is not mocked` }),
    resolverDetail: async () => mockIpcError({ code: "not_found", message: "entry not mocked" }),
    resolveEntry: async () => ok(MOCK_CHANGE),
    listHistory: async () => ok([]),
    commitDetail: async (id) => mockIpcError({ code: "not_found", message: `commit ${id} is not mocked` }),
    listTags: async () => ok([]),
    createTag: async (name, commit) =>
      ok({ name, kind: "user", commit: commit ?? MOCK_CHANGE.commit!, message: null, time: null }),
    deleteTag: async () => ok(null),
    restorePreview: async (rev) =>
      ok({ target: rev, shortId: rev.slice(0, 7), added: [], changed: [], removed: [], files: [], sharedManifests: [], unplaced: [] }),
    restoreStoreVersion: async () =>
      ok({ tag: "auto/pre-restore/mock", commit: MOCK_CHANGE.commit, files: [], manifests: [] }),
    listFileBackups: async () => ok([]),
    restoreClientFiles: async () => ok([]),
    listMergeConflicts: async () => ok([]),
    saveVersionZip: async () => ok(false),
    remotesOverview: async () => ok(MOCK_REMOTES),
    dismissBackupRemoteOffer: async () => ok(null),
    /* M58: an existing setup by default; tests and `?firstrun=` turn the welcome on. */
    firstRunState: async () => ok({ showWelcome: false, skilldockFound: false }),
    dismissWelcome: async () => ok(null),
    pickRemoteFolder: async () => ok(null),
    addFolderRemote: async () => mockIpcError({ code: "not_found", message: "not mocked" }),
    addGitRemote: async () => mockIpcError({ code: "not_found", message: "not mocked" }),
    removeRemote: async (name) => ok({ name, tokenDeleted: false }),
    setRemoteToken: async () => ok(null),
    clearRemoteToken: async () => ok(false),
    pushRemotes: async () => ok([]),
    pullRemotes: async () => ok([]),
    listRestoreMachines: async () => ok({ direct: false, machines: [], artifactsIgnored: 0 }),
    restoreFromRemote: async () => mockIpcError({ code: "not_found", message: "not mocked" }),
    secretProviders: async () => ok(MOCK_PROVIDERS),
    secretsOverview: async () =>
      ok({ aliases: [], undefined: [], environment: null, opAccount: null, serviceAccountSet: false, userEnvSupported: false }),
    checkSecrets: async () => ok([]),
    setSecretReference: async () => ok(MOCK_CHANGE),
    setSecretKeyringValue: async () => ok(MOCK_CHANGE),
    clearSecretKeyringValue: async () => ok(false),
    setOpServiceAccount: async () => ok(null),
    clearOpServiceAccount: async () => ok(false),
    listOpEnvironment: async () => ok({ names: null }),
    mapOpEnvironment: async () => ok({ mapped: [], kept: [], replaced: null, change: MOCK_CHANGE }),
    setOpAccount: async () => ok(MOCK_CHANGE),
    setSecretUserVariable: async (alias, name) =>
      ok({ name: name ?? alias, replaced: false, broadcastFailed: false, change: MOCK_CHANGE }),
    removeSecretUserVariable: async (alias, toKeyring) =>
      ok({ name: alias, deleted: true, movedToKeyring: toKeyring, servers: [], broadcastFailed: false, change: toKeyring ? MOCK_CHANGE : null }),
    listSkills: async () => ok(MOCK_SKILL_LIST),
    listSkillToolDirs: async () => ok([]),
    pickSkillSource: async () => ok(null),
    installLocalSkill: async () => ok(MOCK_SKILL_INSTALLED),
    installGitSkill: async () => ok(MOCK_SKILL_INSTALLED),
    reviewGitSkill: async () => ok(MOCK_SKILL_REVIEW),
    reviewLocalSkill: async () => ok({ ...MOCK_SKILL_REVIEW, source: { kind: "local", url: null, path: null, gitRef: null, commit: null } }),
    // Install now (1.3.0): with SkillSpector on and no report on the review, the installed skill is queued.
    installReviewedSkill: async (token, _id, _renameIfTaken, allowDangerous, trust, movedTrust, external) => {
      await reviewLocks.get(token);
      const gate = skillReviews.get(token);
      const refused = gateRefusal(gate, trust, movedTrust, allowDangerous);
      if (refused) {
        return refused;
      }
      scannerState.installChoice = external;
      const queue = external === "background" && scannerState.enabled && scannerState.availability === "ready" && !gate?.scans[1];
      const installed = MOCK_SKILL_INSTALLED;
      return ok({ ...installed, backgroundScan: queue ? scanner.queueBackground(installed.id, installed.name) : null });
    },
    discardSkillReview: async () => ok(null),
    listSources: async () => ok([]),
    checkSourceTrust: async () => ok(MOCK_TRUST_ASK),
    revokeSource: async () => ok(MOCK_CHANGE.commit),
    blockSource: async () => ok(MOCK_CHANGE.commit),
    blockSourceUrl: async () => ok(MOCK_CHANGE.commit),
    reviewMcpGitSource: async () => ok(MOCK_MCP_REVIEW),
    reviewMcpLocalSource: async () =>
      ok({ ...MOCK_MCP_REVIEW, source: { kind: "local", url: null, folder: "~/code/weather", path: null, gitRef: null, commit: null, catalog: null, version: null } }),
    saveMcpSourceDrafts: async (token, picks, trust, movedTrust, allowDangerous) => {
      const review = mcpReviews.get(token);
      const gate = review && {
        trust: review.trust,
        movedTrust: review.movedTrust,
        scans: [review.scan, ...review.drafts.filter((draft) => picks.some((pick) => pick.key === draft.key)).map((draft) => draft.scan)],
      };
      return (
        gateRefusal(gate, trust, movedTrust, allowDangerous) ??
        ok({ ids: picks.map((pick) => pick.draft.id), change: MOCK_CHANGE, scan: MOCK_SCAN_CLEAN })
      );
    },
    discardMcpSourceReview: async () => ok(null),
    checkMcpSourceUpdate: async (id) =>
      ok({
        id,
        status: "up_to_date",
        current: "3f2a9c1",
        latest: "3f2a9c1",
        changes: [],
        files: [],
        launch: null,
        launchLines: [],
        runsRepoCode: false,
        setup: [],
        setupAgain: false,
        checkoutOutOfDate: false,
        scan: null,
        trust: null,
        movedTrust: null,
        error: null,
      }),
    updateMcpSourceServer: async (id, _latest, trust, movedTrust, allowDangerous) =>
      gateRefusal(mcpChecks.get(id), trust, movedTrust, allowDangerous) ?? ok(MOCK_CHANGE),
    // Already up to date by default; a test that restores answers with a review.
    reviewMcpCheckout: async () => ok(null),
    restoreMcpCheckout: async (token, trust, movedTrust, allowDangerous) =>
      gateRefusal(mcpCheckouts.get(token), trust, movedTrust, allowDangerous) ?? ok(MOCK_CHANGE),
    setSkillClients: async () => ok(MOCK_SKILL_CHANGE),
    setSkillMethod: async () => ok(MOCK_SKILL_CHANGE),
    planSkilldockMigration: async () => mockIpcError({ code: "not_found", message: "no ~/.skilldock" }),
    applySkilldockMigration: async () => mockIpcError({ code: "not_found", message: "no ~/.skilldock" }),
    replaceSkilldockWrapper: async () => ok(MOCK_CHANGE),
    setProjectSkill: async () => ok(MOCK_SKILL_CHANGE),
    removeSkill: async () => ok(MOCK_SKILL_CHANGE),
    setSkillTags: async () => ok(MOCK_CHANGE.commit),
    checkSkillUpdates: async () => ok([]),
    skillUpdateDiff: async (_id, file) => ok({ path: file, before: "", after: "", binary: false }),
    updateSkill: async (id, _latest, allowDangerous, trust, movedTrust) =>
      gateRefusal(skillChecks.get(id), trust, movedTrust, allowDangerous) ??
      ok({
        id,
        from: null,
        to: "0000000",
        commit: MOCK_CHANGE.commit,
        changes: [],
        links: MOCK_SKILL_CHANGE.links,
        scan: MOCK_SCAN_CLEAN,
        external: null,
      }),
    listSkillFiles: async () => ok([]),
    readSkillFile: async (_id, file) => ok({ path: file, text: "", bytes: 0 }),
    revealSkillFolder: async () => ok(null),
    revealSkillToolFolder: async () => ok(null),
    importToolSkill: async () => ok(MOCK_SKILL_INSTALLED),
    trashToolSkill: async () => ok("%LOCALAPPDATA%/Surjection/backups/trash/mock"),
    vendorAgentsSkill: async () => ok(MOCK_SKILL_INSTALLED),
    runAgentsSkillCli: async () => ok(""),
    // No updater by default: the mock build is like a package-manager build.
    updaterStatus: async () => ok({ available: false, enabled: true }),
    setCheckForUpdates: async (enabled) => ok({ available: false, enabled }),
    checkForUpdate: async () => mockIpcError({ code: "update_failed", message: "no updater in the mock" }),
    installUpdate: async () => mockIpcError({ code: "update_failed", message: "no updater in the mock" }),
    agentSkillStatus: async () => ok(MOCK_AGENT_SKILL_STATUS),
    setAgentSkillClient: async () => ok(MOCK_SKILL_CHANGE),
    removeAgentSkill: async () => ok(MOCK_SKILL_CHANGE),
    resetAgentSkill: async () => ok(MOCK_SKILL_CHANGE),
    refreshAgentSkill: async () => ok(null),
    legacyMigrationNotice: async () => ok(null),
    revealAgentSkill: async () => ok(null),
    ejectPreview: async (args) =>
      ok({
        ...MOCK_EJECT_PLAN,
        all: args.clients === null,
        skills: args.keepAgentSkill
          ? MOCK_EJECT_PLAN.skills.map((skill) => (skill.skillId === "surjection" ? { ...skill, action: "copy" } : skill))
          : MOCK_EJECT_PLAN.skills,
      }),
    // Runs what the preview (default or override) plans, and remembers the run for the status.
    ejectRun: async (args) => {
      const preview = await merged.ejectPreview(args);
      if (preview.status !== "ok") {
        return preview;
      }
      const plan = preview.data;
      // Blocked and failed files stay behind for "Finish handing back".
      const leftOver = plan.files.filter((file) => file.outcome === "blocked" || file.outcome === "failed").length;
      ejected = {
        since: new Date().toISOString(),
        all: plan.all,
        clients: args.clients,
        clientNames: args.clients?.map((id) => plan.clients.find((client) => client.id === id)?.name ?? id) ?? null,
        leftOver,
      };
      return ok({
        ...plan,
        ejectId: "e-mock01",
        executed: true,
        files: plan.files.map((file) => (file.outcome === "planned" ? { ...file, outcome: "written" } : file)),
        skills: plan.skills.map((skill) => ({ ...skill, done: skill.error === null })),
      });
    },
    ejectStatus: async () => ok(ejected),
    ejectResume: async () => {
      const count = ejected ? 1 : 0;
      ejected = null;
      return ok(count);
    },
    ejectRollback: async () => {
      if (!ejected) {
        return mockIpcError({ code: "not_found", message: "this machine has no eject run to roll back" });
      }
      ejected = null;
      return ok({ ejectId: "e-mock01", restored: 2, changedSince: [], errors: [] });
    },
  };
  const merged = { ...defaults, ...options.commands } as Commands;

  // Records every call, then answers with the default or the override.
  const commands = Object.fromEntries(
    Object.entries(merged).map(([name, handler]) => [
      name,
      (...args: unknown[]) => {
        calls.push(name as keyof Commands);
        invocations.push({ command: name as keyof Commands, args });
        const answer = (handler as (...rest: unknown[]) => unknown)(...args);
        const settled = name in RECORDED ? Promise.resolve(answer).then((result) => record(name, args, result)) : answer;
        if (name === "externalScanReview") {
          const token = args[0] as string;
          const lock = Promise.resolve(settled).finally(() => {
            if (reviewLocks.get(token) === lock) {
              reviewLocks.delete(token);
            }
          });
          reviewLocks.set(token, lock);
        }
        return settled;
      },
    ]),
  ) as Commands;

  /**
   * Remembers what a review or check asked for; answers with the result unchanged. An external scan
   * joins the gate of the review (`token`) or update (`id`) it ran on, replacing an earlier run. As in the
   * backend (M47, review F1), an update scan forgets the earlier report before it runs (so a failed run
   * leaves none), and turning the scanner off forgets every external report.
   */
  function record(name: string, args: unknown[], result: unknown): unknown {
    const answered = result as CommandResult<unknown>;
    if (name === "externalScanUpdate" || (name === "setScannerEnabled" && args[0] === false)) {
      const forget = name === "setScannerEnabled" ? [...skillChecks.keys(), ...skillReviews.keys()] : [args[0] as string];
      for (const key of forget) {
        for (const gates of [skillChecks, skillReviews]) {
          const gate = gates.get(key);
          if (gate && (gates === skillChecks || name === "setScannerEnabled")) {
            gates.set(key, { ...gate, scans: [gate.scans[0]] });
          }
        }
      }
    }
    if (answered.status !== "ok") {
      return result;
    }
    if (name === "reviewGitSkill" || name === "reviewLocalSkill" || name === "reviewCatalogSkill") {
      const review = answered.data as SkillInstallReview;
      skillReviews.set(review.token, { trust: review.trust, movedTrust: review.movedTrust, scans: [review.scan] });
    } else if (name === "externalScanReview" || name === "externalScanUpdate" || (name === "cachedExternalScanReview" && answered.data)) {
      // A cache hit is attached to the review like a run's result (1.3.0).
      const gates = name === "externalScanUpdate" ? skillChecks : skillReviews;
      const gate = gates.get(args[0] as string);
      if (gate) {
        gates.set(args[0] as string, { ...gate, scans: [gate.scans[0], externalGateScan(answered.data as ExternalScanResult)] });
      }
    } else if (name === "reviewMcpGitSource" || name === "reviewMcpLocalSource" || name === "reviewCatalogMcp") {
      const review = answered.data as McpSourceReview;
      mcpReviews.set(review.token, review);
    } else if (name === "checkSkillUpdates") {
      for (const check of answered.data as SkillUpdateCheck[]) {
        skillChecks.set(check.id, { trust: check.trust, movedTrust: check.movedTrust, scans: [check.scan] });
      }
    } else if (name === "checkMcpSourceUpdate") {
      const check = answered.data as McpUpdateCheck;
      mcpChecks.set(check.id, { trust: check.trust, movedTrust: check.movedTrust, scans: [check.scan] });
    } else if (name === "reviewMcpCheckout" && answered.data) {
      const review = answered.data as McpCheckoutReview;
      mcpCheckouts.set(review.token, { trust: review.trust, movedTrust: review.movedTrust, scans: [review.scan] });
    }
    return result;
  }

  return {
    calls,
    invocations,
    windowCalls,
    commands,
    resize() {
      resizeListeners.forEach((listener) => listener());
    },
    focus() {
      focusListeners.forEach((listener) => listener());
    },
    changeTargets() {
      targetListeners.forEach((listener) => listener());
    },
    scanProgress: (progress) => fire(progressListeners, progress),
    backgroundScan: (event) => fire(backgroundListeners, event),
    backgroundScanDangerous: (event) => fire(dangerousListeners, event),
    window: {
      minimize: async () => {
        windowCalls.push("minimize");
      },
      toggleMaximize: async () => {
        windowCalls.push("toggleMaximize");
        isMaximized = !isMaximized;
      },
      close: async () => {
        windowCalls.push("close");
      },
      isMaximized: async () => isMaximized,
      onResized: subscribe(resizeListeners),
      onFocused: subscribe(focusListeners),
    },
    events: {
      onTargetsChanged: subscribe(targetListeners),
      onScannerPrepareProgress: listen(scannerListeners),
      onExternalScanProgress: listen(progressListeners),
      onBackgroundScan: listen(backgroundListeners),
      onBackgroundScanDangerous: listen(dangerousListeners),
    },
  };
}
