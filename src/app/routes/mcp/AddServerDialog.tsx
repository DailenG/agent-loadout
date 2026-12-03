// Add server (1.2.0, the UX review's Screens 1 and 2): one dialog, two states. Input: paste or type a
// server URL, a config snippet or a command; the backend says what it is as you type
// (`analyze_server_input`). Review: name and ID (checked against the rule as you leave the field,
// with a suggestion), the connection, how it signs in (with "Check this address"), the clients it
// starts enabled in (the detected ones that fit, preselected), and More options with today's
// advanced fields. A repository or folder hands off to Install > MCP > From Git or folder; a server a
// client already has offers Import instead. Saving reports at the field, with a summary next to the
// button. Enter continues, Ctrl+Enter saves, Esc asks before it drops what was typed.

import { useQuery } from "@tanstack/react-query";
import {
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type ClipboardEvent as ReactClipboardEvent,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { useChangeNotice } from "@/app/apply/changeNotice";
import { AppSelect } from "@/app/components/AppSelect";
import { useConfirm } from "@/app/components/ConfirmDialog";
import { Modal } from "@/app/components/Modal";
import type { ImportTarget } from "@/app/routes/import/model";
import type { McpSourcePrefill } from "@/app/routes/install/McpSourcePanel";
import { errorMessage, t } from "@/i18n/en";
import type { AddressCheck, AnalyzedInput, ClientInfo, ConvertedServer, ServerDraft, TransportKind } from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport } from "@/ipc/transport";
import { AddressCheckPanel } from "./AddressCheck";
import { addedMessage, enabledClientNames } from "./addedMessage";
import { ErrorSummary, FieldError, failureWithDetail, invalidProps, useFieldErrors } from "./fieldErrors";
import { pastedChoices, pastedStateOf, PastedSecretsPanel, pasteProblems, renameAlias, type PastedState } from "./PastedSecrets";
import { isServerId } from "./serverId";
import {
  ChipInput,
  ClientGrid,
  CommandField,
  checkDraft,
  emptyDraft,
  KeyValueEditor,
  MoreOptions,
  normalizeDraft,
  placeFailure,
  PreviewPanel,
  SERVER_FIELDS,
  ServerAdvancedFields,
  serverFieldLabels,
  TRANSPORT_OPTIONS,
  UrlField,
  type ServerField,
} from "./ServerEditDialog";

/** Where the dialog sends what it does not add itself. */
export type AddHandOff =
  | { kind: "source"; source: McpSourcePrefill }
  | { kind: "browse" }
  | { kind: "import"; target?: ImportTarget };

export type AddServerDialogProps = {
  clients: readonly ClientInfo[];
  /** The store's server ids: a taken ID is said at the field before the backend refuses it. */
  takenIds: readonly string[];
  /** Text to start with (Ctrl+V on the MCP page, Install > MCP's field): detected at once. */
  initialText?: string;
  /** `command`: straight to the review with an empty local command ("Local command"). */
  start?: "input" | "command";
  /** Servers the clients have that Surjection does not manage (the Import link's count). */
  importCount?: number;
  onHandOff: (handOff: AddHandOff) => void;
  onClose: () => void;
};

type SignIn = "oauth" | "token" | "none";

/** How long typing pauses before the input is detected, in milliseconds. */
const DETECT_DELAY_MS = 300;

function clientName(clients: readonly ClientInfo[], id: string): string {
  return clients.find((client) => client.id === id)?.name ?? id;
}

