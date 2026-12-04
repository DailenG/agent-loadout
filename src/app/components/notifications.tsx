// Portions derived from SkillDock (https://github.com/DailenG/skilldock), MIT, Copyright (c) 2026 wanghuan
// Ported from DailenG/skilldock@181b52b src/app/notifications.tsx.

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { t } from "@/i18n/en";

export type NotificationTone = "success" | "error" | "info";

type AppNotification = {
  id: number;
  exiting: boolean;
  message: string;
  tone: NotificationTone;
  actionLabel?: string;
  onAction?: () => void;
  secondary?: NotificationAction;
};

export type NotificationAction = { label: string; onAction: () => void };

export type NotifyInput = {
  message: string;
  tone?: NotificationTone;
  actionLabel?: string;
  onAction?: () => void;
  /** A second action beside the first (1.3.0: a dangerous background scan's Disable everywhere). */
  secondary?: NotificationAction;
  /** Stays until the user closes it or takes an action: a warning that must not slip by unread. */
  persistent?: boolean;
};

type NotificationContextValue = {
  notify: (input: NotifyInput) => void;
};

const AUTO_DISMISS_DELAY_MS = 4500;
const ACTION_AUTO_DISMISS_DELAY_MS = 12000;
const EXIT_ANIMATION_DELAY_MS = 180;
const NotificationContext = createContext<NotificationContextValue | null>(null);

type NotificationProviderProps = {
  children: ReactNode;
};

export function NotificationProvider({ children }: NotificationProviderProps) {
  const [notifications, setNotifications] = useState<AppNotification[]>([]);
  const dismissTimers = useRef(new Map<number, number>());
  const exitTimers = useRef(new Map<number, number>());
  // Each toast's auto-dismiss delay, kept to restart it after a pause; and the toasts under the pointer.
  const delays = useRef(new Map<number, number>());
  const hovered = useRef(new Set<number>());

  const dismiss = useCallback((notificationId: number) => {
    const timerId = dismissTimers.current.get(notificationId);
    if (timerId) {
      window.clearTimeout(timerId);
      dismissTimers.current.delete(notificationId);
    }
    delays.current.delete(notificationId);
    hovered.current.delete(notificationId);

    setNotifications((current) =>
      current.map((notification) =>
        notification.id === notificationId ? { ...notification, exiting: true } : notification,
      ),
    );

    const exitTimerId = window.setTimeout(() => {
      exitTimers.current.delete(notificationId);
      setNotifications((current) => current.filter((notification) => notification.id !== notificationId));
    }, EXIT_ANIMATION_DELAY_MS);
    exitTimers.current.set(notificationId, exitTimerId);
  }, []);

  /** (Re)starts the auto-dismiss timer of a toast with its full delay. */
  const schedule = useCallback((notificationId: number) => {
    const delay = delays.current.get(notificationId);
    if (delay === undefined) {
      return;
    }
    window.clearTimeout(dismissTimers.current.get(notificationId));
    dismissTimers.current.set(notificationId, window.setTimeout(() => dismiss(notificationId), delay));
  }, [dismiss]);

  /** A toast under the pointer or holding the focus waits (WCAG 2.2.1); it restarts once both left. */
  const pause = useCallback((notificationId: number) => {
    window.clearTimeout(dismissTimers.current.get(notificationId));
    dismissTimers.current.delete(notificationId);
  }, []);

  const notify = useCallback((input: NotifyInput) => {
    const notificationId = Date.now() + Math.random();
    const notification: AppNotification = {
      id: notificationId,
      exiting: false,
      message: input.message,
      tone: input.tone ?? "info",
      actionLabel: input.actionLabel,
      onAction: input.onAction,
      secondary: input.secondary,
    };

    setNotifications((current) => [...current, notification]);
    if (!input.persistent) {
      delays.current.set(notificationId, input.actionLabel || input.secondary ? ACTION_AUTO_DISMISS_DELAY_MS : AUTO_DISMISS_DELAY_MS);
      schedule(notificationId);
    }
  }, [schedule]);

  useEffect(() => () => {
    dismissTimers.current.forEach((timerId) => window.clearTimeout(timerId));
    exitTimers.current.forEach((timerId) => window.clearTimeout(timerId));
    dismissTimers.current.clear();
    exitTimers.current.clear();
  }, []);

  const value = useMemo<NotificationContextValue>(() => ({ notify }), [notify]);

  return (
    <NotificationContext.Provider value={value}>
      {children}
      {/* Stays live while a dialog makes the shell inert (M29), so toasts are still announced. */}
      <div className="app-notification-stack" aria-live="polite" aria-relevant="additions" data-modal-exempt>
        {notifications.map((notification) => (
          <div
            key={notification.id}
            className={`app-notification app-notification--${notification.tone}${
              notification.exiting ? " is-exiting" : ""
            }`}
            role={notification.tone === "error" ? "alert" : "status"}
            onMouseEnter={() => {
              hovered.current.add(notification.id);
              pause(notification.id);
            }}
            onMouseLeave={(event) => {
              hovered.current.delete(notification.id);
              if (!event.currentTarget.contains(document.activeElement) && !notification.exiting) {
                schedule(notification.id);
              }
            }}
            onFocus={() => pause(notification.id)}
            onBlur={(event) => {
              const next = event.relatedTarget as Node | null;
              if (!event.currentTarget.contains(next) && !hovered.current.has(notification.id) && !notification.exiting) {
                schedule(notification.id);
              }
            }}
          >
            <NotificationIcon tone={notification.tone} />
            <span className="app-notification__message">{notification.message}</span>
            {notification.actionLabel ? (
              <button
                className="app-notification__action"
                type="button"
                onClick={() => {
                  notification.onAction?.();
                  dismiss(notification.id);
                }}
              >
                {notification.actionLabel}
              </button>
            ) : null}
            {notification.secondary ? (
              <button
                className="app-notification__action"
                type="button"
                onClick={() => {
                  notification.secondary?.onAction();
                  dismiss(notification.id);
                }}
              >
                {notification.secondary.label}
              </button>
            ) : null}
            <button
              className="app-notification__close"
              type="button"
              aria-label={t("notifications.close")}
              onClick={() => dismiss(notification.id)}
            >
              <svg viewBox="0 0 20 20" aria-hidden="true">
                <path
                  d="m5.5 5.5 9 9m0-9-9 9"
                  fill="none"
                  stroke="currentColor"
                  strokeLinecap="round"
                  strokeWidth="1.8"
                />
              </svg>
            </button>
          </div>
        ))}
      </div>
    </NotificationContext.Provider>
  );
}

