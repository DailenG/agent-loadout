// Portions derived from SkillDock (https://github.com/DailenG/skilldock), MIT, Copyright (c) 2026 wanghuan
// Dialog shell, header, footer and the client checkbox grid ported from McpEditDialog in
// DailenG/skilldock@181b52b src/app/routes/mcp.tsx; the Form | TOML | Preview tabs and the
// reference picker (SPEC 13.2) are new. New servers are added in `AddServerDialog` (1.2.0); this
// dialog edits a saved one, and its form pieces are shared with the add and source reviews.

import { useQuery } from "@tanstack/react-query";
import {
  lazy,
  Suspense,
  useId,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
} from "react";
import { useChangeNotice } from "@/app/apply/changeNotice";
import { orderByRecommended } from "@/app/clients";
import { AppSelect, type AppSelectOption } from "@/app/components/AppSelect";
import { Modal } from "@/app/components/Modal";
import { RecommendedBadge, recommendedReasonId } from "@/app/components/RecommendedBadge";
import { ToolLogo } from "@/app/components/ToolLogo";
import { errorMessage, t, type MessageKey } from "@/i18n/en";
import {
  BIN_NAME,
  type ClientChoice,
  type ClientInfo,
  type DeliveryKind,
  type IpcError,
  type KeyValue,
  type ServerDraft,
  type TransportKind,
} from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport } from "@/ipc/transport";
import {
  ErrorSummary,
  FieldError,
  failureWithDetail,
  invalidProps,
  useFieldErrors,
  type FieldErrors,
} from "./fieldErrors";
import { isServerId } from "./serverId";

// CodeMirror is most of the bundle and only this tab needs it: load it on first use.
const TomlEditor = lazy(() => import("./TomlEditor").then((module) => ({ default: module.TomlEditor })));

export type EditTab = "form" | "toml" | "preview";

export type ServerEditDialogProps = {
  /** The saved server, loaded with `getServer`. */
  serverId: string;
  /** Clients the server can be enabled for (`ServerList.clients`). */
  clients: readonly ClientInfo[];
  initialTab?: EditTab;
  onClose: () => void;
};

const TABS: { id: EditTab; label: MessageKey }[] = [
  { id: "form", label: "mcp.dialog.tab.form" },
  { id: "toml", label: "mcp.dialog.tab.toml" },
  { id: "preview", label: "mcp.dialog.tab.preview" },
];

export const TRANSPORT_OPTIONS: AppSelectOption<TransportKind>[] = [
  { value: "stdio", label: t("mcp.dialog.transport.stdio") },
  { value: "http", label: t("mcp.dialog.transport.http") },
  { value: "sse", label: t("mcp.dialog.transport.sse") },
];

type DeliveryChoice = DeliveryKind | "default";

const DELIVERY_OPTIONS: AppSelectOption<DeliveryChoice>[] = [
  { value: "default", label: t("mcp.dialog.delivery.default") },
  { value: "auto", label: t("mcp.dialog.delivery.auto") },
  { value: "env", label: t("mcp.dialog.delivery.env") },
  { value: "launch", label: t("mcp.dialog.delivery.launch") },
  { value: "command", label: t("mcp.dialog.delivery.command") },
  { value: "inline", label: t("mcp.dialog.delivery.inline") },
];

const ENV_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;

/** An empty server of `transport` enabled for `clients` (the Add dialog's "Local command"). */
export function emptyDraft(transport: TransportKind = "stdio", clients: string[] = []): ServerDraft {
  return {
    id: "",
    displayName: null,
    description: null,
    transport,
    command: null,
    args: [],
    url: null,
    cwd: null,
    env: [],
    headers: [],
    clients: { allDetected: false, clients },
    delivery: null,
    toolsAllow: [],
    toolsDeny: [],
  };
}

/** A trimmed text field, or null when blank. */
export function optional(value: string | null): string | null {
  const trimmed = value?.trim() ?? "";
  return trimmed ? trimmed : null;
}

/** Key/value rows as saved: keys trimmed, blank rows dropped. */
export function keepRows(rows: KeyValue[]): KeyValue[] {
  return rows
    .map((row) => ({ key: row.key.trim(), value: row.value }))
    .filter((row) => row.key || row.value);
}