export function AddServerDialog({
  clients,
  takenIds,
  initialText = "",
  start = "input",
  importCount,
  onHandOff,
  onClose,
}: AddServerDialogProps) {
  const { commands } = useTransport();
  const changeNotice = useChangeNotice();
  const { confirm, dialog: confirmDialog } = useConfirm();
  const base = useId();
  const title = t("mcp.add.title");

  const [step, setStep] = useState<"input" | "review">("input");
  const [text, setText] = useState(initialText);
  const [analysis, setAnalysis] = useState<{ text: string; result: AnalyzedInput } | null>(null);
  const [analyzing, setAnalyzing] = useState(false);
  const [inputError, setInputError] = useState("");
  const [picking, setPicking] = useState<ConvertedServer[] | null>(null);

  const [draft, setDraft] = useState<ServerDraft>(() => emptyDraft());
  const [suggestedId, setSuggestedId] = useState("");
  const [idTouched, setIdTouched] = useState(false);
  const [idSuggestion, setIdSuggestion] = useState("");
  const [signIn, setSignIn] = useState<SignIn | null>(null);
  const [pasted, setPasted] = useState<PastedState | null>(null);
  const [filledFrom, setFilledFrom] = useState<ConvertedServer | null>(null);
  const [existing, setExisting] = useState<AnalyzedInput["existing"]>([]);
  const [showPreview, setShowPreview] = useState(false);
  const [general, setGeneral] = useState("");
  const [saving, setSaving] = useState(false);
  // Something was typed, pasted or chosen: Esc asks before it drops it.
  const [touched, setTouched] = useState(initialText.trim() !== "");
  const { errors, report, clear, setErrors } = useFieldErrors<ServerField>(base, SERVER_FIELDS);

  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const nameRef = useRef<HTMLInputElement | null>(null);
  const latestText = useRef(initialText);
  const immediate = useRef(initialText.trim() !== "");

  const aliases = useQuery({
    queryKey: ["list_secret_aliases"],
    queryFn: async () => unwrap(await commands.listSecretAliases()),
  });

  // Values of pasted snippets stay in the backend under their token: the one the review uses, and the
  // latest detection's. Each is dropped when replaced or when the dialog closes without saving.
  const pasteToken = useRef<string | null>(null);
  const detectToken = useRef<string | null>(null);
  const dropToken = useCallback(
    (token: string | null) => {
      if (token && token !== pasteToken.current && token !== detectToken.current) {
        void commands.discardPaste(token);
      }
    },
    [commands],
  );
  useEffect(
    () => () => {
      for (const token of new Set([pasteToken.current, detectToken.current])) {
        if (token) {
          void commands.discardPaste(token);
        }
      }
    },
    [commands],
  );

  const detect = useCallback(
    async (value: string): Promise<AnalyzedInput | null> => {
      latestText.current = value;
      if (!value.trim()) {
        setAnalysis(null);
        setInputError("");
        return null;
      }
      setAnalyzing(true);
      try {
        const result = unwrap(await commands.analyzeServerInput(value));
        const token = result.snippet?.find((server) => server.token !== null)?.token ?? null;
        if (latestText.current !== value) {
          // A later keystroke won; this answer's values are not needed.
          if (token) {
            void commands.discardPaste(token);
          }
          return null;
        }
        const previous = detectToken.current;
        detectToken.current = token;
        dropToken(previous);
        setAnalysis({ text: value, result });
        setInputError("");
        return result;
      } catch (failure) {
        if (latestText.current === value) {
          setAnalysis(null);
          setInputError(failureWithDetail(failure));
        }
        return null;
      } finally {
        if (latestText.current === value) {
          setAnalyzing(false);
        }
      }
    },
    [commands, dropToken],
  );

  // The detection under way: Continue waits for it instead of dropping the key press.
  const inFlight = useRef<{ text: string; promise: Promise<AnalyzedInput | null> } | null>(null);
  const analyze = useCallback(
    (value: string) => {
      const promise = detect(value);
      inFlight.current = { text: value, promise };
      return promise;
    },
    [detect],
  );

  // Detection as you type (debounced), at once after a paste or for the text the dialog opened with.
  useEffect(() => {
    if (step !== "input") {
      return;
    }
    if (analysis?.text === text) {
      return;
    }
    const delay = immediate.current ? 0 : DETECT_DELAY_MS;
    immediate.current = false;
    const timer = window.setTimeout(() => void analyze(text), delay);
    return () => window.clearTimeout(timer);
  }, [analysis, analyze, step, text]);

  // Each state starts where the user works next: the input, or the review's first field.
  useEffect(() => {
    (step === "input" ? inputRef.current : nameRef.current)?.focus();
  }, [step]);

  const defaultsFor = useCallback(
    async (transport: TransportKind) => {
      try {
        return unwrap(await commands.defaultClientsFor(transport));
      } catch {
        return [];
      }
    },
    [commands],
  );

  function review(next: ServerDraft, from: AnalyzedInput["existing"]) {
    setDraft(next);
    setSuggestedId(next.id);
    setIdTouched(false);
    setIdSuggestion("");
    setErrors({});
    setGeneral("");
    setExisting(from);
    setSignIn(next.transport === "stdio" ? null : next.headers.length > 0 ? "token" : null);
    setShowPreview(false);
    setPicking(null);
    setStep("review");
  }

  async function startCommand() {
    review({ ...emptyDraft("stdio"), clients: { allDetected: false, clients: await defaultsFor("stdio") } }, []);
    setPasted(null);
    setFilledFrom(null);
  }

  // "Local command" from the menu: the review with an empty command.
  const started = useRef(false);
  useEffect(() => {
    if (start === "command" && !started.current) {
      started.current = true;
      void startCommand();
    }
  });

  async function takeConverted(server: ConvertedServer, position: number) {
    if (!server.draft) {
      return;
    }
    const next = { ...server.draft, clients: { allDetected: false, clients: await defaultsFor(server.draft.transport) } };
    // The review now holds this paste's values; an earlier one's can go.
    const previous = pasteToken.current;
    pasteToken.current = server.token;
    if (detectToken.current === server.token) {
      detectToken.current = null;
    }
    dropToken(previous);
    setPasted(pastedStateOf(server, position));
    setFilledFrom(server);
    review(next, []);
    // The raw paste may hold a secret: it is not kept on screen once converted.
    setText("");
    latestText.current = "";
    setAnalysis(null);
  }

  async function handleContinue() {
    const pending = inFlight.current?.text === text ? inFlight.current.promise : null;
    const result = analysis?.text === text ? analysis.result : await (pending ?? analyze(text));
    if (!result) {
      if (!text.trim()) {
        setInputError(t("mcp.add.empty"));
        inputRef.current?.focus();
      }
      return;
    }
    switch (result.kind) {
      case "url":
      case "command":
        if (result.draft) {
          setPasted(null);
          setFilledFrom(null);
          review(result.draft, result.existing);
        }
        return;
      case "snippet": {
        const servers = result.snippet ?? [];
        const usable = servers.filter((server) => server.draft && !server.problem);
        if (servers.length === 1 && usable.length === 1) {
          await takeConverted(usable[0], 0);
        } else {
          setPicking(servers);
          if (usable.length === 0) {
            setInputError(servers.length === 0 ? t("mcp.dialog.paste.none") : t("mcp.add.snippetUnusable"));
            inputRef.current?.focus();
          }
        }
        return;
      }
      case "repository":
        if (result.repository) {
          onHandOff({ kind: "source", source: { kind: "git", url: result.repository.url } });
        }
        return;
      case "folder":
        if (result.folder) {
          const name = result.folder.placeholder.split(/[\\/]/).filter(Boolean).at(-1) ?? result.folder.placeholder;
          onHandOff({
            kind: "source",
            source: { kind: "folder", folder: { token: result.folder.token, path: result.folder.placeholder, name } },
          });
        }
        return;
      default:
        setInputError(t("mcp.add.unknown"));
        inputRef.current?.focus();
    }
  }

  function setField<K extends keyof ServerDraft>(key: K, value: ServerDraft[K]) {
    setDraft((current) => ({ ...current, [key]: value }));
    setTouched(true);
    if (key === "id") {
      // Before the render: an ID check already under way sees the new value at once.
      currentId.current = value as string;
    }
    if (key === "command" || key === "url") {
      clear(key as ServerField);
    }
  }

  // The ID follows the name until the user edits the ID itself.
  const name = draft.displayName ?? "";
  useEffect(() => {
    if (step !== "review" || idTouched) {
      return;
    }
    if (!name.trim()) {
      setDraft((current) => (current.id === suggestedId ? current : { ...current, id: suggestedId }));
      return;
    }
    let live = true;
    const timer = window.setTimeout(() => {
      void commands.suggestServerId(name).then((answer) => {
        if (live && answer.status === "ok") {
          setDraft((current) => ({ ...current, id: answer.data }));
        }
      });
    }, DETECT_DELAY_MS);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [commands, idTouched, name, step, suggestedId]);

  // The ID as typed now: an answer about an earlier value (the field was left, then a fix clicked) is dropped.
  const currentId = useRef(draft.id);
  currentId.current = draft.id;

  /** The ID's message and a fix, as the field is left or the server saved; `undefined` for a stale value. */
  async function checkId(id: string): Promise<{ message?: string } | undefined> {
    const trimmed = id.trim();
    let message: string | undefined;
    if (!trimmed) {
      message = t("mcp.dialog.error.idMissing");
    } else if (!isServerId(trimmed)) {
      message = t("mcp.dialog.error.idRule");
    } else if (takenIds.includes(trimmed)) {
      message = t("mcp.dialog.error.idTaken");
    }
    let suggestion = "";
    if (message && trimmed) {
      try {
        const suggested = unwrap(await commands.suggestServerId(trimmed));
        suggestion = suggested === trimmed ? "" : suggested;
      } catch {
        // No suggestion: the rule still says what to type.
      }
    }
    if (currentId.current !== id) {
      return undefined;
    }
    if (message) {
      setIdSuggestion(suggestion);
    }
    return { message };
  }

  // Leaving the field says what is wrong with the ID; a message the save left (a taken ID) stays until the ID
  // is edited.
  async function handleIdBlur() {
    const value = draft.id;
    const checked = await checkId(value);
    if (checked?.message && currentId.current === value) {
      setErrors((current) => ({ ...current, id: checked.message }));
    }
  }

  function chooseSignIn(next: SignIn) {
    setSignIn(next);
    setTouched(true);
    if (next === "token" && draft.headers.length === 0) {
      setField("headers", [{ key: "Authorization", value: "Bearer " }]);
    } else if (
      next !== "token" &&
      draft.headers.length === 1 &&
      draft.headers[0].key === "Authorization" &&
      draft.headers[0].value === "Bearer "
    ) {
      // The untouched header "Needs a token" added goes with it.
      setField("headers", []);
    }
  }

  function applyCheck(check: AddressCheck) {
    if (check.outcome === "oauth") {
      chooseSignIn("oauth");
    } else if (check.outcome === "token") {
      chooseSignIn("token");
    } else if (check.outcome === "open") {
      chooseSignIn("none");
    }
  }

  async function handleSave() {
    if (saving) {
      return;
    }
    setGeneral("");
    const found = checkDraft(draft, takenIds);
    if (found.id) {
      void checkId(draft.id);
    }
    if (!report(found)) {
      return;
    }
    if (pasteProblems(pasted)) {
      setGeneral(t("mcp.add.secretsIncomplete"));
      return;
    }
    setSaving(true);
    const saved = normalizeDraft(draft);
    try {
      const result = unwrap(
        await (pasted?.token
          ? commands.savePastedServer(saved, true, { token: pasted.token, server: pasted.server, choices: pastedChoices(pasted) })
          : commands.saveServer(saved, true)),
      );
      // Saved: the backend took the paste's values.
      if (pasted?.token === pasteToken.current) {
        pasteToken.current = null;
      }
      changeNotice(
        result,
        addedMessage(saved.displayName ?? saved.id, enabledClientNames(saved.clients, clients)),
        { kind: "server", id: saved.id },
      );
      onClose();
    } catch (failure) {
      const placed = placeFailure(failure);
      if (placed.field) {
        if (placed.field === "id") {
          if (failure instanceof IpcFailure && failure.code === "already_exists") {
            // The backend's suggestion is unique against the store.
            try {
              setIdSuggestion(unwrap(await commands.suggestServerId(saved.id)));
            } catch {
              // The message alone.
            }
          } else {
            void checkId(draft.id);
          }
        }
        report({ [placed.field]: placed.message });
      } else {
        setGeneral(placed.message);
      }
      setSaving(false);
    }
  }

  const dirty = touched || text.trim() !== "";

  // Ctrl+Enter saves a tick later, after a chip field has committed what was typed in it.
  const saveRef = useRef(handleSave);
  saveRef.current = handleSave;

  async function requestClose() {
    if (saving) {
      return;
    }
    if (
      dirty &&
      !(await confirm({
        title: t("mcp.add.discard.title"),
        body: <p>{t("mcp.add.discard.body")}</p>,
        confirmLabel: t("mcp.add.discard.confirm"),
        cancelLabel: t("mcp.add.discard.keep"),
        tone: "danger",
      }))
    ) {
      return;
    }
    onClose();
  }

  function handleKeyDown(event: ReactKeyboardEvent<HTMLDivElement>) {
    if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      if (step === "review") {
        window.setTimeout(() => void saveRef.current(), 0);
      } else {
        void handleContinue();
      }
    }
  }

  function handleInputKeyDown(event: ReactKeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === "Enter" && !event.shiftKey && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      void handleContinue();
    }
  }

  function handlePaste(event: ReactClipboardEvent<HTMLTextAreaElement>) {
    // The pasted text is detected at once, not after the typing pause.
    if (event.clipboardData.getData("text/plain")) {
      immediate.current = true;
    }
  }

  const result = analysis?.text === text ? analysis.result : null;
  const remote = draft.transport !== "stdio";
  const labels = serverFieldLabels();
  const existingNotice = (entries: AnalyzedInput["existing"]) =>
    entries.length > 0 ? (
      <div className="dialog-warning add-server__existing" role="note">
        <p>
          {t("mcp.add.existing", {
            client: entries[0].clientName,
            entry: entries[0].entryName,
          })}
        </p>
        <button
          className="secondary-button secondary-button--compact"
          type="button"
          onClick={() => onHandOff({ kind: "import", target: { name: entries[0].entryName } })}
        >
          {t("mcp.add.existing.import")}
        </button>
      </div>
    ) : null;

  // Only a recognized kind is announced while typing; "Detecting" and the not-recognized hint stay quiet
  // (Continue reports an unknown input as an error).
  let detection = "";
  let quiet = "";
  if (step === "input" && text.trim()) {
    if (analyzing && !result) {
      quiet = t("mcp.add.detecting");
    } else if (result) {
      if (result.kind === "unknown") {
        quiet = t("mcp.add.detected.unknown");
      } else {
        detection = t("mcp.add.detected", { what: result.message });
      }
    }
  }

  const inputStep = (
    <>
      <div className="mcp-edit-dialog__body add-server">
        <div className="mcp-form-field">
          <label htmlFor={`${base}-input`}>{t("mcp.add.input.label")}</label>
          <textarea
            ref={inputRef}
            id={`${base}-input`}
            className="mcp-json-editor add-server__input"
            placeholder={t("mcp.add.input.placeholder")}
            value={text}
            spellCheck={false}
            autoFocus
            aria-invalid={inputError ? true : undefined}
            aria-describedby={`${base}-input-detected${inputError ? ` ${base}-input-error` : ""}`}
            onChange={(event) => {
              setText(event.target.value);
              setTouched(true);
              setInputError("");
              setPicking(null);
            }}
            onPaste={handlePaste}
            onKeyDown={handleInputKeyDown}
          />
          <p id={`${base}-input-detected`} className="add-server__detected">
            {/* Polite live region: a recognized kind is announced as it changes. */}
            <span role="status">{detection}</span>
            {quiet ? <span>{quiet}</span> : null}
          </p>
          <div aria-live="polite">
            <FieldError base={base} field="input" message={inputError} />
          </div>
        </div>
        {result ? existingNotice(result.existing) : null}
        {picking && picking.length > 0 ? (
          <ul className="mcp-paste-results" aria-label={t("mcp.dialog.paste.results")}>
            {picking.filter((server) => server.draft && !server.problem).length > 1 ? (
              <li className="mcp-form-hint">{t("mcp.dialog.paste.pick")}</li>
            ) : null}
            {picking.map((server, index) => {
              const usable = server.draft && !server.problem;
              return (
                <li key={`${index}-${server.name}`} className={`mcp-paste-result${usable ? "" : " is-problem"}`}>
                  <span className="mcp-paste-result__name">{server.name}</span>
                  <span className="mcp-paste-result__source">
                    {t("mcp.dialog.paste.from", { client: clientName(clients, server.sourceClient) })}
                  </span>
                  {server.problem ? (
                    <span className="mcp-paste-result__problem">{errorMessage(server.problem.code)}</span>
                  ) : null}
                  {usable ? (
                    <button
                      className="secondary-button secondary-button--compact"
                      type="button"
                      aria-label={t("mcp.dialog.paste.useAria", { name: server.name })}
                      onClick={() => void takeConverted(server, index)}
                    >
                      {t("mcp.dialog.paste.use")}
                    </button>
                  ) : null}
                </li>
              );
            })}
          </ul>
        ) : null}
        <nav className="add-server__others" aria-label={t("mcp.add.others.aria")}>
          <span>{t("mcp.add.others")}</span>
          <button className="link-button" type="button" onClick={() => void startCommand()}>
            {t("mcp.add.localCommand")}
          </button>
          <button
            className="link-button"
            type="button"
            onClick={() => onHandOff({ kind: "source", source: { kind: "git", url: "" } })}
          >
            {t("mcp.add.fromSource")}
          </button>
          <button className="link-button" type="button" onClick={() => onHandOff({ kind: "browse" })}>
            {t("mcp.add.browse")}
          </button>
          <button className="link-button" type="button" onClick={() => onHandOff({ kind: "import" })}>
            {importCount ? t("mcp.add.importCount", { count: importCount }) : t("mcp.add.import")}
          </button>
        </nav>
      </div>
      <div className="mcp-edit-dialog__footer">
        <span className="add-server__keys mcp-form-hint">{t("mcp.add.keys.input")}</span>
        <button className="secondary-button secondary-button--compact" type="button" onClick={() => void requestClose()}>
          {t("mcp.dialog.cancel")}
        </button>
        <button className="primary-button primary-button--compact" type="button" onClick={() => void handleContinue()}>
          {t("mcp.add.continue")}
        </button>
      </div>
    </>
  );

  const idHint = `${base}-id-hint`;
  const reviewStep = (
    <>
      <div className="mcp-edit-dialog__body add-server">
        <button className="link-button add-server__back" type="button" onClick={() => setStep("input")}>
          {t("mcp.add.back")}
        </button>
        {existingNotice(existing)}
        {filledFrom ? (
          <p className="mcp-paste-box__filled" role="status">
            {t("mcp.add.filled", { name: filledFrom.name, client: clientName(clients, filledFrom.sourceClient) })}{" "}
            <button className="link-button" type="button" onClick={() => setStep("input")}>
              {t("mcp.add.pasteAnother")}
            </button>
          </p>
        ) : null}
        <div className="mcp-form">
          <div className="mcp-form-field">
            <label htmlFor={`${base}-name`}>{t("mcp.add.name")}</label>
            <input
              ref={nameRef}
              id={`${base}-name`}
              value={name}
              placeholder={draft.id}
              autoComplete="off"
              onChange={(event) => setField("displayName", event.target.value)}
            />
          </div>
          <div className="mcp-form-field">
            <label htmlFor={`${base}-id`}>{t("mcp.dialog.id")}</label>
            <input
              {...invalidProps(base, "id", errors.id, idHint)}
              value={draft.id}
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => {
                setIdTouched(true);
                setField("id", event.target.value);
                clear("id");
                setIdSuggestion("");
              }}
              onBlur={() => void handleIdBlur()}
            />
            <p id={idHint} className="mcp-form-hint">{t("mcp.dialog.idRule")}</p>
            <FieldError base={base} field="id" message={errors.id}>
              {idSuggestion ? (
                <button
                  className="link-button field-error__fix"
                  type="button"
                  onClick={() => {
                    setIdTouched(true);
                    setField("id", idSuggestion);
                    clear("id");
                    setIdSuggestion("");
                  }}
                >
                  {t("mcp.dialog.error.useId", { id: idSuggestion })}
                </button>
              ) : null}
            </FieldError>
          </div>
          <fieldset className="add-server__group">
            <legend>{t("mcp.add.connection")}</legend>
            <div className="mcp-form-field">
              <span>{t("mcp.dialog.transport")}</span>
              <AppSelect
                value={draft.transport}
                options={TRANSPORT_OPTIONS}
                ariaLabel={t("mcp.dialog.transport")}
                onChange={(value) => {
                  setField("transport", value);
                  if (value === "stdio") {
                    setSignIn(null);
                  }
                }}
              />
            </div>
            {remote ? (
              <UrlField base={base} value={draft.url ?? ""} error={errors.url} onChange={(value) => setField("url", value)} />
            ) : (
              <>
                <CommandField
                  base={base}
                  value={draft.command ?? ""}
                  error={errors.command}
                  onChange={(value) => setField("command", value)}
                />
                <ChipInput
                  label={t("mcp.dialog.args")}
                  placeholder={t("mcp.dialog.argsPlaceholder")}
                  values={draft.args}
                  onChange={(values) => setField("args", values)}
                />
              </>
            )}
          </fieldset>
          {pasted ? (
            <PastedSecretsPanel
              pasted={pasted}
              onChange={setPasted}
              onRename={(field, occurrence, to) => setDraft((current) => renameAlias(current, field, occurrence, to))}
            />
          ) : null}
          {remote ? (
            <fieldset className="add-server__group">
              <legend>{t("mcp.add.signIn")}</legend>
              <div className="add-server__choices" role="radiogroup" aria-label={t("mcp.add.signIn")}>
                {(["oauth", "token", "none"] as const).map((choice) => (
                  <label key={choice} className={`add-server__choice${signIn === choice ? " is-selected" : ""}`}>
                    <input
                      type="radio"
                      name={`${base}-sign-in`}
                      checked={signIn === choice}
                      onChange={() => chooseSignIn(choice)}
                    />
                    <span>{t(`mcp.add.signIn.${choice}`)}</span>
                  </label>
                ))}
              </div>
              {signIn === "oauth" ? <p className="mcp-form-hint">{t("mcp.add.signIn.oauthNote")}</p> : null}
              {signIn === "token" ? (
                <>
                  <p className="mcp-form-hint">{t("mcp.add.signIn.tokenNote")}</p>
                  <KeyValueEditor
                    kind="headers"
                    rows={draft.headers}
                    aliases={aliases.data ?? []}
                    onChange={(rows) => setField("headers", rows)}
                  />
                </>
              ) : null}
              <AddressCheckPanel url={draft.url ?? ""} onChecked={applyCheck} />
            </fieldset>
          ) : null}
          <ClientGrid
            id={`${base}-clients`}
            clients={clients}
            choice={draft.clients}
            onChange={(choice) => setField("clients", choice)}
            warnEmpty
          />
          <MoreOptions summary={t("mcp.add.moreSummary")}>
            <ServerAdvancedFields draft={draft} onChange={setDraft} />
            {remote && signIn === "token" ? null : (
              <KeyValueEditor
                kind={remote ? "headers" : "env"}
                rows={remote ? draft.headers : draft.env}
                aliases={aliases.data ?? []}
                onChange={(rows) => setField(remote ? "headers" : "env", rows)}
              />
            )}
            <div className="mcp-form-field">
              <button
                className="link-button"
                type="button"
                aria-expanded={showPreview}
                onClick={() => setShowPreview((current) => !current)}
              >
                {showPreview ? t("mcp.add.previewHide") : t("mcp.add.preview")}
              </button>
              {showPreview ? <PreviewPanel clients={clients} draft={normalizeDraft(draft)} /> : null}
            </div>
          </MoreOptions>
        </div>
      </div>
      <div className="mcp-edit-dialog__footer">
        <ErrorSummary base={base} errors={errors} labels={labels} general={general} />
        <button className="secondary-button secondary-button--compact" type="button" onClick={() => void requestClose()}>
          {t("mcp.dialog.cancel")}
        </button>
        <button
          className="primary-button primary-button--compact"
          type="button"
          aria-keyshortcuts="Control+Enter"
          onClick={() => void handleSave()}
          disabled={saving}
        >
          {saving ? t("mcp.dialog.saving") : t("mcp.add.save")}
        </button>
      </div>
    </>
  );

  return (
    <Modal className="mcp-edit-dialog add-server-dialog" label={title} onClose={() => void requestClose()} dismissible={!saving}>
      <div className="add-server__frame" onKeyDown={handleKeyDown}>
        <div className="mcp-edit-dialog__header">
          <h3>{title}</h3>
          <button
            className="tool-manage-dialog__close"
            type="button"
            onClick={() => void requestClose()}
            aria-label={t("mcp.dialog.close")}
          >
            ×
          </button>
        </div>
        {step === "input" ? inputStep : reviewStep}
      </div>
      {confirmDialog}
    </Modal>
  );
}
