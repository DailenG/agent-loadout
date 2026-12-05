# Where your MCP secrets live

For anyone whose MCP servers need API keys or tokens and who doesn't want
them sitting in plain text in `~/.claude.json`, `mcp.json` or Surjection's
store. A server never holds the value. It holds a reference such as
`${secret:GITHUB_TOKEN}` (an **alias**), and the alias points at the place
the value lives. This page helps you pick that place, and is the one
reference for which clients can use which choice.

## The three choices

| Where the value lives | Alias points at | Use it when |
|---|---|---|
| OS keyring (Windows Credential Manager, macOS Keychain, Secret Service on Linux) | `keyring://surjection/GITHUB_TOKEN` | The default for import and paste, and the best choice for local servers: the value is encrypted at rest, and only the one server that needs it ever sees it |
| An environment variable you set | `env:GITHUB_TOKEN` | Remote servers' headers, in nearly every client that runs remote servers; values another tool already sets |
| 1Password (optional) | `op://MCP/GitHub PAT/credential` | Values you already keep in 1Password. See [Use 1Password (optional)](onepassword.md) |

A server can also use a variable directly, without an alias:
`${env:GITHUB_TOKEN}` in a field. Surjection writes each client's own
spelling of it (for example `${GITHUB_TOKEN}` or `${env:GITHUB_TOKEN}`).

**Local or remote?** The server card on the **MCP** page shows **STDIO**
(a local server the client starts) or **HTTP** (a remote server). The
tables below depend on it.

## What each client can use

### Keyring or 1Password alias

The client gets the value at the moment it needs it, through `surject`,
and the value is never written into its file.

| Where the secret goes | Clients |
|---|---|
| Local server, the whole value of an environment variable | Every client. The client starts `surject exec`, which reads the value and starts the real server with it (**Launcher**) |
| Remote server, a header (the whole value, or text such as `Bearer ` around it) | oh-my-pi and Pi (a `!surject secret get` value), Claude Code (`headersHelper` runs `surject secret-header`). **Codex**: Surjection writes the variable's name, and Codex reads it from its own environment, so set `GITHUB_TOKEN` there. Codex takes only the whole value, or `Bearer ` and the variable in `Authorization`. Every other client: blocked |
| A command-line argument, a URL, or a local environment value with other text around it | Blocked for every client |

