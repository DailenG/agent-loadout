# Use 1Password for your MCP secrets

For anyone who keeps API keys and tokens in 1Password and wants their MCP
servers to use them from there. At the end, each server's secret lives in
1Password only: Surjection's store and the clients' config files hold a
reference, and the value is read from 1Password when a client starts the
server.

This guide covers the whole setup: the 1Password CLI, its link to the
1Password app, getting a reference for an item, or using a 1Password
Environment, and what to expect when servers start. To stop the approval
prompts afterwards, continue with
[Stop 1Password prompts with a service account](op-service-account.md).

## How it works

A server never holds a value. It names an **alias**, such as
`${secret:GITHUB_TOKEN}`, and the alias points at a reference. For
1Password there are two kinds:

| Reference | Points at | Good for |
|---|---|---|
| `op://Vault/Item/field` | One field of one item | Secrets you already keep as items; the most common choice |
| `op-env://<environment-id>/NAME` | One variable of a 1Password Environment | A set of variables you manage together, for servers the client starts itself (stdio); not yet for remote servers' headers |

When a client starts the server, `surject exec` asks the 1Password CLI
(`op`) for the value, hands it to the server in memory, and writes nothing
to disk. Because `op` goes through the 1Password app, the app asks you to
approve it (with Windows Hello, Touch ID or your system password).

## Before you start

1. **The 1Password desktop app**, signed in, with your secrets in it.
2. **The 1Password CLI**, version 2 (2.41.0 or later for Environments,
   2.42.0 or later to list an Environment's names):
   - Windows: `winget install AgileBits.1Password.CLI`
   - macOS: `brew install 1password-cli`
   - Arch Linux: `yay -S 1password-cli`; other Linux: 1Password's packages
3. **The CLI linked to the app.** In the 1Password app, open **Settings >
   Developer** and turn on **Integrate with 1Password CLI**. On Windows,
   Windows Hello must be on in the app (**Settings > Security**) first.
   Without this link `op` can't sign in, and the **Copy Secret Reference**
   menu item used below doesn't appear.
4. **Check it in Surjection.** Open **Settings > Secrets**. The **1Password
   CLI** row should say **Available**, with its version and what it
   supports: item references, Environments and Environment name listing.
   If it says **1Password CLI not found**, the row lists the install
   steps; restart Surjection after installing.

## Steps: use a 1Password item

1. **Put the secret in 1Password**, if it isn't there yet. Any item works;
   an **API Credential** item keeps a token in its `credential` field.
   Put it in a vault other than Personal or Private if you plan to use a
   service account later: service accounts can't read those vaults (see
   [the service account guide](op-service-account.md)).
2. **Copy its reference.** Open the item, select the menu next to the
   field that holds the secret, and choose **Copy Secret Reference**. You
   get something like `op://Developer/GitHub PAT/credential`.
3. **Point the alias at it.** In Surjection, **Settings > Secrets**, choose
   **Check all**. In the **Secrets checklist**, find the alias (a server
   that needs a missing one is marked **Blocks apply**), choose **Choose a
   1Password item**, paste the reference into **1Password item
   reference**, and choose **Save**.
   - **This machine only** keeps the choice on this computer, for example
     when another computer uses the OS keyring for the same alias.
   - An alias that already points somewhere else (for example the keyring,
     after an import) has the same fix on its row.
4. **Review and apply** so the clients get the new reference.

On the command line, the same as step 3 (single quotes keep the reference
as one argument in PowerShell, bash and zsh):

```powershell
surject secrets set GITHUB_TOKEN --ref 'op://Developer/GitHub PAT/credential'
```

## Steps: use a 1Password Environment

Use this when you'd rather keep a server's variables together. Each
Environment variable whose name matches an alias becomes that alias's
source.

