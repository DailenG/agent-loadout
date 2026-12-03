// The secrets of a pasted snippet (#45), for the Add server dialog: the values stay in the backend
// under the paste's token; here each one gets an alias (the reference the draft holds) and a
// destination, with Import's chooser.

import { type AppSelectOption } from "@/app/components/AppSelect";
import { t, type MessageKey } from "@/i18n/en";
import type { ConvertedServer, PastedSecret, PastedSecretChoice, ServerDraft } from "@/ipc/bindings";
import { DEFAULT_SECRET_ANSWER, secretProblem, secretTarget, type SecretAnswer } from "@/app/routes/import/model";
import { SECRET_DESTINATIONS, SecretChooser } from "@/app/routes/import/SecretChooser";

/** The secrets of the pasted server the form was filled from (#45), one per `ConvertedServer.secrets`. */
export type PastedState = {
  name: string;
  /** Holds the values that are not placeholders in the backend; `null` when there are none. */
  token: string | null;
  /** The server's position in the conversion's answer: the token holds the whole snippet's values. */
  server: number;
  secrets: PastedSecret[];
  /** The alias each one has in the draft, as edited. */
  aliases: string[];
  answers: SecretAnswer[];
};

const PASTE_SECRET_CHOICES: AppSelectOption<SecretAnswer["choice"]>[] = [
  ...SECRET_DESTINATIONS,
  { value: "skip", label: t("mcp.dialog.paste.secret.later") },
];

/** A secret alias (`model::ids`): 1 to 64 letters, digits and `_`, not starting with a digit. */
const SECRET_ALIAS = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/;

export function pastedStateOf(result: ConvertedServer, server: number): PastedState | null {
  if (result.secrets.length === 0) {
    return null;
  }
  return {
    name: result.name,
    token: result.token,
    server,
    secrets: result.secrets,
    aliases: result.secrets.map((secret) => secret.alias),
    answers: result.secrets.map(() => DEFAULT_SECRET_ANSWER),
  };
}

function aliasProblem(pasted: PastedState, index: number): MessageKey | null {
  const alias = pasted.aliases[index];
  if (!SECRET_ALIAS.test(alias)) {
    return "mcp.dialog.paste.secret.badAlias";
  }
  return pasted.aliases.some((other, j) => j !== index && other === alias) ? "mcp.dialog.paste.secret.aliasTwice" : null;
}

/** Whether an alias or a destination cannot be used yet (Save waits). */
export function pasteProblems(pasted: PastedState | null): boolean {
  return (
    pasted !== null &&
    pasted.secrets.some(
      (secret, index) =>
        aliasProblem(pasted, index) !== null || (!secret.placeholder && secretProblem(pasted.answers[index]) !== null),
    )
  );
}

/** Where each pasted value goes; "Leave empty for now" sends no target. */
export function pastedChoices(pasted: PastedState): PastedSecretChoice[] {
  return pasted.secrets.flatMap((secret, index) =>
    secret.placeholder ? [] : [{ index, alias: pasted.aliases[index], target: secretTarget(pasted.answers[index]) }],
  );
}

const SECRET_REFERENCE = /\$\{secret:[^}]*\}/g;

/**
 * `draft` with the `occurrence`-th `${secret:…}` reference of `field` (where a pasted secret came
 * from) renamed to `${secret:to}`. The extraction writes a field's references in the order of its
 * secrets, so two secrets of one URL each keep their own reference.
 */
export function renameAlias(draft: ServerDraft, field: string, occurrence: number, to: string): ServerDraft {
  const swap = (value: string) => {
    let seen = -1;
    return value.replace(SECRET_REFERENCE, (reference) => {
      seen += 1;
      return seen === occurrence ? `\${secret:${to}}` : reference;
    });
  };
  if (field === "url") {
    return { ...draft, url: draft.url === null ? null : swap(draft.url) };
  }
  const arg = /^args\[(\d+)\]$/.exec(field);
  if (arg) {
    const position = Number(arg[1]) - 1;
    return { ...draft, args: draft.args.map((value, index) => (index === position ? swap(value) : value)) };
  }
  const dot = field.indexOf(".");
  const kind = field.slice(0, dot);
  const key = field.slice(dot + 1);
  if (kind === "env" || kind === "headers") {
    return { ...draft, [kind]: draft[kind].map((row) => (row.key === key ? { ...row, value: swap(row.value) } : row)) };
  }
  return draft;
}

export type PastedSecretsPanelProps = {
  pasted: PastedState;
  onChange: (next: PastedState) => void;
  /** An alias was edited: the secret's own reference (the `occurrence`-th in its field) follows. */
  onRename: (field: string, occurrence: number, to: string) => void;
};

/**
 * The paste's literal secrets (#45), with Import's chooser: the OS keyring (default; the value
 * goes there from the backend on save), a 1Password reference, an environment variable, or no
 * value yet. A placeholder only gets its alias. Nothing here holds a value.
 */
export function PastedSecretsPanel({ pasted, onChange, onRename }: PastedSecretsPanelProps) {
  function setAlias(index: number, alias: string) {
    // Only an alias the reference can hold reaches the draft; the next valid one rewrites the same reference.
    if (/^[A-Za-z0-9_]*$/.test(alias)) {
      const field = pasted.secrets[index].field;
      const occurrence = pasted.secrets.slice(0, index).filter((secret) => secret.field === field).length;
      onRename(field, occurrence, alias);
    }
    onChange({ ...pasted, aliases: pasted.aliases.map((current, j) => (j === index ? alias : current)) });
  }

  function setAnswer(index: number, answer: SecretAnswer) {
    onChange({ ...pasted, answers: pasted.answers.map((current, j) => (j === index ? answer : current)) });
  }

  return (
    <div
      className="mcp-paste-secrets import-candidate__secrets"
      role="group"
      aria-label={t("mcp.dialog.paste.secrets.aria", { name: pasted.name })}
    >
      <p className="import-candidate__note">{t("mcp.dialog.paste.secrets.intro")}</p>
      <ul className="migrate-secrets">
        {pasted.secrets.map((secret, index) => {
          const label = `${pasted.name} ${secret.field}`;
          const problem = aliasProblem(pasted, index);
          const alias = (
            <input
              className="migrate-secret__input mcp-paste-secret__alias"
              type="text"
              spellCheck={false}
              autoComplete="off"
              aria-label={t("mcp.dialog.paste.secret.aliasAria", { field: label })}
              aria-invalid={problem ? true : undefined}
              value={pasted.aliases[index]}
              onChange={(event) => setAlias(index, event.target.value)}
            />
          );
          if (secret.placeholder) {
            return (
              <li key={index} className="migrate-secret">
                <div className="migrate-secret__copy">
                  <strong>{secret.field}</strong>
                  {alias}
                </div>
                <span className="migrate-secret__later mcp-paste-secret__placeholder">
                  {t("mcp.dialog.paste.secret.placeholder")}
                </span>
                {problem ? (
                  <span className="migrate-secret__problem" role="alert">
                    {t(problem)}
                  </span>
                ) : null}
              </li>
            );
          }
          const answer = pasted.answers[index];
          return (
            <SecretChooser
              key={index}
              field={secret.field}
              label={label}
              alias={alias}
              answer={answer}
              options={PASTE_SECRET_CHOICES}
              hint={t(answer.choice === "skip" ? "mcp.dialog.paste.secret.laterHint" : "mcp.dialog.paste.secret.keyringHint")}
              problem={problem}
              onChange={(next) => setAnswer(index, next)}
            />
          );
        })}
      </ul>
    </div>
  );
}
