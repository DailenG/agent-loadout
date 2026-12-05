// Where one literal secret goes (SPEC 11.7): the OS keyring, a 1Password
// reference or an environment variable, or the caller's fourth choice (Import
// skips the server, the server dialog's paste leaves the alias empty, #45).
// On Windows, the environment variable can also be set as a user variable
// with the value the backend holds (#58). Shared by Import's candidate cards
// and the paste box; no value is ever shown, only a masked mark.

import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { storeQueryKeys } from "@/app/apply/changeNotice";
import { AppSelect, type AppSelectOption } from "@/app/components/AppSelect";
import { t, type MessageKey } from "@/i18n/en";
import { unwrap, useTransport } from "@/ipc/transport";
import { secretProblem, type SecretAnswer } from "./model";

/** The destinations every chooser offers; callers add their own `skip` option. */
export const SECRET_DESTINATIONS: AppSelectOption<SecretAnswer["choice"]>[] = [
  { value: "keyring", label: t("import.secret.keyring") },
  { value: "onepassword", label: t("import.secret.onepassword") },
  { value: "env", label: t("import.secret.env") },
];

export type SecretChooserProps = {
  /** `env.NAME`, `headers.NAME`, `args[N]` or `url`. */
  field: string;
  /** Names the field in labels, e.g. "github env.GITHUB_TOKEN". */
  label: string;
  /** The alias line: its text, or an input when it can be edited. */
  alias: ReactNode;
  answer: SecretAnswer;
  options: AppSelectOption<SecretAnswer["choice"]>[];
  /** The note shown for a keyring or skip choice. */
  hint: string;
  /** Another problem than the answer's own (an alias that cannot be used). */
  problem?: MessageKey | null;
  onChange: (answer: SecretAnswer) => void;
  /** Extra notes under the choice. */
  children?: ReactNode;
};

/** One literal secret: its field, alias, a masked mark and where its value goes. */
export function SecretChooser({ field, label, alias, answer, options, hint, problem, onChange, children }: SecretChooserProps) {
  const shown = problem ?? secretProblem(answer);
  const { commands } = useTransport();
  // Settings > Secrets' overview says whether this machine has user variables (Windows).
  const userEnvSupported =
    useQuery({
      queryKey: storeQueryKeys.secrets,
      queryFn: async () => unwrap(await commands.secretsOverview()),
    }).data?.userEnvSupported ?? false;
  return (
    <li className="migrate-secret">
      <div className="migrate-secret__copy">
        <strong>{field}</strong>
        {alias}
        <span className="migrate-secret__masked" aria-hidden="true">••••••••</span>
      </div>
      <AppSelect
        className="migrate-secret__choice"
        value={answer.choice}
        options={options}
        ariaLabel={t("import.secret.choiceAria", { field: label })}
        onChange={(next) => onChange({ choice: next, text: "" })}
      />
      {answer.choice === "onepassword" ? (
        <input
          className="migrate-secret__input"
          type="text"
          spellCheck={false}
          aria-label={t("import.secret.refAria", { field: label })}
          placeholder="op://vault/item/field"
          value={answer.text}
          onChange={(event) => onChange({ choice: "onepassword", text: event.target.value })}
        />
      ) : answer.choice === "env" ? (
        <>
          <input
            className="migrate-secret__input"
            type="text"
            spellCheck={false}
            aria-label={t("import.secret.envAria", { field: label })}
            placeholder="NAME"
            value={answer.text}
            onChange={(event) => onChange({ choice: "env", text: event.target.value, userVariable: answer.userVariable })}
          />
          <span className="migrate-secret__later">
            {t("import.secret.envHint", { name: answer.text.trim() || "NAME" })}
          </span>
          {userEnvSupported ? (
            <label className="project-dialog__choice migrate-secret__user-variable">
              <input
                type="checkbox"
                aria-label={t("import.secret.userVariableAria", { field: label })}
                checked={answer.userVariable === true}
                onChange={(event) => onChange({ choice: "env", text: answer.text, userVariable: event.target.checked })}
              />
              <span>{t("import.secret.userVariable")}</span>
            </label>
          ) : null}
          {userEnvSupported && answer.userVariable ? (
            <span className="migrate-secret__later">{t("settings.secrets.userVar.limits")}</span>
          ) : null}
        </>
      ) : (
        <span className="migrate-secret__later">{hint}</span>
      )}
      {children}
      {shown ? (
        <span className="migrate-secret__problem" role="alert">
          {t(shown)}
        </span>
      ) : null}
    </li>
  );
}
