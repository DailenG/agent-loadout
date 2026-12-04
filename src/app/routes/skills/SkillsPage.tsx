// Portions derived from SkillDock (https://github.com/DailenG/skilldock), MIT, Copyright (c) 2026 wanghuan
// Ported from DailenG/skilldock@181b52b src/features/skills/components/SkillListPage.tsx: header
// toolbar (search, list/grid/grouped views, refresh, update all), the source tabs above the list,
// card list and grid rows, grouped sections with collapsible headers, and empty states. The data
// layer is new: typed commands over TanStack Query; scope-aware (SPEC 13.7: a project scope lists
// the skills enabled in that project); update checks run on request (SPEC 12.4).

import { useIsFetching, useQuery } from "@tanstack/react-query";
import { useCallback, useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { storeQueryKeys, useInvalidateStore } from "@/app/apply/changeNotice";
import { useRecheckTargets } from "@/app/apply/driftTriggers";
import { useActiveScope } from "@/app/scope/ActiveScope";
import { focusRevealed, REVEAL_HIGHLIGHT_MS, useRevealRequest } from "@/app/navigation";
import { collapsibleAction, HEADER_ACTION_LABEL, HeaderToolbar } from "@/app/components/HeaderSlots";
import { useVirtualList, VirtualSlot } from "@/app/components/useVirtualSlots";
import { useNotifications } from "@/app/components/notifications";
import { useExternalScanStatuses } from "@/app/components/BackgroundScans";
import { scannerPhase, useScannerStatus } from "@/app/components/ExternalScan";
import { SearchFieldIcon } from "@/app/components/SearchFieldIcon";
import { ToolbarGoInstallButton } from "@/app/components/ToolbarGoInstallButton";
import { errorMessage, t } from "@/i18n/en";
import type { SkillInfo, SkillScope, SkillUpdateCheck } from "@/ipc/bindings";
import { unwrap, useTransport } from "@/ipc/transport";
import { RefreshIcon } from "../mcp/icons";
import { GridIcon, GroupIcon, ListIcon, UpdateAllIcon } from "./icons";
import { failureText, monogram } from "./labels";
import { SkillCard } from "./SkillCard";
import { AGENTS_SOURCE, STORE_SOURCE, SkillSourceSwitcher, type SourceTab } from "./SkillSourceSwitcher";
import { AgentsCliListView, ToolSkillList } from "./SkillSourceView";
import { useSkillActions } from "./actions";
import { useRenameConfirm } from "./useRenameConfirm";

export type SkillViewMode = "list" | "grid" | "grouped";

const GRID_COLUMNS = 3;
/** Heights of a list card and a grid row never rendered yet (#17), in pixels. */
const LIST_CARD_ESTIMATE = 68;
const GRID_ROW_ESTIMATE = 180;

const VIEW_MODES: { mode: SkillViewMode; label: "skills.view.list" | "skills.view.grid" | "skills.view.grouped"; icon: () => JSX.Element }[] = [
  { mode: "list", label: "skills.view.list", icon: ListIcon },
  { mode: "grid", label: "skills.view.grid", icon: GridIcon },
  { mode: "grouped", label: "skills.view.grouped", icon: GroupIcon },
];

type SkillGroup = {
  id: string;
  label: string;
  skills: SkillInfo[];
};

/** SkillDock's grouping by source: one group per repository URL, local folders together. */
function groupBySource(skills: SkillInfo[]): SkillGroup[] {
  const groups = new Map<string, SkillGroup>();
  for (const skill of skills) {
    const url = skill.source?.url;
    const id = url ?? (skill.source?.kind === "local" ? "local" : "other");
    const label = url ?? t(id === "local" ? "skills.group.local" : "skills.group.other");
    const group = groups.get(id) ?? { id, label, skills: [] };
    group.skills.push(skill);
    groups.set(id, group);
  }
  return [...groups.values()].sort((a, b) => a.label.localeCompare(b.label));
}

/**
 * Reads the page's fetching state itself, so a refetch re-renders this button
 * and not the page with its 300 cards.
 */
function SkillsRefreshButton({ scope }: { scope: SkillScope }) {
  const invalidate = useInvalidateStore();
  const recheckTargets = useRecheckTargets();
  const isFetching =
    useIsFetching({ queryKey: [...storeQueryKeys.skills, scope] })
    + useIsFetching({ queryKey: [...storeQueryKeys.skillToolDirs, scope] }) > 0;
  return (
    <button
      className={`secondary-button secondary-button--compact skills-toolbar-button skills-toolbar-button--refresh${isFetching ? " is-loading" : ""}`}
      type="button"
      onClick={() => void recheckTargets().then(() => invalidate())}
      disabled={isFetching}
      {...collapsibleAction(t("skills.refresh"), "early")}
    >
      <span aria-hidden="true" className="skills-toolbar-button__icon">
        <RefreshIcon isSpinning={isFetching} />
      </span>
      <span className={HEADER_ACTION_LABEL}>{t("skills.refresh")}</span>
    </button>
  );
}

export type SkillsPageProps = {
  /** Opens the Install page. */
  onOpenInstall: () => void;
};

export function SkillsPage({ onOpenInstall }: SkillsPageProps) {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const actions = useSkillActions();
  const { confirmRename, dialog: renameDialog } = useRenameConfirm();
  // The sidebar's scope (SPEC 13.1); a switch closes the open card and returns to the store tab.
  const { scope } = useActiveScope();
  const scopeKey = scope.kind === "user" ? "user" : `project:${scope.id}`;
  const [shownScopeKey, setShownScopeKey] = useState(scopeKey);
  const [source, setSource] = useState(STORE_SOURCE);
  const [query, setQuery] = useState("");
  const [viewMode, setViewMode] = useState<SkillViewMode>("list");
  const [expandedId, setExpandedId] = useState("");
  // Cards with a dialog, the tag editor, a toggle or a delete under way: kept rendered (#17).
  const [activeIds, setActiveIds] = useState<readonly string[]>([]);
  if (shownScopeKey !== scopeKey) {
    setShownScopeKey(scopeKey);
    setExpandedId("");
    setSource(STORE_SOURCE);
  }
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({});
  const [updates, setUpdates] = useState<Record<string, SkillUpdateCheck>>({});
  const [isChecking, setIsChecking] = useState(false);
  const [isUpdatingAll, setIsUpdatingAll] = useState(false);

  const list = useQuery({
    queryKey: [...storeQueryKeys.skills, scope],
    queryFn: async () => unwrap(await commands.listSkills(scope)),
  });
  const toolDirs = useQuery({
    queryKey: [...storeQueryKeys.skillToolDirs, scope],
    queryFn: async () => unwrap(await commands.listSkillToolDirs(scope)),
  });

  const data = list.data;
  const project = data?.project ?? null;
  const skills = data?.skills ?? [];
  const clients = data?.clients ?? [];
  const allTags = useMemo(
    () => [...new Set(skills.flatMap((skill) => skill.tags))].sort((a, b) => a.localeCompare(b)),
    [skills],
  );
  // SkillSpector's status on each card (1.3.0), only while it is on and ready here.
  const scannerOn = scannerPhase(useScannerStatus()) === "on";
  const skillIds = useMemo(() => skills.filter((skill) => skill.hasContent).map((skill) => skill.id), [skills]);
  const scanStatuses = useExternalScanStatuses(skillIds, scannerOn);
  // Typing stays responsive: the list filters on the deferred query in a background render.
  const deferredQuery = useDeferredValue(query);
  const needle = deferredQuery.trim().toLowerCase();
  const filtered = skills.filter(
    (skill) =>
      !needle
      || [skill.id, skill.name, skill.description ?? "", skill.source?.url ?? "", ...skill.tags]
        .join(" ")
        .toLowerCase()
        .includes(needle),
  );
  // A project scope lists the skills enabled there first.
  const visible = project
    ? [...filtered].sort((a, b) => Number(b.projectEnabled) - Number(a.projectEnabled))
    : filtered;
  const available = Object.values(updates).filter((check) => check.status === "available");

  const toolTabs: SourceTab[] = [
    ...(toolDirs.data ?? []).map((dir) => ({
      id: dir.client,
      name: dir.name,
      count: dir.entries.length,
      readOnly: dir.readOnly,
      path: dir.dir,
    })),
    ...(data?.agentsCli
      ? [{ id: AGENTS_SOURCE, name: t("skills.source.agentsCli"), count: data.agentsCli.skills.length }]
      : []),
  ];
  const activeDir = toolDirs.data?.find((dir) => dir.client === source);
  const activeSource = source === STORE_SOURCE || activeDir || (source === AGENTS_SOURCE && data?.agentsCli)
    ? source
    : STORE_SOURCE;

  async function handleCheckUpdates() {
    setIsChecking(true);
    try {
      const checks = unwrap(await commands.checkSkillUpdates([]));
      setUpdates(Object.fromEntries(checks.map((check) => [check.id, check])));
      const count = checks.filter((check) => check.status === "available").length;
      const unreachable = checks.filter((check) => check.status === "source_unreachable").length;
      const failed = checks.filter((check) => check.status === "failed").length;
      notify({
        tone: unreachable + failed > 0 ? "info" : "success",
        message: [
          count > 0 ? t("skills.checked.available", { count }) : t("skills.checked.none"),
          unreachable > 0 ? t("skills.checked.unreachable", { count: unreachable }) : "",
          failed > 0 ? t("skills.checked.failed", { count: failed }) : "",
        ].join(" ").trim(),
      });
    } catch (error) {
      notify({ tone: "error", message: failureText(error) });
    } finally {
      setIsChecking(false);
    }
  }

  async function handleUpdateAll() {
    setIsUpdatingAll(true);
    const done: string[] = [];
    let failed = 0;
    for (const check of available) {
      const skill = skills.find((entry) => entry.id === check.id);
      try {
        await actions.update(check.id, skill?.name ?? check.id, check.latest ?? "");
        done.push(check.id);
      } catch {
        failed += 1;
      }
    }
    // Failed updates keep their entry, so they can be retried or reviewed.
    setUpdates((current) => Object.fromEntries(Object.entries(current).filter(([id]) => !done.includes(id))));
    const updated = done.length;
    notify({
      tone: failed > 0 ? "info" : "success",
      message: failed > 0
        ? t("skills.updateAll.partialFailed", { updated, failed })
        : t("skills.updateAll.done", { count: updated }),
    });
    setIsUpdatingAll(false);
  }

  function showManaged(skillId: string) {
    setSource(STORE_SOURCE);
    setQuery("");
    setExpandedId(skillId);
  }

  // A toast's View (1.2.0): the store tab, the search cleared when it hides the skill, its group opened,
  // the card expanded (the open card always renders), then scrolled to, focused and highlighted.
  const [revealedId, setRevealedId] = useState("");
  const bodyRef = useRef<HTMLDivElement | null>(null);
  useRevealRequest(
    "skill",
    (id) => skills.some((skill) => skill.id === id),
    (id) => {
      setSource(STORE_SOURCE);
      if (!filtered.some((skill) => skill.id === id)) {
        setQuery("");
      }
      const skill = skills.find((entry) => entry.id === id);
      const group = skill ? groupBySource([skill])[0]?.id : undefined;
      if (group) {
        setCollapsedGroups((current) => ({ ...current, [group]: false }));
      }
      setExpandedId(id);
      setRevealedId(id);
    },
  );
  useEffect(() => {
    if (!revealedId) {
      return;
    }
    const cancel = focusRevealed(() => bodyRef.current, revealedId, viewMode === "grid");
    const timer = window.setTimeout(() => setRevealedId(""), REVEAL_HIGHLIGHT_MS);
    return () => {
      cancel();
      window.clearTimeout(timer);
    };
    // Only a new reveal moves the focus.
  }, [revealedId]);

  const handleExpandedChange = useCallback((skillId: string, open: boolean) => setExpandedId(open ? skillId : ""), []);
  const handleActiveChange = useCallback(
    (skillId: string, active: boolean) =>
      setActiveIds((current) =>
        active === current.includes(skillId)
          ? current
          : active
            ? [...current, skillId]
            : current.filter((id) => id !== skillId),
      ),
    [],
  );
  const handleUpdated = useCallback(
    (skillId: string) =>
      setUpdates((current) => Object.fromEntries(Object.entries(current).filter(([id]) => id !== skillId))),
    [],
  );

  function renderCard(skill: SkillInfo, layout: "list" | "grid" = "list") {
    return (
      <SkillCard
        key={skill.id}
        skill={skill}
        clients={clients}
        project={project}
        layout={layout}
        expanded={expandedId === skill.id}
        revealed={revealedId === skill.id}
        onExpandedChange={handleExpandedChange}
        update={updates[skill.id]}
        onUpdated={handleUpdated}
        onActiveChange={handleActiveChange}
        allTags={allTags}
        externalScan={scanStatuses?.get(skill.id)}
      />
    );
  }

  const toolbar = (
    <section className="mcp-toolbar skills-header-bar__tools" aria-label={t("skills.toolbar.aria")}>
      <label className="search-field search-field--header mcp-toolbar__search">
        <span className="sr-only">{t("skills.searchAria")}</span>
        <SearchFieldIcon />
        <input
          type="search"
          autoComplete="off"
          spellCheck={false}
          aria-label={t("skills.searchAria")}
          placeholder={t("skills.searchPlaceholder")}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
      </label>
      <div className="skills-view-toggle" role="group" aria-label={t("skills.view.aria")}>
        {VIEW_MODES.map(({ mode, label, icon: Icon }) => (
          <button
            key={mode}
            className={`skills-view-toggle__button${viewMode === mode ? " is-active" : ""}`}
            type="button"
            aria-pressed={viewMode === mode}
            aria-label={t(label)}
            data-tooltip={t(label)}
            onClick={() => setViewMode(mode)}
          >
            <Icon />
          </button>
        ))}
      </div>
      <SkillsRefreshButton scope={scope} />
      {available.length > 0 ? (
        <button
          className="secondary-button secondary-button--compact skills-toolbar-button skills-toolbar-button--update-all"
          type="button"
          onClick={() => void handleUpdateAll()}
          disabled={isUpdatingAll}
        >
          <span aria-hidden="true" className="skills-toolbar-button__icon">
            <UpdateAllIcon isSpinning={isUpdatingAll} />
          </span>
          <span>{isUpdatingAll ? t("skills.updating") : t("skills.updateAllWithCount", { count: available.length })}</span>
        </button>
      ) : (
        <button
          className="secondary-button secondary-button--compact skills-toolbar-button skills-toolbar-button--update-all"
          type="button"
          onClick={() => void handleCheckUpdates()}
          disabled={isChecking || skills.length === 0}
          {...collapsibleAction(isChecking ? t("skills.checkingUpdates") : t("skills.checkUpdates"), "late")}
        >
          <span aria-hidden="true" className="skills-toolbar-button__icon">
            <UpdateAllIcon isSpinning={isChecking} />
          </span>
          <span className={HEADER_ACTION_LABEL}>{isChecking ? t("skills.checkingUpdates") : t("skills.checkUpdates")}</span>
        </button>
      )}
      <ToolbarGoInstallButton onClick={onOpenInstall} />
    </section>
  );

  const gridRows: SkillInfo[][] = [];
  for (let index = 0; index < visible.length; index += GRID_COLUMNS) {
    gridRows.push(visible.slice(index, index + GRID_COLUMNS));
  }
  // Only the cards near the viewport render (#17); the open card and a card with a dialog, an editor or
  // an action under way always do. Grid rows are slots keyed by position, so an insert above keeps heights.
  const pinnedIds = [expandedId, ...activeIds];
  const pinnedRows = gridRows.flatMap((row, index) =>
    row.some((skill) => pinnedIds.includes(skill.id)) ? [`row:${index}`] : [],
  );
  const slots = useVirtualList(LIST_CARD_ESTIMATE, [...pinnedIds, ...pinnedRows], viewMode);
  function slotted(skill: SkillInfo, index: number) {
    return (
      <VirtualSlot key={skill.id} list={slots} id={skill.id} index={index} label={skill.name} className="virtual-slot">
        {() => renderCard(skill)}
      </VirtualSlot>
    );
  }

  let body: JSX.Element;
  if (activeSource === AGENTS_SOURCE && data?.agentsCli) {
    body = <AgentsCliListView list={data.agentsCli} query={deferredQuery} confirmRename={confirmRename} />;
  } else if (activeDir) {
    body = (
      <ToolSkillList dir={activeDir} scope={scope} query={deferredQuery} onShowManaged={showManaged} confirmRename={confirmRename} />
    );
  } else if (list.isPending) {
    body = (
      <div className="panel-card empty-state">
        <h3>{t("skills.loading")}</h3>
      </div>
    );
  } else if (visible.length === 0) {
    body = (
      <div className="panel-card empty-state">
        {skills.length === 0 ? (
          <>
            <h3>{t("skills.empty.noneTitle")}</h3>
            <p>{t("skills.empty.noneDescription")}</p>
            <div className="empty-state__actions">
              <button className="primary-button" type="button" onClick={onOpenInstall}>
                {t("skills.empty.git")}
              </button>
              <button className="secondary-button" type="button" onClick={onOpenInstall}>
                {t("skills.empty.local")}
              </button>
            </div>
          </>
        ) : (
          <>
            <h3>{t("skills.empty.noMatchTitle")}</h3>
            <p>{t("skills.empty.noMatchDescription")}</p>
          </>
        )}
      </div>
    );
  } else if (viewMode === "grouped") {
    let position = 0;
    body = (
      <>
        {groupBySource(visible).map((group) => {
          const isCollapsed = collapsedGroups[group.id] ?? false;
          const updateCount = group.skills.filter((skill) => updates[skill.id]?.status === "available").length;
          const toggle = () => setCollapsedGroups((current) => ({ ...current, [group.id]: !isCollapsed }));
          return (
            <section key={group.id} className="skill-group-section skill-group-section--default">
              <div
                className="skill-group-section__header"
                role="button"
                tabIndex={0}
                onClick={toggle}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    toggle();
                  }
                }}
                aria-expanded={!isCollapsed}
                aria-label={t(isCollapsed ? "skills.group.expand" : "skills.group.collapse", { label: group.label })}
              >
                <div className="skill-group-section__title">
                  <div className="link-badge link-badge--monogram" aria-hidden="true">
                    <span className="link-badge__label">{monogram(group.label)}</span>
                  </div>
                  <div className="skill-group-section__copy">
                    <div className="skill-group-section__name-row">
                      <h3>{group.label}</h3>
                      <span className="skill-group-section__badge" aria-hidden="true">{t("skills.group.badge")}</span>
                      <span className="skill-group-section__count">{t("skills.group.count", { count: group.skills.length })}</span>
                    </div>
                  </div>
                </div>
                <div className="skill-group-section__meta">
                  {updateCount > 0 ? (
                    <span className="skill-group-section__state skill-group-section__state--update">
                      {t("skills.group.updateCount", { count: updateCount })}
                    </span>
                  ) : null}
                  <span className="skill-group-section__toggle" aria-hidden="true">
                    <span className={`skill-group-section__chevron${isCollapsed ? " is-collapsed" : ""}`}>⌄</span>
                  </span>
                </div>
              </div>
              {!isCollapsed ? (
                <div className="skill-group-section__list">
                  {group.skills.map((skill) => slotted(skill, position++))}
                </div>
              ) : null}
            </section>
          );
        })}
      </>
    );
  } else if (viewMode === "grid") {
    body = (
      <>
        {gridRows.map((row, index) => (
          <VirtualSlot
            key={`row:${index}`}
            list={slots}
            id={`row:${index}`}
            index={index}
            label={row.map((skill) => skill.name).join(", ")}
            className="skill-card-grid__row"
            estimate={GRID_ROW_ESTIMATE}
          >
            {() => row.map((skill) => renderCard(skill, "grid"))}
          </VirtualSlot>
        ))}
      </>
    );
  } else {
    body = <>{visible.map((skill, index) => slotted(skill, index))}</>;
  }

  const projectClients = project
    ? project.clients.map((id) => clients.find((client) => client.id === id)?.name ?? id).join(", ")
      || t("skills.scope.projectNoClients")
    : "";

  return (
    <div className="skills-page">
      <HeaderToolbar>{toolbar}</HeaderToolbar>
      {list.isError ? (
        <div className="dialog-error mcp-page-error" role="alert">
          <span>{failureText(list.error)}</span>
          <button className="secondary-button secondary-button--compact" type="button" onClick={() => void list.refetch()}>
            {t("app.action.retry")}
          </button>
        </div>
      ) : null}
      {data?.sizeWarning ? <p className="mcp-page-warning" role="note">{t("skills.sizeWarning")}</p> : null}
      {data?.agentsCli?.warnings.map((warning, index) => (
        <p key={`${index}-${warning.code}`} className="mcp-page-warning" role="note">
          {errorMessage(warning.code)}
        </p>
      ))}
      {project ? (
        <p className="skills-scope-note" role="note">
          {t(project.share ? "skills.scope.projectNoteShare" : "skills.scope.projectNote", {
            name: project.name,
            clients: projectClients,
          })}
          {project.trust !== "trusted" ? ` ${t("skills.scope.untrusted")}` : ""}
        </p>
      ) : null}
      <SkillSourceSwitcher active={activeSource} storeCount={skills.length} tools={toolTabs} onChange={setSource} />
      {activeSource === STORE_SOURCE ? (
        <div ref={bodyRef} className={`card-list${viewMode === "grid" ? " skill-card-grid" : ""}`}>{body}</div>
      ) : (
        body
      )}
      {renameDialog}
    </div>
  );
}
