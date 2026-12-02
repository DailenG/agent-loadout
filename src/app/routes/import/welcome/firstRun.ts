// The first-run state (M58), kept apart from the welcome dialog so the shell
// asks for it at start without loading the dialog's import views.

import { useQuery } from "@tanstack/react-query";
import { unwrap, useTransport } from "@/ipc/transport";

/** Query key of `first_run_state`: not a store key, so a change never reshuffles the open welcome. */
export const FIRST_RUN_KEY = ["first_run_state"] as const;

export function useFirstRunState() {
  const { commands } = useTransport();
  return useQuery({
    queryKey: FIRST_RUN_KEY,
    queryFn: async () => unwrap(await commands.firstRunState()),
    meta: { inlineError: true },
  });
}

/** Where the welcome's nothing-found actions lead: Install > MCP, or Install > Browse. */
export type WelcomeInstallTarget = "mcp" | "browse";
