// The Settings page: preferences and one section per subsystem. A lazy
// route, so its sections (and the catalog browser Catalogs shares with
// Install) load on the first visit, not at startup.

import { SettingsGroup, SettingsItem, ThemePicker } from "@/app/components/SettingsGroup";
import { DiagnosticsSection } from "@/app/components/DiagnosticReport";
import type { ThemePreference } from "@/app/components/theme";
import { UnmanagedNoticeSetting } from "@/app/routes/import/UnmanagedNotice";
import { MigrateSection } from "@/app/routes/migrate/MigrateSection";
import { AgentSection } from "@/app/routes/settings/agent/AgentSection";
import { CatalogsSection } from "@/app/routes/settings/catalogs/CatalogsSection";
import { AddressChecksSection } from "@/app/routes/settings/addressChecks/AddressChecksSection";
import { StopManagingSection } from "@/app/routes/settings/eject/StopManagingSection";
import { SecretsSection } from "@/app/routes/settings/secrets/SecretsSection";
import { SecuritySection } from "@/app/routes/settings/security/SecuritySection";
import { SourcesSection } from "@/app/routes/settings/sources/SourcesSection";
import { UpdatesSection } from "@/app/routes/settings/updates/UpdatesSection";
import { VersioningSection } from "@/app/routes/settings/versioning/VersioningSection";
import { t } from "@/i18n/en";

export function SettingsPage(props: {
  theme: ThemePreference;
  onThemeChange: (theme: ThemePreference) => void;
  onOpenPending: () => void;
  onOpenImport: () => void;
}) {
  return (
    <div className="placeholder-grid settings-page">
      <SettingsGroup title={t("settings.group.preferences")}>
        <SettingsItem label={t("settings.theme.label")} description={t("settings.theme.description")}>
          <ThemePicker value={props.theme} onChange={props.onThemeChange} />
        </SettingsItem>
        <UnmanagedNoticeSetting />
      </SettingsGroup>
      <VersioningSection onOpenPending={props.onOpenPending} />
      <MigrateSection onOpenImport={props.onOpenImport} />
      <SecretsSection onOpenPending={props.onOpenPending} />
      <SourcesSection />
      <SecuritySection />
      <CatalogsSection />
      <AddressChecksSection />
      <AgentSection />
      <UpdatesSection />
      <DiagnosticsSection />
      <StopManagingSection />
    </div>
  );
}