/** The draft as saved: blanks are unset, fields of the other transport dropped. */
export function normalizeDraft(draft: ServerDraft): ServerDraft {
  const stdio = draft.transport === "stdio";
  return {
    ...draft,
    id: draft.id.trim(),
    displayName: optional(draft.displayName),
    description: optional(draft.description),
    command: stdio ? optional(draft.command) : null,
    args: stdio ? draft.args : [],
    cwd: stdio ? optional(draft.cwd) : null,
    env: stdio ? keepRows(draft.env) : [],
    url: stdio ? null : optional(draft.url),
    headers: stdio ? [] : keepRows(draft.headers),
  };
}

/** The fields the server form checks, in form order. */
export type ServerField = "id" | "command" | "url" | "clients";
export const SERVER_FIELDS: readonly ServerField[] = ["id", "command", "url", "clients"];

export function serverFieldLabels(): Record<ServerField, string> {
  return {
    id: t("mcp.dialog.id"),
    command: t("mcp.dialog.command"),
    url: t("mcp.dialog.url"),
    clients: t("mcp.dialog.clients"),
  };
}

const REMOTE_URL = /^https?:\/\/\S+$/i;

/**
 * What the dialog checks before the backend does (UX review finding 2): the ID rule, a command for a local
 * server, an http(s) address for a remote one. `taken` ids are the store's (the Add dialog's duplicate check).
 */
export function checkDraft(draft: ServerDraft, taken: readonly string[] = []): FieldErrors<ServerField> {
  const saved = normalizeDraft(draft);
  const errors: FieldErrors<ServerField> = {};
  if (!saved.id) {
    errors.id = t("mcp.dialog.error.idMissing");
  } else if (!isServerId(saved.id)) {
    errors.id = t("mcp.dialog.error.idRule");
  } else if (taken.includes(saved.id)) {
    errors.id = t("mcp.dialog.error.idTaken");
  }
  if (saved.transport === "stdio" && !saved.command) {
    errors.command = t("mcp.dialog.error.commandMissing");
  }
  if (saved.transport !== "stdio") {
    if (!saved.url) {
      errors.url = t("mcp.dialog.error.urlMissing");
    } else if (!REMOTE_URL.test(saved.url)) {
      errors.url = t("mcp.dialog.error.urlScheme");
    }
  }
  return errors;
}

/**
 * A save failure at the field it is about (by code, and for a value by the field the backend's detail
 * names), with the backend's detail; anything else is the footer's.
 */
export function placeFailure(error: unknown): { field: ServerField | null; message: string } {
  const message = failureWithDetail(error);
  if (!(error instanceof IpcFailure)) {
    return { field: null, message };
  }
  if (error.code === "invalid_id") {
    return { field: "id", message };
  }
  if (error.code === "already_exists") {
    return { field: "id", message: t("mcp.dialog.error.idTaken") };
  }
  if (error.code === "invalid_value" || error.code === "missing_field") {
    const detail = error.message.toLowerCase();
    if (/\burl\b/.test(detail)) {
      return { field: "url", message };
    }
    if (/\bcommand\b/.test(detail)) {
      return { field: "command", message };
    }
  }
  return { field: null, message };
}

function failureText(error: unknown): string {
  return error instanceof IpcFailure ? errorMessage(error.code) : t("app.error.unknown");
}

function clientName(clients: readonly ClientInfo[], id: string): string {
  return clients.find((client) => client.id === id)?.name ?? id;
}

/** Server editor (SPEC 13.2): Form, TOML and Preview tabs. */
export function ServerEditDialog(props: ServerEditDialogProps) {
  const { serverId, onClose } = props;
  const { commands } = useTransport();
  const detail = useQuery({
    queryKey: ["get_server", serverId],
    queryFn: async () => unwrap(await commands.getServer(serverId)),
    gcTime: 0,
  });

  const title = t("mcp.dialog.editTitle");

  let body;
  if (detail.data) {
    body = (
      <ServerEditor
        {...props}
        initialDraft={detail.data.draft ?? { ...emptyDraft(), id: serverId }}
        initialToml={detail.data.toml}
        invalid={detail.data.invalid}
        initialTab={detail.data.draft ? props.initialTab : "toml"}
      />
    );
  } else {
    body = (
      <>
        <div className="mcp-edit-dialog__body">
          {detail.isError ? (
            <div className="dialog-error" role="alert">{failureText(detail.error)}</div>
          ) : (
            <p className="mcp-edit-dialog__note">{t("mcp.dialog.loading")}</p>
          )}
        </div>
        <div className="mcp-edit-dialog__footer">
          <button className="secondary-button secondary-button--compact" type="button" onClick={onClose}>
            {t("mcp.dialog.cancel")}
          </button>
        </div>
      </>
    );
  }

  return (
    <Modal className="mcp-edit-dialog" label={title} onClose={onClose}>
      <div className="mcp-edit-dialog__header">
        <h3>{title}</h3>
        <button className="tool-manage-dialog__close" type="button" onClick={onClose} aria-label={t("mcp.dialog.close")}>
          ×
        </button>
      </div>
      {body}
    </Modal>
  );
}

