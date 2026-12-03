// Portions derived from SkillDock (https://github.com/DailenG/skilldock), MIT, Copyright (c) 2026 wanghuan
// Ported from DailenG/skilldock@181b52b src/app/routes/market.tsx (category switcher in the
// header, install method tabs and their icons), src/features/install/components/RepoInstallPanel.tsx
// (Git form) and LocalInstallPanel.tsx (manual install form). SPEC 13.7: Skill: Git | Local and
// MCP: URL, snippet or command (the Add server dialog, 1.2.0) | From Git or folder; the
// marketplace and plugin tabs are hidden in v1. The data
// layer is new: a local source is picked in the OS dialog (the path stays in the backend under a
// token, SPEC 17), and a taken id installs as `<id>-2` only after confirmation
// (SPEC 12.1). Browse (M45) searches the online catalogs and hands an entry
// to the same reviews.

import { useQuery } from "@tanstack/react-query";
import { useMemo, useState, type FormEvent } from "react";
import { storeQueryKeys } from "@/app/apply/changeNotice";
import { PlaceholderPath } from "@/app/components/PlaceholderPath";
import { HeaderToolbar } from "@/app/components/HeaderSlots";
import { useNotifications } from "@/app/components/notifications";
import type { ImportTarget } from "@/app/routes/import/model";
import { useScopeUnmanaged } from "@/app/routes/import/UnmanagedSection";
import { t, type MessageKey } from "@/i18n/en";
import type { PickedSkillSource, SkillSourcePick } from "@/ipc/bindings";
import { unwrap, useTransport } from "@/ipc/transport";
import { AddServerDialog, type AddHandOff } from "../mcp/AddServerDialog";
import { AddServerField } from "../mcp/AddServerEntry";
import { PasteIcon } from "../mcp/icons";
import { failureText } from "../skills/labels";
import { BrowsePanel } from "./catalog/BrowsePanel";
import { McpSourcePanel, type McpSourcePrefill } from "./McpSourcePanel";
import type { BrowseFilter, InstallCategory, InstallTarget, McpInstallTab } from "./target";
import { useReviewInstall } from "./useReviewInstall";

export type { InstallCategory } from "./target";
export type InstallTab = "git" | "local";

const CATEGORIES: { key: InstallCategory; label: MessageKey }[] = [
  { key: "skill", label: "install.category.skill" },
  { key: "mcp", label: "install.category.mcp" },
  { key: "browse", label: "install.category.browse" },
];

const TABS: { key: InstallTab; label: MessageKey }[] = [
  { key: "git", label: "install.tab.git" },
  { key: "local", label: "install.tab.local" },
];

const MCP_TABS: { key: McpInstallTab; label: MessageKey }[] = [
  { key: "add", label: "install.mcp.tab.add" },
  { key: "source", label: "install.mcp.tab.source" },
];

