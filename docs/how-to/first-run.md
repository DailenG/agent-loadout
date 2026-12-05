# Install and bring in your existing setup

For anyone starting with Surjection who already has MCP servers or skills in
one or more AI coding clients (Claude Code, Codex, omp, Grok Build and
others). At the end, Surjection is installed and manages the servers and
skills your clients already had, with any tokens moved out of the client
files.

## Before you start

- A supported OS: Windows, Linux, or macOS for the command line only (see
  [user guide, Install](../user-guide.md#install)).
- Your clients can stay open. Surjection only reads their files until you
  confirm the import.
- If you use Surjection on another machine already and back it up to a
  remote, have that remote's address ready: you can restore from it
  instead.

## Steps

1. **Install Surjection.** Download the installer for your OS from the
   [latest release](https://github.com/DailenG/surjection/releases/latest)
   and run it. On Windows, `Surjection_X.Y.Z_x64-setup.exe` installs per user
   without administrator rights and puts `surject` on your user `PATH`.
   The full table of packages is in [getting started](../getting-started.md#1-install).
2. **Start Surjection** from the Start menu (on Linux, `surjection`).
   On a new data folder the app opens with a welcome in three steps. Step 1
   says what Surjection found, for example "Surjection found 6 MCP servers in 4
   clients and 3 skills on this machine". Finding them only reads your
   clients' files.

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/first-run-welcome.dark.webp"><img src="../media/first-run-welcome.light.webp" alt="Step 1 of 3 of the welcome: Surjection found 6 MCP servers in 4 clients and 3 skills on this machine, with Migrate from SkillDock, Restore from remote, Skip and Next buttons." width="908" height="382"></picture>

   Choose **Next**. (Already use Surjection elsewhere? **Restore from
   remote...** ends the welcome and sets this machine up from your backup.
   Coming from SkillDock? **Migrate from SkillDock...**.)
3. **Choose what to import.** Step 2 lists one row per server with the
   clients that have it, and the skill folders, all selected. Decide three
   things here:
   - **A server defined differently in two clients** (marked "2 different
     definitions") waits for you: **Use the definition from ...** one
     client, **Import both under their own IDs**, or **Skip for now**.
   - **A value that looks like a secret** (a token in `env` or a header)
     goes to the **OS keyring** by default. You can pick a 1Password
     reference or an environment variable instead, or skip that server.
     The store keeps only a `${secret:ALIAS}` reference, never the value.
   - **A skill with two different contents** in two clients: **Use one
     content**, **Keep each content** or **Skip for now**.

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/first-run-import.dark.webp"><img src="../media/first-run-import.light.webp" alt="Step 2 of 3: notion, identical in omp and Claude Code, with its token going to the OS keyring; docs, with two different definitions, waiting for a choice." width="908" height="784"></picture>

   Uncheck anything you want to leave alone, then choose **Import
   selected**.
4. **Read the result.** Step 3, **Done**, lists what was imported and
   where each secret went. In the default instant mode Surjection now manages
   those entries: entries that already matched were adopted without a
   write, the others were rewritten to use the stored server. Each adopted
   skill folder was replaced by a link to the store copy, and the original
   is in the trash.

   <picture><source media="(prefers-color-scheme: dark)" srcset="../media/first-run-done.dark.webp"><img src="../media/first-run-done.light.webp" alt="Step 3 of 3, Done: two servers imported, one kept as a definition only, the secrets moved to the OS keyring, and Remove those backups now." width="908" height="784"></picture>

   The client files were backed up before they were written, and those
   backups still hold the old secret values; **Remove those backups now**
   deletes exactly them (you can then no longer restore those files byte
   for byte). **Set up a backup remote...** is optional. Choose **Finish**.
5. **Restart your clients** so they read their updated files (Claude
   Desktop reads servers only at launch).

   Imported servers whose tokens went to the keyring now start through
   `surject` in the client files, so before uninstalling Surjection run
   **Eject** (`surject eject`) to hand them back.

![The welcome in motion: Next, the import list, Import selected and the Done step.](../media/first-run.webp)

**Skip**, or closing the welcome at any step, ends it; it is not shown
again on this machine. The same steps stay on the **Import** page (**Open
guided import...**), and the page's sections import one kind at a time
with more options.

## On the command line

```sh
surject import --scan          # list the servers your clients have; changes nothing
surject import                 # import them and take ownership
surject import --pick docs=omp # a server that differs between clients: take omp's
surject skills adopt           # list unmanaged skill folders; changes nothing
surject skills adopt --all     # adopt every skill that has one content
```

A literal secret in a client file goes to the keyring by default, as in
the app (`--extract NAME=keyring` picks the destination per server). See
[CLI reference, surject import](../cli.md#surject-import).

## Check that it worked

- The **MCP** page lists the imported servers with a pill per client; the
  line above the list counts managed and not managed entries.
- `surject status` shows each entry as in sync.
- Open the client's own MCP view (for example `/mcp` in Claude Code) and
  check that the servers are still there and connect.

## Undo

The import is one apply: **History**, select it, **Undo this apply**, or
`surject rollback last`. That puts the store and the client files back to
before the import. See [Undo a change or restore a client file](undo.md).

## More detail

- [User guide, First run](../user-guide.md#first-run) and
  [Importing in the app](../user-guide.md#importing-in-the-app)
- [Concepts, ownership](../concepts.md#ownership-managed-and-foreign-entries)
- [Where your MCP secrets live](secrets.md)