type ServerEditorProps = ServerEditDialogProps & {
  initialDraft: ServerDraft;
  /** The server file. */
  initialToml: string;
  /** The file does not load: only the TOML tab can fix it. */
  invalid?: IpcError | null;
};

/** Which side holds edits the other has not seen yet. */
type Edited = "form" | "toml" | null;

function ServerEditor(props: ServerEditorProps) {
  const { clients, initialDraft, initialToml, invalid, onClose, serverId } = props;
  const { commands } = useTransport();
  const changeNotice = useChangeNotice();
  const [tab, setTab] = useState<EditTab>(props.initialTab ?? "form");
  const [draft, setDraft] = useState(initialDraft);
  const [tomlText, setTomlText] = useState(initialToml);
  // Form edits are written into the TOML text when the TOML tab opens;
  // TOML edits are read into the Form when it is left (a text that does
  // not parse keeps the TOML tab open). Save then always has every edit.
  const [edited, setEdited] = useState<Edited>(null);
  const [isSwitching, setIsSwitching] = useState(false);
  const [error, setError] = useState("");
  const [isSaving, setIsSaving] = useState(false);
  const base = useId();
  const { errors, report, clear } = useFieldErrors(base, SERVER_FIELDS);

  const panelId = `${base}-tabs`;
  const savesToml = tab === "toml";

  function editDraft(update: (current: ServerDraft) => ServerDraft) {
    setDraft(update);
    setEdited("form");
  }

  function editToml(text: string) {
    setTomlText(text);
    setEdited("toml");
  }

  async function selectTab(next: EditTab) {
    if (next === tab || isSwitching) {
      return;
    }
    setError("");
    setIsSwitching(true);
    try {
      if (next === "toml" && edited === "form") {
        setTomlText(unwrap(await commands.serverDraftToToml(normalizeDraft(draft), tomlText)));
        setEdited(null);
      } else if (tab === "toml" && edited === "toml") {
        setDraft(unwrap(await commands.serverTomlToDraft(serverId, tomlText)));
        setEdited(null);
      }
      setTab(next);
    } catch (failure) {
      setError(failureText(failure));
    } finally {
      setIsSwitching(false);
    }
  }

  async function handleSave() {
    setError("");
    if (!savesToml) {
      if (tab !== "form") {
        setTab("form");
      }
      if (!report(checkDraft(draft))) {
        return;
      }
    }
    setIsSaving(true);
    try {
      if (savesToml) {
        const result = unwrap(await commands.saveServerToml(serverId, tomlText));
        changeNotice(result, t("mcp.saved", { name: serverId }));
      } else {
        const saved = normalizeDraft(draft);
        const result = unwrap(await commands.saveServer(saved, false));
        changeNotice(result, t("mcp.saved", { name: saved.displayName ?? saved.id }));
      }
      onClose();
    } catch (failure) {
      const placed = savesToml ? { field: null, message: failureWithDetail(failure) } : placeFailure(failure);
      if (placed.field) {
        setTab("form");
        report({ [placed.field]: placed.message });
      } else {
        setError(placed.message);
      }
      setIsSaving(false);
    }
  }

  return (
    <>
      <div className="mcp-edit-dialog__body">
        <div className="skills-source-tabs mcp-edit-tabs" role="tablist" aria-label={t("mcp.dialog.tabs.aria")}>
          {TABS.map((item) => (
            <button
              key={item.id}
              id={`${panelId}-${item.id}`}
              className={`skills-source-tab${tab === item.id ? " is-selected" : ""}`}
              type="button"
              role="tab"
              aria-selected={tab === item.id}
              aria-controls={`${panelId}-panel`}
              disabled={Boolean(invalid) && item.id !== "toml"}
              onClick={() => void selectTab(item.id)}
            >
              {t(item.label)}
            </button>
          ))}
        </div>
        <div id={`${panelId}-panel`} role="tabpanel" aria-labelledby={`${panelId}-${tab}`} className="mcp-edit-panel">
          {tab === "form" ? (
            <ServerForm
              base={base}
              clients={clients}
              draft={draft}
              mode="edit"
              errors={errors}
              onChange={editDraft}
              onFieldEdited={clear}
            />
          ) : null}
          {tab === "toml" ? (
            <div className="mcp-form-field">
              {invalid ? (
                <div className="dialog-error" role="alert">
                  {errorMessage(invalid.code)}
                </div>
              ) : null}
              <span>{t("mcp.dialog.toml.label")}</span>
              {/* The empty host keeps the editor's box while CodeMirror loads, so nothing flashes. */}
              <Suspense fallback={<div className="mcp-toml-editor" />}>
                <TomlEditor value={tomlText} onChange={editToml} ariaLabel={t("mcp.dialog.toml.label")} />
              </Suspense>
              <p className="mcp-form-hint">{t("mcp.dialog.toml.hint")}</p>
            </div>
          ) : null}
          {tab === "preview" ? <PreviewPanel clients={clients} draft={normalizeDraft(draft)} /> : null}
        </div>
      </div>
      <div className="mcp-edit-dialog__footer">
        <ErrorSummary base={base} errors={savesToml ? {} : errors} labels={serverFieldLabels()} general={error} />
        <button className="secondary-button secondary-button--compact" type="button" onClick={onClose}>
          {t("mcp.dialog.cancel")}
        </button>
        <button
          className="primary-button primary-button--compact"
          type="button"
          onClick={() => void handleSave()}
          disabled={isSaving || isSwitching}
        >
          {isSaving ? t("mcp.dialog.saving") : t("mcp.dialog.save")}
        </button>
      </div>
    </>
  );
}

