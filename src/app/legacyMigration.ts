import { useEffect, useRef } from "react";
import { useInvalidateStore } from "@/app/apply/changeNotice";
import { useNotifications } from "@/app/components/notifications";
import { t } from "@/i18n/en";
import type { LegacyMigrationNotice } from "@/ipc/bindings";
import { useTransport } from "@/ipc/transport";

/** The sentences of the notice after the automatic migration from Loadout 1.0.x. */
export function legacyMigrationMessage(notice: LegacyMigrationNotice): string {
  const done: string[] = [];
  if (notice.movedDataFolder) {
    done.push(t("migration.loadout.moved"));
  }
  if (notice.repairedEntries === 1) {
    done.push(t("migration.loadout.repairedOne"));
  } else if (notice.repairedEntries > 1) {
    done.push(t("migration.loadout.repaired", { count: notice.repairedEntries }));
  }
  if (notice.swappedSkill) {
    done.push(t("migration.loadout.skill"));
  }
  if (done.length === 0) {
    done.push(t("migration.loadout.carried"));
  }
  return t("migration.loadout.notice", { done: done.join(" ") });
}

/**
 * Once per app start: says what the automatic migration from Loadout 1.0.x did (the data folder moved, client
 * entries repaired), or that part of it will be tried again.
 */
export function useLegacyMigrationNotice() {
  const { commands } = useTransport();
  const { notify } = useNotifications();
  const invalidate = useInvalidateStore();
  const ran = useRef(false);

  useEffect(() => {
    if (ran.current) {
      return;
    }
    ran.current = true;
    void commands
      .legacyMigrationNotice()
      .then((result) => {
        if (result.status !== "ok" || !result.data) {
          return;
        }
        const notice = result.data;
        notify({ tone: "info", message: legacyMigrationMessage(notice) });
        if (notice.failed.length > 0) {
          notify({ tone: "info", message: t("migration.loadout.failed") });
        }
        void invalidate();
      })
      .catch(() => undefined);
  }, [commands, invalidate, notify]);
}
