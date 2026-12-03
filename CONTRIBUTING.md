# Contributing to Surjection

Thanks for helping. This page covers setting up a development environment,
the checks every change must pass, the test rules, and how releases work.
How the code is organized is in [docs/architecture.md](docs/architecture.md);
the design contract is [SPEC.md](SPEC.md).

## Where things are decided

- **[SPEC.md](SPEC.md)** is the design contract. Code comments cite it by
  section (`SPEC 8.3`). A change in behavior updates SPEC.md in the same
  commit.
- **[docs/milestones/](docs/milestones)** are notes written when each
  milestone landed. They are history; do not update them for later
  changes.
- **User-facing docs** ([docs/](docs/README.md)) describe current
  behavior and are updated with the change.
- **Issues** on GitHub track bugs and planned work.

## Development setup

All platforms need:

- Rust stable with `rustfmt` and `clippy` (`rust-toolchain.toml` selects
  it; `rustup` installs it on first use);
- Node.js 24 and npm, for the desktop app and its tests;
- git.

### Windows

- Visual Studio Build Tools with the "Desktop development with C++"
  workload (MSVC and the Windows SDK).
- WebView2 (included in Windows 11).

### Linux

The desktop app needs WebKitGTK 4.1 and its build libraries. On Ubuntu
and Debian:

```sh
sudo apt-get install -y build-essential libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev
```

On Arch: `sudo pacman -S --needed base-devel webkit2gtk-4.1 rustup nodejs npm`.

The root Cargo workspace (core, CLI, testkit) needs none of these.

### macOS

Xcode command line tools (`xcode-select --install`). No macOS bundle is
published, but the workspace builds and tests there.

### First build

```sh
cargo build --workspace
cargo run -p surjection -- --version
npm install
npx tauri dev            # the desktop app
npm run dev:mock         # the frontend in a browser against the mock backend
```

When running the CLI by hand during development, pass a throwaway data
directory so your real store is not touched:
`cargo run -p surjection -- --home /tmp/surjection-dev status`.
Note that `apply` writes real client files under your profile; test against
a temp `HOME` (as the test suite does) rather than your own configs.

## Gates

Every change must pass these before it is merged (CI runs them on Windows,
Ubuntu, macOS and an Arch container):

```sh
# Root workspace: core, CLI, testkit
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# Desktop app crate (its own workspace)
cargo fmt --manifest-path src-tauri/Cargo.toml --all --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked

# Frontend
npm test
npx tsc --noEmit
```

CI also runs `cargo deny` (licenses: no GPL, AGPL or SSPL dependencies),
`scripts/check-no-baked-ids.sh`, `npx tauri build --debug`, and the AUR
package validation.

### Generated files

Regenerate these in the same commit as the change that affects them; never
edit them by hand:

| After changing | Run |
|---|---|
| A Tauri command or IPC type | `npm run bindings` (updates `src/ipc/bindings.ts`) |
| The adapter table | `SURJECTION_UPDATE_DOCS=1 cargo test -p surjection-core --test docs_adapters` (updates the table in `docs/adapters.md`) |
| A store schema type | `SURJECTION_BLESS=1 cargo test -p surjection-core --test model` (updates `docs/schema/`) |
| A CLI command, option or help text | `node scripts/gen-cli-docs.mjs` (updates `docs/cli.md`; CI checks it) |

In PowerShell, set the variable first: `$env:SURJECTION_UPDATE_DOCS = "1"`.

### The docs website