export type ServerFormProps = {
  /** The `useId` the field ids and messages hang off. */
  base: string;
  clients: readonly ClientInfo[];
  draft: ServerDraft;
  /** `draft`: a proposed server under review (M42): the id is editable. */
  mode: "edit" | "draft";
  errors?: FieldErrors<ServerField>;
  onChange: (update: (draft: ServerDraft) => ServerDraft) => void;
  /** A checked field was edited: its message goes away. */
  onFieldEdited?: (field: ServerField) => void;
};

/** Whether any field behind More options holds a value (it then starts open). */
function hasAdvanced(draft: ServerDraft): boolean {
  return Boolean(
    optional(draft.description) || optional(draft.cwd) || draft.delivery || draft.toolsAllow.length || draft.toolsDeny.length,
  );
}

export function ServerForm({ base, clients, draft, mode, errors = {}, onChange, onFieldEdited }: ServerFormProps) {
  const { commands } = useTransport();
  const aliases = useQuery({
    queryKey: ["list_secret_aliases"],
    queryFn: async () => unwrap(await commands.listSecretAliases()),
  });
  const stdio = draft.transport === "stdio";
  const idHint = `${base}-id-hint`;

  function set<K extends keyof ServerDraft>(key: K, value: ServerDraft[K]) {
    onChange((current) => ({ ...current, [key]: value }));
    if (key === "id" || key === "command" || key === "url") {
      onFieldEdited?.(key as ServerField);
    }
  }

  return (
    <div className="mcp-form">
      <div className="mcp-form-field">
        <label htmlFor={`${base}-id`}>{t("mcp.dialog.id")}</label>
        <input
          {...invalidProps(base, "id", errors.id, mode === "draft" ? idHint : undefined)}
          value={draft.id}
          readOnly={mode === "edit"}
          disabled={mode === "edit"}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => set("id", event.target.value)}
        />
        {mode === "draft" ? <p id={idHint} className="mcp-form-hint">{t("mcp.dialog.idRule")}</p> : null}
        <FieldError base={base} field="id" message={errors.id} />
      </div>
      <label className="mcp-form-field">
        <span>{t("mcp.dialog.displayName")}</span>
        <input value={draft.displayName ?? ""} onChange={(event) => set("displayName", event.target.value)} />
      </label>
      <div className="mcp-form-field">
        <span>{t("mcp.dialog.transport")}</span>
        <AppSelect
          value={draft.transport}
          options={TRANSPORT_OPTIONS}
          ariaLabel={t("mcp.dialog.transport")}
          onChange={(value) => set("transport", value)}
        />
      </div>
      {stdio ? (
        <>
          <CommandField base={base} value={draft.command ?? ""} error={errors.command} onChange={(value) => set("command", value)} />
          <ChipInput
            label={t("mcp.dialog.args")}
            placeholder={t("mcp.dialog.argsPlaceholder")}
            values={draft.args}
            onChange={(values) => set("args", values)}
          />
        </>
      ) : (
        <UrlField base={base} value={draft.url ?? ""} error={errors.url} onChange={(value) => set("url", value)} />
      )}
      <KeyValueEditor
        kind={stdio ? "env" : "headers"}
        rows={stdio ? draft.env : draft.headers}
        aliases={aliases.data ?? []}
        onChange={(rows) => set(stdio ? "env" : "headers", rows)}
      />
      <ClientGrid clients={clients} choice={draft.clients} onChange={(choice) => set("clients", choice)} />
      <MoreOptions initiallyOpen={hasAdvanced(draft)}>
        <ServerAdvancedFields draft={draft} onChange={onChange} />
      </MoreOptions>
    </div>
  );
}

