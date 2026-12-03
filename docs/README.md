# Surjection documentation

<!-- github-only -->
These pages are also published as a website, with search and light and dark
themes: [surject.dev/docs](https://surject.dev/docs/).
<!-- /github-only -->

## Formerly Loadout

Surjection is the new name of Loadout (1.0.x). The command is now
`surject`; the old `loadout` command keeps working and forwards to it. Your
data, app preferences, client entries and agent skill move over on their
own the first time 1.1.0 starts, and projects with a `.loadout/` folder keep
working as they are. On Windows, one script does the whole move: see
[Move from Loadout to Surjection](how-to/move-from-loadout.md). What
changed, in detail: [Coming from Loadout](user-guide.md#coming-from-loadout).

## Using Surjection

| Page | What it covers |
|---|---|
| [Getting started](getting-started.md) | Install, first run, bringing in what you have (Import page, CLI), first apply, installing a skill or MCP server from Git or a folder (the trust question, the scan), browsing a catalog, adding the Surjection skill for agents, undo |
| [How-to guides](how-to/README.md) | Short guides for common tasks: install and bring in your existing setup, add an MCP server from a README (with a token) or a remote one that signs in with OAuth, install a skill from a catalog, keep tokens out of config files, undo a change |
| [Concepts](concepts.md) | Store, scopes, clients and adapters, apply and drift, read-only files, ownership (managed and not managed entries, import, adopt), secrets, projects and trust, skills, sources, trust and the built-in scan, MCP servers from a source (checkouts, folders bound to a machine), catalogs (sources, cache, trust keys), the read-only Surjection skill for agents, remotes |
| [User guide](user-guide.md) | Every task in the app and on the command line, including importing, skill adopt, Discover projects, the not-managed notice, servers from a Git repository or folder, the built-in scan, source trust, catalogs and the Surjection skill for agents |
| [CLI reference](cli.md) | Every `surject` command and option (generated from `--help`) |
| [Supported clients](adapters.md) | All 38 client adapters: files, formats, capabilities, verification |
| [Troubleshooting](troubleshooting.md) | Known problems and fixes, including trust, scan, checkout, catalog, missing Git and agent skill errors |
| [FAQ](faq.md) | Short answers to common questions |
| [Security model](security.md) | What Surjection guarantees about secrets, client files, sources, the scan, catalogs (network use) and the agent skill |

## Working on Surjection

| Page | What it covers |
|---|---|
| [Architecture](architecture.md) | Crates, core modules, Tauri commands and IPC, frontend structure, data flow |
| [CONTRIBUTING](../CONTRIBUTING.md) | Setup, gates, test rules, commits, releases |
| [SPEC.md](../SPEC.md) | The design contract |
| [CHANGELOG](../CHANGELOG.md) | Changes per release |
| [History](history.md) | How Surjection (then called Loadout) was built, milestone by milestone |
| [schema/](schema) | JSON Schemas for the store files (generated) |
| [verify/](verify/README.md) | Real-client verification records |
| [milestones/](milestones) | Milestone completion notes (historical) |
| [internal/](internal/README.md) | Pre-build notes such as the survey of comparable tools (historical) |

You can also ask questions about the code on
[DeepWiki](https://deepwiki.com/DailenG/surjection).
