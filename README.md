# Surjection

[![CI](https://github.com/DailenG/surjection/actions/workflows/ci.yml/badge.svg)](https://github.com/DailenG/surjection/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/DailenG/surjection)](https://github.com/DailenG/surjection/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
[![Ask DeepWiki](https://img.shields.io/badge/Ask-DeepWiki-1f6feb)](https://deepwiki.com/DailenG/surjection)
[![Website](https://img.shields.io/badge/website-surject.dev-8b5cf6)](https://surject.dev/)
[![Docs](https://img.shields.io/badge/docs-surject.dev-8b5cf6)](https://surject.dev/docs/)

**Write it once. It lands in every agent.**

Surjection (`surjection`) manages MCP servers, skills and secret references
for AI coding clients from one versioned, offline store: omp (the
recommended client), Claude Code, Codex, Pi, Claude Desktop, VS Code with
GitHub Copilot, Grok Build (formerly Cursor) and 31 more.

- **One store, every client.** Define a server once, turn it on per client,
  and Surjection writes each client's native config file.
- **Never touches what it did not write.** Your existing entries, comments
  and formatting stay as they are; every file is backed up before a write.
- **Every change is a commit.** See what changed, undo an apply, restore
  any earlier version.
- **No secret values in the store.** Servers refer to secrets by alias; the
  values come from environment variables, the OS keyring or 1Password.
- **Bring your setup in.** The Import page (or `surject import`,
  `surject skills adopt`, `surject project discover`) takes over the MCP
  servers, skill folders and project folders your clients already have,
  moving literal secrets to the keyring, 1Password or an environment
  variable on the way.
- **Install from anywhere, safely.** Skills and MCP servers come from any
  Git repository or folder (`surject server add --from`, **Install > MCP >
  From Git or folder**). Surjection asks before it trusts a new source,
  scans everything it fetched offline with its own rules before anything
  is saved, and pins commands to the commit or version it checked.
- **Catalogs, when you want them.** Search the Official MCP Registry,
  Anthropic's skills and any registry or Git tap you add from **Install >
  Browse** or `surject catalog search`. Online catalogs stay off until you
  turn them on, nothing is contacted in the background, and every install
  goes through the same review, trust question and scan.
- **A read-only skill for your agents.** `surject agent install` (or
  Settings > Agent integration) teaches omp, Claude Code and your other
  clients how to read your Surjection setup. For any change, the agent hands
  you the command to run; it never makes the change itself.
- **Per-project servers**, applied only after you trust the project's
  manifest; **skills** linked into each client's skill folder; optional
  **remotes** to back up and sync between machines.
- **Read-only aware.** Files and folders your account cannot write are
  marked with the reason and left alone; the rest still applies.

A desktop app (Windows, Linux) and a command-line tool, `surject`, work on
the same data.

| MCP servers | Browse catalogs | Install from Git |
|---|---|---|
| ![MCP page](site/img/screens/mcp.png) | ![Install, Browse: catalog results with publisher, pinning and saved-result labels](site/img/screens/browse.png) | ![Trust dialog over a skill install review with scan findings](site/img/screens/trust-dialog.png) |

Screenshots use demo data.

## Formerly Loadout

Surjection was called Loadout up to version 1.0.x (repository
`DailenG/agent-loadout`, command `loadout`). If you used Loadout:

- Your setup moves over on its own the first time Surjection 1.1.0 starts
  (or right after the Windows installer runs): the data folder, app
  preferences, the launch entries Surjection wrote into your user and
  private client files, and the agent skill. Shared project files keep
  starting `loadout`, so teammates still on Loadout are not affected.
  `surject migrate loadout --dry-run` shows what it would do.
- The `loadout` command keeps working; it forwards to `surject`.
- Projects with a `.loadout/` folder keep working as they are; new projects
  get `.surjection/`. `LOADOUT_HOME`, `LOADOUT_LOG` and keyring references
  `keyring://loadout/...` are still honored.
- Packages are now winget `DailenG.Surjection`, Chocolatey `surjection`,
  and AUR, `.deb` and `.rpm` `surjection`.

On Windows, `move-from-loadout.ps1` does the whole move. Download the
signed copy from https://surject.dev/move-from-loadout.ps1 (source:
[`scripts/move-from-loadout.ps1`](scripts/move-from-loadout.ps1)); it
installs Surjection when needed, checking the download's hash and
signature, runs the migration and prints the result. `-DryRun` shows what
it would do first. Walk-through:
[Move from Loadout to Surjection](docs/how-to/move-from-loadout.md); every
detail: [user guide, Coming from Loadout](docs/user-guide.md#coming-from-loadout).

## Install

Downloads are on the [latest release](https://github.com/DailenG/surjection/releases/latest);
`SHA256SUMS` lists every asset's hash.

- **Windows:** `Surjection_<version>_x64-setup.exe` (per-user, signed; puts
  `surject` on your PATH and updates itself), or Chocolatey
  (`choco install surjection`, per-user like the installer). winget
  (`winget install DailenG.Surjection`) once the package is accepted.
- **Linux:** the AppImage (updates itself), or the `.deb` / `.rpm`.
- **Arch Linux:** the AUR packages `surjection` (source) and
  `surjection-bin` are not published yet (AUR account registration is
  closed for now); until then build them from this repository:

  ```sh
  git clone https://github.com/DailenG/surjection
  cd surjection/packaging/aur/surjection-bin   # or surjection
  makepkg -si
  ```

- **macOS, or the CLI only:**
  `cargo install --git https://github.com/DailenG/surjection surjection`
  (`cargo install surjection` once the crate is on crates.io; the
  binary is `surject`).
- **macOS app:** in development, and we need testers. If you have a Mac
  and would like to help, [say so in an issue](https://github.com/DailenG/surjection/issues/new?title=macOS%20tester).

Per-OS details, checksums and uninstalling: [user guide, Install](docs/user-guide.md#install).

## Quick start

**Desktop app:** start Surjection, open **Tools** to see the detected clients,
then **Import** to bring in the MCP servers, skills and projects your
clients already have. To add a server, open **MCP**, **Add server**, and
paste its URL, a config snippet from any client or its command:
Surjection detects which it is and fills in the rest, with your installed
clients already turned on. The **Add server** menu also leads to **From
Git or folder** for a repository and **Browse catalogs**. Each
change is applied at once; the notification's **View** shows the result,
and **History** undoes it. The **Scope** switcher at the top of the sidebar picks User
or one of your projects.

**Command line:**

```sh
surject import --scan        # servers your clients already have
surject import               # bring them under Surjection
surject server add https://mcp.linear.app/mcp   # a remote server: id from the address, enabled for your detected clients
surject server add github --client omp --client claude-code \
  --env 'GITHUB_PERSONAL_ACCESS_TOKEN=${secret:GITHUB_PAT}' \
  -- npx -y @modelcontextprotocol/server-github
surject server add --from https://github.com/acme/weather --dry-run   # propose servers, scan, save nothing
surject skills add https://github.com/acme/skills   # asks whether you trust the source, then scans
surject catalog online on && surject catalog search weather   # catalogs stay off until you turn them on
surject agent install        # the read-only Surjection skill for your coding agents
surject secrets set GITHUB_PAT --ref 'op://Developer/GitHub PAT/credential'
surject status               # what is in sync, pending or drifted
surject rollback last        # undo the last apply
```

The first install from a Git source asks whether you trust it (this time
only, always, or cancel; `surject source ls` lists your decisions), and a
dangerous finding of the built-in scan blocks the install (exit code 8)
until you review it and pass `--allow-dangerous`.

The full walk-through is [Getting started](docs/getting-started.md).

## Supported clients

38 clients in four tiers: Tier A (omp, Claude Code, Codex, Claude
Desktop) and Tier B (Pi, GitHub Copilot, Grok Build) are the daily clients
checked against the real apps; Tier C (Gemini CLI, Antigravity, OpenCode,
Grok Build TUI) is supported; Tier D (Windsurf, Devin Desktop and clients ported
from SkillDock) is best effort. Files, formats and capabilities per client:
[docs/adapters.md](docs/adapters.md).

## Documentation

The documentation is on the website, with search, how-to guides and light
and dark themes: [surject.dev/docs](https://surject.dev/docs/).
It is built from the Markdown in [docs/](docs/README.md), which reads the same
on GitHub:

- [Getting started](docs/getting-started.md) and [Concepts](docs/concepts.md)
- [How-to guides](docs/how-to/README.md)
- [User guide](docs/user-guide.md) and [CLI reference](docs/cli.md)
- [Troubleshooting](docs/troubleshooting.md) and [FAQ](docs/faq.md)
- [Security model](docs/security.md)
- [Architecture](docs/architecture.md), [CONTRIBUTING](CONTRIBUTING.md) and
  the design spec, [SPEC.md](SPEC.md)
- [All documentation](docs/README.md)

Questions about the code: [Ask DeepWiki](https://deepwiki.com/DailenG/surjection).

## Status and roadmap

Surjection is feature complete on Windows and Linux (since 1.0, released as
Loadout). What changed in each release is in the [changelog](CHANGELOG.md);
how it was built is in [docs/history.md](docs/history.md). Planned work and
known issues are tracked in
[GitHub issues](https://github.com/DailenG/surjection/issues).
Security problems: see [SECURITY.md](SECURITY.md).

## Build from source

Requires stable Rust (see `rust-toolchain.toml`) and, for the desktop app,
Node.js and npm:

```sh
cargo build --workspace
cargo run -p surjection -- --version
npm install
npx tauri dev
```

Development setup, the checks every change must pass, and the release
process are in [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT, see [LICENSE](LICENSE). Portions are derived from SkillDock; see
[NOTICE](NOTICE) and [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
