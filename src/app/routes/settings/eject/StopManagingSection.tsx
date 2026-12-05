// Settings > Stop managing (M57, `surject eject`): hands every client file
// and skill folder back to the clients. The dialog previews the plan (a dry
// run), runs it on confirmation and then says what is left to do: the
// variables to set, the values to paste by hand (never a value), blocked
// files and failures, with Undo. While the machine (or some clients) is
// handed back, the group says so and offers "Start managing again".

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { useInvalidateStore } from "@/app/apply/changeNotice";
import { SettingsGroup, SettingsItem } from "@/app/components/SettingsGroup";
import { useNotifications } from "@/app/components/notifications";
import { PlaceholderPath } from "@/app/components/PlaceholderPath";
import { displayPath } from "@/app/routes/projects/labels";
import { errorMessage, t, type MessageKey } from "@/i18n/en";
import type {
  EjectPlanView,
  EjectRollbackView,
  EjectSkillAction,
  EjectStatusView,
  EjectStillReason,
} from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport } from "@/ipc/transport";
import { SettingsDialog } from "../SettingsDialog";

export const ejectStatusKey = ["eject_status"] as const;

function failureText(error: unknown): string {
  return error instanceof IpcFailure ? errorMessage(error.code) : t("app.error.unknown");
}

function statusText(status: EjectStatusView): string {
  const since = new Date(status.since);
  const date = Number.isNaN(since.getTime()) ? status.since : since.toLocaleDateString();
  if (status.all || !status.clientNames) {
    return t("settings.eject.status.all", { date });
  }
  return t("settings.eject.status.clients", { date, clients: status.clientNames.join(", ") });
}

const SKILL_ACTIONS: Record<EjectSkillAction, MessageKey> = {
  copy: "settings.eject.skills.copy",
  keep: "settings.eject.skills.keep",
  remove: "settings.eject.skills.remove",
  changed: "settings.eject.skills.changed",
  gone: "settings.eject.skills.gone",
};

const STILL_REASONS: Record<EjectStillReason, MessageKey> = {
  manual: "settings.eject.still.reason.manual",
  uses_data_folder: "settings.eject.still.reason.uses_data_folder",
  blocked: "settings.eject.still.reason.blocked",
  failed: "settings.eject.still.reason.failed",
  skill_link: "settings.eject.still.reason.skill_link",
};

/** The Undo notice: how many files came back, and which were left alone or failed. */
function undoneText(result: EjectRollbackView): string {
  const parts = [
    result.restored === 1
      ? t("settings.eject.undone.one")
      : t("settings.eject.undone.many", { count: result.restored }),
  ];
  if (result.changedSince.length > 0) {
    parts.push(t("settings.eject.undone.changed", { files: result.changedSince.map((file) => displayPath(file)).join(", ") }));
  }
  if (result.errors.length > 0) {
    parts.push(t("settings.eject.undone.errors", { files: result.errors.map((error) => displayPath(error.file)).join(", ") }));
  }
  return parts.join(" ");
}

/** Refetches the status and everything a store change can affect. */
function useInvalidateEject() {
  const queryClient = useQueryClient();
  const invalidate = useInvalidateStore();
  return async () => {
    await Promise.all([queryClient.invalidateQueries({ queryKey: ejectStatusKey }), invalidate()]);
  };
}

export function StopManagingSection() {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const invalidate = useInvalidateEject();
  const [keepAgentSkill, setKeepAgentSkill] = useState(false);
  const [open, setOpen] = useState(false);
  const status = useQuery({
    queryKey: ejectStatusKey,
    queryFn: async () => unwrap(await commands.ejectStatus()),
  });

  const resume = useMutation({
    mutationFn: async () => unwrap(await commands.ejectResume()),
    onSuccess: () => notify({ tone: "success", message: t("settings.eject.resumed") }),
    onError: (error) => notify({ tone: "error", message: failureText(error) }),
    onSettled: () => invalidate(),
  });

  const ejected = status.data ?? null;
  // Blocked or failed leftovers of an eject: once writable, they can be handed back now.
  const leftOver = ejected?.leftOver ?? 0;

  return (
    <SettingsGroup title={t("settings.eject.title")} tone="danger">
      {ejected ? (
        <SettingsItem readonly label={t("settings.eject.status.label")} description={statusText(ejected)}>
          <button
            className="secondary-button secondary-button--compact"
            type="button"
            disabled={resume.isPending}
            onClick={() => resume.mutate()}
          >
            {t("settings.eject.resume")}
          </button>
          {leftOver > 0 ? (
            <button
              className="secondary-button secondary-button--compact danger-button"
              type="button"
              onClick={() => setOpen(true)}
            >
              {t("settings.eject.finish", { count: leftOver })}
            </button>
          ) : null}
        </SettingsItem>
      ) : null}
      {!ejected || !ejected.all ? (
        <SettingsItem
          label={t("settings.eject.label")}
          description={
            <span className="sources-meaning">
              <span>{t("settings.eject.description")}</span>
              <label>
                <input
                  type="checkbox"
                  checked={keepAgentSkill}
                  onChange={(event) => setKeepAgentSkill(event.target.checked)}
                />{" "}
                {t("settings.eject.keepAgentSkill")}
              </label>
            </span>
          }
        >
          <button
            className="secondary-button secondary-button--compact danger-button"
            type="button"
            onClick={() => setOpen(true)}
          >
            {t("settings.eject.open")}
          </button>
        </SettingsItem>
      ) : null}
      {open ? <StopManagingDialog keepAgentSkill={keepAgentSkill} onClose={() => setOpen(false)} /> : null}
    </SettingsGroup>
  );
}

