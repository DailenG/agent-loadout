// Mounted once in the app shell (M58): the welcome on a brand-new store, once
// per data folder. Once shown it stays for the session even though an import
// makes the store non-empty; closing it in any way records Skip or Finish
// (`dismiss_welcome`), so it is not shown again. "Restore from remote..."
// closes it as Skip and opens the restore flow here, which outlives it. The
// dialogs load only when shown.

import { useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useState } from "react";
import { useNotifications } from "@/app/components/notifications";
import { errorMessage, t } from "@/i18n/en";
import type { FirstRunState } from "@/ipc/bindings";
import { IpcFailure, unwrap, useTransport } from "@/ipc/transport";
import { FIRST_RUN_KEY, useFirstRunState, type WelcomeInstallTarget } from "./firstRun";

const WelcomeDialog = lazy(() => import("./WelcomeDialog").then((module) => ({ default: module.WelcomeDialog })));
const RestoreFromRemoteDialog = lazy(() =>
  import("@/app/routes/settings/versioning/RestoreFromRemoteDialog").then((module) => ({
    default: module.RestoreFromRemoteDialog,
  })),
);

export type FirstRunWelcomeProps = {
  onOpenInstall: (category: WelcomeInstallTarget) => void;
  onOpenPending: () => void;
};

export function FirstRunWelcome({ onOpenInstall, onOpenPending }: FirstRunWelcomeProps) {
  const { commands } = useTransport();
  const queryClient = useQueryClient();
  const { notify } = useNotifications();
  const firstRun = useFirstRunState();
  const [phase, setPhase] = useState<"waiting" | "shown" | "restoring" | "closed">("waiting");
  if (phase === "waiting" && firstRun.data?.showWelcome) {
    setPhase("shown");
  }
  if (phase === "restoring") {
    return (
      <Suspense fallback={null}>
        <RestoreFromRemoteDialog open onClose={() => setPhase("closed")} onOpenPending={onOpenPending} />
      </Suspense>
    );
  }
  if (phase !== "shown") {
    return null;
  }

  async function close(finished: boolean) {
    setPhase("closed");
    queryClient.setQueryData<FirstRunState>(FIRST_RUN_KEY, (current) => current && { ...current, showWelcome: false });
    try {
      unwrap(await commands.dismissWelcome(finished));
    } catch (failure) {
      notify({
        tone: "error",
        message: failure instanceof IpcFailure ? errorMessage(failure.code) : t("app.error.unknown"),
      });
    }
  }

  return (
    <Suspense fallback={null}>
      <WelcomeDialog
        onClose={(finished) => void close(finished)}
        onOpenInstall={onOpenInstall}
        onOpenPending={onOpenPending}
        onOpenRestore={() => setPhase("restoring")}
      />
    </Suspense>
  );
}
