// A yes-or-no question over the page or a dialog (1.2.0): what happens, then the two answers. The
// confirm button is the primary one, or a danger one for a loss (discarding an unsaved server).

import { useCallback, useId, useRef, useState, type ReactNode } from "react";
import { Modal } from "@/app/components/Modal";

export type ConfirmOptions = {
  title: string;
  /** What happens: plain sentences, a command line. */
  body: ReactNode;
  confirmLabel: string;
  cancelLabel: string;
  tone?: "primary" | "danger";
};

type ConfirmDialogProps = ConfirmOptions & {
  onAnswer: (yes: boolean) => void;
};

export function ConfirmDialog({ title, body, confirmLabel, cancelLabel, tone = "primary", onAnswer }: ConfirmDialogProps) {
  const id = useId();
  return (
    <Modal
      className="batch-delete-dialog confirm-dialog"
      backdropClassName="dialog-backdrop batch-delete-dialog__backdrop"
      element="section"
      role="alertdialog"
      labelledBy={`${id}-title`}
      describedBy={`${id}-body`}
      onClose={() => onAnswer(false)}
    >
      <div className="batch-delete-dialog__copy">
        <h3 id={`${id}-title`}>{title}</h3>
        <div id={`${id}-body`} className="confirm-dialog__body">
          {body}
        </div>
      </div>
      <div className="batch-delete-dialog__actions">
        <button className="secondary-button secondary-button--compact" type="button" onClick={() => onAnswer(false)} data-autofocus>
          {cancelLabel}
        </button>
        <button
          className={tone === "danger" ? "batch-delete-dialog__confirm" : "primary-button primary-button--compact"}
          type="button"
          onClick={() => onAnswer(true)}
        >
          {confirmLabel}
        </button>
      </div>
    </Modal>
  );
}

/** `confirm(options)` opens the question and resolves to the answer; render `dialog`. */
export function useConfirm(): { confirm: (options: ConfirmOptions) => Promise<boolean>; dialog: ReactNode } {
  const [open, setOpen] = useState<ConfirmOptions | null>(null);
  const resolveRef = useRef<((yes: boolean) => void) | null>(null);
  const confirm = useCallback(
    (options: ConfirmOptions) =>
      new Promise<boolean>((resolve) => {
        resolveRef.current?.(false);
        resolveRef.current = resolve;
        setOpen(options);
      }),
    [],
  );
  const dialog = open ? (
    <ConfirmDialog
      {...open}
      onAnswer={(yes) => {
        setOpen(null);
        resolveRef.current?.(yes);
        resolveRef.current = null;
      }}
    />
  ) : null;
  return { confirm, dialog };
}