/** The command of a local server, with its message. */
export function CommandField({ base, value, error, onChange }: { base: string; value: string; error?: string; onChange: (value: string) => void }) {
  return (
    <div className="mcp-form-field">
      <label htmlFor={`${base}-command`}>{t("mcp.dialog.command")}</label>
      <input
        {...invalidProps(base, "command", error)}
        value={value}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => onChange(event.target.value)}
      />
      <FieldError base={base} field="command" message={error} />
    </div>
  );
}

/** The address of a remote server, with its message. */
export function UrlField({ base, value, error, onChange }: { base: string; value: string; error?: string; onChange: (value: string) => void }) {
  return (
    <div className="mcp-form-field">
      <label htmlFor={`${base}-url`}>{t("mcp.dialog.url")}</label>
      <input
        {...invalidProps(base, "url", error)}
        type="url"
        value={value}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => onChange(event.target.value)}
      />
      <FieldError base={base} field="url" message={error} />
    </div>
  );
}

/** "More options": the fields most servers never need, collapsed (UX review finding 4). */
export function MoreOptions({ initiallyOpen = false, summary, children }: { initiallyOpen?: boolean; summary?: string; children: ReactNode }) {
  const [open, setOpen] = useState(initiallyOpen);
  const regionId = useId();
  return (
    <div className={`more-options${open ? " is-open" : ""}`}>
      <button
        className="more-options__toggle"
        type="button"
        aria-expanded={open}
        aria-controls={regionId}
        onClick={() => setOpen((current) => !current)}
      >
        <span className="more-options__chevron" aria-hidden="true">{open ? "⌄" : "›"}</span>
        <span>{t("mcp.dialog.moreOptions")}</span>
        {summary && !open ? <span className="more-options__summary">{summary}</span> : null}
      </button>
      {open ? (
        <div id={regionId} className="more-options__body mcp-form">
          {children}
        </div>
      ) : null}
    </div>
  );
}

/** Description, working directory, secret delivery and the tool filters. */
export function ServerAdvancedFields({ draft, onChange }: { draft: ServerDraft; onChange: (update: (draft: ServerDraft) => ServerDraft) => void }) {
  function set<K extends keyof ServerDraft>(key: K, value: ServerDraft[K]) {
    onChange((current) => ({ ...current, [key]: value }));
  }
  return (
    <>
      <label className="mcp-form-field">
        <span>{t("mcp.dialog.description")}</span>
        <input value={draft.description ?? ""} onChange={(event) => set("description", event.target.value)} />
      </label>
      {draft.transport === "stdio" ? (
        <label className="mcp-form-field">
          <span>{t("mcp.dialog.cwd")}</span>
          <input
            value={draft.cwd ?? ""}
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => set("cwd", event.target.value)}
          />
        </label>
      ) : null}
      <div className="mcp-form-field">
        <span>{t("mcp.dialog.delivery")}</span>
        <AppSelect
          value={draft.delivery ?? "default"}
          options={DELIVERY_OPTIONS}
          ariaLabel={t("mcp.dialog.delivery")}
          onChange={(value) => set("delivery", value === "default" ? null : value)}
        />
      </div>
      <ChipInput
        label={t("mcp.dialog.toolsAllow")}
        placeholder={t("mcp.dialog.toolsPlaceholder")}
        values={draft.toolsAllow}
        onChange={(values) => set("toolsAllow", values)}
      />
      <ChipInput
        label={t("mcp.dialog.toolsDeny")}
        placeholder={t("mcp.dialog.toolsPlaceholder")}
        values={draft.toolsDeny}
        onChange={(values) => set("toolsDeny", values)}
      />
    </>
  );
}

