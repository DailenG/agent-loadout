// The server ID rule of core's `model::ids` (checked in the dialogs before the backend does):
// 1 to 64 characters from a-z, 0-9, '.', '_', '-', starting with a letter or digit.

export const SERVER_ID = /^[a-z0-9][a-z0-9._-]{0,63}$/;

/** Whether `id` (trimmed) follows the rule. */
export function isServerId(id: string): boolean {
  return SERVER_ID.test(id.trim());
}
