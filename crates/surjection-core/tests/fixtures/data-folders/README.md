# Frozen data folders (M56)

Each `v<version>/` folder is what a released CLI left behind after a short session (`loadout` up to 1.0.x, when
the product was called Loadout; `surject` from 1.1.0). Tests open copies of them with the current build
(`crates/surjection-core/tests/versions.rs`) to prove that data written by older
releases still opens, plans and migrates, and that data written by a newer release is refused untouched.

| Folder | Written by | Holds |
|---|---|---|
| `home/` | `SURJECTION_HOME` (`LOADOUT_HOME` up to 1.0.x) | the store (git repository), `state/`, `backups/`, `cache/` |
| `profile/` | `USERPROFILE` | `.claude.json`, `.cursor/mcp.json`, `.claude/skills/demo` as the apply left them |
| `project/` | a project folder | `.loadout/project.local.toml` (`.surjection/` from 1.1.0) |
| `remote/` | a folder remote | `<store-id>/<machine-id>/store.git` and `machine.json` after `remote push` |

The session (`generate.ps1`): three servers (stdio, http, one with a `${secret:...}` reference), a secret alias
(`env:` reference), a skill imported from Claude Code and enabled as a copy, a private project (created and
trusted), a folder remote, an apply and a push.

## Scrubbing

- The script maps a temp folder to a free drive letter with `subst` and runs everything below it, so every
  absolute path the CLI writes, including the ones inside git objects, is `<drive>:\...` and names nothing of the
  generating machine. The machine label is `fixture-host`.
- In text files, `<drive>:\` and `<drive>:/` are replaced by `@ROOT@\` and `@ROOT@/`. The tests copy the fixture
  to a temp folder and put that folder back in (doubling backslashes where the placeholder is followed by an
  escaped backslash, as in JSON). Git objects are compressed and keep `<drive>:\`, so the store's working tree
  differs from HEAD in the files that hold a path (`machines/<machine-id>.toml`): the CLI reads the working tree.
- The store's `.git` is stored as `dot-git` (a nested `.git` would make the outer repository treat it as a
  submodule); the tests rename it back. The store lock in `state/` is dropped. Empty folders are not kept by git.
- `.gitattributes` (`* -text`) keeps every byte as written on every checkout.
- `state/ledger.key` is a throwaway key made for the fixture.

## Regenerating

Windows, PowerShell 7, from the repository root. Build the old CLI from its release tag in an ovnfs checkout
(the checkout is the old tree; nothing in this repository changes):

```powershell
$old = ovnfs new --name m56-old --rev v1.1.0
cargo build --manifest-path "$old\Cargo.toml" -p surjection --bin surject
pwsh -NoProfile -File crates/surjection-core/tests/fixtures/data-folders/generate.ps1 `
    -Cli "$old\target\debug\surject.exe" -Version 1.1.0
ovnfs rm m56-old
```

If the checkout serves broken files (a build error about NUL bytes), export the tag instead:
`git archive v1.0.1 | tar -x -C <temp folder>` and build there (tags up to v1.0.1 build `-p agent-loadout --bin
loadout` and take the old script's `-Loadout` parameter).

Only add fixtures for new releases; never regenerate an existing one with a newer CLI (that would defeat the
point). Once a fixture is committed it is frozen: a test that fails on it is a compatibility bug in the current
build, or needs a migration (see CONTRIBUTING.md, "Schema migrations").