function CategoryIcon({ category }: { category: InstallCategory }) {
  if (category === "browse") {
    return (
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <circle cx="10.5" cy="10.5" r="5.5" fill="none" stroke="currentColor" strokeWidth="1.8" />
        <path d="m15 15 4.5 4.5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
      </svg>
    );
  }
  if (category === "skill") {
    return (
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="M12 4.5 14 10l5.5 2-5.5 2L12 19.5l-2-5.5L4.5 12 10 10 12 4.5Z" fill="currentColor" />
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M2.4 11.3 11.45 2.26a3.2 3.2 0 0 1 4.53 4.53l-6.84 6.83" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="1.6" />
      <path d="m9.24 13.53 6.74-6.74a3.2 3.2 0 0 1 4.52 0l.05.05a3.2 3.2 0 0 1 0 4.52l-8.19 8.19a1.07 1.07 0 0 0 0 1.51l1.68 1.68" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="1.6" />
      <path d="m13.71 4.53-6.69 6.69a3.2 3.2 0 0 0 4.53 4.53l6.69-6.7" fill="none" stroke="currentColor" strokeLinecap="round" strokeWidth="1.6" />
    </svg>
  );
}

function TabIcon({ tab }: { tab: InstallTab | McpInstallTab }) {
  if (tab === "add") {
    return <PasteIcon />;
  }
  if (tab === "local") {
    return (
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path
          d="M4 7.5A2.5 2.5 0 0 1 6.5 5h3.3c.5 0 1 .2 1.4.6l1.3 1.3c.2.2.5.4.9.4H17.5A2.5 2.5 0 0 1 20 9.8v6.7A2.5 2.5 0 0 1 17.5 19h-11A2.5 2.5 0 0 1 4 16.5v-9Z"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.8"
          strokeLinejoin="round"
        />
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M10 7.5h-2A3.5 3.5 0 1 0 8 14h2m4-6.5h2a3.5 3.5 0 1 1 0 7h-2m-5 0 6-5" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/** Empty text is "not given". */
function optional(value: string): string | null {
  return value.trim() || null;
}

type PanelProps = {
  /** "View in Skills" on the success toast. */
  onView: () => void;
};

function GitInstallPanel({ onView }: PanelProps) {
  const { commands } = useTransport();
  const { review, dialog } = useReviewInstall(onView);
  const [url, setUrl] = useState("");
  const [path, setPath] = useState("");
  const [gitRef, setGitRef] = useState("");
  const [id, setId] = useState("");
  const [isInstalling, setIsInstalling] = useState(false);

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    setIsInstalling(true);
    await review(() => commands.reviewGitSkill(url.trim(), optional(path), optional(gitRef)), optional(id), () => {
      setUrl("");
      setPath("");
      setGitRef("");
      setId("");
    });
    setIsInstalling(false);
  }

  return (
    <section className="panel-card market-panel">
      <form className="repo-form" onSubmit={(event) => void handleSubmit(event)}>
        <div className="repo-form__section">
          <div className="repo-form__source-row">
            <label className="repo-form__field">
              <span className="repo-form__label">{t("install.repo.url")}</span>
              <input
                type="text"
                placeholder={t("install.repo.urlPlaceholder")}
                value={url}
                onChange={(event) => setUrl(event.target.value)}
              />
            </label>
            <label className="repo-form__field repo-form__field--branch">
              <span className="repo-form__label">{t("install.repo.ref")}</span>
              <input
                type="text"
                placeholder={t("install.repo.refPlaceholder")}
                value={gitRef}
                onChange={(event) => setGitRef(event.target.value)}
              />
            </label>
          </div>
          <div className="repo-form__source-row">
            <label className="repo-form__field">
              <span className="repo-form__label">{t("install.repo.path")}</span>
              <input
                type="text"
                placeholder={t("install.repo.pathPlaceholder")}
                value={path}
                onChange={(event) => setPath(event.target.value)}
              />
            </label>
            <label className="repo-form__field repo-form__field--branch">
              <span className="repo-form__label">{t("install.repo.id")}</span>
              <input
                type="text"
                placeholder={t("install.repo.idPlaceholder")}
                value={id}
                onChange={(event) => setId(event.target.value)}
              />
            </label>
          </div>
          <div className="repo-form__hint-block">
            <p className="repo-form__hint-title">{t("install.repo.supported")}</p>
            <ul className="repo-form__hint-list">
              <li>https://github.com/acme/skills</li>
              <li>https://github.com/acme/skills/tree/main/skills/repo-conventions</li>
              <li>git@github.com:acme/skills.git</li>
            </ul>
            <p className="repo-form__hint-title">{t("install.repo.hint")}</p>
          </div>
        </div>
        <div className="repo-form__actions">
          <button
            className={`primary-button repo-form__submit-button${isInstalling ? " is-loading" : ""}`}
            type="submit"
            disabled={!url.trim() || isInstalling}
          >
            {isInstalling ? t("install.repo.installing") : t("install.repo.install")}
          </button>
        </div>
      </form>
      {dialog}
    </section>
  );
}

function LocalInstallPanel({ onView }: PanelProps) {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const { review, dialog } = useReviewInstall(onView);
  const [picked, setPicked] = useState<PickedSkillSource | null>(null);
  const [id, setId] = useState("");
  const [isInstalling, setIsInstalling] = useState(false);

  async function pick(kind: SkillSourcePick) {
    try {
      const result = unwrap(await commands.pickSkillSource(kind));
      if (result) {
        setPicked(result);
      }
    } catch (error) {
      notify({ tone: "error", message: failureText(error) });
    }
  }

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (!picked) {
      return;
    }
    setIsInstalling(true);
    await review(() => commands.reviewLocalSkill(picked.token), optional(id), () => {
      setPicked(null);
      setId("");
    });
    setIsInstalling(false);
  }

  return (
    <section className="panel-card market-panel local-install-panel">
      <div className="panel-header">
        <h2>{t("install.tab.local")}</h2>
        <p>{t("install.local.manualDescription")}</p>
      </div>
      <form className="local-install-form" onSubmit={(event) => void handleSubmit(event)}>
        <button
          className={`local-install-dropzone${picked ? " is-selected" : ""}`}
          type="button"
          onClick={() => void pick("folder")}
        >
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M12 4v10m0-10 4 4m-4-4-4 4M5 18h14" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
          </svg>
          {picked ? (
            <strong className="local-install-dropzone__selected">
              <span>{t("install.local.selected")}</span>
              <span><PlaceholderPath path={picked.path} focusable={false} /></span>
            </strong>
          ) : (
            <strong>{t("install.local.pickTitle")}</strong>
          )}
          <span>{t("install.local.pickHint")}</span>
        </button>
        <div className="local-install-form__section">
          <div className="local-install-form__path-row">
            <button
              className="secondary-button local-install-form__icon-button"
              type="button"
              aria-label={t("install.local.chooseFolder")}
              title={t("install.local.chooseFolder")}
              onClick={() => void pick("folder")}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path
                  d="M4 7.5A2.5 2.5 0 0 1 6.5 5h3.2l1.5 1.5h6.3A2.5 2.5 0 0 1 20 9v7.5A2.5 2.5 0 0 1 17.5 19h-11A2.5 2.5 0 0 1 4 16.5v-9Z"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.8"
                  strokeLinejoin="round"
                />
              </svg>
            </button>
            <button
              className="secondary-button local-install-form__icon-button"
              type="button"
              aria-label={t("install.local.chooseArchive")}
              title={t("install.local.chooseArchive")}
              onClick={() => void pick("archive")}
            >
              <svg viewBox="0 0 24 24" aria-hidden="true">
                <path d="M8 4h6l4 4v12H8V4Zm6 0v4h4M5 7v13" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
                <path d="M11 11h2m-2 3h2m-2 3h2" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
              </svg>
            </button>
          </div>
        </div>
        <label className="repo-form__field">
          <span className="repo-form__label">{t("install.repo.id")}</span>
          <input
            type="text"
            placeholder={t("install.repo.idPlaceholder")}
            value={id}
            onChange={(event) => setId(event.target.value)}
          />
        </label>
        <div className="repo-form__actions">
          <button className="primary-button" type="submit" disabled={!picked || isInstalling}>
            {isInstalling ? t("install.local.installing") : t("install.local.install")}
          </button>
        </div>
      </form>
      {dialog}
    </section>
  );
}

type McpInstallPanelProps = {
  /** Where the Add server dialog hands off on this page: the Git or folder tab, Browse, Import. */
  onHandOff: (handOff: AddHandOff) => void;
};

/** The URL, snippet or command field: Continue opens the Add server dialog with it. */
function McpInstallPanel({ onHandOff }: McpInstallPanelProps) {
  const { commands } = useTransport();
  const [text, setText] = useState<string | null>(null);
  const servers = useQuery({
    queryKey: storeQueryKeys.servers,
    queryFn: async () => unwrap(await commands.listServers()),
  });
  const unmanaged = useScopeUnmanaged();
  const takenIds = useMemo(() => (servers.data?.servers ?? []).map((row) => row.id), [servers.data]);

  return (
    <section className="panel-card market-panel">
      <div className="panel-header">
        <h2>{t("install.mcp.title")}</h2>
        <p>{t("install.mcp.description")}</p>
      </div>
      <AddServerField onContinue={setText} />
      {text !== null ? (
        <AddServerDialog
          clients={servers.data?.clients ?? []}
          takenIds={takenIds}
          initialText={text}
          importCount={unmanaged.data?.total}
          onHandOff={(next) => {
            setText(null);
            onHandOff(next);
          }}
          onClose={() => setText(null)}
        />
      ) : null}
    </section>
  );
}

export type InstallPageProps = {
  /** Opens the Skills page after an install (outside the shell; inside, View reveals the skill). */
  onOpenSkills: () => void;
  /** Opens Settings (Browse links to Settings > Catalogs). */
  onOpenSettings?: () => void;
  /** Opens Import (the Add server dialog's "Import from your clients"). */
  onOpenImport?: (target?: ImportTarget) => void;
  /** Where it opens (the first-run welcome, the MCP page's Add server menu and dialog); Skill by default. */
  target?: InstallTarget;
};

export function InstallPage({ onOpenSkills, onOpenSettings, onOpenImport, target }: InstallPageProps) {
  const [category, setCategory] = useState<InstallCategory>(target?.category ?? "skill");
  const [tab, setTab] = useState<InstallTab>("git");
  const [mcpTab, setMcpTab] = useState<McpInstallTab>(target?.mcpTab ?? "add");
  const [source, setSource] = useState<McpSourcePrefill | undefined>(target?.source);
  // A new hand-off restarts the source panel on its source.
  const [sourceKey, setSourceKey] = useState(0);
  const [browseFilter, setBrowseFilter] = useState<BrowseFilter>(target?.browseFilter ?? "all");

  function handOff(next: AddHandOff) {
    if (next.kind === "source") {
      setCategory("mcp");
      setMcpTab("source");
      setSource(next.source.kind === "git" && !next.source.url ? undefined : next.source);
      setSourceKey((key) => key + 1);
    } else if (next.kind === "browse") {
      setBrowseFilter("server");
      setCategory("browse");
    } else {
      onOpenImport?.(next.target);
    }
  }
  const tabs = category === "skill" ? TABS : MCP_TABS;
  const selectedTab = category === "skill" ? tab : mcpTab;

  return (
    <div className="market-route">
      <HeaderToolbar>
        <div className="page-tabs-row page-tabs-center install-category-tabs-row">
          <div className="page-tabs filter-tabs install-category-row" role="tablist" aria-label={t("install.category.aria")}>
            {CATEGORIES.map((entry) => {
              const selected = entry.key === category;
              return (
                <button
                  key={entry.key}
                  className={`filter-tab install-category-tab${selected ? " active is-selected" : ""}`}
                  type="button"
                  role="tab"
                  aria-selected={selected}
                  onClick={() => setCategory(entry.key)}
                >
                  <span className="tab-icon install-category-tab__icon">
                    <CategoryIcon category={entry.key} />
                  </span>
                  <span>{t(entry.label)}</span>
                </button>
              );
            })}
          </div>
        </div>
      </HeaderToolbar>
      <section className="market-shell">
        {category === "browse" ? (
          <BrowsePanel
            onOpenSkills={onOpenSkills}
            onOpenSettings={onOpenSettings}
            filter={browseFilter}
            onFilterChange={setBrowseFilter}
          />
        ) : (
          <>
            <div className="market-tab-row" role="tablist" aria-label={t("install.tabs.aria")}>
              {tabs.map((entry) => {
                const selected = entry.key === selectedTab;
                return (
                  <button
                    key={entry.key}
                    className={`market-tab${selected ? " is-selected" : ""}`}
                    type="button"
                    role="tab"
                    aria-selected={selected}
                    onClick={() => {
                      if (category === "skill") {
                        setTab(entry.key as InstallTab);
                      } else {
                        // A tab the user picks starts empty: a hand-off's source is not run again.
                        setSource(undefined);
                        setMcpTab(entry.key as McpInstallTab);
                      }
                    }}
                  >
                    <span className="market-tab__icon">
                      <TabIcon tab={entry.key} />
                    </span>
                    <span>{t(entry.label)}</span>
                  </button>
                );
              })}
            </div>
            {category === "skill" ? (
              tab === "git" ? (
                <GitInstallPanel onView={onOpenSkills} />
              ) : (
                <LocalInstallPanel onView={onOpenSkills} />
              )
            ) : mcpTab === "add" ? (
              <McpInstallPanel onHandOff={handOff} />
            ) : (
              <McpSourcePanel key={sourceKey} initial={source} />
            )}
          </>
        )}
      </section>
    </div>
  );
}