export type ChipInputProps = {
  label: string;
  placeholder: string;
  values: string[];
  onChange: (values: string[]) => void;
};

/** Values as removable chips; Enter adds the typed value. */
export function ChipInput({ label, placeholder, values, onChange }: ChipInputProps) {
  const [text, setText] = useState("");

  function commit() {
    if (text.trim()) {
      onChange([...values, text.trim()]);
      setText("");
    }
  }

  function handleKeyDown(event: ReactKeyboardEvent<HTMLInputElement>) {
    if (event.key === "Enter") {
      event.preventDefault();
      commit();
    } else if (event.key === "Backspace" && !text && values.length > 0) {
      onChange(values.slice(0, -1));
    }
  }

  return (
    <div className="mcp-form-field">
      <span>{label}</span>
      <div className="mcp-chip-input">
        {values.map((value, index) => (
          <span key={`${index}-${value}`} className="mcp-chip">
            <span className="mcp-chip__text">{value}</span>
            <button
              className="mcp-chip__remove"
              type="button"
              aria-label={t("mcp.dialog.chip.remove", { value })}
              onClick={() => onChange(values.filter((_, item) => item !== index))}
            >
              ×
            </button>
          </span>
        ))}
        <input
          aria-label={label}
          value={text}
          placeholder={placeholder}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => setText(event.target.value)}
          onKeyDown={handleKeyDown}
          onBlur={commit}
        />
      </div>
    </div>
  );
}

export type KeyValueEditorProps = {
  kind: "env" | "headers";
  rows: KeyValue[];
  aliases: string[];
  onChange: (rows: KeyValue[]) => void;
};

/** Environment variables or headers; values are literals or references. */
export function KeyValueEditor({ kind, rows, aliases, onChange }: KeyValueEditorProps) {
  const label = kind === "env" ? t("mcp.dialog.env") : t("mcp.dialog.headers");

  function update(index: number, row: KeyValue) {
    onChange(rows.map((item, position) => (position === index ? row : item)));
  }

  return (
    <div className="mcp-form-field">
      <span>{label}</span>
      <div className="mcp-kv-list">
        {rows.map((row, index) => (
          <KeyValueRow
            key={index}
            index={index}
            row={row}
            aliases={aliases}
            onChange={(next) => update(index, next)}
            onRemove={() => onChange(rows.filter((_, position) => position !== index))}
          />
        ))}
        <div className="mcp-kv-list__footer">
          <button
            className="secondary-button secondary-button--compact"
            type="button"
            onClick={() => onChange([...rows, { key: "", value: "" }])}
          >
            {kind === "env" ? t("mcp.dialog.kv.addEnv") : t("mcp.dialog.kv.addHeader")}
          </button>
        </div>
        <p className="mcp-form-hint">{t("mcp.dialog.secretsHint", { command: `${BIN_NAME} secrets set <ALIAS>` })}</p>
      </div>
    </div>
  );
}

const ENV_OPTION = "__env";

type KeyValueRowProps = {
  index: number;
  row: KeyValue;
  aliases: string[];
  onChange: (row: KeyValue) => void;
  onRemove: () => void;
};

