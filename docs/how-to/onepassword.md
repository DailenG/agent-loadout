# Use 1Password (optional)

For anyone who keeps API keys and tokens in 1Password and wants their MCP
servers to read them from there. At the end, Surjection's store and the
clients' files hold a reference such as `op://MCP/GitHub PAT/credential`,
and the value is read from 1Password when a client starts or connects to
the server.

1Password is optional: the OS keyring and environment variables need no
extra tools ([Where your MCP secrets live](secrets.md)). A 1Password item
reaches the same clients and fields as a keyring alias; check
[the table](secrets.md#keyring-or-1password-alias) before you start, in
particular for remote servers.

## Before you start

1. **The 1Password desktop app**, signed in.
2. **The 1Password CLI**, version 2:
   - Windows: `winget install AgileBits.1Password.CLI`
   - macOS: `brew install 1password-cli` (Surjection on macOS is not
     tested with 1Password)
   - Arch Linux: `yay -S 1password-cli`; other Linux: 1Password's packages
3. **The CLI linked to the app.** In the 1Password app, open **Settings >
   Developer** and turn on **Integrate with 1Password CLI**. On Windows,
   Windows Hello must be on first (**Settings > Security**). On Linux, turn
   on **Settings > Security > Unlock using system authentication**, and a
   PolKit agent must be running.
4. **Restart Surjection**, then open **Settings > Secrets**. The
   **1Password CLI** row should say **Available**, with its version. That
   means installed, not linked: **Check all** is what tests the link.

## Steps

0. **Give the server an alias.**
   - **New server:** paste its setup snippet
     ([Add an MCP server from a README](paste-token.md)) and, for the
     token, choose **1Password reference** with the reference from step 2.
     Then skip to step 4.
   - **Importing:** choose **1Password reference** in the import dialog.
   - **A server you already have:** run step 3 on the command line, then in
     the server's dialog choose **Reference > Secret: GITHUB_TOKEN** for
     that variable or header.
1. **Put the secret in 1Password.** An **API Credential** item keeps a
   token in its `credential` field. Use a vault you create yourself (for
   example `MCP`), not Personal, Private, Employee or your account's default
   Shared vault, if you might use a
   [service account](op-service-account.md) later: it can't read those.
2. **Copy its reference.** Open the item, select the menu next to the
   field, and choose **Copy Secret Reference**. You get something like
   `op://MCP/GitHub PAT/credential`.
3. **Point the alias at it.** For an alias that doesn't resolve yet: in
   **Settings > Secrets**, choose **Check all**, then on its row **Choose a
   1Password item**, paste the reference, and **Save**. Or:

   ```powershell
   surject secrets set GITHUB_TOKEN --ref 'op://MCP/GitHub PAT/credential'
   ```

   **This machine only** (`--this-machine`) keeps the choice on this
   computer.
4. **Apply and restart the client.** In the default instant mode the
   change is applied when you save; in review mode, choose **Review and
   apply**. Restart open clients and approve the 1Password prompt.

### Move an alias from the keyring

An alias that already works from the keyring (for example after an
import) shows **Resolved** and has no fix buttons. Move it on the command
line. To delete the keyring copy too, clear it first (`clear` works only
while the alias points at the keyring):

```powershell
surject secrets clear GITHUB_TOKEN
surject secrets set GITHUB_TOKEN --ref 'op://MCP/GitHub PAT/credential'
```

## What to expect

- The 1Password app shows a prompt naming your account and the program
  asking. Approve it with Windows Hello, Touch ID or your system password
  (PolKit on Linux). If the app is locked, approving unlocks it.
- On Windows, every server start asks again (1Password ties an approval to
  one process). On macOS and Linux an approval lasts up to 10 idle
  minutes in the same terminal session, 12 hours at most. Locking the app
  revokes it.
- Remote servers in oh-my-pi, Pi and Claude Code ask each time the client
  connects.
- If you dismiss the prompt or it times out, the server fails to start and
  **Check all** shows **Locked: sign in or approve**.
- To start servers without prompts, use a
  [service account](op-service-account.md).

Details: 1Password's
[app integration security](https://www.1password.dev/cli/app-integration-security).

## Check that it worked

- **Check all** shows **Resolved** for the alias (it may ask for approval
  once); `surject secrets check` does the same from the command line.
- The client connects to the server after you approve. If not, its MCP log
  has a `surject-exec:` line: exit 77, the secret couldn't be read; 78, a
  setup problem such as `1Password CLI not found`.

## Several 1Password accounts

With more than one account signed in to the app, `op` refuses to guess.
**Check all** then shows **Error**, and `surject secrets check` shows
1Password's `multiple accounts found`. Enter the account under **Settings >
Secrets > 1Password account** (its sign-in address, such as
`my.1password.com`, or its account ID), or run
`surject secrets op-account my.1password.com`. With a service account
token set, this setting is ignored.

## Common problems

| You see | What to do |
|---|---|
| **1Password CLI not found** | Install the CLI and restart Surjection. On one computer only: point the alias at the keyring or a variable there with **This machine only**. |
| **1Password CLI too old** | `winget upgrade AgileBits.1Password.CLI` or `brew upgrade 1password-cli`, then restart Surjection. |
| **Error** right after installing | Turn on **Integrate with 1Password CLI**; `surject secrets check` shows 1Password's message. |
| **Locked: sign in or approve** | Unlock the app and approve the prompt. |
| A client **blocked**: "can't get this server's secret without Surjection writing the value into its config" | That client can't fetch a secret for this field ([table](secrets.md#keyring-or-1password-alias)). For a remote server, use an environment variable instead. |
| No **Copy Secret Reference** | Turn on **Integrate with 1Password CLI** first. |

More in [Troubleshooting, Secrets](../troubleshooting.md#secrets).

## Undo

- A reference change is a store commit: in **History**, restore the
  commit before it, or run `surject restore <REV> --path secrets`
  ([Undo a change or restore a client file](undo.md)).
- To move an alias back to the keyring (PowerShell 7):
  `Read-Host -MaskInput | surject secrets set GITHUB_TOKEN --keyring`.
  In bash or zsh:
  `read -rs VALUE && printf %s "$VALUE" | surject secrets set GITHUB_TOKEN --keyring; unset VALUE`.

## Optional: use a 1Password Environment

**Local (STDIO) servers only, one Environment per server.** An Environment
(`op-env://`) can't reach a remote server's header in any client; use an
item for those. It needs `op` 2.41.0 or later (2.42.0 to list names), and
on Teams and Business an administrator has to allow Environments.

1. In the 1Password app: **Developer > View Environments > New
   environment**. Add one variable per secret, named like the alias (for
   example `GITHUB_TOKEN`).
2. Select it, **View environment**, then **Manage environment > Copy
   environment ID**.
3. In Surjection: **Settings > Secrets > Map a 1Password Environment…**,
   paste the **Environment ID**, choose **Load names**, pick names, and
   **Map**. Only names are read. A name that already points elsewhere is
   kept and listed; mapping another Environment replaces the recorded one.

Or: `surject secrets map-op-env <ENVIRONMENT-ID> --all`.

## More detail

- [Stop 1Password prompts with a service account](op-service-account.md)
- [User guide, Secrets](../user-guide.md#secrets)
- 1Password:
  [CLI app integration](https://www.1password.dev/cli/app-integration),
  [secret references](https://www.1password.dev/cli/secret-reference-syntax),
  [Environments](https://www.1password.dev/environments)
