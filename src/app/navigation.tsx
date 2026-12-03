// App-wide navigation that outlives the page or dialog that asks for it (1.2.0): a toast's View
// opens the MCP or Skills page and reveals one entry there, and Review changes / Open Pending
// changes open the drawer. The shell provides it; pages consume reveal requests for their kind.

import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

export type RevealKind = "server" | "skill";

/** One request to show an entry: `seq` tells two requests for the same entry apart. */
export type RevealRequest = { kind: RevealKind; id: string; seq: number };

export type Navigation = {
  /** Opens the entry's page and asks it to show the entry (clear a hiding search, scroll, expand, focus). */
  reveal: (kind: RevealKind, id: string) => void;
  /** Opens the Pending changes drawer. */
  openPending: () => void;
};

type RevealState = {
  request: RevealRequest | null;
  /** The page showed the entry: the request is done. */
  settle: (seq: number) => void;
};

// Two contexts: the actions never change (toasts and memoized views keep them), the request does.
const NavigationContext = createContext<Navigation | null>(null);
const RevealContext = createContext<RevealState | null>(null);

export type NavigationProviderProps = {
  /** Opens the page of `kind` (MCP for servers, Skills for skills). */
  onOpenPage: (kind: RevealKind) => void;
  onOpenPending: () => void;
  children: ReactNode;
};

export function NavigationProvider({ onOpenPage, onOpenPending, children }: NavigationProviderProps) {
  const [request, setRequest] = useState<RevealRequest | null>(null);
  const latest = useRef({ onOpenPage, onOpenPending });
  latest.current = { onOpenPage, onOpenPending };
  const seq = useRef(0);

  const navigation = useMemo<Navigation>(
    () => ({
      reveal: (kind, id) => {
        seq.current += 1;
        latest.current.onOpenPage(kind);
        setRequest({ kind, id, seq: seq.current });
      },
      openPending: () => latest.current.onOpenPending(),
    }),
    [],
  );
  const settle = useCallback(
    (done: number) => setRequest((current) => (current?.seq === done ? null : current)),
    [],
  );
  const reveal = useMemo(() => ({ request, settle }), [request, settle]);
  return (
    <NavigationContext.Provider value={navigation}>
      <RevealContext.Provider value={reveal}>{children}</RevealContext.Provider>
    </NavigationContext.Provider>
  );
}

/** The shell's navigation, or null outside it (a component rendered on its own). */
export function useNavigation(): Navigation | null {
  return useContext(NavigationContext);
}

/**
 * Calls `show(id)` once for each reveal request of `kind` whose entry `has` (the page's data holds it), then
 * settles it. A request for an entry the page does not list yet waits until it does (the list refetches after a
 * save).
 */
export function useRevealRequest(kind: RevealKind, has: (id: string) => boolean, show: (id: string) => void) {
  const state = useContext(RevealContext);
  const request = state?.request ?? null;
  const latest = useRef({ has, show });
  latest.current = { has, show };
  useEffect(() => {
    if (!state || !request || request.kind !== kind || !latest.current.has(request.id)) {
      return;
    }
    latest.current.show(request.id);
    state.settle(request.seq);
  });
}

/** How long a revealed entry stays highlighted, in milliseconds. */
export const REVEAL_HIGHLIGHT_MS = 2_000;

/** How often and how many times a reveal looks for the entry's card while the list catches up. */
const REVEAL_RETRY_MS = 50;
const REVEAL_TRIES = 20;

/**
 * After a reveal: once the element marked `data-reveal-id="<id>"` under `root()` is rendered (a cleared search
 * renders in a deferred pass), scrolls it into view and, unless `scrollOnly` (a detail modal holds the focus),
 * focuses its `[data-reveal-focus]` control (the card's header). Returns the cancel.
 */
export function focusRevealed(root: () => ParentNode | null, id: string, scrollOnly = false): () => void {
  let tries = 0;
  let timer = 0;
  const attempt = () => {
    const target = Array.from(root()?.querySelectorAll<HTMLElement>("[data-reveal-id]") ?? []).find(
      (element) => element.dataset.revealId === id && element.dataset.virtual !== "placeholder",
    );
    if (!target) {
      tries += 1;
      if (tries < REVEAL_TRIES) {
        timer = window.setTimeout(attempt, REVEAL_RETRY_MS);
      }
      return;
    }
    target.scrollIntoView?.({ block: "center", behavior: "smooth" });
    if (!scrollOnly) {
      (target.querySelector<HTMLElement>("[data-reveal-focus]") ?? target).focus({ preventScroll: true });
    }
  };
  timer = window.setTimeout(attempt, 0);
  return () => window.clearTimeout(timer);
}