**Environments are for servers the client starts itself (stdio).** A
remote (HTTP) server's secret, usually a header, can't come from an
Environment yet: clients that would fetch it with a command when they
connect (oh-my-pi, Pi, Claude Code) can't get Environment variables that
way, so Surjection blocks them for that server. Use a 1Password item for
those aliases instead ([details](../troubleshooting.md#a-client-is-blocked-this-client-cannot-receive-the-secret-without-writing-it-to-its-config);
support is being looked into in [#53](https://github.com/DailenG/surjection/issues/53)).

1. **Create the Environment** in the 1Password app: **Developer > View
   Environments > New environment**. Add one variable per secret, named
   like the alias your servers use (for example `GITHUB_TOKEN`).
2. **Copy its ID**: select the Environment, then **Manage environment >
   Copy environment ID**.
3. **Map it in Surjection**: **Settings > Secrets > Map a 1Password
   Environment...**. Paste the **Environment ID**, choose **Load names**,
   pick the names to map, and choose **Map**. Only the names are read; the
   values stay in 1Password. A CLI older than 2.42.0 can't list names, so
   type them instead. A name that already points elsewhere is kept as it
   is and listed.
4. **Review and apply.**

On the command line:

```powershell
surject secrets map-op-env <ENVIRONMENT-ID> --all
```

## Several 1Password accounts

If the 1Password app is signed in to more than one account (for example a
personal and a work account), `op` refuses to guess and reports
`multiple accounts found`. Enter the account that holds your secrets under
**Settings > Secrets > 1Password account** (its sign-in address, such as
`my.1password.com`, or its account ID), or run
`surject secrets op-account my.1password.com`.

## What to expect when a client starts a server

- The 1Password app asks you to approve when a server starts. How long an
  approval lasts is up to 1Password, and a new server process often asks
  again. That's 1Password protecting the values, and it is the trade-off
  of this setup.
- If the app is locked or you dismiss the prompt, the server fails to
  start, and **Check all** shows **Locked: sign in or approve** for its
  aliases.
- To start servers without prompts, for example for clients that start
  servers in the background, set up a service account:
  [Stop 1Password prompts with a service account](op-service-account.md).

## Check that it worked

- **Check all** shows **Resolved** for each alias. It may ask for
  1Password approval once. No value is ever shown.
- `surject secrets check` reports the same (exit code 5 when an alias
  can't be resolved), and `surject secrets ls` shows each alias with its
  reference.
- A client file Surjection wrote (for example `~/.claude.json`) holds a
  `surject exec --ref NAME=op://...` command or a reference, never the
  value.

## Common problems

| You see | What to do |
|---|---|
| **1Password CLI not found** | Install the CLI (above) and restart Surjection. |
| **1Password CLI too old** | Update it: `winget upgrade AgileBits.1Password.CLI`, `brew upgrade 1password-cli`. |
| **Locked: sign in or approve** | Unlock the 1Password app and approve the prompt; check that **Integrate with 1Password CLI** is on. |
| `multiple accounts found` | Set **1Password account** (above). |
| A client **BLOCKED**: "cannot receive the secret without writing it to its config" | Usually a remote server whose alias points at an Environment: use a 1Password item for that alias. [All causes and fixes](../troubleshooting.md#a-client-is-blocked-this-client-cannot-receive-the-secret-without-writing-it-to-its-config). |
| **Provider not available** on one computer only | That computer has no 1Password CLI. Point the alias at the keyring or a variable there with **This machine only**. |
| No **Copy Secret Reference** in the app | Turn on **Integrate with 1Password CLI** first. |

## Undo

- A reference change is a store commit: in **History**, restore the
  commit before it, or run `surject restore <REV> --path secrets`
  ([Undo a change or restore a client file](undo.md)).
- To move an alias back to the keyring: **Enter value into keyring** on
  its row, or `surject secrets set ALIAS --keyring` with the value on
  stdin.

## More detail

- [Keep tokens out of config files](secrets.md): the keyring and
  environment variables, and how imports move tokens out of files
- [Stop 1Password prompts with a service account](op-service-account.md)
- [User guide, Secrets](../user-guide.md#secrets): delivery modes and
  `surject exec`
- 1Password's documentation:
  [CLI app integration](https://www.1password.dev/cli/app-integration),
  [secret references](https://www.1password.dev/cli/secret-reference-syntax),
  [Environments](https://www.1password.dev/environments)