function KeyValueRow({ index, row, aliases, onChange, onRemove }: KeyValueRowProps) {
  const [askingEnv, setAskingEnv] = useState(false);
  const [envName, setEnvName] = useState("");
  const [envError, setEnvError] = useState("");
  const position = index + 1;
  const options: AppSelectOption<string>[] = [
    { value: ENV_OPTION, label: t("mcp.dialog.ref.env") },
    ...aliases.map((alias) => ({ value: `secret:${alias}`, label: t("mcp.dialog.ref.secret", { alias }) })),
  ];

  function insert(reference: string) {
    onChange({ ...row, value: `${row.value}${reference}` });
  }

  function handlePick(value: string) {
    if (value === ENV_OPTION) {
      setAskingEnv(true);
      setEnvName("");
      setEnvError("");
    } else {
      insert(`\${${value}}`);
    }
  }

  function insertEnv() {
    const name = envName.trim();
    if (!ENV_NAME.test(name)) {
      setEnvError(t("mcp.dialog.ref.envInvalid"));
      return;
    }
    insert(`\${env:${name}}`);
    setAskingEnv(false);
  }

  return (
    <div className="mcp-kv-row">
      <div className="mcp-kv-row__fields">
        <input
          aria-label={t("mcp.dialog.kv.keyAria", { n: position })}
          placeholder={t("mcp.dialog.kv.key")}
          value={row.key}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => onChange({ ...row, key: event.target.value })}
        />
        <input
          aria-label={t("mcp.dialog.kv.valueAria", { n: position })}
          placeholder={t("mcp.dialog.kv.value")}
          value={row.value}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => onChange({ ...row, value: event.target.value })}
        />
        <AppSelect
          className="mcp-kv-row__ref"
          value=""
          options={options}
          selectedLabel={t("mcp.dialog.ref.label")}
          ariaLabel={t("mcp.dialog.ref.aria", { n: position })}
          minMenuWidth={200}
          onChange={handlePick}
        />
        <button
          className="skill-card__icon-button"
          type="button"
          aria-label={t("mcp.dialog.kv.remove", { n: position })}
          data-tooltip={t("mcp.dialog.kv.removeTooltip")}
          onClick={onRemove}
        >
          ×
        </button>
      </div>
      {askingEnv ? (
        <div className="mcp-kv-row__env">
          <input
            aria-label={t("mcp.dialog.ref.envName")}
            placeholder={t("mcp.dialog.ref.envName")}
            value={envName}
            autoFocus
            spellCheck={false}
            autoComplete="off"
            onChange={(event) => setEnvName(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                insertEnv();
              }
            }}
          />
          <button className="secondary-button secondary-button--compact" type="button" onClick={insertEnv}>
            {t("mcp.dialog.ref.insert")}
          </button>
          <button className="ghost-button" type="button" onClick={() => setAskingEnv(false)}>
            {t("mcp.dialog.cancel")}
          </button>
          {envError ? <span className="mcp-form-error">{envError}</span> : null}
        </div>
      ) : null}
    </div>
  );
}

export type ClientGridProps = {
  clients: readonly ClientInfo[];
  choice: ClientChoice;
  onChange: (choice: ClientChoice) => void;
  /** Warn when no client is picked (a new server). */
  warnEmpty?: boolean;
  /** The id of the grid's group, for Go to field. */
  id?: string;
};

/**
 * The client checkbox grid with "All detected clients" (UX review finding 5): the clients installed here
 * first; the rest (not installed, or without an MCP config here) behind "Show N more", unless one of them
 * is picked. No pick at all says so.
 */
