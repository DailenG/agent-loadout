# Troubleshooting

Start with `surject doctor`. It checks the data directory, warns when it is
inside a sync folder (`sync_root_detected`), and with `--paths` prints the
resolved folders; `--scan-history` scans every store commit for secrets (it
reports, and never rewrites history).

For questions about how Surjection is meant to behave, see the [FAQ](faq.md).

## Getting help

When something here does not fix it, open an issue at
https://github.com/DailenG/surjection/issues and attach the diagnostic
report: run `surject doctor --report > report.md`, or click **Copy
diagnostic report** on the app's About page (or in Settings > Diagnostics)
and paste it into the issue. The report holds versions, file names and
sizes, counts, client detection, recent error codes and the last log lines
from `<SURJECTION_HOME>/logs/surjection.log`; it holds no secret values, file
contents, remote addresses or full paths (your home folder shows as `~`).
Read it before you post it. Surjection never sends it anywhere itself.

## Installing

### Windows setup sits on "Create shortcut" for minutes (0.1.2)

The 0.1.2 installer told running programs about the `PATH` change one
window at a time and waited 5 seconds for each window that did not answer.
Fixed in 0.1.3, which skips hung windows and waits at most 1 second per
window. Install 0.1.3 or later.

### `surject` fails to start on Windows with `STATUS_DLL_NOT_FOUND` (0.1.2)

The 0.1.2 CLI needed the Visual C++ Redistributable. Since 0.1.3
`surject.exe` includes the runtime. Update to 0.1.3 or later (or install
the Visual C++ Redistributable).

### `surject` is not found after installing on Windows

- Open a new terminal: the installer changes your user `PATH`, and
  terminals that were already open keep the old one.
- If your user `PATH` is longer than 1024 characters, the installer cannot
  read it safely, so it leaves it unchanged and says so. Add
  `%LOCALAPPDATA%\Programs\Surjection` to your user `PATH` by hand.

### Another program named loadout

Another tool also ships a binary named `loadout` (an AI-agent launcher
CLI, published on winget as `TheCodeSaiyan.Loadout` and as `.deb` and
`.rpm` packages). Surjection's own command is `surject`, so that tool no
longer gets in the way; only the `loadout` command Surjection ships for
Loadout 1.0.x scripts can collide with it. If both are installed, the one
that comes first on `PATH` wins when you type `loadout`.

