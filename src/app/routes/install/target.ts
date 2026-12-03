// Where the Install page opens (the first-run welcome, the MCP page's Add server menu and the Add
// dialog's hand-offs, 1.2.0).

import type { McpSourcePrefill } from "./McpSourcePanel";

export type InstallCategory = "skill" | "mcp" | "browse";
/** MCP: the URL, snippet or command field, or drafts from a Git repository or folder (M42). */
export type McpInstallTab = "add" | "source";
/** Browse: every entry, or only MCP servers. */
export type BrowseFilter = "all" | "server";

export type InstallTarget = {
  category: InstallCategory;
  mcpTab?: McpInstallTab;
  /** From Git or folder starts on this source and finds its servers (the Add dialog recognized it). */
  source?: McpSourcePrefill;
  browseFilter?: BrowseFilter;
};