function StopManagingDialog(props: { keepAgentSkill: boolean; onClose: () => void }) {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const invalidate = useInvalidateEject();
  const describedBy = useId();
  const args = { clients: null, keepAgentSkill: props.keepAgentSkill };
  const preview = useQuery({
    queryKey: ["eject_preview", props.keepAgentSkill],
    queryFn: async () => unwrap(await commands.ejectPreview(args)),
    gcTime: 0,
  });

  const run = useMutation({
    mutationFn: async () => unwrap(await commands.ejectRun(args)),
    onSuccess: () => notify({ tone: "success", message: t("settings.eject.done") }),
    onError: (error) => notify({ tone: "error", message: failureText(error) }),
    onSettled: () => invalidate(),
  });

  const undo = useMutation({
    mutationFn: async () => unwrap(await commands.ejectRollback()),
    onSuccess: (result) => {
      const partial = result.changedSince.length > 0 || result.errors.length > 0;
      notify({ tone: partial ? "info" : "success", message: undoneText(result) });
      props.onClose();
    },
    onError: (error) => notify({ tone: "error", message: failureText(error) }),
    onSettled: () => invalidate(),
  });

  const result = run.data;
  const plan = result ?? preview.data;
  const busy = run.isPending || undo.isPending;
  const empty = plan ? plan.clients.length === 0 && plan.files.length === 0 && plan.skills.length === 0 : false;

  return (
    <SettingsDialog
      title={t(result ? "settings.eject.dialog.resultTitle" : "settings.eject.dialog.title")}
      closeLabel={t("settings.eject.dialog.close")}
      role={result ? "dialog" : "alertdialog"}
      describedBy={describedBy}
      wide
      initialFocus="dialog"
      dismissible={!busy}
      onClose={props.onClose}
      actions={
        result ? (
          <>
            {result.ejectId ? (
              <button
                className="secondary-button secondary-button--compact"
                type="button"
                disabled={busy}
                onClick={() => undo.mutate()}
              >
                {t("settings.eject.dialog.undo")}
              </button>
            ) : null}
            <button className="secondary-button secondary-button--compact" type="button" disabled={busy} onClick={props.onClose}>
              {t("settings.eject.dialog.close")}
            </button>
          </>
        ) : (
          <>
            <button className="secondary-button secondary-button--compact" type="button" disabled={busy} onClick={props.onClose}>
              {t("settings.eject.dialog.cancel")}
            </button>
            <button
              className="secondary-button secondary-button--compact danger-button"
              type="button"
              disabled={busy || !plan || empty}
              onClick={() => run.mutate()}
            >
              {t("settings.eject.dialog.confirm")}
            </button>
          </>
        )
      }
    >
      <div id={describedBy}>
        {preview.isError && !result ? (
          <p>{failureText(preview.error)}</p>
        ) : !plan ? (
          <p>{t("settings.eject.loading")}</p>
        ) : empty ? (
          <p>{t("settings.eject.dialog.nothing")}</p>
        ) : (
          <>
            {result ? null : <p>{t("settings.eject.dialog.intro")}</p>}
            <PlanDetails plan={plan} />
            {result ? (
              <>
                {result.stillNeedSurjection.length === 0 ? (
                  <p>{t("settings.eject.after.remove", { folder: displayPath(result.dataFolder) })}</p>
                ) : (
                  <p role="alert">{t("settings.eject.still.warning", { folder: displayPath(result.dataFolder) })}</p>
                )}
                <p>{t("settings.eject.after.resume")}</p>
              </>
            ) : null}
          </>
        )}
      </div>
    </SettingsDialog>
  );
}

function Names(props: { label: MessageKey; names: string[] }) {
  return props.names.length > 0 ? <li>{t(props.label, { names: props.names.join(", ") })}</li> : null;
}

