// Sign-in in a remote server's details (#47, 1.2.0): for each client the server is enabled in, how
// that client signs in to it. A client with a login command gets "Sign in with <client>", which
// runs the command after a confirmation that says exactly what runs (no secret is passed; the
// client opens its own sign-in).

import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useConfirm } from "@/app/components/ConfirmDialog";
import { useNotifications } from "@/app/components/notifications";
import { t, type MessageKey } from "@/i18n/en";
import type { ClientSignIn, SignInKind } from "@/ipc/bindings";
import { unwrap, useTransport } from "@/ipc/transport";
import { failureWithDetail } from "./fieldErrors";

const KIND_LABELS: Record<SignInKind, MessageKey> = {
  command: "mcp.signIn.kind.command",
  in_client: "mcp.signIn.kind.inClient",
  connector: "mcp.signIn.kind.connector",
  unsupported: "mcp.signIn.kind.unsupported",
};

export function signInQueryKey(serverId: string) {
  return ["client_sign_in", serverId] as const;
}

export function SignInSection({ serverId, name }: { serverId: string; name: string }) {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const { confirm, dialog } = useConfirm();
  const [running, setRunning] = useState("");
  const steps = useQuery({
    queryKey: signInQueryKey(serverId),
    queryFn: async () => unwrap(await commands.clientSignIn(serverId)),
    meta: { inlineError: true },
  });

  async function signIn(entry: ClientSignIn) {
    const yes = await confirm({
      title: t("mcp.signIn.confirm.title", { client: entry.clientName }),
      body: (
        <>
          <p>{t("mcp.signIn.confirm.body", { client: entry.clientName, name })}</p>
          <pre className="mcp-sign-in__command">{entry.command}</pre>
          <p className="catalog-muted">{t("mcp.signIn.confirm.noSecrets")}</p>
        </>
      ),
      confirmLabel: t("mcp.signIn.confirm.run"),
      cancelLabel: t("mcp.dialog.cancel"),
    });
    if (!yes) {
      return;
    }
    setRunning(entry.client);
    try {
      const run = unwrap(await commands.runClientSignIn(serverId, entry.client));
      notify(
        run.started
          ? { tone: "success", message: t("mcp.signIn.started", { client: entry.clientName }) }
          : { tone: "error", message: t("mcp.signIn.notStarted", { client: entry.clientName, detail: run.detail }) },
      );
    } catch (failure) {
      notify({ tone: "error", message: failureWithDetail(failure) });
    } finally {
      setRunning("");
    }
  }

  let body;
  if (steps.isError) {
    body = <p className="field-error">{failureWithDetail(steps.error)}</p>;
  } else if (!steps.data) {
    body = <p className="mcp-form-hint">{t("mcp.signIn.loading")}</p>;
  } else if (steps.data.length === 0) {
    body = <p className="mcp-server-card__tool-empty">{t("mcp.signIn.none")}</p>;
  } else {
    body = (
      <ul className="mcp-sign-in">
        {steps.data.map((entry) => (
          <li key={entry.client} className="mcp-sign-in__client">
            <div className="mcp-sign-in__head">
              <strong>{entry.clientName}</strong>
              <span className={`status-badge ${entry.kind === "unsupported" ? "tone-warning" : "tone-neutral"}`}>
                {t(KIND_LABELS[entry.kind])}
              </span>
              {entry.verified ? null : <span className="status-badge tone-neutral">{t("mcp.signIn.unverified")}</span>}
              {entry.kind === "command" && entry.command ? (
                <button
                  className="secondary-button secondary-button--compact mcp-sign-in__run"
                  type="button"
                  disabled={running !== ""}
                  onClick={() => void signIn(entry)}
                >
                  {running === entry.client
                    ? t("mcp.signIn.starting")
                    : t("mcp.signIn.run", { client: entry.clientName })}
                </button>
              ) : null}
            </div>
            <p className="mcp-sign-in__steps">{entry.steps}</p>
            {entry.command ? <code className="mcp-sign-in__command">{entry.command}</code> : null}
            {entry.docsUrl ? (
              <p className="mcp-form-hint">
                {t("mcp.signIn.docs")} <span className="mcp-sign-in__docs">{entry.docsUrl}</span>
              </p>
            ) : null}
          </li>
        ))}
      </ul>
    );
  }

  return (
    <section>
      <div className="skill-card__section-header">
        <h4>{t("mcp.signIn.title")}</h4>
      </div>
      {body}
      {dialog}
    </section>
  );
}
