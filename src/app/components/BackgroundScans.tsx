// SkillSpector in the background (1.3.0, M62): "Install now" and a card's
// Scan now queue a scan of the installed store copy; the backend runs them
// one at a time, independent of any dialog or page, and keeps each result in
// its cache on this computer. The library reads where each skill stands; the
// watcher keeps that current from the queue's events and raises a warning
// with View and Disable everywhere when a scan rates a skill dangerous.

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { storeQueryKeys } from "@/app/apply/changeNotice";
import { useNavigation } from "@/app/navigation";
import { t } from "@/i18n/en";
import type { BackgroundScanEvent, SkillExternalScanStatus } from "@/ipc/bindings";
import { unwrap, useTransport } from "@/ipc/transport";
import { useSkillActions } from "@/app/routes/skills/actions";
import { useNotifications } from "./notifications";

/** Where SkillSpector stands for each of `ids`, by id; nothing asked while `enabled` is false (SkillSpector off or not ready). */
export function useExternalScanStatuses(ids: string[], enabled: boolean): Map<string, SkillExternalScanStatus> | undefined {
  const { commands } = useTransport();
  const query = useQuery({
    queryKey: [...storeQueryKeys.externalScans, ids],
    queryFn: async () => unwrap(await commands.externalScanStatuses(ids)),
    enabled: enabled && ids.length > 0,
    select: (statuses) => new Map(statuses.map((status) => [status.id, status])),
  });
  return enabled ? query.data : undefined;
}

/** One queue event applied to a skill's status. */
function applyEvent(status: SkillExternalScanStatus, event: BackgroundScanEvent): SkillExternalScanStatus {
  switch (event.state) {
    case "queued":
      return { ...status, state: "queued", runId: event.runId };
    case "started":
      return { ...status, state: "scanning", runId: event.runId };
    case "finished":
      // A result that isn't a verdict (not scanned, not understood) is kept to say why; only verdicts are cached.
      return {
        id: status.id,
        state: event.result?.status === "scanned" ? "scanned" : "not_scanned",
        runId: null,
        result: event.result,
      };
    case "failed":
      return { id: status.id, state: "not_scanned", runId: null, result: null };
  }
}

/**
 * Mounted once in the shell: the queue's events update every loaded status
 * list in place, and a dangerous verdict raises a warning that stays until
 * closed: View shows the skill, Disable everywhere turns it off in every
 * client (Install now may have let it into use before SkillSpector answered).
 */
export function BackgroundScanWatcher() {
  const { events } = useTransport();
  const queryClient = useQueryClient();
  const { notify } = useNotifications();
  const navigation = useNavigation();
  const actions = useSkillActions();

  useEffect(() => {
    let disposed = false;
    const unsubscribers: (() => void)[] = [];
    const keep = (subscription: Promise<() => void>) =>
      void subscription.then((unsubscribe) => {
        if (disposed) {
          unsubscribe();
        } else {
          unsubscribers.push(unsubscribe);
        }
      });
    keep(
      events.onBackgroundScan((event) => {
        queryClient.setQueriesData<SkillExternalScanStatus[]>({ queryKey: storeQueryKeys.externalScans }, (statuses) =>
          statuses?.map((status) => (status.id === event.id ? applyEvent(status, event) : status)),
        );
        // The run scanned the content it started with: the backend says whether that is still the skill's.
        if (event.state === "finished" || event.state === "failed") {
          void queryClient.invalidateQueries({ queryKey: storeQueryKeys.externalScans });
        }
      }),
    );
    keep(
      events.onBackgroundScanDangerous((event) => {
        notify({
          tone: "error",
          message: t("external.background.dangerous", { name: event.name }),
          actionLabel: t("install.success.view"),
          onAction: () => navigation?.reveal("skill", event.id),
          secondary: {
            label: t("external.background.disable"),
            onAction: () => void actions.setClients(event.id, event.name, [], false).catch(() => undefined),
          },
          persistent: true,
        });
      }),
    );
    return () => {
      disposed = true;
      unsubscribers.forEach((unsubscribe) => unsubscribe());
    };
  }, [actions, events, navigation, notify, queryClient]);

  return null;
}