A 1Password Environment (`op-env://`) works only for the first row. See
[Use 1Password (optional)](onepassword.md#optional-use-a-1password-environment).

### Environment variable

The client expands the variable itself, from its own environment. "Not
verified" means the client's documentation or file format says it works,
but it was not tested in that client.

| Client | Local server environment | Local server argument | Remote header | Remote URL |
|---|---|---|---|---|
| Claude Code | Yes | Yes | Yes (not verified) | Yes (not verified) |
| oh-my-pi | Yes | Yes | Yes (not verified) | Yes (not verified) |
| Cursor | Yes | Yes | Yes | Yes |
| VS Code (legacy `mcp.json`) | Yes (not verified) | Yes (not verified) | Yes (not verified) | Yes (not verified) |
| GitHub Copilot (VS Code) | Yes | Yes | Yes (not verified) | No |
| Windsurf, Gemini CLI, OpenCode, Devin Desktop | Yes (not verified) | Yes (not verified) | Yes (not verified) | Yes (not verified) |
| Pi | Yes | No | Yes (not verified) | No |
| Grok Build TUI | Yes (not verified) | No | Yes (not verified) | No |
| Codex | Whole value only. Under the same name Codex forwards it (`env_vars`); under another name the client starts `surject exec`, which reads it | No | Yes: the whole value, or `Bearer ` and the variable in `Authorization` | No |
| Claude Desktop | Whole value only, through `surject exec`, which reads Claude Desktop's environment (not verified) | No | No remote servers | No remote servers |
| Antigravity | Whole value only, through `surject exec` (not verified) | No | No | No |

"Whole value only" means text around the variable (`--token=${env:X}` in
an environment value) is blocked in that client. The server's command and
working folder (`cwd`) follow the same rule: a variable there works only
in clients that expand that field. Claude Code, Cursor, GitHub Copilot,
Windsurf, OpenCode and Devin Desktop don't expand `cwd`; Codex, Pi, Grok
Build TUI, Claude Desktop and Antigravity expand neither. For other
clients, **More options > Preview client entries** in the server's dialog
shows what each client file gets.

Where a cell says **No**, Surjection does not write the variable's current
value into the client file. It blocks that client for the server (the card
says "can't get this server's secret without Surjection writing the value
into its config") and the apply reports `no_secret_free_delivery`, for
example:

> Codex cannot read `${env:GITHUB_TOKEN}` in `args`, and Surjection writes
> a variable's value into a client file only when asked

Your choices, in this order: use the server in a client that can take the
variable there; turn the server off for that client; or, if you accept the
value in client files, edit the server and choose **More options > Secret
delivery > Inline (written into the client file)**. Inline is per server:
it writes the values of all the server's references (variables and keyring
or 1Password aliases) into every client file the server is enabled for,
not only the blocked one
([Troubleshooting](../troubleshooting.md#a-client-is-blocked-cant-get-this-servers-secret-without-surjection-writing-the-value-into-its-config)).

**After upgrading** from 1.3.0 or earlier: older versions wrote the
variable's value into such fields (for example a Codex or Pi argument
`--tag=value`). A blocked entry is never rewritten or removed, so that
entry keeps its value until you turn the server off for that client
(which removes the entry) or choose Inline.

## Set a user environment variable

A user variable is plain text at rest, and every program you start
afterwards can read it, every MCP server and agent shell included. For a
local server, the keyring is safer.

**Windows, with Surjection.** In **Settings > Secrets**, choose **Set as
user variable…** on the alias's row: type the value once (it is masked),
or tick **Use the keyring value** for a keyring alias. When you import or
paste a server, the **Environment variable** destination offers **Also set
it as a Windows user variable**. From a terminal, pipe the value in (it is
never taken from arguments):

```powershell
Get-Clipboard | surject secrets user-env set GITHUB_PAT --name GITHUB_TOKEN
surject secrets user-env set GITHUB_PAT --from-keyring   # the alias's keyring entry
surject secrets user-env ls
surject secrets user-env remove GITHUB_PAT --to-keyring  # back to the keyring
```

Surjection writes `HKCU\Environment\NAME` as a plain string (`REG_SZ`),
tells running programs about it, and points the alias at `env:NAME` on
this machine only. It never replaces a variable it didn't set unless you
confirm (`--overwrite`), and **Remove user variable** deletes it only while
it still holds the value Surjection wrote (`--force` otherwise). **Check
all** reads these variables from the registry, so they show as resolved
right away. **Stop managing** lists them; they stay until you remove them.
Only the check reads the registry: where **Inline** delivery writes a
variable's value into a client file, Surjection uses the value it started
with, so restart Surjection after setting or changing a variable such a
server needs.

**Windows, by hand.** Open **Edit environment variables for your account**
from the Start menu and add the variable under **User variables**. Or in
PowerShell 7 (the value is typed at a prompt, not on the command line):

```powershell
[Environment]::SetEnvironmentVariable('GITHUB_TOKEN', (Read-Host -MaskInput 'Value'), 'User')
```

Don't use `setx`: it puts the value on a command line and cuts it at 1024
characters. Programs started afterwards from the Start menu or taskbar see
the variable. Programs already running don't, and neither do terminals
already open or what they start (including VS Code, Claude Desktop and
Codex started earlier). Signing out and back in covers everything.

**macOS** (not tested). Terminal clients read your shell profile: put
`export GITHUB_TOKEN=...` in a file only you can read (`chmod 600`) and
source it from `~/.zshrc`. Apps started from the Dock don't read shell
profiles. Either quit the app and start its executable from that terminal,
or set the variable for apps started from the Dock until you restart. This
keeps the value out of shell history (it is still on `launchctl`'s command
line for a moment):

```sh
read -rs VALUE && launchctl setenv GITHUB_TOKEN "$VALUE"; unset VALUE
```

**Linux** (not tested). Graphical sessions read
`~/.config/environment.d/*.conf` (`GITHUB_TOKEN=...`) at the next login.
Shells, SSH and WSL read `~/.profile` or `~/.bashrc`; source a separate
`chmod 600` file from there rather than writing the value into a file you
keep in a dotfiles repository.

Then restart the client. **Check all** in Surjection sees only
Surjection's own environment, so restart Surjection too before checking.

## Give a server an alias

- **Importing** servers your clients have: each literal token goes to the
  OS keyring by default ([Install and bring in your existing setup](first-run.md)).
- **Pasting** a setup page's snippet: the token goes where you choose
  ([Add an MCP server from a README or setup page](paste-token.md)).
- **On the command line**, then pick it in the server's dialog under
  **Reference > Secret: GITHUB_TOKEN**:

```powershell
# PowerShell 7: keyring (the value is read from stdin, not typed on the command line)
Read-Host -MaskInput | surject secrets set GITHUB_TOKEN --keyring
# An environment variable
surject secrets set GITHUB_TOKEN --ref env:GITHUB_TOKEN
# 1Password
surject secrets set GITHUB_TOKEN --ref 'op://MCP/GitHub PAT/credential'
```

```sh
# bash or zsh: keyring
read -rs VALUE && printf %s "$VALUE" | surject secrets set GITHUB_TOKEN --keyring; unset VALUE
```

`--this-machine` changes the alias on this machine only, so another
machine can keep its own source. In a field, write the alias in single
quotes so the shell leaves it alone:
`--env 'GITHUB_PERSONAL_ACCESS_TOKEN=${secret:GITHUB_TOKEN}'` or
`--header 'Authorization=Bearer ${secret:GITHUB_TOKEN}'`. A literal value
there is refused with `leak_detected`.

**Settings > Secrets** lists every alias, its reference and the servers in
**Used by**. **Check all** marks each one **Resolved**, **Missing**,
**Locked: sign in or approve** or another status (with the reason under
it), and an alias that doesn't resolve gets **Enter value into keyring**,
**Choose a 1Password item** and **Use environment variable** on its row.

<picture><source media="(prefers-color-scheme: dark)" srcset="../media/secrets-checklist.dark.webp"><img src="../media/secrets-checklist.light.webp" alt="The Secrets checklist: GITHUB_TOKEN and SENTRY_TOKEN resolved, LINEAR_API_KEY missing and blocking the apply, with Enter value into keyring selected and an empty Value field." width="1060" height="621"></picture>

## Move an alias to another place

An alias that already resolves shows no fix buttons, so moving it is done
on the command line for now
([#56](https://github.com/DailenG/surjection/issues/56) plans it for the
app). For example, from the keyring to a variable:

1. Set the variable ([above](#set-a-user-environment-variable)).
2. To delete the keyring copy, run `surject secrets clear GITHUB_TOKEN`
   first. It works only while the alias still points at the keyring.
3. Run `surject secrets set GITHUB_TOKEN --ref env:GITHUB_TOKEN` (add
   `--this-machine` to change this machine only).

The change is applied like any other: each client gets the delivery that
fits it, and clients that can't use the new place are blocked (see the
tables). Restart open clients.

## Check that it worked

1. Restart the client, and check that the server connects in its MCP view
   (for example `/mcp` in Claude Code).
2. If it doesn't, look in the client's MCP log for a line starting with
   `surject-exec:`. Exit code 77 means the secret couldn't be read, for
   example `surject-exec: GITHUB_TOKEN: missing: environment variable GITHUB_TOKEN is not set`;
   78 means a setup problem, such as no 1Password CLI.
3. `surject secrets check` resolves every alias without showing a value
   (exit code 5 when one isn't resolved), and `surject secrets ls` shows
   each alias, this machine's reference and the servers using it.
4. A client file Surjection wrote holds a reference or a `surject`
   command, never the value (unless you chose **Inline** for that server).

## What Surjection never does

- Keep a secret value in its store or its history.
- Write a value into a client file, unless you chose **Inline** for that
  server, and never into a shared project file.
- Put a value on a command line, in a log, or in the app's screens.
- Set environment variables or edit your shell profile.

## Undo

- A reference change is a store commit: **History**, select it, **Restore
  this version** on the commit before it, or `surject restore <REV> --path
  secrets` ([Undo a change or restore a client file](undo.md)).
- `surject secrets clear GITHUB_TOKEN` deletes the keyring value on this
  machine (the reference stays).
- After an import moved tokens out of a client file, the backup taken
  before that write still holds the old values: **Remove those backups
  now** in the import result, or `surject import --remove-old-backups=<APPLY-ID>`.
- Before uninstalling, run **Eject** (`surject eject`): client entries
  that run `surject` are rewritten to plain `${NAME}` references, and it
  lists the variables to set.

## More detail

- [Use 1Password (optional)](onepassword.md) and
  [Stop 1Password prompts with a service account](op-service-account.md)
- [User guide, Secrets](../user-guide.md#secrets): references, delivery
  modes, `surject exec`, `surject env --export`
- [Security](../security.md#secrets)
- [Troubleshooting, Secrets](../troubleshooting.md#secrets)
