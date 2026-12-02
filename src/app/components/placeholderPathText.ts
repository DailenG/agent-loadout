// Paths from IPC are under a placeholder root (`~/...`, `<P>/...`,
// `%APPDATA%/...`, `$CODEX_HOME/...`); a path under none of them is
// `%EXTERNAL%/<name>` on Windows and `$EXTERNAL/<name>` elsewhere
// (`agent_loadout_core::apply::placeholder_path`). The GUI never shows the
// EXTERNAL token (#39): such a path reads as `…\<name>` (`…/<name>`), marked
// "Outside your home folder".

import { t } from "@/i18n/en";

/** The backend's spellings of the external root, with the separator of their platform. */
const EXTERNAL_ROOTS = [
  { root: "%EXTERNAL%", separator: "\\" },
  { root: "$EXTERNAL", separator: "/" },
] as const;

export type ExternalPath = {
  /** What follows the root, joined with `separator`; empty when the backend had no file name. */
  name: string;
  /** `\` for the Windows spelling, `/` for the unix one. */
  separator: "\\" | "/";
};

/** The parts of an external path, or null for any other path. */
export function externalPath(path: string): ExternalPath | null {
  for (const { root, separator } of EXTERNAL_ROOTS) {
    if (path === root || path.startsWith(`${root}/`)) {
      const name = path.slice(root.length).split("/").filter(Boolean).join(separator);
      return { name, separator };
    }
  }
  return null;
}

/**
 * A placeholder path as plain text, for tooltips, labels, toasts and
 * messages: an external path is `…\<name>` (`…/<name>` on unix), or
 * "Outside your home folder" with no name. Other paths are unchanged.
 */
export function formatPlaceholderPath(path: string): string {
  const external = externalPath(path);
  if (!external) {
    return path;
  }
  return external.name ? `…${external.separator}${external.name}` : t("path.external");
}

/** An external path inside free text: the root (not `$EXTERNAL_HOME`), then the path up to a space or punctuation. */
const EXTERNAL_IN_TEXT = /(?:%EXTERNAL%|\$EXTERNAL(?![A-Za-z0-9_]))(?:\/[^\s;,)'"`]*)?/g;

/**
 * Free text from IPC (report details, setup steps, changed field values) with every external path in it
 * formatted as `formatPlaceholderPath` does; the rest is unchanged.
 */
export function formatPlaceholderPathsIn(text: string): string {
  return text.replace(EXTERNAL_IN_TEXT, (path) => formatPlaceholderPath(path));
}
