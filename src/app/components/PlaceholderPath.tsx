// A path from IPC as people read it (#39): `<P>/...` names the project folder
// (`displayPath`), and a path outside every known root shows a folder icon
// and `…\<name>` with the tooltip "Outside your home folder", never the
// backend's `%EXTERNAL%` / `$EXTERNAL` token. Other placeholders (`~`,
// `%APPDATA%`, `$CODEX_HOME`) show as they are.

import { externalPath } from "@/app/components/placeholderPathText";
import { displayPath, projectRelativePath } from "@/app/routes/projects/labels";
import { FolderIcon } from "@/app/routes/skills/icons";
import { t } from "@/i18n/en";

type PlaceholderPathProps = {
  /** The path as IPC sent it. */
  path: string;
  /** The project folder (as IPC sent it) that `<P>` stands for, when known. */
  root?: string;
  className?: string;
  /**
   * False inside a button, a label or another focusable control: the icon takes no tab stop of its own and
   * its tooltip shows when that control has focus (`data-tooltip-on-parent-focus`).
   */
  focusable?: boolean;
};

export function PlaceholderPath({ path, root, className, focusable = true }: PlaceholderPathProps) {
  const text = displayPath(path, root);
  const external = externalPath(projectRelativePath(path, root));
  if (!external) {
    return className ? <span className={className}>{text}</span> : <>{text}</>;
  }
  const hint = t("path.external");
  // The app's tooltip (shown on hover and keyboard focus), not a native `title`; the accessible name says it too.
  return (
    <span className={`placeholder-path is-external${className ? ` ${className}` : ""}`}>
      {external.name ? (
        <span
          className="placeholder-path__icon"
          role="img"
          aria-label={hint}
          tabIndex={focusable ? 0 : undefined}
          data-tooltip={hint}
          data-tooltip-on-parent-focus=""
        >
          <FolderIcon />
        </span>
      ) : (
        <span className="placeholder-path__icon">
          <FolderIcon />
        </span>
      )}
      <span>{text}</span>
    </span>
  );
}