- Use `surject` in scripts. The migration from Loadout rewrites the launch
  entries Surjection owns in user and private files to the new `surject`;
  shared project files keep starting the bare `loadout` so teammates still
  on Loadout keep working, which is where this collision can bite (see
  [Coming from Loadout](user-guide.md#coming-from-loadout)).
- Check which one you get: `where.exe loadout` (Windows) or
  `which -a loadout` (Linux). Surjection's `loadout` prints "loadout is now
  surject" on stderr and then runs `surject`.

### Blank window on Linux

On some GPU and driver combinations, WebKitGTK shows an empty window. Start
the app with the DMA-BUF renderer turned off:

```
WEBKIT_DISABLE_DMABUF_RENDERER=1 surjection
```

For the AppImage: `WEBKIT_DISABLE_DMABUF_RENDERER=1 ./surjection_X.Y.Z_amd64.AppImage`.
To make it permanent for the menu entry, copy the desktop file to
`~/.local/share/applications/` and change its `Exec=` line to
`Exec=env WEBKIT_DISABLE_DMABUF_RENDERER=1 surjection`. Surjection does
not apply this setting by itself yet.

### Console windows flash open on Windows (1.0.0)

Surjection 1.0.0's app opened a console window, briefly, for each program it
started: git while it cloned a skill or MCP source for a review, checked
for updates, refreshed a catalog or pushed to a remote, and 1Password's
`op`. Nothing ran that you didn't ask for. 1.0.1 starts every one of them
without a window. The `surject` command line runs in your terminal, and
the git and `op` it starts keep using it (an ssh prompt appears there, and
Ctrl+C stops git).

### An SSH remote or Git source fails in the app with "Permission denied (publickey)" or "Host key verification failed" (1.0.1)

The app starts git without a console window, so nobody could answer an
ssh prompt. Since 1.0.1 its git runs ssh in batch mode (`ssh -o
BatchMode=yes`): instead of waiting two minutes for an answer, ssh fails
at once when it would ask for a key's passphrase or about a host it does
not know yet. Either:

- load the key into the ssh agent your git's ssh uses, so no passphrase is
  asked (Git for Windows' own ssh finds its agent through `SSH_AUTH_SOCK`;
  the Windows OpenSSH uses the "OpenSSH Authentication Agent" service);
- connect once from a terminal (`ssh -T git@github.com`) and accept the
  host key; or
- run the same thing with the `surject` command, which shows ssh's
  prompts in your terminal.

If you set your own ssh command (`GIT_SSH_COMMAND`, `GIT_SSH`, or git's
`core.sshCommand`, which Git for Windows sets when you choose the
Windows OpenSSH), Surjection leaves it as it is; a prompt from it then waits
until git's two-minute idle timeout stops it.

## Servers and clients

### Manage or the MCP page shows 0 servers, but my client has some

The MCP list and the Manage switches show the servers in Surjection's store.
Servers already in a client's config that Surjection did not write are
*foreign* entries: Surjection never touches them. Since 0.3.1 they are listed
below, under **Not managed by Surjection** (per client and file, with
"N managed, M not managed by Surjection" above the list), and each Tools card
counts its client's. Choose **Import...** on an entry, or open the
**Import** page, to bring them in. On the command line:

```sh
surject import --scan               # what is there; changes nothing
surject import --client omp         # import one client's servers
```

If the section is empty too, check the **Scope** switcher (a project scope
lists only that project's files) and that the client is detected on the
Tools page. See [concepts: ownership](concepts.md#ownership-managed-and-foreign-entries).

### The sidebar says "N not managed"

Your clients have MCP entries or skill folders that Surjection does not
manage. Click the line to read which, then **Review** (the Import page) or
**Dismiss**; both mark what was shown as seen on this machine. Turn the
notice off in Settings, Preferences, **Not-managed notice**.

### `surject import` skips an entry with `needs_secret_extraction`

The entry holds a literal value (in `env`, `headers`, `args` or the URL)
that looks like a secret, and Surjection never puts secret values in the
store. Tell the import where each value goes: `surject import --scan`
lists them by field, then for example

```sh
surject import --extract chatty=keyring                         # the OS keyring
surject import --extract "chatty=op://Private/Chatty/credential" # a 1Password item
surject import --extract chatty:env.CHATTY_API_KEY=env:CHATTY_KEY # an environment variable
```

The store gets a `${secret:ALIAS}` reference and the client entry is
rewritten to use it. A URL that looks like it holds a secret, with no part
Surjection can cut out, still needs a hand edit.

### `surject import` skips an entry with `collision`

The entry differs between clients (or between your user file and a
project). Pick one definition with `--pick NAME=CLIENT`, or import both:
`--pick docs=claude-code --as docs=omp` stores `docs` and `docs-omp`.

### The MCP and Tools pages show my user servers when I expected a project

The Skills, MCP and Tools pages follow the **Scope** switcher at the top of
the sidebar. Pick the project there. The app always starts at **User**.
History and Projects cover every scope.

### A project waits for trust, or apply exits with code 7

The project's manifest is new, or changed since you trusted it (for
example after a `git pull`). Surjection applies a manifest only after you
trusted its exact content. Review and trust it:
`surject project trust PATH`, or **Review & trust** in the app. Until then
its servers cannot be edited in the app and its targets are blocked; user
scope and other projects still apply.

### A file or project is marked read only

Your account can read the file or folder but not write it: its
permissions (`acl`), the read-only attribute (`attribute`), another
owner (`owner`), or a read-only share, mount or drive (`share`). A
project folder managed by a separate, security-focused installer is the
usual case. This is not the same as an untrusted project.

Surjection leaves such a file alone: the entries it would write there are
blocked (`read_only_target`, `read-only (<kind>)` in `surject status`),
everything else applies, and the exit code is not affected. You can
still import a definition from it into the store. To let Surjection manage
it, make the file (or the project's `.surjection` folder) writable for your
account, or ask whoever manages that folder; otherwise there is nothing
to fix. The app keeps its answer until the file watcher sees a change in
that folder; after a permissions-only change, click **Refresh** (any
page's Refresh button), or switch back to the app after five minutes or
more, and it checks the permissions again. Details:
[user guide, Read-only files and folders](user-guide.md#read-only-files-and-folders).

### A server did not appear in the client

- Claude Desktop loads servers only at launch: quit it fully (also from the
  system tray or menu bar) and start it again.
- Grok Build (formerly Cursor) lists project servers as disabled until you
  turn each on once in Grok Build (Customize > MCPs).
- Claude Code, Codex and Gemini CLI ask before using project servers, or
  load them only in trusted folders.
- A slow server never starts in omp: omp's `timeout` (milliseconds) also
  limits startup; raise or remove it.
- Run `surject status --client <id>`: a **blocked** entry says why (for
  example `missing_secret`, `checkout_out_of_date` or
  `folder_on_other_machine`, below).

### Drift after editing a client file by hand

`surject status` shows the entry as changed outside. Resolve it in the
Pending changes drawer (**Resolve...**) or with
`surject apply --on-conflict overwrite|import|skip`.

### `adopt` kept some skill folders

`surject skills adopt` and the app's **Adopt** replace a folder with
Surjection's link only when nothing would be lost. The result lists each
kept folder with its reason:

- another content of its name was chosen, or its name has several
  contents and you did not choose (`--pick NAME=CLIENT`, or `--both` to
  keep each as `NAME-<client>`);
- it holds a git repository, an empty folder, or (Linux, macOS) an
  executable file, which the store copy would not keep;
- the project's repository tracks it;
- it changed after the scan (scan again).

Kept folders stay as they are; the skill is still in the store for the
clients where it was adopted. When Surjection's data folder is on another
drive than the skill folder, the original is copied into
`backups/trash` and compared before it is removed, so adopting takes
longer there but loses nothing.

### My client file's old secret values are still in `backups/`

An import that moved literal secrets out of a client file backed the file
up first, so that backup still holds the old values. The import result
says so and lists the backups: choose **Remove those backups now** in the
app, or run `surject import --remove-old-backups=<APPLY-ID>` (the import
printed the id). Exactly those backups are overwritten with zeros and
deleted; undoing that import then restores the store but reports the
files it can no longer put back. Copies kept by file system snapshots or
backup tools are out of Surjection's reach. In review mode the import itself
writes nothing; the apply that later rewrites the file takes a backup that
is not marked, so delete that run's folder under `backups/files` or let
retention remove it (50 runs or 30 days). See
[security: old secret values in backups](security.md#client-files).

### "Surjection is not managing this machine"

`surject eject` (Settings > Stop managing) handed the client files back,
so `apply`, `status` and the app leave them alone and say so. To manage
them again, run `surject eject --resume` (Settings: **Start managing
again**), `surject import` or `surject adopt`; the next apply adopts the
entries that match the store and asks about the others. To undo the eject
itself, run `surject rollback <eject-id>` (or `last`).

### A server does not start after `surject eject`

An entry that Surjection started with a secret now reads it from an
environment variable (`${GITHUB_TOKEN}`, `${env:GITHUB_TOKEN}`, ...): set that
variable where the client starts (your shell profile; on Windows, the user
environment variables, then restart the client). The eject result, and
`surject eject --dry-run` before it, list every variable and the entries
that read it. For a client without variable references (Claude Desktop,
Antigravity), the result lists the entry and key whose value you paste
into the client file yourself. An entry listed as left as it is (`manual`)
still starts `surject`: keep Surjection installed, or rewrite the entry by
hand.

### `surject eject` says a file is read only

The file (or its folder) is not writable by your account, so it was left
as it was and Surjection still owns its entries. Make it writable and run
`surject eject` again; only what is left is handed back.

### Exit code 6

Another Surjection process (the app or another CLI command) holds the store
lock. Wait for it or close the other instance.

### Long paths on Windows

Surjection handles client files and backups past the 260-character `MAX_PATH`
limit itself, so applies and `restore --files` work in deep folders. Some
clients and tools may not; keep project folders reasonably shallow if a
client fails to read its files.

### "This data folder was written by a newer Surjection"

Every command fails with `unsupported_schema`, and the app shows only this
message: a newer Surjection wrote a file in the data folder in a format this
version cannot read (for example after you used a newer version, or after
going back to an older one). The message names the schema versions, and the
app and the error's path name the first newer file. Surjection changed
nothing in the folder.

Install the newer Surjection (or the same version as your other machines);
it opens the folder as it is. Do not edit the `schema` number back by hand:
the file may hold settings this version would drop. To keep using an older
version, point it at another data folder (`--home` or `SURJECTION_HOME`) and
restore into it from a remote written by that version.

A pull or `restore --from` can fail the same way ("Machine ... on the
remote ... was pushed by a newer Surjection", "The remote ... holds data
written by a newer Surjection"): another machine pushed with a newer version.
Your store is left as it was; update Surjection here and pull again.

When you update Surjection, a version that changed a file format upgrades the
data folder the first time it runs (the CLI prints `note: upgraded N data
folder file(s)`): the store files in one commit `migrate: store schema ...`
(see `surject history`), and copies of the state files it rewrote in
`backups/schema/<time>/`.

## Secrets

### 1Password asks for approval every time a client starts a server

With **Launcher** delivery, `surject exec` calls `op` each time a client
starts the server, and on Windows the 1Password app asks every time. To
avoid the prompts, use a 1Password service account; its items must be in
a vault you created, not Personal, Private, Employee or a Families Shared
vault: see [Stop 1Password prompts with a service account](how-to/op-service-account.md).

### A server stops starting after you set a service account token

`surject exec` now reads 1Password as the service account, which sees only
the vaults and Environments chosen when it was created. **Check all** (and
`surject secrets check`) checks as the service account too: an item it
can't read shows **Missing**. To test one reference, run
`surject exec --ref 'TEST=op://MCP/GitHub PAT/credential' -- whoami`; it
prints `surject-exec: TEST: missing: 1Password item, field or Environment
variable not found` and exits 77 when the service account can't read it.
Move the item to a vault the service account has and update the alias, or
create a service account with that vault
([Stop 1Password prompts with a service account](how-to/op-service-account.md)).

### **Error** right after installing `op`

The 1Password CLI is installed but not linked to the app. In the
1Password app, turn on **Settings > Developer > Integrate with 1Password
CLI**, then **Check all** again; `surject secrets check` shows 1Password's
own message. After installing or upgrading `op`, restart Surjection.

### Variable set but **Missing** until Surjection restarts

**Check all** reads an `env:` alias from Surjection's own environment,
which is fixed when Surjection starts. Restart Surjection after setting a
variable. Clients have the same rule: restart them too
([when clients see a variable](how-to/secrets.md#set-a-user-environment-variable)).

### `multiple accounts found` from 1Password

Several accounts are signed in to the 1Password app, and **Check all**
shows **Error**. Set the one to use: **Settings > Secrets > 1Password
account**, or `surject secrets op-account my.1password.com`.

### Servers are blocked on one machine only

That machine cannot resolve an alias (for example no 1Password CLI, or no
keyring entry). `surject secrets check` shows the status per alias. Point
the alias at something available there:
`surject secrets set ALIAS --ref ... --this-machine`. A server added from
a Git repository or folder can also be blocked on one machine only; see
[Sources and the scan](#sources-and-the-scan).

<a id="a-client-is-blocked-this-client-cannot-receive-the-secret-without-writing-it-to-its-config"></a>

### A client is blocked: "can't get this server's secret without Surjection writing the value into its config"

The server needs a secret in a field where this client can't fetch or
expand it, and Surjection won't write the value into the client's file
unless you ask. So it blocks that client (`no_secret_free_delivery`).
The other clients are not affected. The tables in
[Where your MCP secrets live](how-to/secrets.md#what-each-client-can-use)
show what each client can take. In short:

- **Local server, whole environment value:** every client, through
  `surject exec`.
- **Remote server header from the keyring or 1Password:** oh-my-pi and Pi
  (`surject secret get`), Claude Code (`surject secret-header`). **Codex**
  isn't blocked: it gets the variable's name and reads it from its own
  environment, so set that variable there (the whole value, or `Bearer `
  and the variable in `Authorization`). A 1Password Environment reaches no
  client here.
- **An `${env:NAME}` reference:** most clients expand it in most fields;
  Codex, Pi, Grok Build TUI and Claude Desktop not in arguments or URLs,
  GitHub Copilot not in URLs, Antigravity only through `surject exec`.
  Codex, Claude Desktop and Antigravity take only a whole environment
  value, and many clients don't expand `cwd`.
- **A command-line argument or URL from the keyring or 1Password:** no
  client.

What to do, in this order:

1. **Use an environment variable** where the client expands one: set the
   variable ([how](how-to/secrets.md#set-a-user-environment-variable)),
   then `surject secrets set ALIAS --ref env:NAME`. For a remote header
   this reaches every client in the table except Antigravity.
2. **Use the server in a client that can** fetch the secret (above), or
   **turn the server off for this client**.
3. **Export from your shell** (keyring and 1Password aliases): add
   `surject env --export | Invoke-Expression` (PowerShell) or
   `eval "$(surject env --export)"` (bash, zsh) to your shell profile and
   start the client from that shell. `surject env --export` only prints the
   statements. Then add `[delivery]` with `export_provider_secrets = true`
   to `store/machines/<machine-id>.toml` in the data directory
   ([details](user-guide.md#secrets)). Any program started from that shell
   can read the value.
4. **Last resort, Inline:** edit the server, **More options > Secret
   delivery > Inline (written into the client file)** (or `[delivery] mode
   = "inline"`). Inline is per server: the values of all its references
   (variables and keyring or 1Password aliases) are written in plain text
   into every client file the server is enabled for, not only this
   client's, and never into a shared project file.

**After upgrading** from 1.3.0 or earlier: older versions wrote a
variable's value into fields like these (for example a Codex or Pi
argument `--tag=value`). A blocked entry is never rewritten or removed, so
an entry written that way keeps its value in the client file until you turn
the server off for that client (which removes the entry) or choose Inline.

### Secrets on Linux

The OS keyring on Linux is the Secret Service, provided by gnome-keyring,
KWallet or KeePassXC (with its Secret Service integration turned on).
Without one, keyring aliases report `provider_unavailable`. When the
keyring collection is locked and no unlock prompt can appear (SSH, WSL, a
service), Surjection reports `locked` instead of waiting; unlock the keyring
in your desktop session and try again. Surjection never asks for an unlock
itself.

## Sources and the scan

### `source_trust_required`

You have not trusted the source, and nothing answered the trust question.
Nothing was fetched into the store or installed. In a terminal, Surjection
prompts (`[o]nce / [a]lways / [c]ancel`); in a script, an agent session or
with `--json` there is no prompt, so the command fails. Decide first:

- run the command again in a terminal and answer the prompt;
- pass `--trust-source` (this time only) or `--trust-source=repo`,
  `=owner` or `=host` (always; write it with `=`) to `skills add`,
  `skills update`, `server add --from`, `server update` or
  `server checkout`;
- or record the decision first: `surject source trust <URL>
  [--scope repo|owner|host]`.

`--yes` never answers it. When the host redirected the repository (renamed
or transferred), the new location is a separate question: the CLI prints
`note: X moved to Y` and asks again, and `--trust-source` does not carry
over to it. In the app, **Update all** on the Skills page sends no trust
answer, so updates from sources that need one fail with a message and stay
for you to review one by one.

### `source_blocked`

A block in `store/sources.toml` matches the repository, its owner or its
host. Surjection does not contact the source and changes nothing. A block wins
over any trust and over `--trust-source`. To unblock it: Settings >
Sources, **Unblock**, or `surject source ls` and `surject source untrust
<KEY>`. Blocks sync with your remotes, so a block made on another machine
applies here too.

### The trust question comes back for a source I trusted

Trust lapses when the repository changes under you: its history was
rewritten (a force-push removed the commit you have) or the host redirects
it to another repository (renamed or transferred). Settings > Sources shows
**Asks again** with the reason and date, and `surject source ls` shows
`lapsed`. Check what happened to the repository, then answer the question
again. An `http://` or `git://` address of the same repository is a
separate source: HTTPS or SSH trust never covers it.

### `scan_blocked`, or exit code 8

Surjection's built-in scan found something `dangerous` in what you were
installing, updating or saving (the files, or an MCP server's command
line). Nothing was saved. The command printed the findings (severity,
rule, `file:line`, message and a masked excerpt); `--json` has them under
`scan`. Read them. If you trust the content and its author, run the
command again with `--allow-dangerous`, or tick "I read the findings and
want to go ahead anyway" and choose **Install anyway**, **Update anyway**,
**Save anyway** or **Restore anyway** in the app. `surject skills update`
leaves a blocked skill as it is (`blocked`), applies the other updates and
still exits 8. In the app's MCP review, editing a server's command after
the review means it is scanned again when you save; a dangerous edit turns
the gate on for that server.

A finding is not always malice: an installer command in a script, or an
instruction in an HTML comment, matches the rules on purpose. Trusting a
source never skips the scan, and custom rules in `state/scan-rules.toml`
can add rules or raise severities but never lower or remove one.

### A finding says `not-fully-scanned` or `not-content-scanned`

- `not-fully-scanned` (warning): a file is larger than 4 MiB, and only its
  first 4 MiB were scanned. Look at the rest yourself, or leave the file
  out of the source.
- `not-content-scanned` (info): files Surjection does not read as text
  (images, fonts, archives, media, native binaries) are listed once. A
  native binary also gets a `native-binary` warning: it cannot be reviewed
  by reading it.

Dependency and build folders of an MCP source (`node_modules`, `.venv`,
`venv`, `__pycache__`, `target`, `dist`, `build`) are not read or scanned
at all; the review names them. A server that runs from `dist/` relies on
the repository you trusted.

### `checkout_out_of_date`: the server's local copy is out of date

The server runs from a copy of its repository that Surjection keeps on each
machine in `SURJECTION_HOME/servers/<id>` (never synced), and this machine's
copy is missing or at another commit than the server file names. That
happens after another machine updated the server and you pulled the store,
on a new machine, or when the folder was deleted. Its client entries stay
blocked until the copy matches. Restore it: **Restore copy** in the
server's details on the MCP page (a review with the trust state and scan,
then **Restore**), or `surject server checkout <ID>` (`--trust-source`,
`--allow-dangerous` as for adding it). Run the server's setup steps again
afterwards if it has any.

### `folder_on_other_machine`

The server was added from a local folder on another machine. It runs from
that folder, which does not exist here, so its entries are blocked on this
machine, and **Check for update** or `surject server update` reports it.
Nothing is wrong on the machine that added it. To use the server
everywhere, add it from a Git repository instead (`surject server add
--from <GIT-URL>`).

### `surject server update` or **Check for update** says `source_unreachable`

The repository could not be fetched (offline, removed, or private without
credentials), or the folder is gone or belongs to another machine. The
server and its checkout are left as they are; other servers are still
checked.

## Catalogs

### `catalogs_off`

Online catalogs are off on this machine (the default), so nothing was
contacted. Searches and `catalog show` answer only from saved results;
refreshing, installing from a catalog (`catalog:<source>/<id>`) and
checking a registry server for updates stop with this error. Turn them on
with **Turn on online catalogs** in Install > Browse, Settings > Catalogs,
or `surject catalog online on`. The setting is per machine, so turning it
on elsewhere does not turn it on here.

Installing a skill from a Git tap's own repository, or with
`surject skills add https://skills.sh/...`, is a plain git install and
does not need online catalogs.

### `catalog_host_waiting`

Online catalogs are on, but you have not allowed this catalog's host yet
("Surjection has not contacted skills.sh: it waits for your OK"): a catalog
added since you turned them on, or skills.sh after an upgrade from before
0.9. Nothing was contacted; searches answer from saved results only
(`surject catalog search` labels them "not contacted yet"). Allow it with
**Allow** in Install > Browse or Settings > Catalogs, or with
`surject catalog online on`.

### `catalog_unreachable`, "Timed out" or "Offline"

The catalog did not answer, or answered with an error: no network, a time
limit (10 seconds to connect, 20 seconds in all), an HTTP error or rate
limit, an answer larger than 8 MiB, or something that isn't the expected
JSON. Each catalog is searched on its own, so the others still answer.

- **Behind a proxy:** Surjection reads `HTTPS_PROXY` (then `ALL_PROXY`) and
  `NO_PROXY` from the environment of the app or the shell. A SOCKS proxy
  (`socks5://...`) is not supported and an address it can't parse is
  refused: the request fails with a message naming the variable instead of
  connecting directly. Point the variable at an HTTP proxy
  (`http://host:port`), or add the catalog's host to `NO_PROXY` if it
  should be reached directly. The desktop app reads the environment it was
  started with; restart it after you change these variables.
- **A self-hosted registry:** its address must be https (http only for
  `localhost`), and redirects must stay on https.
- **A Git tap:** taps are fetched with your system git, so git's own proxy
  and credential settings apply; see the git error in the message.

**Try again** (app) or `surject catalog refresh [ID]` fetches again.

### Git isn't installed, so Git catalogs can't be searched

Git taps (such as `anthropics/skills`) are fetched with your system git.
Without it, Install > Browse shows "Git isn't installed, so Git catalogs
can't be searched. Install Git to use them." for each tap; registries
still answer. Skills from Git, MCP servers from Git and Git remotes need
git too, and say "Git isn't installed or isn't on PATH; install Git to use
...".

Install Git (<https://git-scm.com/downloads>; on Windows, `winget install
Git.Git`), make sure `git --version` works in a new terminal, then restart
Surjection so it sees the new `PATH` and choose **Try again**. Surjection looks
for git only on `PATH`, never in a project folder.

### Results say "Stale" or "saved 1 day ago"

Results are kept for 24 hours. When a catalog can't be refreshed, Surjection
shows the saved ones with their age and the reason ("Stale: 4 results
saved 1 day ago. Couldn't refresh: ..."), and "Offline" while this
computer has no network. Nothing is wrong with your setup; refresh once
the catalog answers again. Details of an entry can be stale the same way.

### A registry search says "type at least 3 characters"

MCP registries answer only queries of 3 characters or more. Git taps list
all their entries for an empty query.

### "looks like a short commit: pin the full 40-character commit"

A `--ref` (for `skills add`, a catalog's tap, or a server from Git) that
looks like an abbreviated commit is refused, because a short id can match
a different commit later. Use the full commit, for example
`git rev-parse a1b2c3d` in a clone of the repository, or a branch or tag
name.

### "a tap URL must not hold a user name, password or token"

The catalog list is part of your store, which syncs to your remotes, so a
credential in a tap address would be copied there. Add the tap without
it (`https://github.com/acme/private-skills`) and let git supply the
credential: a credential helper (`git credential-manager`, `gh auth
setup-git`) or an SSH URL (`git@github.com:acme/private-skills`).

### A plugin says "Can't be installed"

Plugins from npm, archive or command sources aren't supported; only
plugins in a tap's folder or a Git repository (`github`, `url`,
`git-subdir`) can be installed. A deleted registry entry can't be
installed either. Ask the publisher for a Git source, or install its MCP
server or skill from its repository with **From Git or folder**.

## SkillSpector

### Not scanned: "SkillSpector was not found" / "isn't available on this computer"

Neither uv nor a `skillspector` was found on `PATH` (on Windows only
`.exe` files count), and Surjection has no uv of its own. Choose **Set up
SkillSpector** in Settings > Security or run `surject scanner setup`
(it downloads a private uv into Surjection's data folder). Or install
[uv](https://docs.astral.sh/uv/getting-started/installation/) and run
`surject scanner prepare` (or **Prepare** in Settings > Security), or
`pipx install skillspector==2.13.7 --python 3.13`. The app and the CLI
see the `PATH` they were started with: restart the app (or open a new
terminal) after installing.

### Not scanned: "SkillSpector is not downloaded yet" / "isn't prepared yet"

uv is on `PATH`, but the pinned SkillSpector is not in uv's cache yet.
Scans run uv with `--offline` and never download, so run Prepare once. If
you cleared uv's cache (`uv cache clean`), prepare again.

### Prepare fails

The error shows uv's last line. Common causes: no network or a proxy
(Surjection passes `HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY` and
`SSL_CERT_FILE` / `REQUESTS_CA_BUNDLE` through to uv), or a Python that
can't be used. SkillSpector needs Python 3.12 or 3.13; 3.14 and later
fail while installing yara-python. The uvx form asks uv for 3.13 and
downloads it when uv has none.

### Set up fails

- **Download failed** (`scanner_download_failed`): "uv or SkillSpector
  could not be downloaded. Nothing was turned on; check the connection
  (and any proxy) and try Set up again." The CLI names the host ("the
  file could not be downloaded from `<host>`: ..."). The uv download goes
  only to `github.com` and GitHub's release asset hosts
  (`objects.githubusercontent.com`, `release-assets.githubusercontent.com`)
  over https; a firewall that blocks them stops Set up. When the uv
  download worked, the failure is in Prepare (see above), and the app
  shows uv's "Last message: ...".
- **Verification failed** (`scanner_verification_failed`): "The
  downloaded uv didn't match the build pinned in Surjection, so it was
  deleted. Nothing was installed." The file was altered in transit (often
  a TLS-inspecting proxy serving something else) or truncated. Try again
  from another network; never replace the file by hand.
- **Canceled:** partial files are removed; Set up again starts over.
- **Not offered:** Set up needs a pinned uv build for this platform
  (Windows x64, Linux x64 and Arm64, macOS). Elsewhere, set it up
  yourself as the Settings page and `surject scanner status` describe.

### Set up behind a proxy

Surjection's uv download uses `HTTPS_PROXY` (then `ALL_PROXY`, lowercase
forms too) from the environment it was started with. A SOCKS proxy, or
one Surjection can't use, is an error, never a silent direct connection:
use an HTTP(S) proxy, or download nothing and install uv yourself. uv
then gets the same proxy and CA variables for Prepare (see above).

### Removing the private uv

**Remove** on the **uv installed by Surjection** row in Settings > Security,
or `surject scanner remove`, deletes `<SURJECTION_HOME>/tools/uv/` with its
cache, SkillSpector's environment and Python. SkillSpector stops working
until you set it up again; the on/off switch stays as it was, so while it
is on, reviews read "Not scanned". In the app, Remove is refused while a
Prepare or Set up runs: cancel it first.

### Surjection's uv reads as not installed

Before each use Surjection re-hashes its private `uv` and `uvx` against the
SHA-256 values built in. If either was changed on disk (by another
program, an antivirus quarantine, or by hand), it is treated as not
installed and never run. Choose **Set up SkillSpector** again (it
downloads a fresh copy), or **Remove** it.

### "SkillSpector X is not tested with this Surjection"

The `skillspector` on `PATH` is not 2.13.7. It still runs, and its output
is read defensively: anything Surjection cannot read is "not understood",
never clean. To match, `pipx install --force skillspector==2.13.7 --python
3.13`, or use uv (`surject scanner prepare`), which pins 2.13.7.

### A SkillSpector scan takes minutes

That is normal for a skill with scripts and a dependency manifest: an
ordinary one took about 4 minutes on its first scan and about 2 after that.
Most of it is SkillSpector starting up (loading its Python libraries) and
its pattern analyzers; the OSV.dev lookups take about a second. The
review shows the time so far and the limit, and installing waits for the
scan or for **Cancel scan**. On the command line, `scanner run` and
installs say so before they start.

### Not scanned (timed out)

A scan ran longer than its limit (600 s, 10 minutes, by default; 120 s
before 1.0.1) and was stopped. The first scan after Prepare is the slowest
(Python compiles its files once). Raise `timeout_secs` under
`[skillspector]` in `state/local-settings.toml` in Surjection's data folder
(up to 3540, 59 minutes; Settings > Security shows the current limit).

### A finding "OSV.dev unreachable"

The skill has a dependency manifest and SkillSpector could not reach
`api.osv.dev` (offline, firewall or proxy), so it fell back to a small
built-in list. The result may miss known-vulnerable dependencies.

### Snyk Agent Scan (0.7.0 only)

Surjection 0.7.0 shipped an optional Snyk Agent Scan; it is disabled from
0.7.1 because Snyk's free tier refuses new accounts. If you installed it,
run `surject scanner remove`.

## The Surjection skill for agents

### `surject agent status` says `outdated`

You updated Surjection, and the store still holds the previous version of the
skill. Read commands never write, so it is replaced only at the next app
start, the next command that changes the store, or when you run
`surject agent install` (the command `agent status` shows). Each of these
makes one commit and says so.

### "The Surjection skill in your store is customized, so it wasn't updated"

The store copy no longer matches the copy Surjection put there: someone
edited it. Surjection never overwrites an edited copy on its own; it tells you once
per Surjection version, and `surject agent status` shows `customized`. Junk
files such as `.DS_Store` and line-ending changes don't count as edits. To
go back to Surjection's version and keep the clients it is turned on for, run
`surject agent install --reset` or click **Restore Surjection's version** in
Settings > Agent integration; your edited version stays in History.

### `agent install` says the id `surjection` is taken

Your store already has a skill of your own with the id `surjection`, and
Surjection never changes it. Remove it (`surject skills rm surjection`) or add it
again under another id (`surject skills add <its folder> --id <other>`),
then run `surject agent install` again.

## Data directory

### My Loadout data did not move over

The move from `%LOCALAPPDATA%\Loadout` (or `~/.local/share/loadout`,
`~/Library/Application Support/Loadout`) waits when Loadout 1.0.x is still
running and holds the folder, and says so; it tries again at the next
start. Close Loadout (on Windows, also check the tray and Task Manager for
`agent-loadout-app.exe`), then start Surjection again or run
`surject migrate loadout`. `surject migrate loadout --dry-run` shows what is
left to do. A folder you chose with `LOADOUT_HOME` is never moved: Surjection
uses it where it is. The move is also skipped when the new folder already
exists; `surject doctor --paths` shows which folder is in use. On Windows,
`move-from-loadout.ps1` checks all of this and finishes the move; see
[Move from Loadout to Surjection](how-to/move-from-loadout.md) and
[Coming from Loadout](user-guide.md#coming-from-loadout).

### `sync_root_detected`

The data directory is inside a file-sync folder (OneDrive, Dropbox, Google
Drive, Syncthing, Resilio Sync). Sync tools corrupt live git repositories.
Move it (set `SURJECTION_HOME`) and use a remote to share the store; a folder
remote inside a synced folder is fine.
