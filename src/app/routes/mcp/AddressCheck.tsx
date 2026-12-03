// "Check this address" (#47, 1.2.0): one unauthenticated request to a remote server's host (and, for
// OAuth, its sign-in server's public metadata) tells whether it signs in with OAuth, wants a token
// or is open. Surjection asks once per host before it contacts one and remembers the answer on this
// computer (Settings > Address checks), as it does for online catalogs.

import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useConfirm } from "@/app/components/ConfirmDialog";
import { t } from "@/i18n/en";
import type { AddressCheck, AddressOutcome } from "@/ipc/bindings";
import { unwrap, useTransport } from "@/ipc/transport";
import { failureWithDetail } from "./fieldErrors";

/** Query key of the remembered host decisions (Settings > Address checks). */
export const ADDRESS_HOSTS_KEY = ["address_check_hosts"] as const;

/** The host[:port] of `url`, or "" when it is not an address. */
export function hostOf(url: string): string {
  try {
    return new URL(url.trim()).host;
  } catch {
    return "";
  }
}

/** What an outcome tells the user, in one or two sentences. */
export function outcomeText(check: AddressCheck): string {
  switch (check.outcome) {
    case "oauth": {
      const server = check.oauth?.authorizationServer ?? check.host;
      const registration = check.oauth?.registrationKnown === false
        ? t("mcp.check.oauth.registrationUnknown")
        : check.oauth?.registrationSupported
          ? t("mcp.check.oauth.registration")
          : t("mcp.check.oauth.noRegistration");
      return `${t("mcp.check.oauth", { server })} ${registration}`;
    }
    case "token":
      return t("mcp.check.token", { status: check.status ?? 401 });
    case "open":
      return t("mcp.check.open");
    case "unreachable":
      return t("mcp.check.unreachable", { host: check.host, detail: check.detail });
    case "unexpected":
      return t("mcp.check.unexpected", { status: check.status ?? "?", detail: check.detail });
    case "host_waiting":
      return t("mcp.check.notAllowed", { host: check.host });
  }
}

const TONES: Record<AddressOutcome, string> = {
  oauth: "info",
  token: "info",
  open: "success",
  unreachable: "danger",
  unexpected: "warning",
  host_waiting: "neutral",
};

export type AddressCheckPanelProps = {
  url: string;
  /** A check answered: the sign-in choice follows it. */
  onChecked?: (check: AddressCheck) => void;
};

/** The button, the consent question for a new host, and the outcome. */
export function AddressCheckPanel({ url, onChecked }: AddressCheckPanelProps) {
  const { commands } = useTransport();
  const queryClient = useQueryClient();
  const { confirm, dialog } = useConfirm();
  const [result, setResult] = useState<{ url: string; check: AddressCheck } | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const host = hostOf(url);
  // An outcome is about the address it checked: editing the address drops it.
  const shown = result && result.url === url ? result.check : null;

  async function run() {
    setError("");
    setBusy(true);
    try {
      let check = unwrap(await commands.checkServerAddress(url.trim()));
      if (check.outcome === "host_waiting") {
        const allow = await confirm({
          title: t("mcp.check.consent.title", { host: check.host }),
          body: (
            <>
              <p>{t("mcp.check.consent.body", { host: check.host })}</p>
              <p className="catalog-muted">{t("mcp.check.consent.remember")}</p>
            </>
          ),
          confirmLabel: t("mcp.check.consent.allow", { host: check.host }),
          cancelLabel: t("mcp.check.consent.deny"),
        });
        unwrap(await commands.answerAddressCheckHost(check.host, allow));
        void queryClient.invalidateQueries({ queryKey: ADDRESS_HOSTS_KEY });
        if (allow) {
          check = unwrap(await commands.checkServerAddress(url.trim()));
        }
      }
      setResult({ url, check });
      if (check.outcome !== "host_waiting") {
        onChecked?.(check);
      }
    } catch (failure) {
      setResult(null);
      setError(failureWithDetail(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="address-check">
      <div className="address-check__row">
        <button
          className="secondary-button secondary-button--compact"
          type="button"
          disabled={busy || !host}
          onClick={() => void run()}
        >
          {busy ? t("mcp.check.running") : t("mcp.check.button")}
        </button>
        <span className="mcp-form-hint">
          {host ? t("mcp.check.hint", { host }) : t("mcp.check.hintNoHost")}
        </span>
      </div>
      <div aria-live="polite">
        {shown ? (
          <p className={`address-check__outcome tone-${TONES[shown.outcome]}`}>{outcomeText(shown)}</p>
        ) : null}
        {error ? <p className="field-error">{error}</p> : null}
      </div>
      {dialog}
    </div>
  );
}
