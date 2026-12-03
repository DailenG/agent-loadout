# Add an MCP server from a README or setup page

For anyone who found an MCP server whose README or setup page shows a
config snippet to copy, often with a token or API key already in it. At
the end, the server is in Surjection's store and enabled for the clients you
pick, and the token is in your OS keyring instead of any config file.

## Before you start

- Surjection is installed ([Install and bring in your existing setup](first-run.md)).
- Copy the snippet from the setup page. Any client's format works: a
  JSON block with `mcpServers` (Claude Code, Cursor, omp), VS Code's
  `servers`, or a Codex TOML table. If the page offers a "copy" button,
  use it.
- If the page shows the token only once, keep it on the clipboard or in
  your password manager until you have saved the server.

## Steps

1. Open **MCP** in the sidebar and choose **Paste config** in the toolbar.

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/mcp-page.dark.webp"><img src="../media/mcp-page.light.webp" alt="The MCP page with its server cards; Paste config and Add are highlighted in the toolbar." width="1280" height="800"></picture>

2. **Paste the snippet** into **Paste a config snippet**. Pasting converts
   it at once (after typing or editing, choose **Convert**). The dialog
   says which entry it used, for example "Filled the form from n8n-mcp
   (Claude Code)."; a snippet with several servers asks you to pick one.
3. **Decide where the token goes.** A value that may be a secret (an
   `Authorization` header, a token in `env`, an `--api-key` argument, a key
   in the URL) is replaced in the form by a reference such as
   `Bearer ${secret:N8N_MCP_AUTHORIZATION}`, and listed with a destination:
   - **OS keyring** (the default): the value goes to the keyring when you
     save and is never shown again.
   - **1Password reference**: an `op://vault/item/field` reference to an
     item you keep in 1Password.
   - **Environment variable**: the name of a variable you set yourself.
   - **Leave empty for now**: set the value later in **Settings >
     Secrets**.

   You can change the alias name next to the field. An obvious placeholder
   such as `YOUR_TOKEN` is not treated as a secret: it becomes an alias
   without a value.

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/paste-token-convert.dark.webp"><img src="../media/paste-token-convert.light.webp" alt="The Add MCP server dialog after pasting: Filled the form from n8n-mcp (Claude Code), and headers.Authorization with the alias N8N_MCP_AUTHORIZATION going to the OS keyring." width="808" height="800"></picture>

4. **Check the form and pick clients.** The ID comes from the snippet's
   name. Under **Enable in clients**, turn on the clients that should get
   the server, or **All detected clients**. A client that cannot use this
   transport is marked "Not supported".

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/paste-token-clients.dark.webp"><img src="../media/paste-token-clients.light.webp" alt="The same dialog further down: the URL, the Authorization header holding Bearer and the secret reference, omp, Claude Code and Codex turned on, and the Save button highlighted." width="808" height="800"></picture>

5. Choose **Save**. In the default instant mode the change is applied at
   once: each client file is backed up, then written, and a notification
   shows the result with **Undo this apply**.
6. Restart the clients that were open, so they load the new server.

![Pasting a snippet with a token: Paste config, Convert, the keyring choice, three clients and Save.](../media/paste-token.webp)

How the token reaches the server depends on the client: Surjection picks a
delivery that never writes the value into a client file (for example a
command the client runs at connect time, or `surject exec`). **Secret
delivery** in the form overrides it; see
[user guide, Secrets](../user-guide.md#secrets).

## On the command line

Put the token in the keyring first (piped on stdin, so it stays out of
your shell history), then add the server with a reference to it:

```powershell
# PowerShell 7
Read-Host -MaskInput | surject secrets set N8N_MCP_AUTHORIZATION --keyring
surject server add n8n-mcp --url https://n8n.example.test/mcp-server/http --header 'Authorization=Bearer ${secret:N8N_MCP_AUTHORIZATION}' --client omp --client claude-code --client codex
```

```sh
# bash or zsh
read -rs VALUE && printf %s "$VALUE" | surject secrets set N8N_MCP_AUTHORIZATION --keyring; unset VALUE
surject server add n8n-mcp --url https://n8n.example.test/mcp-server/http \
  --header 'Authorization=Bearer ${secret:N8N_MCP_AUTHORIZATION}' \
  --client omp --client claude-code --client codex
```

Use single quotes so the shell leaves `${...}` alone. A literal token on
the command line is refused (`leak_detected`). For a stdio server, use
`--env 'NAME=${secret:ALIAS}'` and put the command after `--`.

## Check that it worked

- The notification says the server was saved, and the server has a card on the
  **MCP** page with a pill for each client.
- `surject secrets check` reports the alias as resolved; `surject status`
  shows the entries as in sync.
- In the client, open its MCP view and check that the server connects.

## Undo

**Undo this apply** in the notification, or **History**, select the apply,
**Undo this apply** (`surject rollback last`). To remove the server later,
use the trash button on its card, or `surject server rm n8n-mcp`. The
keyring entry stays until you run `surject secrets clear
N8N_MCP_AUTHORIZATION`.

## More detail

- [User guide, Servers](../user-guide.md#servers) (the paste box and references)
- [User guide, Secrets](../user-guide.md#secrets) (providers and delivery)
- [Keep tokens out of config files](secrets.md)
- [Add a remote MCP server that signs in with OAuth](oauth-url.md), when
  the setup page gives only a URL
