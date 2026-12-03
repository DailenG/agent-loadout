// What the toast after adding a server says (1.2.0): "Added n8n. Enabled in omp, Claude Code."
// or "Added n8n. Not enabled in any client yet."

import { t } from "@/i18n/en";
import type { ClientChoice, ClientInfo } from "@/ipc/bindings";

/** The names of the clients `choice` enables: all detected ones with an MCP config here, or those listed. */
export function enabledClientNames(choice: ClientChoice, clients: readonly ClientInfo[]): string[] {
  if (choice.allDetected) {
    return clients.filter((client) => client.detected && client.supported).map((client) => client.name);
  }
  return choice.clients.map((id) => clients.find((client) => client.id === id)?.name ?? id);
}

export function addedMessage(name: string, clientNames: readonly string[]): string {
  return clientNames.length > 0
    ? t("mcp.added", { name, clients: clientNames.join(", ") })
    : t("mcp.added.none", { name });
}
