// The first-run welcome (M58): what Surjection found on this machine, imported
// in a few clicks, then what happened. Three steps in one dialog:
//
// 1. Welcome: what Surjection does and what the read-only scans found (or that
//    nothing was found, with Add a server / Browse catalogs / Finish), and
//    the SkillDock migration when SkillDock data is on this machine.
// 2. Import: the Import page's own MCP candidate cards (identical entries one
//    row, conflicts with a choice, each literal secret sent to a reference)
//    and its skill adopt rows; Import selected runs `apply_import`, then
//    `adopt_skills`.
// 3. Done: the Import page's result views, Pending changes when the apply did
//    not run, and an optional link to the old "Add a backup remote" step.
//
// The shell shows it once per data folder (`FirstRunWelcome`); the Import
// page opens it again (Guided import).

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import { storeQueryKeys, useChangeNotice, useInvalidateImports, useInvalidateStore } from "@/app/apply/changeNotice";
import { Modal } from "@/app/components/Modal";
import { CandidateCard, useImportNames, useImportScan } from "@/app/routes/import/McpImportSection";
import { useImportResult } from "@/app/routes/import/ImportResult";
import {
  choiceOf,
  editKey,
  IMPORT_SCAN_KEY,
  importableVariants,
  planImport,
  type ImportPlan,
  type ImportState,
} from "@/app/routes/import/model";
import { adoptChoices, initialDecision, unmanagedSkillsQuery, type AdoptDecision } from "@/app/routes/import/skills/adopt";
import { AdoptResultView, ConflictRow, IdenticalRow, resultCounts } from "@/app/routes/import/skills/AdoptPanel";
import { MigrateWizard } from "@/app/routes/migrate/MigrateWizard";
import { BackupRemoteStep } from "@/app/routes/settings/versioning/BackupRemoteStep";
import { USER_ACTIVE_SCOPE } from "@/app/scope/ActiveScope";
import { errorMessage, t, type MessageKey } from "@/i18n/en";
import type { ImportApplied, SkillAdoptResult, UnmanagedSkill } from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport } from "@/ipc/transport";
import { useFirstRunState, type WelcomeInstallTarget } from "./firstRun";

export type WelcomeDialogProps = {
  /** Closed; `finished` once the user reached the end (Finish, Done, or a nothing-found action). */
  onClose: (finished: boolean) => void;
  onOpenInstall: (category: WelcomeInstallTarget) => void;
  onOpenPending: () => void;
  /**
   * "Restore from remote...": the welcome closes as Skip (`onClose(false)` first) and the holder opens the
   * restore flow, which outlives the welcome.
   */
  onOpenRestore: () => void;
};

type Step = 1 | 2 | 3;

const TITLES: Record<Step, MessageKey> = {
  1: "welcome.title.welcome",
  2: "welcome.title.import",
  3: "welcome.title.done",
};

function failureText(error: unknown): string {
  return error instanceof IpcFailure ? errorMessage(error.code) : t("app.error.unknown");
}

function counted(count: number, one: MessageKey, many: MessageKey): string {
  return count === 1 ? t(one) : t(many, { count });
}

const EMPTY_STATE: ImportState = { choices: {}, ids: {}, secrets: {} };

