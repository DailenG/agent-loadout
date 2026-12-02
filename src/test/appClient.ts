import { createQueryClient, queryKeys } from "@/app/App";

/**
 * A query client whose startup data folder check (M56) has already passed, so `App` renders the shell on its
 * first frame. Tests of the check itself use `createQueryClient()`.
 */
export function readyQueryClient() {
  const client = createQueryClient();
  client.setQueryData(queryKeys.dataFolderCheck, null);
  return client;
}
