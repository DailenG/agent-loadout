// Toasts with an action wait while the pointer or the focus is on them (WCAG 2.2.1, 1.2.0).

import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NotificationProvider, useNotifications } from "./notifications";

function Trigger({ onAction }: { onAction: () => void }) {
  const { notify } = useNotifications();
  return (
    <button type="button" onClick={() => notify({ tone: "success", message: "Added weather.", actionLabel: "View", onAction })}>
      notify
    </button>
  );
}

function renderToast() {
  const onAction = vi.fn();
  render(
    <NotificationProvider>
      <Trigger onAction={onAction} />
    </NotificationProvider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "notify" }));
  const toast = screen.getByText("Added weather.").closest(".app-notification") as HTMLElement;
  return { onAction, toast };
}

/** Past the action toast's 12 s and its exit animation. */
function waitOut() {
  act(() => {
    vi.advanceTimersByTime(13_000);
  });
}

describe("notifications", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("closes an action toast on its own when nothing is on it", () => {
    renderToast();
    waitOut();
    expect(screen.queryByText("Added weather.")).toBeNull();
  });

  it("waits while the pointer is on it, and restarts once it leaves", () => {
    const { toast } = renderToast();
    fireEvent.mouseEnter(toast);
    waitOut();
    expect(screen.getByText("Added weather.")).toBeInTheDocument();
    fireEvent.mouseLeave(toast);
    waitOut();
    expect(screen.queryByText("Added weather.")).toBeNull();
  });

  it("waits while its action holds the focus", () => {
    const { toast, onAction } = renderToast();
    const view = screen.getByRole("button", { name: "View" });
    act(() => view.focus());
    waitOut();
    expect(toast).toBeInTheDocument();
    fireEvent.click(view);
    expect(onAction).toHaveBeenCalled();
  });

  it("keeps a persistent warning until an action closes it, and runs its second action (1.3.0)", () => {
    const disable = vi.fn();
    function Warn() {
      const { notify } = useNotifications();
      return (
        <button
          type="button"
          onClick={() =>
            notify({
              tone: "error",
              message: "SkillSpector rated tidy dangerous.",
              actionLabel: "View",
              onAction: () => undefined,
              secondary: { label: "Disable everywhere", onAction: disable },
              persistent: true,
            })
          }
        >
          warn
        </button>
      );
    }
    render(
      <NotificationProvider>
        <Warn />
      </NotificationProvider>,
    );
    fireEvent.click(screen.getByRole("button", { name: "warn" }));
    waitOut();
    waitOut();
    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("SkillSpector rated tidy dangerous.");
    fireEvent.click(screen.getByRole("button", { name: "Disable everywhere" }));
    expect(disable).toHaveBeenCalledTimes(1);
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(screen.queryByText("SkillSpector rated tidy dangerous.")).toBeNull();
  });
});
