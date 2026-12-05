// Settings > Secrets alias rows on Windows (#58): "Set as user variable…" writes the alias's value
// (typed once into a masked field, or its keyring entry) to HKCU\Environment and points the alias
// at env:NAME on this machine; "Remove user variable" deletes it again, optionally moving the value
// back to the keyring. The value goes one way: nothing here ever receives it back.

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useId, useState } from "react";
import { storeQueryKeys, useChangeNotice } from "@/app/apply/changeNotice";
import { useConfirm } from "@/app/components/ConfirmDialog";
import { useNotifications } from "@/app/components/notifications";
import { failureText } from "@/app/routes/projects/labels";
import { SettingsDialog } from "@/app/routes/settings/SettingsDialog";
import { t } from "@/i18n/en";
import type { AliasEntry } from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport } from "@/ipc/transport";

/** An environment variable name, as core checks it. */
const ENV_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;

export type SetUserVariableDialogProps = {
  alias: AliasEntry;
  onClose: () => void;
};

/** "Set as user variable…": the variable name, then the value (masked) or the keyring entry. */
export function SetUserVariableDialog({ alias, onClose }: SetUserVariableDialogProps) {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const reportChange = useChangeNotice();
  const queryClient = useQueryClient();
  const { confirm, dialog } = useConfirm();
  const formId = useId();
  const limitsId = useId();
  const keyringAlias = alias.reference.startsWith("keyring://");
  const [name, setName] = useState(alias.envName);
  const [fromKeyring, setFromKeyring] = useState(keyringAlias);
  const [value, setValue] = useState("");
  const trimmed = name.trim();
  const nameOk = ENV_NAME.test(trimmed);

  const save = useMutation({
    mutationFn: async ({ sent, overwrite }: { sent: string | null; overwrite: boolean }) =>
      unwrap(await commands.setSecretUserVariable(alias.alias, trimmed, sent, sent === null, overwrite)),
  });

  async function submit() {
    if (!nameOk || (!fromKeyring && value === "")) {
      return;
    }
    // The value leaves the form before it is sent; a retry after "Replace" reuses this copy only.
    const sent = fromKeyring ? null : value;
    setValue("");
    let overwrite = false;
    for (;;) {
      try {
        const result = await save.mutateAsync({ sent, overwrite });
        reportChange(
          result.change,
          t(result.broadcastFailed ? "settings.secrets.userVar.broadcastFailed" : "settings.secrets.userVar.saved", {
            name: result.name,
          }),
        );
        void queryClient.invalidateQueries({ queryKey: storeQueryKeys.secrets });
        onClose();
        return;
      } catch (error) {
        if (!overwrite && error instanceof IpcFailure && error.code === "confirmation_required") {
          const yes = await confirm({
            title: t("settings.secrets.userVar.replaceTitle", { name: trimmed }),
            body: t("settings.secrets.userVar.replaceBody", { name: trimmed }),
            confirmLabel: t("settings.secrets.userVar.replace"),
            cancelLabel: t("settings.secrets.cancel"),
            tone: "danger",
          });
          if (yes) {
            overwrite = true;
            continue;
          }
          return;
        }
        notify({ tone: "error", message: failureText(error) });
        return;
      }
    }
  }

  return (
    <>
      <SettingsDialog
        title={t("settings.secrets.userVar.dialogTitle", { alias: alias.alias })}
        closeLabel={t("settings.secrets.cancel")}
        onClose={onClose}
        describedBy={limitsId}
        dismissible={!save.isPending}
        actions={
          <>
            <button className="secondary-button secondary-button--compact" type="button" onClick={onClose}>
              {t("settings.secrets.cancel")}
            </button>
            <button
              className="primary-button primary-button--compact"
              type="submit"
              form={formId}
              disabled={save.isPending || !nameOk || (!fromKeyring && value === "")}
            >
              {t("settings.secrets.userVar.submit")}
            </button>
          </>
        }
      >
        <form
          id={formId}
          className="project-dialog__field"
          onSubmit={(event) => {
            event.preventDefault();
            void submit();
          }}
        >
          <label className="project-dialog__field">
            <span>{t("settings.secrets.userVar.name")}</span>
            <input
              className="tool-manage-dialog__search"
              type="text"
              spellCheck={false}
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          {!nameOk ? (
            <span className="project-dialog__hint" role="alert">
              {t("import.secret.badEnv")}
            </span>
          ) : null}
          {keyringAlias ? (
            <label className="project-dialog__choice">
              <input type="checkbox" checked={fromKeyring} onChange={(event) => setFromKeyring(event.target.checked)} />
              <span>{t("settings.secrets.userVar.useKeyring")}</span>
            </label>
          ) : null}
          {!fromKeyring ? (
            <label className="project-dialog__field">
              <span>{t("settings.secrets.userVar.value")}</span>
              <input
                className="tool-manage-dialog__search"
                type="password"
                autoComplete="off"
                value={value}
                onChange={(event) => setValue(event.target.value)}
              />
            </label>
          ) : null}
          <span id={limitsId} className="project-dialog__hint">
            {t("settings.secrets.userVar.limits")}
          </span>
        </form>
      </SettingsDialog>
      {dialog}
    </>
  );
}