export function useNotifications() {
  const context = useContext(NotificationContext);
  if (!context) {
    throw new Error("useNotifications must be used inside NotificationProvider");
  }

  return context;
}

function NotificationIcon(props: { tone: NotificationTone }) {
  const { tone } = props;
  if (tone === "error") {
    return (
      <svg className="app-notification__icon" viewBox="0 0 20 20" aria-hidden="true">
        <circle cx="10" cy="10" r="7.2" fill="none" stroke="currentColor" strokeWidth="2" />
        <path d="m7.5 7.5 5 5m0-5-5 5" stroke="currentColor" strokeLinecap="round" strokeWidth="2" />
      </svg>
    );
  }

  if (tone === "success") {
    return (
      <svg className="app-notification__icon" viewBox="0 0 20 20" aria-hidden="true">
        <circle cx="10" cy="10" r="7.2" fill="none" stroke="currentColor" strokeWidth="2" />
        <path
          d="m6.3 10.2 2.4 2.3 5-5.4"
          fill="none"
          stroke="currentColor"
          strokeLinecap="round"
          strokeLinejoin="round"
          strokeWidth="2"
        />
      </svg>
    );
  }

  return (
    <svg className="app-notification__icon" viewBox="0 0 20 20" aria-hidden="true">
      <circle cx="10" cy="10" r="7.2" fill="none" stroke="currentColor" strokeWidth="2" />
      <path d="M10 9.2v4.2m0-6.8h.01" stroke="currentColor" strokeLinecap="round" strokeWidth="2" />
    </svg>
  );
}