The pages in [docs/](docs/README.md) are also published as a website at
[surject.dev/docs](https://surject.dev/docs/),
built with [mdBook](https://rust-lang.github.io/mdBook/). The navigation is
[docs/SUMMARY.md](docs/SUMMARY.md): a page that is not listed there stays on
GitHub only. The configuration and the theme are in `site/book/`.
`site/tools/mdbook.mjs` downloads the pinned mdBook release, checks its
SHA-256 and caches it outside the repository (`%LOCALAPPDATA%\surjection-build`
on Windows, `~/.cache/surjection-build` elsewhere), so no Rust install is
needed for the docs.

- Preview while you write: `node site/tools/mdbook.mjs serve site/book --open`.
  The page reloads on every save; the website's fonts are missing in this
  preview only.
- Build the website as it is deployed, docs included:
  `node site/tools/build.mjs --out <temp folder>`, then open
  `<temp folder>/docs/index.html`. The build fails on an mdBook warning, a
  link or image to a missing file, or an anchor that no heading has; CI runs
  it on every pull request.
- Preview the site as Cloudflare serves it, with its headers (CSP) and
  redirects: `node site/tools/build.mjs --out _site`, then
  `npx wrangler dev --config site/wrangler.jsonc` and open the address it
  prints. `_site/` is ignored by git.

The site and the docs are served by Cloudflare Workers static assets at
[surject.dev](https://surject.dev/) (no Worker script). The configuration is
`site/wrangler.jsonc`; response headers (CSP, HSTS, caching) are in
`site/_headers` and redirects in `site/_redirects`, both copied into the
build. The build fills the SHA-256 hashes of mdBook's inline scripts into the
docs CSP, so a docs page needs no `'unsafe-inline'`; the product site has no
inline script. `.github/workflows/website.yml` deploys on every push to
`main` that touches `site/` or `docs/` (or by hand) with
`wrangler deploy`, using the `CLOUDFLARE_API_TOKEN` and
`CLOUDFLARE_ACCOUNT_ID` secrets of the `website` environment; on a pull
request it only builds and runs `wrangler deploy --dry-run`.

Write the Markdown for GitHub; the build adapts it to the website. Links to
files outside `docs/` and into `internal/`, `milestones/`, `perf/`,
`verify/` and `schema/` point to GitHub. A clip written as
`![alt](../media/<id>.webp)` (an animated WebP, which GitHub plays) becomes a
video of `<id>.mp4` on the website, with `<id>.poster.webp` as its poster;
the animated WebP is not deployed. Screenshots in a `<picture>` get lazy
loading and their width and height. Text between `<!-- github-only -->` and
`<!-- /github-only -->` is left out of the website. A new color in
`site/book/theme/surjection.css` needs a pair in `site/tools/contrast.mjs`.

### Moving SkillSpector to a new version

The optional external scanner (#30) is NVIDIA SkillSpector, tested with
one version (`VERSION` in
`crates/surjection-core/src/scan/external/skillspector/mod.rs`); the
uvx form pins it and a `skillspector` on `PATH` of another version gets a
"not tested" note. To move to a new release:

1. Read the release notes and the JSON report (`Finding.to_dict`, the
   report node, `analysis_completeness`), the exit codes and the CLI flags.
   Surjection parses that output (`scan/external/skillspector/adapter.rs`);
   output it can't read is "not understood", never clean.
2. Check that the scan command (`SCAN_ARGS`) is still static only and that
   nothing new reaches the network or an AI provider in `--no-llm` mode;
   update `DISCLOSURE` (and `docs/security.md`, which quotes it) if it
   does. Check the supported Python versions (`PYTHON`).
3. Set `VERSION`, update `fixtures/skillspector/output/` when the schema
   changed, and run `cargo test -p surjection-core --lib
   scan::external` and `--test skillspector_scan`.
4. Update the version in `docs/user-guide.md`, `docs/security.md`,
   `docs/troubleshooting.md`, the frontend strings (`src/i18n/en.ts`) and
   `SPEC.md`, regenerate `docs/cli.md`, and add a CHANGELOG entry.

### Bumping the uv pin

**Set up SkillSpector** downloads one pinned uv release when no uv is on
`PATH` (M52). The pin is compiled into Surjection in
`crates/surjection-core/src/scan/external/skillspector/uv_pin.rs`:
`VERSION` and `PINNED`, one entry per platform (Windows x64 `.zip`, Linux
x64/arm64 and macOS arm64/x64 `.tar.gz`) with the archive's SHA-256 and
size and the path, SHA-256 and size of `uv` and `uvx` inside it. Never
write these values by hand:

1. Run `pwsh scripts/pin-uv.ps1 -Version <v>` (for example `-Version
   0.13.10`). It needs an authenticated `gh` and the system `tar`. For
   each platform it downloads the release asset from `astral-sh/uv`
   into a temporary folder (deleted afterwards), checks its SHA-256
   against both the release's `<archive>.sha256` file and the digest
   GitHub's API reports, extracts it and hashes `uv` and `uvx`. It stops
   on any mismatch.
2. It prints a comment line with the release date, `pub const VERSION`
   and the `pub const PINNED: &[PinnedUv] = &[...]` table. Paste them
   over the same items in `uv_pin.rs` (update the doc comment's
   "published" date to match).
3. Read uv's changelog for changes to the environment variables Surjection
   sets (`PrivateUv::env` in `skillspector/uv.rs`) and to where uv
   writes, then run `cargo test -p surjection-core --lib
   scan::external`.
4. Update the uv version and size in `DISCLOSURE` (`skillspector/mod.rs`),
   `docs/user-guide.md`, `docs/security.md` and `SPEC.md`, regenerate
   `docs/cli.md`, and add a CHANGELOG entry.

### Schema migrations

Every versioned file of the data folder is listed in
`crates/surjection-core/src/versions/mod.rs` (`Registry::builtin`, SPEC
5.0): one `store` kind for all store files, one kind per state file. A
build refuses files newer than it reads and migrates older ones before any
command runs. Change a file format compatibly when you can (a new optional
key needs no new version: unknown keys are kept). When you cannot:

1. Raise the version constant the file's reader and writer use
   (`model::SCHEMA_VERSION` for the store and the state files that share
   it, else the module's own, such as `LEDGER_SCHEMA`), and make the
   reader accept only the new version.
2. Add the step to that kind in `Registry::builtin` with `.with_step(kind,
   Step { rewrite })`. `rewrite` gets the area-relative path and the parsed
   file (`Doc::Toml` keeps comments and formatting; `Doc::Json`) at the old
   version and changes only what the new version changed; the runner sets
   `schema`. Steps run in order, one version at a time, so never edit an
   existing step.
3. `versions::tests::builtin_matches_module_constants` checks that the
   kind's version equals the constant. Add a unit test of the step, and
   check that `--test versions` still passes: every frozen fixture must
   migrate to the new version and keep its servers, skills and project.
4. Update SPEC 5 and the JSON Schemas (`SURJECTION_BLESS=1`), and add a
   CHANGELOG entry that says the data folder is upgraded on first run and
   that older versions then refuse it.

Fixtures of released data folders live in
`crates/surjection-core/tests/fixtures/data-folders/`. Add one for a
release with `generate.ps1` (its README has the steps: build the tagged CLI
in an ovnfs checkout, run the script, which scrubs machine paths). Never
regenerate an existing fixture.

## Test rules

Tests must never touch real client configs, real secrets, the real OS
keyring, a real `op` or `gh`, or the network.

- **Hermetic environment.** Use `surjection_testkit::TempHome`: it
  builds a temp root with `home/`, `appdata/`, `localappdata/` and `xdg/`
  and gives you an `Env` and a `RootedFs`. `RootedFs` panics on any path
  outside the root.
- **Core never reads the process.** Pass the `Env` and `Fs`; do not call
  `std::env`, home-folder lookups or the system clock in core.
- **CLI tests** clear the environment, pass `--home`, and set only the
  home, AppData, XDG and client override variables inside the temp root.
- **Stubs.** `op-stub` stands in for the 1Password CLI, `gh-stub` for the
  GitHub CLI, `MemKeyring` for the OS keyring; `git_env` gives system git
  an isolated configuration.
- **Fixtures** for client files live in `fixtures/` (comments, CRLF, BOM,
  foreign entries, legacy shapes). Golden tests use `insta`; property
  tests use `proptest`.
- **Frontend tests** use Vitest and Testing Library against the explicit
  mock transport (`src/test/mockTransport.ts`).
- **E2E** (`npm run test:e2e`, `tests/e2e`) drives a built app with
  `tauri-driver` against a temp profile.
- **Real-client checks** are manual and done by the maintainer
  (`scripts/verify-clients.md`, results in `docs/verify/`).

## Code conventions

- Core owns the logic; the CLI (`crates/surjection/src/cmd`) and the
  Tauri commands (`src-tauri/src/commands`) stay thin.
- Errors are `CoreError` with a stable `ErrorCode`; user-facing text lives
  only in `src/i18n/en.ts` (English, American spelling).
- Every store change goes through one transaction and makes one commit.
- No secret value in the store, in logs, or across IPC.
- Files derived from SkillDock keep their attribution header; see
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Commits

Commit subjects use a short type and optional scope, then an imperative
summary, as in the history:

```
feat(gui): MCP page at project scope and Discard pending (M24)
fix(windows): installer PATH broadcast skips hung windows
packaging(aur): real 0.1.3 checksums
ci(release): check the extracted deb tree for both binaries
docs: ...
release: 0.1.3
```

The body is a short list of what changed and why, plus the gates that
passed. Keep one logical change per commit.

## Releases

Maintainers only.

1. **Docs and website.** For every user-visible change in the release,
   update before tagging: [README.md](README.md) (features, screenshots),
   the pages under [docs/](docs/README.md) that describe it (getting
   started, concepts, user guide, troubleshooting, FAQ, security,
   architecture for new modules; regenerate `docs/cli.md` with
   `node scripts/gen-cli-docs.mjs` when help text changed), the website
   in `site/` (copy, screenshots in `site/img/screens` as WebP with a PNG
   fallback, package channel statuses in `site/data/channels.json`; run
   `node site/tools/contrast.mjs` and `node site/tools/build.mjs --out
   <temp>`, and refresh `site/previews/`), and the DeepWiki notes in
   `.devin/wiki.json`. Screenshots show demo data only: no user names or
   absolute paths. Material for a version not yet released is marked
   "from X.Y.Z" until it ships; drop the marker in this step.
2. Update the version in every place the release workflow checks: the
   workspace `Cargo.toml`, `src-tauri/Cargo.toml`, `package.json` and
   `packaging/aur/surjection/PKGBUILD` (plus the `-bin` PKGBUILD and the
   `.SRCINFO` files). Move the `Unreleased` section of
   [CHANGELOG.md](CHANGELOG.md) under the new version. Commit as
   `release: X.Y.Z`.
3. Tag `vX.Y.Z` and push the tag. `.github/workflows/release.yml` checks
   that the tag matches every version, builds the Windows NSIS installer
   (signed with Azure Trusted Signing through `scripts/sign-windows.ps1`
   when the `release` environment is configured) and the Linux AppImage,
   `.deb`, `.rpm` and tarball, smoke-tests them, and creates a **draft**
   GitHub release with `SHA256SUMS`, the rendered winget manifests and,
   when the updater key is set, `latest.json` and `.sig` files. The draft's
   notes are the version's CHANGELOG section followed by the generated
   list of pull requests.
4. Review the draft and publish it. Release tags are protected: a failed
   run means a new version, not a re-tag.
5. After publishing:
   - **Chocolatey**: `.github/workflows/chocolatey.yml` runs on the
     published release, builds the package from
     `packaging/chocolatey/surjection` (templates) and the release's
     `SHA256SUMS`, and pushes it. If it fails, run it by hand with the tag.
     It also pushes the transitional `agent-loadout` 1.1.0 package once
     (see [packaging/chocolatey/README.md](packaging/chocolatey/README.md)).
   - **winget**: submit the manifests from `winget-manifests-X.Y.Z.zip`
     (rendered by `packaging/winget/render.ps1`) to `microsoft/winget-pkgs`.
     While an earlier version's pull request is still open, replace its
     manifests with the new version's on the same branch (and update its
     title) rather than opening a second pull request.
   - **AUR**: fill the real checksums (`updpkgsums`), regenerate
     `.SRCINFO`, run `packaging/aur/verify-release.sh` on Arch, commit as
     `packaging(aur): real X.Y.Z checksums`. (Publishing the packages to
     the AUR itself waits for AUR account registration to reopen.)

### The rename release (1.1.0, Loadout to Surjection)

1.1.0 is the first release under the name Surjection and the first from the
renamed repository `DailenG/surjection`. Before tagging it:

- Rename the repository on GitHub (`DailenG/agent-loadout` to
  `DailenG/surjection`). GitHub redirects the old URLs, so 1.0.x apps still
  reach the updater feed through
  `github.com/DailenG/agent-loadout/releases/latest/download/latest.json`.
- On the `release` environment, create the variables `SURJECTION_SIGN_ACCOUNT`,
  `SURJECTION_SIGN_ENDPOINT`, `SURJECTION_SIGN_PROFILE` and
  `SURJECTION_UPDATER_PUBKEY` with the same values as the `LOADOUT_*` ones
  (same updater key: 1.0.x apps only accept updates signed by it), and
  `SURJECTION_UPDATER_ENDPOINT` only if `LOADOUT_UPDATER_ENDPOINT` was set.
  Secrets (`AZURE_*`, `CODE_SIGNING_KIT_SSH_KEY`, `TAURI_SIGNING_*`,
  `CHOCO_API_KEY`) keep their names. Delete the `LOADOUT_*` variables after
  the release.
- Asset names change: `Loadout_<v>_x64-setup.exe` is now
  `Surjection_<v>_x64-setup.exe`, and `agent-loadout_<v>_amd64.deb`,
  `agent-loadout_<v>_amd64.AppImage`, `agent-loadout-<v>-1.x86_64.rpm` and
  `agent-loadout-<v>-x86_64-linux.tar.gz` now start with `surjection`.
  Older releases keep their old asset names.
- Test the 1.0.x upgrade before publishing: the in-app updater of a 1.0.x
  install runs the new installer with `/UPDATE`; the installer removes the
  Loadout program (files, shortcuts, uninstall entry, PATH entry, never
  `%LOCALAPPDATA%\Loadout`) and runs `surject migrate loadout --quiet`.
- Packages: Chocolatey `surjection` plus the transitional `agent-loadout`
  1.1.0; winget submits `DailenG.Surjection` as a new package (ask for
  `DailenG.AgentLoadout` to be deprecated in the same pull request); the AUR
  packages are `surjection` and `surjection-bin`, which replace
  `agent-loadout` and `agent-loadout-bin`.

## License

By contributing you agree that your contributions are licensed under the
[MIT License](LICENSE).