export type RemoveUserVariableDialogProps = {
  alias: AliasEntry;
  /** The variable Surjection set for the alias. */
  name: string;
  onClose: () => void;
};

/** "Remove user variable": what breaks (the servers using the alias), and the way back to the keyring. */
export function RemoveUserVariableDialog({ alias, name, onClose }: RemoveUserVariableDialogProps) {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const reportChange = useChangeNotice();
  const queryClient = useQueryClient();
  const { confirm, dialog } = useConfirm();
  const bodyId = useId();
  const [toKeyring, setToKeyring] = useState(false);
  const count = alias.servers.length;

  const remove = useMutation({
    mutationFn: async (force: boolean) => unwrap(await commands.removeSecretUserVariable(alias.alias, toKeyring, force)),
  });

  async function submit() {
    let force = false;
    for (;;) {
      try {
        const result = await remove.mutateAsync(force);
        const message = !result.deleted
          ? t("settings.secrets.userVar.gone", { name: result.name, alias: alias.alias })
          : result.movedToKeyring
            ? t("settings.secrets.userVar.movedToKeyring", { name: result.name, alias: alias.alias })
            : t("settings.secrets.userVar.removed", { name: result.name });
        if (result.change) {
          reportChange(result.change, message);
        } else {
          notify({ tone: "success", message });
        }
        void queryClient.invalidateQueries({ queryKey: storeQueryKeys.secrets });
        onClose();
        return;
      } catch (error) {
        if (!force && error instanceof IpcFailure && error.code === "confirmation_required") {
          const yes = await confirm({
            title: t("settings.secrets.userVar.forceTitle", { name }),
            body: t("settings.secrets.userVar.forceBody", { name }),
            confirmLabel: t("settings.secrets.userVar.forceAction"),
            cancelLabel: t("settings.secrets.cancel"),
            tone: "danger",
          });
          if (yes) {
            force = true;
            continue;
          }
          return;
        }
        notify({ tone: "error", message: failureText(error) });
        return;
      }
    }
  }

  return (
    <>
      <SettingsDialog
        title={t("settings.secrets.userVar.removeTitle", { name })}
        closeLabel={t("settings.secrets.cancel")}
        onClose={onClose}
        role="alertdialog"
        describedBy={bodyId}
        dismissible={!remove.isPending}
        actions={
          <>
            <button className="secondary-button secondary-button--compact" type="button" onClick={onClose}>
              {t("settings.secrets.cancel")}
            </button>
            <button
              className="batch-delete-dialog__confirm"
              type="button"
              disabled={remove.isPending}
              onClick={() => void submit()}
            >
              {t("settings.secrets.userVar.removeAction")}
            </button>
          </>
        }
      >
        <div id={bodyId}>
          <p>{t("settings.secrets.userVar.removeBody", { name })}</p>
          {count > 0 && !toKeyring ? (
            <p role="note">
              {count === 1
                ? t("settings.secrets.userVar.removeServersOne", { alias: alias.alias, name })
                : t("settings.secrets.userVar.removeServers", { count, alias: alias.alias, name })}
            </p>
          ) : null}
        </div>
        <label className="project-dialog__choice">
          <input type="checkbox" checked={toKeyring} onChange={(event) => setToKeyring(event.target.checked)} />
          <span>{t("settings.secrets.userVar.toKeyring")}</span>
        </label>
        {toKeyring ? (
          <span className="project-dialog__hint">{t("settings.secrets.userVar.toKeyringHint", { alias: alias.alias })}</span>
        ) : null}
      </SettingsDialog>
      {dialog}
    </>
  );
}
