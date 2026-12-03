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
});