export function WelcomeDialog({ onClose, onOpenInstall, onOpenPending, onOpenRestore }: WelcomeDialogProps) {
  const { commands } = useTransport();
  const queryClient = useQueryClient();
  const changeNotice = useChangeNotice();
  const invalidateImports = useInvalidateImports();
  const invalidateStore = useInvalidateStore();
  const titleId = useId();
  const summaryId = useId();
  const stepId = useId();
  const headingRef = useRef<HTMLHeadingElement | null>(null);
  const firstRun = useFirstRunState();
  const scan = useImportScan();
  const skillScan = useQuery(unmanagedSkillsQuery(commands, USER_ACTIVE_SCOPE, null));
  const remotes = useQuery({
    queryKey: storeQueryKeys.remotes,
    queryFn: async () => unwrap(await commands.remotesOverview()),
  });
  const { names, storeIds } = useImportNames();

  const [step, setStep] = useState<Step>(1);
  const [state, setState] = useState<ImportState>(EMPTY_STATE);
  const [decisions, setDecisions] = useState<Record<string, AdoptDecision>>({});
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [imported, setImported] = useState<{ result: ImportApplied; plan: ImportPlan } | null>(null);
  const [adopted, setAdopted] = useState<SkillAdoptResult | null>(null);
  const [skillError, setSkillError] = useState<string | null>(null);
  const [migrating, setMigrating] = useState(false);
  const [backup, setBackup] = useState<"closed" | "open" | "answered">("closed");

  // A new step replaces the content and its buttons: focus goes to the step's title.
  useEffect(() => {
    headingRef.current?.focus();
  }, [step]);

  const candidates = scan.data?.candidates ?? [];
  const skills = skillScan.data?.candidates ?? [];
  const clientCount = new Set(
    candidates.flatMap((candidate) => candidate.variants.flatMap((variant) => variant.sources.map((source) => source.client))),
  ).size;
  const scanning = scan.isPending || skillScan.isPending;
  const scanError = scan.error ?? skillScan.error;
  const found = candidates.length > 0 || skills.length > 0;

  const plan = useMemo(() => planImport(candidates, state, null, storeIds), [candidates, state, storeIds]);
  const blocked = plan.problems.size > 0;
  const decisionOf = (candidate: UnmanagedSkill) => decisions[candidate.name] ?? initialDecision(candidate);
  const chosenSkills = skills.filter((candidate) => decisionOf(candidate).mode !== "skip").length;

  // What "Select all" covers: importable, with one definition to take, and not in the store yet (a conflict
  // waits for a choice, and a name the store has would need a new id: both stay as the user leaves them).
  const selectableServers = candidates.filter(
    (candidate) => !candidate.conflict && !candidate.inStore && importableVariants(candidate).length > 0,
  );
  const allServers =
    selectableServers.length > 0 &&
    selectableServers.every((candidate) => choiceOf(state, candidate, null).mode !== "skip");
  const identicalSkills = skills.filter((candidate) => !candidate.conflict);
  const allSkills =
    identicalSkills.length > 0 && identicalSkills.every((candidate) => decisionOf(candidate).mode !== "skip");

  const view = useImportResult(imported?.result ?? null, imported?.plan ?? plan, names, summaryId);

  function selectAllServers(checked: boolean) {
    setState((current) => {
      const choices = { ...current.choices };
      for (const candidate of selectableServers) {
        choices[candidate.name] = { mode: checked ? "pick" : "skip", variant: importableVariants(candidate)[0].key };
      }
      return { ...current, choices };
    });
  }

  function selectAllSkills(checked: boolean) {
    setDecisions((current) => {
      const next = { ...current };
      for (const candidate of identicalSkills) {
        next[candidate.name] = { ...decisionOf(candidate), mode: checked ? "pick" : "skip" };
      }
      return next;
    });
  }

  async function importSelected() {
    setBusy(true);
    setError(null);
    const planned = plan;
    let result: ImportApplied | null = null;
    try {
      if (planned.picks.length > 0) {
        result = unwrap(await commands.applyImport(planned.request));
        setImported({ result, plan: planned });
        changeNotice(result.change, t("import.result.toast", { count: result.imported.length + result.definitionOnly.length }));
      }
    } catch (failure) {
      // Nothing was committed: the choices stay for another try.
      setError(failureText(failure));
      setBusy(false);
      await queryClient.invalidateQueries({ queryKey: IMPORT_SCAN_KEY });
      return;
    }
    if (chosenSkills > 0) {
      try {
        const offered = new Set(skills.map((candidate) => candidate.name));
        setAdopted(unwrap(await commands.adoptSkills(USER_ACTIVE_SCOPE, null, adoptChoices(skills, offered, decisions))));
      } catch (failure) {
        if (!result) {
          // Only skills were chosen and none was adopted: stay, with the error, for another try.
          setError(failureText(failure));
          setBusy(false);
          void invalidateImports();
          return;
        }
        setSkillError(failureText(failure));
      }
    }
    setBusy(false);
    setStep(3);
    void invalidateImports();
    void invalidateStore();
    void queryClient.invalidateQueries({ queryKey: IMPORT_SCAN_KEY });
  }

  // What Done announces: the servers' summary and the skills' result (or why the skills failed).
  const skillCounts = adopted ? resultCounts(adopted.folders) : null;
  const announcement =
    step === 3
      ? [
          view.announcement,
          skillCounts ? t("adopt.result.summary", skillCounts) : "",
          skillError ? t("welcome.import.skillsFailed", { error: skillError }) : "",
        ]
          .filter(Boolean)
          .join(" ")
      : "";

  function openInstall(category: WelcomeInstallTarget) {
    onClose(true);
    onOpenInstall(category);
  }

  let body: JSX.Element;
  let actions: JSX.Element;
  if (step === 1) {
    body = (
      <>
        <p>{t("welcome.intro")}</p>
        {scanning ? <p className="migrate-note">{t("welcome.scanning")}</p> : null}
        {scanError ? (
          <div className="dialog-error" role="alert">
            <span>{t("welcome.scanFailed", { error: failureText(scanError) })}</span>
            <button
              className="secondary-button secondary-button--compact"
              type="button"
              onClick={() => {
                void scan.refetch();
                void skillScan.refetch();
              }}
            >
              {t("app.action.retry")}
            </button>
          </div>
        ) : null}
        {!scanning && !scanError && found ? (
          <>
            <p className="welcome-dialog__found">
              {t("welcome.found", {
                servers: counted(candidates.length, "welcome.count.server.one", "welcome.count.server.many"),
                clients: counted(clientCount, "welcome.count.client.one", "welcome.count.client.many"),
                skills: counted(skills.length, "welcome.count.skill.one", "welcome.count.skill.many"),
              })}
            </p>
            <p className="project-dialog__hint">{t("welcome.readOnly")}</p>
          </>
        ) : null}
        {!scanning && !scanError && !found ? <p className="welcome-dialog__found">{t("welcome.nothing")}</p> : null}
        {firstRun.data?.skilldockFound ? (
          <div className="welcome-dialog__skilldock" role="note">
            <p>{t("welcome.skilldock")}</p>
            <button className="secondary-button secondary-button--compact" type="button" onClick={() => setMigrating(true)}>
              {t("migrate.section.open")}
            </button>
          </div>
        ) : null}
        <div className="welcome-dialog__restore">
          <span className="project-dialog__hint">{t("welcome.restore.question")}</span>
          <button
            className="ghost-button"
            type="button"
            onClick={() => {
              onClose(false);
              onOpenRestore();
            }}
          >
            {t("settings.versioning.restoreFrom")}
          </button>
        </div>
      </>
    );
    actions =
      !scanning && !scanError && !found ? (
        <>
          <button className="secondary-button" type="button" onClick={() => openInstall("mcp")}>
            {t("welcome.action.addServer")}
          </button>
          <button className="secondary-button" type="button" onClick={() => openInstall("browse")}>
            {t("welcome.action.browse")}
          </button>
          <button className="primary-button" type="button" onClick={() => onClose(true)}>
            {t("welcome.action.finish")}
          </button>
        </>
      ) : (
        <>
          <button className="ghost-button" type="button" onClick={() => onClose(false)}>
            {t("welcome.action.skip")}
          </button>
          <button className="primary-button" type="button" disabled={scanning || !found} onClick={() => setStep(2)}>
            {t("welcome.action.next")}
          </button>
        </>
      );
  } else if (step === 2) {
    body = (
      <>
        <section className="welcome-dialog__section" aria-labelledby={`${titleId}-servers`}>
          <h4 id={`${titleId}-servers`}>{t("welcome.import.servers")}</h4>
          <p className="project-dialog__hint">{t("welcome.import.serversHint")}</p>
          {candidates.length === 0 ? <p className="migrate-note">{t("welcome.import.noServers")}</p> : null}
          {selectableServers.length > 1 ? (
            <label className="import-candidate__include welcome-dialog__all">
              <input type="checkbox" checked={allServers} onChange={(event) => selectAllServers(event.target.checked)} />
              {t("welcome.import.selectAllServers")}
            </label>
          ) : null}
          <div className="import-candidates">
            {candidates.map((candidate) => (
              <CandidateCard
                key={candidate.name}
                candidate={candidate}
                choice={choiceOf(state, candidate, null)}
                state={state}
                names={names}
                idProblems={plan.idProblems}
                onChoice={(choice) =>
                  setState((current) => ({ ...current, choices: { ...current.choices, [candidate.name]: choice } }))}
                onId={(variant, id) =>
                  setState((current) => ({ ...current, ids: { ...current.ids, [editKey(candidate.name, variant.key)]: id } }))}
                onSecret={(field, answer) =>
                  setState((current) => ({
                    ...current,
                    secrets: { ...current.secrets, [editKey(candidate.name, field)]: answer },
                  }))}
              />
            ))}
          </div>
        </section>
        <section className="welcome-dialog__section" aria-labelledby={`${titleId}-skills`}>
          <h4 id={`${titleId}-skills`}>{t("welcome.import.skills")}</h4>
          <p className="project-dialog__hint">{t("welcome.import.skillsHint")}</p>
          {skills.length === 0 ? <p className="migrate-note">{t("welcome.import.noSkills")}</p> : null}
          {identicalSkills.length > 1 ? (
            <label className="import-candidate__include welcome-dialog__all">
              <input type="checkbox" checked={allSkills} onChange={(event) => selectAllSkills(event.target.checked)} />
              {t("welcome.import.selectAllSkills")}
            </label>
          ) : null}
          <ul className="adopt-list">
            {skills.map((candidate) =>
              candidate.conflict ? (
                <ConflictRow
                  key={candidate.name}
                  candidate={candidate}
                  names={names.client}
                  decision={decisionOf(candidate)}
                  onChange={(decision) => setDecisions((current) => ({ ...current, [candidate.name]: decision }))}
                />
              ) : (
                <IdenticalRow
                  key={candidate.name}
                  candidate={candidate}
                  names={names.client}
                  checked={decisionOf(candidate).mode !== "skip"}
                  onChange={(checked) =>
                    setDecisions((current) => ({
                      ...current,
                      [candidate.name]: { ...decisionOf(candidate), mode: checked ? "pick" : "skip" },
                    }))}
                />
              ),
            )}
          </ul>
        </section>
        <p className="migrate-note" role="status">
          {blocked
            ? t("import.footer.blocked")
            : t("welcome.import.selected", { servers: plan.picks.length, skills: chosenSkills })}
        </p>
        {plan.skippedForSecrets.length > 0 ? (
          <p className="migrate-note">{t("import.review.skippedSecrets", { names: plan.skippedForSecrets.join(", ") })}</p>
        ) : null}
        {error ? (
          <p className="migrate-note" role="alert">
            {t("import.review.failed", { error })}
          </p>
        ) : null}
      </>
    );
    actions = (
      <>
        <button className="ghost-button" type="button" disabled={busy} onClick={() => onClose(false)}>
          {t("welcome.action.skip")}
        </button>
        <button className="secondary-button" type="button" disabled={busy} onClick={() => setStep(1)}>
          {t("welcome.action.back")}
        </button>
        <button
          className="primary-button"
          type="button"
          disabled={busy || blocked || plan.picks.length + chosenSkills === 0}
          onClick={() => void importSelected()}
        >
          {busy ? t("welcome.action.importing") : t("welcome.action.import")}
        </button>
      </>
    );
  } else {
    const run = imported?.result.change.apply ?? null;
    body = (
      <>
        {!imported && !adopted && !skillError ? <p id={summaryId}>{t("welcome.done.nothing")}</p> : null}
        {imported ? (
          <section className="welcome-dialog__section" aria-labelledby={`${titleId}-done-servers`}>
            <h4 id={`${titleId}-done-servers`}>{t("welcome.done.servers")}</h4>
            {run?.status === "done" ? <p className="migrate-note">{t("welcome.done.adopted")}</p> : null}
            {view.body}
          </section>
        ) : null}
        {adopted || skillError ? (
          <section className="welcome-dialog__section" aria-labelledby={`${titleId}-done-skills`}>
            <h4 id={`${titleId}-done-skills`}>{t("welcome.done.skills")}</h4>
            {skillError ? (
              <p className="migrate-note" role="alert">
                {t("welcome.import.skillsFailed", { error: skillError })}
              </p>
            ) : null}
            {adopted ? <AdoptResultView result={adopted} names={names.client} /> : null}
          </section>
        ) : null}
        <p className="project-dialog__hint">{t("welcome.done.later")}</p>
        {remotes.data?.offerBackupRemote && backup !== "answered" ? (
          <div className="welcome-dialog__backup">
            <p className="project-dialog__hint">{t("welcome.done.backup")}</p>
            <button className="ghost-button" type="button" onClick={() => setBackup("open")}>
              {t("welcome.done.backupAction")}
            </button>
          </div>
        ) : null}
      </>
    );
    actions = (
      <>
        {view.needsPending ? (
          <button
            className="secondary-button"
            type="button"
            onClick={() => {
              onClose(true);
              onOpenPending();
            }}
          >
            {t("import.result.openPending")}
          </button>
        ) : null}
        <button className="primary-button" type="button" onClick={() => onClose(true)}>
          {t("welcome.action.finish")}
        </button>
      </>
    );
  }

  return (
    <>
      <Modal
        className="tool-manage-dialog project-dialog settings-dialog settings-dialog--wide welcome-dialog"
        labelledBy={titleId}
        describedBy={
          step === 3 && (imported || (!adopted && !skillError)) ? `${stepId} ${summaryId}` : stepId
        }
        dismissible={!busy}
        initialFocus="dialog"
        onClose={() => onClose(step === 3)}
      >
        <div className="tool-manage-dialog__header">
          <div className="tool-manage-dialog__title">
            <h3 id={titleId} ref={headingRef} tabIndex={-1}>
              {t(TITLES[step])}
            </h3>
            <p id={stepId}>{t("welcome.step", { step })}</p>
          </div>
          <button
            className="tool-manage-dialog__close"
            type="button"
            disabled={busy}
            onClick={() => onClose(step === 3)}
            aria-label={t("welcome.close")}
          >
            ×
          </button>
        </div>
        <div className="project-dialog__body settings-dialog__body">
          {/* Mounted with the dialog, so the import's result is announced when it arrives. */}
          <p className="sr-only" aria-live="polite">
            {announcement}
          </p>
          {body}
        </div>
        <div className="tool-manage-dialog__actions">{actions}</div>
      </Modal>
      {view.dialogs}
      {migrating ? <MigrateWizard onClose={() => setMigrating(false)} onOpenPending={onOpenPending} /> : null}
      {backup === "open" ? <BackupRemoteStep onDone={() => setBackup("answered")} /> : null}
    </>
  );
}