export function ClientGrid({ clients, choice, onChange, warnEmpty = false, id }: ClientGridProps) {
  const { allDetected, clients: chosen } = choice;
  const baseId = useId();
  const [showAll, setShowAll] = useState(false);
  const ordered = orderByRecommended(clients, (client) => client.id);
  const ready = (client: ClientInfo) => client.detected && client.supported;
  const shown = ordered.filter((client) => ready(client) || (!allDetected && chosen.includes(client.id)));
  const rest = ordered.filter((client) => !shown.includes(client));
  const visible = showAll ? [...shown, ...rest] : shown;
  const none = !allDetected && chosen.length === 0;

  function setAllDetected(checked: boolean) {
    onChange(
      checked
        ? { allDetected: true, clients: [] }
        : { allDetected: false, clients: clients.filter(ready).map((client) => client.id) },
    );
  }

  function setClient(clientId: string, checked: boolean) {
    const others = chosen.filter((item) => item !== clientId);
    onChange({ allDetected: false, clients: checked ? [...others, clientId] : others });
  }

  return (
    <div className="mcp-form-field" role="group" aria-labelledby={`${baseId}-label`} id={id} tabIndex={id ? -1 : undefined}>
      <span id={`${baseId}-label`}>{t("mcp.dialog.clients")}</span>
      <label className={`mcp-form-app mcp-form-app--all${allDetected ? " is-selected" : ""}`}>
        <input type="checkbox" checked={allDetected} onChange={(event) => setAllDetected(event.target.checked)} />
        <span>{t("mcp.dialog.allDetected")}</span>
      </label>
      <div className="mcp-form-apps">
        {visible.map((client) => {
          const checked = allDetected ? ready(client) : chosen.includes(client.id);
          const disabled = allDetected || !client.supported || (!client.detected && !checked);
          const label = !client.supported
            ? t("mcp.dialog.clientUnsupported", { name: client.name })
            : !client.detected
              ? t("mcp.dialog.clientNotInstalled", { name: client.name })
              : client.name;
          const reasonId = recommendedReasonId(baseId, client.id);
          return (
            <label key={client.id} className={`mcp-form-app${checked ? " is-selected" : ""}${disabled ? " is-disabled" : ""}`}>
              <input
                type="checkbox"
                aria-label={label}
                aria-describedby={reasonId}
                checked={checked}
                disabled={disabled}
                onChange={(event) => setClient(client.id, event.target.checked)}
              />
              <ToolLogo clientId={client.id} name={client.name} />
              <span className="mcp-form-app__name">{label}</span>
              <RecommendedBadge clientId={client.id} variant="mark" reasonId={reasonId} />
            </label>
          );
        })}
      </div>
      {rest.length > 0 ? (
        <button className="link-button mcp-form-apps__more" type="button" aria-expanded={showAll} onClick={() => setShowAll((current) => !current)}>
          {showAll ? t("mcp.dialog.clientsFewer") : t("mcp.dialog.clientsMore", { count: rest.length })}
        </button>
      ) : null}
      {warnEmpty && none ? (
        <p className="dialog-warning mcp-form-apps__none" role="note">
          {t("mcp.dialog.clientsNone")}
        </p>
      ) : null}
    </div>
  );
}

export function PreviewPanel({ clients, draft }: { clients: readonly ClientInfo[]; draft: ServerDraft }) {
  const { commands } = useTransport();
  const noClients = !draft.clients.allDetected && draft.clients.clients.length === 0;
  const preview = useQuery({
    queryKey: ["preview_server", draft],
    queryFn: async () => unwrap(await commands.previewServer(draft)),
    enabled: !noClients,
    gcTime: 0,
    staleTime: 0,
  });

  if (noClients) {
    return <p className="mcp-edit-dialog__note">{t("mcp.dialog.preview.noClients")}</p>;
  }
  if (preview.isError) {
    return <div className="dialog-error" role="alert">{failureText(preview.error)}</div>;
  }
  if (!preview.data) {
    return <p className="mcp-edit-dialog__note">{t("mcp.dialog.preview.loading")}</p>;
  }
  if (preview.data.length === 0) {
    return <p className="mcp-edit-dialog__note">{t("mcp.dialog.preview.empty")}</p>;
  }
  return (
    <div className="mcp-preview-list">
      {orderByRecommended(preview.data, (entry) => entry.client).map((entry) => {
        const name = clientName(clients, entry.client);
        return (
          <section key={entry.client} className={`mcp-preview${entry.problem ? " is-blocked" : ""}`} aria-label={name}>
            <header className="mcp-preview__header">
              <ToolLogo clientId={entry.client} name={name} />
              <strong>{name}</strong>
              <span className="status-badge tone-neutral">{entry.format}</span>
              <span className="mcp-preview__entry">{t("mcp.dialog.preview.entry", { name: entry.name })}</span>
            </header>
            {entry.problem ? (
              <p className="mcp-preview__problem">{errorMessage(entry.problem.code)}</p>
            ) : null}
            {entry.text !== null ? <pre className="mcp-preview__text">{entry.text}</pre> : null}
            {entry.delivery ? (
              <p className="mcp-form-hint">{t("mcp.dialog.preview.delivery", { mode: entry.delivery })}</p>
            ) : null}
            {entry.warnings.map((warning, index) => (
              <p key={`${index}-${warning.code}`} className="mcp-preview__warning">{errorMessage(warning.code)}</p>
            ))}
          </section>
        );
      })}
    </div>
  );
}
