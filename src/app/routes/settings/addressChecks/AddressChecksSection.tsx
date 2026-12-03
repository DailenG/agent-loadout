// Settings > Address checks (#47, 1.2.0): the hosts "Check this address" may contact, and those the
// user said no to. Each answer is this computer's only; forgetting one asks again next time.

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { SettingsGroup, SettingsItem } from "@/app/components/SettingsGroup";
import { useNotifications } from "@/app/components/notifications";
import { ADDRESS_HOSTS_KEY } from "@/app/routes/mcp/AddressCheck";
import { failureWithDetail } from "@/app/routes/mcp/fieldErrors";
import { t } from "@/i18n/en";
import { unwrap, useTransport } from "@/ipc/transport";

export function AddressChecksSection() {
  const { commands } = useTransport();
  const queryClient = useQueryClient();
  const { notify } = useNotifications();
  const hosts = useQuery({
    queryKey: ADDRESS_HOSTS_KEY,
    queryFn: async () => unwrap(await commands.addressCheckHosts()),
  });
  const forget = useMutation({
    mutationFn: async (host: string) => unwrap(await commands.clearAddressCheckHost(host)),
    onSuccess: (_data, host) => {
      void queryClient.invalidateQueries({ queryKey: ADDRESS_HOSTS_KEY });
      notify({ tone: "success", message: t("settings.addressChecks.forgotten", { host }) });
    },
    onError: (error) => notify({ tone: "error", message: failureWithDetail(error) }),
  });

  const list = hosts.data ?? [];
  return (
    <SettingsGroup title={t("settings.addressChecks.title")}>
      <SettingsItem
        readonly
        label={t("settings.addressChecks.label")}
        description={
          hosts.isError
            ? failureWithDetail(hosts.error)
            : list.length === 0
              ? t("settings.addressChecks.none")
              : t("settings.addressChecks.description")
        }
      />
      {list.length > 0 ? (
        <ul className="sources-list" aria-label={t("settings.addressChecks.listAria")}>
          {list.map((entry) => (
            <li key={entry.host} className="sources-list__item">
              <div className="sources-list__copy">
                <div className="sources-list__title">
                  <strong>{entry.host}</strong>
                  <span className={`status-badge ${entry.allowed ? "tone-success" : "tone-neutral"}`}>
                    {t(entry.allowed ? "settings.addressChecks.allowed" : "settings.addressChecks.denied")}
                  </span>
                </div>
              </div>
              <div className="sources-list__actions">
                <button
                  className="secondary-button secondary-button--compact"
                  type="button"
                  aria-label={t("settings.addressChecks.forgetAria", { host: entry.host })}
                  disabled={forget.isPending}
                  onClick={() => forget.mutate(entry.host)}
                >
                  {t("settings.addressChecks.forget")}
                </button>
              </div>
            </li>
          ))}
        </ul>
      ) : null}
    </SettingsGroup>
  );
}
