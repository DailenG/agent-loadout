// The ways in to adding a server (1.2.0, UX review "Where things live"): the MCP toolbar's
// Add server split button with its menu, and the inline "URL, snippet or command" field of the
// empty MCP page and Install > MCP. Both open the one Add server dialog.

import { useEffect, useId, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { t } from "@/i18n/en";
import { AddIcon } from "./icons";

export type AddServerMenuProps = {
  onAdd: () => void;
  onLocalCommand: () => void;
  onSource: () => void;
  onBrowse: () => void;
  onImport: () => void;
  /** Servers the clients have that Surjection does not manage. */
  importCount?: number;
};

/** Add server, with a menu of the other ways in (a menu button: arrows move, Escape closes). */
export function AddServerMenu({ onAdd, onLocalCommand, onSource, onBrowse, onImport, importCount }: AddServerMenuProps) {
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const rootRef = useRef<HTMLDivElement | null>(null);
  const toggleRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    menuRef.current?.querySelector<HTMLElement>("[role='menuitem']")?.focus();
    function handlePointerDown(event: PointerEvent) {
      if (!rootRef.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    }
    document.addEventListener("pointerdown", handlePointerDown);
    return () => document.removeEventListener("pointerdown", handlePointerDown);
  }, [open]);

  function choose(action: () => void) {
    setOpen(false);
    // The item goes with the menu: the dialog returns focus to the Add button instead.
    toggleRef.current?.focus();
    action();
  }

  function handleMenuKeyDown(event: ReactKeyboardEvent<HTMLDivElement>) {
    const items = Array.from(menuRef.current?.querySelectorAll<HTMLElement>("[role='menuitem']") ?? []);
    const index = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      items[(index + step + items.length) % items.length]?.focus();
    } else if (event.key === "Home" || event.key === "End") {
      event.preventDefault();
      (event.key === "Home" ? items[0] : items.at(-1))?.focus();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      setOpen(false);
      toggleRef.current?.focus();
    } else if (event.key === "Tab") {
      setOpen(false);
    }
  }

  const items: { label: string; action: () => void }[] = [
    { label: t("mcp.addMenu.paste"), action: onAdd },
    { label: t("mcp.addMenu.command"), action: onLocalCommand },
    { label: t("mcp.addMenu.source"), action: onSource },
    { label: t("mcp.addMenu.browse"), action: onBrowse },
    {
      label: importCount ? t("mcp.addMenu.importCount", { count: importCount }) : t("mcp.addMenu.import"),
      action: onImport,
    },
  ];

  return (
    <div ref={rootRef} className="split-button">
      <button className="primary-button primary-button--compact skills-toolbar-button split-button__main" type="button" onClick={onAdd} aria-keyshortcuts="Control+N">
        <span aria-hidden="true" className="skills-toolbar-button__icon">
          <AddIcon />
        </span>
        <span>{t("mcp.toolbar.add")}</span>
      </button>
      <button
        ref={toggleRef}
        className="primary-button primary-button--compact split-button__toggle"
        type="button"
        aria-label={t("mcp.addMenu.aria")}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        onClick={() => setOpen((current) => !current)}
      >
        <span aria-hidden="true">▾</span>
      </button>
      {open ? (
        <div ref={menuRef} id={menuId} className="split-button__menu" role="menu" aria-label={t("mcp.addMenu.aria")} onKeyDown={handleMenuKeyDown}>
          {items.map((item) => (
            <button key={item.label} className="split-button__item" type="button" role="menuitem" tabIndex={-1} onClick={() => choose(item.action)}>
              {item.label}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}

/** The inline field: paste or type, then Continue opens the Add dialog with the text. */
export function AddServerField({ onContinue }: { onContinue: (text: string) => void }) {
  const [text, setText] = useState("");
  const id = useId();
  return (
    <form
      className="add-server-field"
      onSubmit={(event) => {
        event.preventDefault();
        // The raw paste may hold a secret: the dialog converts it, and it is not kept on screen here.
        setText("");
        onContinue(text);
      }}
    >
      <label className="repo-form__label" htmlFor={id}>
        {t("mcp.add.input.label")}
      </label>
      <div className="add-server-field__row">
        <input
          id={id}
          type="text"
          spellCheck={false}
          autoComplete="off"
          placeholder={t("mcp.add.field.placeholder")}
          value={text}
          onChange={(event) => setText(event.target.value)}
          onPaste={(event) => {
            // A field of one line would join a snippet's lines: a multi-line paste opens the dialog with it.
            const pasted = event.clipboardData.getData("text/plain");
            if (pasted.includes("\n")) {
              event.preventDefault();
              onContinue(pasted);
            }
          }}
        />
        <button className="primary-button" type="submit">
          {t("mcp.add.continue")}
        </button>
      </div>
    </form>
  );
}