function PlanDetails({ plan }: { plan: EjectPlanView }) {
  const blocked = plan.files.filter((file) => file.outcome === "blocked");
  const failedFiles = plan.files.filter((file) => file.outcome === "failed");
  const failedSkills = plan.skills.filter((skill) => skill.error && !skill.readOnly);
  const blockedSkills = plan.skills.filter((skill) => skill.readOnly);
  return (
    <>
      {plan.stillNeedSurjection.length > 0 ? (
        <section aria-label={t("settings.eject.still.title")}>
          <h4>{t("settings.eject.still.title")}</h4>
          <p>{t("settings.eject.still.description")}</p>
          <ul>
            {plan.stillNeedSurjection.map((still) => {
              const reason = t(STILL_REASONS[still.reason]);
              const text = still.entry
                ? t("settings.eject.still.item", { client: still.clientName, entry: still.entry, file: displayPath(still.file), reason })
                : t("settings.eject.still.file", { client: still.clientName, file: displayPath(still.file), reason });
              return (
                <li key={`${still.client}/${still.entry ?? ""}/${still.file}/${still.reason}`}>
                  {text}
                  {still.detail ? `: ${still.detail}` : null}
                </li>
              );
            })}
          </ul>
        </section>
      ) : null}
      <ul aria-label={t("settings.eject.clientsAria")}>
        {plan.clients.map((client) => (
          <li key={client.id}>
            <strong>{client.name}</strong>
            <ul>
              <Names label="settings.eject.kept" names={client.kept} />
              <Names label="settings.eject.rewritten" names={client.rewritten} />
              <Names label="settings.eject.needsEnv" names={client.needsEnv} />
              <Names label="settings.eject.needsManual" names={client.needsManual} />
              <Names
                label="settings.eject.left"
                names={client.left.map((entry) => (entry.problem ? `${entry.name} (${entry.problem})` : entry.name))}
              />
              <Names label="settings.eject.gone" names={client.gone} />
              <Names label="settings.eject.usesDataFolder" names={client.usesDataFolder} />
            </ul>
          </li>
        ))}
      </ul>
      {plan.skills.length > 0 ? (
        <section aria-label={t("settings.eject.skills.title")}>
          <h4>{t("settings.eject.skills.title")}</h4>
          <ul>
            {plan.skills.map((skill) => (
              <li key={`${skill.client}/${skill.skillId}/${skill.path}`}>
                {skill.clientName}: {skill.skillId}, {t(SKILL_ACTIONS[skill.action])}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {plan.env.length > 0 ? (
        <section aria-label={t("settings.eject.env.title")}>
          <h4>{t("settings.eject.env.title")}</h4>
          <p>{t("settings.eject.env.description")}</p>
          <ul>
            {plan.env.map((env) => (
              <li key={env.name}>
                {env.secret
                  ? t("settings.eject.env.secret", { name: env.name, secret: env.secret, entries: env.entries.join(", ") })
                  : t("settings.eject.env.entry", { name: env.name, entries: env.entries.join(", ") })}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {plan.userVariables.length > 0 ? (
        <section aria-label={t("settings.eject.userVariables.title")}>
          <h4>{t("settings.eject.userVariables.title")}</h4>
          <p>{t("settings.eject.userVariables.description")}</p>
          <ul>
            {plan.userVariables.map((variable) => (
              <li key={variable.name}>
                {t("settings.eject.userVariables.item", { name: variable.name, alias: variable.alias })}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {plan.conflicts.length > 0 ? (
        <section aria-label={t("settings.eject.conflicts.title")}>
          <h4>{t("settings.eject.conflicts.title")}</h4>
          <ul>
            {plan.conflicts.map((conflict) => (
              <li key={conflict.name}>
                {t("settings.eject.conflicts.item", {
                  name: conflict.name,
                  secrets: conflict.secrets.join(", "),
                  entries: conflict.entries.join(", "),
                })}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {plan.manual.length > 0 ? (
        <section aria-label={t("settings.eject.manual.title")}>
          <h4>{t("settings.eject.manual.title")}</h4>
          <p>{t("settings.eject.manual.description")}</p>
          <ul>
            {plan.manual.map((manual) => (
              <li key={`${manual.client}/${manual.entry}/${manual.field}/${manual.key}`}>
                {t("settings.eject.manual.entry", {
                  client: manual.clientName,
                  entry: manual.entry,
                  field: manual.field,
                  key: manual.key,
                  file: displayPath(manual.file),
                  secret: manual.secret,
                })}
                {manual.conflictsWith ? `; ${t("settings.eject.manual.conflict", { other: manual.conflictsWith })}` : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
      {blocked.length > 0 || blockedSkills.length > 0 ? (
        <section aria-label={t("settings.eject.blocked.title")}>
          <h4>{t("settings.eject.blocked.title")}</h4>
          <p>{t("settings.eject.blocked.description")}</p>
          <ul>
            {blocked.map((file) => (
              <li key={file.file}><PlaceholderPath path={file.file} /></li>
            ))}
            {blockedSkills.map((skill) => (
              <li key={skill.path}><PlaceholderPath path={skill.path} /></li>
            ))}
          </ul>
        </section>
      ) : null}
      {failedFiles.length > 0 || failedSkills.length > 0 ? (
        <section aria-label={t("settings.eject.failed.title")}>
          <h4>{t("settings.eject.failed.title")}</h4>
          <p>{t("settings.eject.failed.description")}</p>
          <ul>
            {failedFiles.map((file) => (
              <li key={file.file}>
                <PlaceholderPath path={file.file} />
                {file.error ? `: ${file.error}` : null}
              </li>
            ))}
            {failedSkills.map((skill) => (
              <li key={skill.path}>
                <PlaceholderPath path={skill.path} />
                {skill.error ? `: ${skill.error}` : null}
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </>
  );
}
