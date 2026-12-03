// Errors at the field (1.2.0, UX review finding 2): each invalid field gets its message right under
// it, `aria-invalid` and `aria-describedby`; the dialog's footer sums them up next to the primary
// button with a Go to field link; submit moves the focus to the first invalid field. Save stays
// enabled: a greyed-out button does not say why.

import { useCallback, useState, type ReactNode } from "react";
import { errorMessage, t } from "@/i18n/en";
import { IpcFailure } from "@/ipc/transport";

/** Field key to message, in the order the form shows the fields. */
export type FieldErrors<K extends string = string> = Partial<Record<K, string>>;

/** The DOM id of a field's control; its message is `<id>-error`. */
export function fieldId(base: string, field: string): string {
  return `${base}-${field}`;
}

/** `aria-invalid` and `aria-describedby` of a field's control (with its hint, when it has one). */
export function invalidProps(base: string, field: string, error: string | undefined, hintId?: string) {
  const describedBy = [error ? `${fieldId(base, field)}-error` : null, hintId ?? null].filter(Boolean).join(" ");
  return {
    id: fieldId(base, field),
    "aria-invalid": error ? (true as const) : undefined,
    "aria-describedby": describedBy || undefined,
  };
}

function ErrorIcon() {
  return (
    <svg className="field-error__icon" viewBox="0 0 20 20" aria-hidden="true">
      <circle cx="10" cy="10" r="7.2" fill="none" stroke="currentColor" strokeWidth="1.8" />
      <path d="M10 6.2v4.6m0 2.9h.01" stroke="currentColor" strokeLinecap="round" strokeWidth="2" />
    </svg>
  );
}

/** A field's message, under it; `children` adds a fix ("Use n8n-pes-test"). */
export function FieldError({ base, field, message, children }: { base: string; field: string; message?: string; children?: ReactNode }) {
  if (!message) {
    return null;
  }
  return (
    <p id={`${fieldId(base, field)}-error`} className="field-error">
      <ErrorIcon />
      <span>{message}</span>
      {children}
    </p>
  );
}

/** Focuses a field's control (Go to field, submit). */
export function focusField(base: string, field: string) {
  const element = document.getElementById(fieldId(base, field));
  element?.scrollIntoView?.({ block: "center" });
  element?.focus();
}

export type ErrorSummaryProps<K extends string> = {
  base: string;
  errors: FieldErrors<K>;
  /** Field labels, in form order. */
  labels: Record<K, string>;
  /** A failure no field owns (the backend's detail included). */
  general?: string;
};

/**
 * The footer's summary next to the primary button: "1 problem: ID. Go to field", each field a link to
 * itself. Lives in a polite live region, so a submit that finds problems is announced.
 */
export function ErrorSummary<K extends string>({ base, errors, labels, general }: ErrorSummaryProps<K>) {
  const fields = (Object.keys(labels) as K[]).filter((field) => errors[field]);
  return (
    <div className="error-summary" aria-live="polite">
      {fields.length > 0 ? (
        <p className="error-summary__line">
          <ErrorIcon />
          <span>
            {t(fields.length === 1 ? "form.problems.one" : "form.problems.many", { count: fields.length })}{" "}
          </span>
          {fields.map((field, index) => (
            <span key={field}>
              <button
                className="error-summary__link"
                type="button"
                aria-label={t("form.goToField", { field: labels[field] })}
                onClick={() => focusField(base, field)}
              >
                {labels[field]}
              </button>
              {index < fields.length - 1 ? ", " : null}
            </span>
          ))}
        </p>
      ) : null}
      {general ? (
        <p className="error-summary__line" role="alert">
          <ErrorIcon />
          <span>{general}</span>
        </p>
      ) : null}
    </div>
  );
}

/** A backend failure as a sentence: the code's text plus the backend's own detail (which names the value). */
export function failureWithDetail(error: unknown): string {
  if (!(error instanceof IpcFailure)) {
    return t("app.error.unknown");
  }
  const text = errorMessage(error.code);
  const detail = error.message.trim();
  return detail && detail !== text ? t("form.failureDetail", { text, detail }) : text;
}

/** The form's errors with a setter that also focuses the first invalid field (submit). */
export function useFieldErrors<K extends string>(base: string, order: readonly K[]) {
  const [errors, setErrors] = useState<FieldErrors<K>>({});
  const report = useCallback(
    (next: FieldErrors<K>) => {
      setErrors(next);
      const first = order.find((field) => next[field]);
      if (first) {
        // After the render that marks the field invalid.
        window.setTimeout(() => focusField(base, first), 0);
      }
      return first === undefined;
    },
    [base, order],
  );
  const clear = useCallback(
    (field: K) => setErrors((current) => (current[field] ? { ...current, [field]: undefined } : current)),
    [],
  );
  return { errors, setErrors, report, clear };
}
