// The skill install review's split Install button (1.3.0, M62): Install with
// a menu of when to install while SkillSpector is on and ready. "Install
// after both scans" waits for SkillSpector as before; "Install now" installs
// once the built-in scan passed and SkillSpector goes on in the background.
// The menu picks the choice (remembered on this computer); the main button
// then installs. Keyboard and screen readers as the Add server menu (1.2.0):
// a menu button, arrows move, Escape closes and returns to the toggle.

import { useEffect, useId, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { t } from "@/i18n/en";

export type InstallMode = "wait" | "background";

export type InstallChoiceButtonProps = {
  mode: InstallMode;
  onModeChange: (mode: InstallMode) => void;
  /** The main button's text: the choice, or "Install anyway" / "Installing…". */
  label: string;
  /** Install anyway's danger style. */
  danger: boolean;
  disabled: boolean;
  /** The menu stays usable while Install waits; only an install in flight locks it. */
  menuDisabled: boolean;
  onInstall: () => void;
};

const MODES: InstallMode[] = ["wait", "background"];

export function InstallChoiceButton({ mode, onModeChange, label, danger, disabled, menuDisabled, onInstall }: InstallChoiceButtonProps) {
  const [open, setOpen] = useState(false);
  const menuId = useId();
  const noteId = useId();
  const rootRef = useRef<HTMLDivElement | null>(null);
  const toggleRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) {
      return;
    }
    // The checked item takes the focus, as a radio group's selection does.
    (menuRef.current?.querySelector<HTMLElement>("[aria-checked='true']")
      ?? menuRef.current?.querySelector<HTMLElement>("[role='menuitemradio']"))?.focus();
    function handlePointerDown(event: PointerEvent) {
      if (!rootRef.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    }
    document.addEventListener("pointerdown", handlePointerDown);
    return () => document.removeEventListener("pointerdown", handlePointerDown);
  }, [open]);

  useEffect(() => {
    if (menuDisabled) {
      setOpen(false);
    }
  }, [menuDisabled]);

  function choose(next: InstallMode) {
    setOpen(false);
    toggleRef.current?.focus();
    if (next !== mode) {
      onModeChange(next);
    }
  }

  function handleMenuKeyDown(event: ReactKeyboardEvent<HTMLDivElement>) {
    const items = Array.from(menuRef.current?.querySelectorAll<HTMLElement>("[role='menuitemradio']") ?? []);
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
      // The menu closes, not the review around it.
      event.stopPropagation();
      setOpen(false);
      toggleRef.current?.focus();
    } else if (event.key === "Tab") {
      setOpen(false);
    }
  }

  const tone = danger ? "secondary-button secondary-button--compact danger-button" : "primary-button primary-button--compact";

  return (
    <div ref={rootRef} className="split-button split-button--up">
      <button className={`${tone} split-button__main`} type="button" disabled={disabled} onClick={onInstall}>
        {label}
      </button>
      <button
        ref={toggleRef}
        className={`${tone} split-button__toggle`}
        type="button"
        aria-label={t("install.review.mode.aria")}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        disabled={menuDisabled}
        onClick={() => setOpen((current) => !current)}
      >
        <span aria-hidden="true">▾</span>
      </button>
      {open ? (
        <div
          ref={menuRef}
          id={menuId}
          className="split-button__menu"
          role="menu"
          aria-label={t("install.review.mode.aria")}
          onKeyDown={handleMenuKeyDown}
        >
          {MODES.map((item) => {
            const itemLabel = t(item === "wait" ? "install.review.mode.wait" : "install.review.mode.background");
            return (
              <button
                key={item}
                className="split-button__item split-button__item--choice"
                type="button"
                role="menuitemradio"
                aria-checked={item === mode}
                aria-label={itemLabel}
                aria-describedby={item === "background" ? noteId : undefined}
                tabIndex={-1}
                onClick={() => choose(item)}
              >
                <span className="split-button__check" aria-hidden="true">{item === mode ? "✓" : ""}</span>
                <span className="split-button__text">
                  <span>{itemLabel}</span>
                  {item === "background" ? (
                    <span id={noteId} className="split-button__note">{t("install.review.mode.backgroundNote")}</span>
                  ) : null}
                </span>
              </button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}
