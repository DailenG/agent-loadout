//! Schema versions of the data folder (M56): frozen data folders written by
//! older releases (`tests/fixtures/data-folders`) open with this build, a
//! test migration upgrades them, and data a newer release wrote is refused
//! untouched, locally and on pull.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use support::{CLIENT, copy_dir, host_os};
use surjection_core::adapters::detect::NoRegistry;
use surjection_core::apply::{self, ApplyEnv, EntryState, PlanOptions};
use surjection_core::paths::{SurjectionHome, surjection_home};
use surjection_core::remote::config::RemotesFile;
use surjection_core::remote::folder;
use surjection_core::remote::manifest::{MANIFEST_FILE, MachineManifest};
use surjection_core::remote::sync::{STATUS_FILE, StatusFile};
use surjection_core::remote::unc::NoUnc;
use surjection_core::secrets::delivery::DeliveryEnv;
use surjection_core::store::merge::{MERGE_STATE, write_merge_state};
use surjection_core::store::{LogFilter, Store};
use surjection_core::versions::{self, Area, BACKUP_DIR, Doc, NewerData, Prepared, Registry, Step};
use surjection_core::{CoreError, Env, ErrorCode, FixedClock, KnownFolder, Os};
use surjection_testkit::{MemKeyring, RootedFs, TempHome};

/// Every frozen fixture (README.md in the fixtures folder).
const FIXTURES: [&str; 3] = ["0.2.0", "0.9.0", "1.0.1"];
const PLACEHOLDER: &str = "@ROOT@";
static NO_REGISTRY: NoRegistry = NoRegistry;

/// A copy of one fixture in a temp root, with its placeholders resolved.
struct Folder {
    th: TempHome,
    root: PathBuf,
    env: Env,
    fs: RootedFs,
    home: SurjectionHome,
    delivery: DeliveryEnv,
}

impl Folder {
    fn open(version: &str) -> Self {
        let th = TempHome::new();
        let root = th.root().join("fx");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/data-folders")
            .join(format!("v{version}"));
        copy_dir(&source, &root);
        let store = root.join("home").join("store");
        std::fs::rename(store.join("dot-git"), store.join(".git")).unwrap();
        resolve_placeholders(&root, &root);
        let profile = root.join("profile");
        let env = Env::builder(host_os(), profile.clone())
            .clock(FixedClock(
                SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000),
            ))
            .known_folder(
                KnownFolder::LocalAppData,
                profile.join("AppData").join("Local"),
            )
            .known_folder(
                KnownFolder::RoamingAppData,
                profile.join("AppData").join("Roaming"),
            )
            .hostname("fixture-host")
            .var("DEMO_TOKEN", "fixture-value-not-a-secret")
            .build();
        let fs = th.fs();
        let home = surjection_home(&env, &fs, Some(&root.join("home"))).unwrap();
        let delivery = DeliveryEnv::new(None, Arc::new(MemKeyring::new()));
        Self {
            th,
            root,
            env,
            fs,
            home,
            delivery,
        }
    }

    fn ax(&self) -> ApplyEnv<'_> {
        ApplyEnv {
            env: &self.env,
            fs: &self.fs,
            home: &self.home,
            registry: &NO_REGISTRY,
            delivery: &self.delivery,
        }
    }

    fn store(&self) -> Store<'_> {
        Store::open(&self.env, &self.fs, &self.home, CLIENT)
            .unwrap()
            .expect("the fixture has a store")
    }

    fn prepare(&self, registry: &Registry) -> Result<Option<versions::Migration>, CoreError> {
        self.prepared(registry)?.into_result(&self.home)
    }

    fn prepared(&self, registry: &Registry) -> Result<Prepared, CoreError> {
        versions::prepare_with(&self.env, &self.fs, &self.home, CLIENT, registry)
    }

    /// Every file below the temp root with its bytes.
    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut files = BTreeMap::new();
        snapshot_into(self.th.root(), &mut files);
        files
    }

    /// Replaces the first `schema = 1` (TOML) or `"schema": 1` (JSON) of a
    /// data folder file with version 2, as a newer Surjection would write it.
    fn bump(&self, file: &str) {
        let path = self.home.path.join(file);
        let text = std::fs::read_to_string(&path).unwrap();
        let bumped = if file.ends_with(".json") {
            text.replacen("\"schema\": 1", "\"schema\": 2", 1)
        } else {
            text.replacen("schema = 1", "schema = 2", 1)
        };
        assert_ne!(bumped, text, "{file} has a schema to bump");
        std::fs::write(&path, bumped).unwrap();
    }
}

/// `@ROOT@` back to `root` in every text file. On Windows the fixture's
/// paths stay as written: doubled backslashes where the placeholder is
/// followed by an escaped one (JSON), single ones elsewhere (TOML literal
/// strings, plain text). Elsewhere the fixtures (written by a Windows build)
/// are made into what this OS's build would have written: the path after
/// the placeholder takes `/` separators, and the machine overlay's `os` is
/// this OS, so its project paths are read as this OS's paths.
fn resolve_placeholders(dir: &Path, root: &Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            resolve_placeholders(&path, root);
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let overlay = path.parent().and_then(Path::file_name) == Some("machines".as_ref())
            && !path.to_string_lossy().ends_with(".applied.toml");
        let resolved = if host_os() == Os::Windows {
            let native = root.to_string_lossy().into_owned();
            let escaped = native.replace('\\', "\\\\");
            text.replace(&format!("{PLACEHOLDER}\\\\"), &format!("{escaped}\\\\"))
                .replace(PLACEHOLDER, &native)
        } else {
            let resolved = unix_paths(&text, &root.to_string_lossy());
            if overlay {
                resolved.replace(
                    "os = \"windows\"",
                    &format!("os = \"{}\"", host_os().as_str()),
                )
            } else {
                resolved
            }
        };
        if resolved == text {
            continue;
        }
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).unwrap();
        std::fs::write(&path, resolved).unwrap();
    }
}

/// Every `@ROOT@<path>` in `text` as `<root><path>` with `/` separators:
/// the path runs to the closing quote or whitespace, and its separators are
/// `\` (TOML literal strings, plain text) or `\\` (JSON escapes).
fn unix_paths(text: &str, root: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(PLACEHOLDER) {
        out.push_str(&rest[..at]);
        out.push_str(root);
        rest = &rest[at + PLACEHOLDER.len()..];
        let end = rest
            .find(|c: char| c == '"' || c == '\'' || c.is_whitespace())
            .unwrap_or(rest.len());
        out.push_str(&rest[..end].replace("\\\\", "/").replace('\\', "/"));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn snapshot_into(dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            snapshot_into(&path, files);
        } else {
            files.insert(path.clone(), std::fs::read(&path).unwrap());
        }
    }
}

fn store_files(found: &[versions::Found]) -> Vec<&versions::Found> {
    found
        .iter()
        .filter(|file| file.area == Area::Store)
        .collect()
}

#[test]
fn fixtures_open_with_this_build_and_need_no_migration() {
    for version in FIXTURES {
        let folder = Folder::open(version);
        let registry = Registry::builtin();
        let found = versions::survey(&folder.fs, &folder.home, &registry).unwrap();
        let kinds: Vec<&str> = found.iter().map(|file| file.kind).collect();
        for kind in ["store", "machine", "remotes", "ledger", "trust", "journal"] {
            assert!(
                kinds.contains(&kind),
                "v{version}: no {kind} file in {kinds:?}"
            );
        }
        // loadout.toml, three servers, secrets, the skill's metadata, the
        // project and the machine's overlay and apply record.
        assert!(store_files(&found).len() >= 9, "v{version}: {found:?}");
        assert!(
            found.iter().all(|file| file.version == 1),
            "v{version}: {found:?}"
        );

        // Machine-local files a 1.0.x release named after Loadout get their
        // new names first (every start does this); then nothing is written.
        versions::rename_legacy_names(&folder.fs, &folder.home);
        // Today every kind is at version 1, so there is nothing to migrate
        // and nothing is written. Once a real migration exists, the fixture
        // is upgraded here and must still open below.
        let before = folder.snapshot();
        let migration = folder.prepare(&registry).unwrap();
        if registry.kinds().iter().all(|kind| kind.current() == 1) {
            assert_eq!(migration, None, "v{version}");
            assert!(folder.snapshot() == before, "v{version}: prepare wrote");
        }
        assert_eq!(folder.prepared(&registry).unwrap(), Prepared::Ready(None));
        let before = folder.snapshot();

        let store = folder.store();
        let servers: Vec<String> = store
            .servers()
            .unwrap()
            .into_iter()
            .map(|entry| {
                entry
                    .document
                    .unwrap_or_else(|err| panic!("v{version} {}: {err}", entry.id));
                entry.id
            })
            .collect();
        assert_eq!(
            servers,
            ["everything", "remote-api", "with-secret"],
            "v{version}"
        );
        let skills = surjection_core::skills::store::list(&store).unwrap();
        assert_eq!(skills.len(), 1, "v{version}");
        assert_eq!(skills[0].id, "demo");
        assert!(skills[0].meta.is_some(), "v{version}: skill-meta/demo.toml");

        let plan = apply::preview(Some(&store), &folder.ax(), &PlanOptions::default())
            .unwrap_or_else(|err| panic!("v{version}: plan: {err}"));
        assert!(!plan.targets.is_empty(), "v{version}");
        // The client files as the old release left them: nothing to do. On
        // Linux and macOS the same files sit at the same profile-relative
        // places, and the ledger's paths were made this OS's.
        for target in &plan.targets {
            for entry in &target.entries {
                assert_eq!(
                    entry.state,
                    EntryState::Synced,
                    "v{version}: {} in {}",
                    entry.name,
                    target.file.display()
                );
            }
        }

        let config = RemotesFile::load(&folder.fs, &folder.home.state_dir()).unwrap();
        let remote = config.get("backup").expect("the fixture has a remote");
        let listing = folder::list(
            &folder.fs,
            &folder.root.join("remote"),
            Some(store.store_id()),
        )
        .unwrap();
        assert_eq!(listing.machines.len(), 1, "v{version}: {remote:?}");
        assert!(folder.snapshot() == before, "v{version}: reading wrote");
    }
}

/// The test migration: one key added, so the upgrade is visible.
fn mark(_: &str, doc: &mut Doc) -> Result<(), CoreError> {
    match doc {
        Doc::Toml(doc) => {
            doc.insert("migrated_by", toml_edit::value("m56-test"));
        }
        Doc::Json(value) => {
            value["migrated_by"] = serde_json::Value::from("m56-test");
        }
    }
    Ok(())
}

fn test_registry() -> Registry {
    Registry::builtin()
        .with_step("store", Step { rewrite: mark })
        .with_step("ledger", Step { rewrite: mark })
}

#[test]
fn a_test_migration_upgrades_each_fixture_once() {
    for version in FIXTURES {
        let folder = Folder::open(version);
        let registry = test_registry();
        // 2 today; one more than any real migration adds later.
        let to = registry.kind("store").unwrap().current();
        let ledger_to = registry.kind("ledger").unwrap().current();
        let ledger_path = folder.home.state_dir().join("ledger.json");
        let ledger_before = std::fs::read(&ledger_path).unwrap();
        let skill = folder.home.store_dir().join("skills/demo/SKILL.md");
        let skill_before = std::fs::read(&skill).unwrap();
        let store_count =
            store_files(&versions::survey(&folder.fs, &folder.home, &registry).unwrap()).len();
        let commits_before = folder.store().log(&LogFilter::default()).unwrap().len();

        let migration = folder
            .prepare(&registry)
            .unwrap()
            .unwrap_or_else(|| panic!("v{version}: nothing migrated"));
        assert_eq!(migration.files.len(), store_count + 1, "v{version}");
        assert!(migration.files.iter().all(|file| file.from == 1));
        assert!(
            migration
                .files
                .iter()
                .all(|file| file.to == if file.kind == "ledger" { ledger_to } else { to })
        );
        assert!(
            migration
                .files
                .iter()
                .any(|file| file.file == "state/ledger.json" && file.kind == "ledger")
        );

        // One store commit with every store file. The files are at a schema
        // this build does not read, so the history is read with git itself.
        let commit = migration.commit.clone().expect("a store commit");
        let repo = git2::Repository::open(folder.home.store_dir()).unwrap();
        let head = repo.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head.id().to_string(), commit.to_string());
        assert_eq!(
            head.summary().unwrap(),
            Some(format!("migrate: store schema 1 -> {to} ({store_count} files)").as_str())
        );
        let mut walk = repo.revwalk().unwrap();
        walk.push_head().unwrap();
        assert_eq!(walk.count(), commits_before + 1, "v{version}");
        let parent = head.parent(0).unwrap();
        let diff = repo
            .diff_tree_to_tree(
                Some(&parent.tree().unwrap()),
                Some(&head.tree().unwrap()),
                None,
            )
            .unwrap();
        assert_eq!(diff.deltas().len(), store_count, "v{version}");

        // The state file was copied first, then rewritten.
        let backup = migration.backup.clone().expect("a backup folder");
        assert!(backup.starts_with(folder.home.backups_dir().join(BACKUP_DIR)));
        assert_eq!(
            std::fs::read(backup.join("state").join("ledger.json")).unwrap(),
            ledger_before
        );
        let ledger: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&ledger_path).unwrap()).unwrap();
        assert_eq!(ledger["schema"], ledger_to);
        assert_eq!(ledger["migrated_by"], "m56-test");
        assert!(!ledger["entries"].as_array().unwrap().is_empty());

        // Nothing lost: every server and the skill are still there.
        let found = versions::survey(&folder.fs, &folder.home, &registry).unwrap();
        assert!(store_files(&found).iter().all(|file| file.version == to));
        let store_dir = folder.home.store_dir();
        for id in ["everything", "remote-api", "with-secret"] {
            let text =
                std::fs::read_to_string(store_dir.join(format!("servers/{id}.toml"))).unwrap();
            assert!(text.contains(&format!("id = \"{id}\"")), "{text}");
            assert!(text.contains("migrated_by = \"m56-test\""), "{text}");
        }
        assert_eq!(std::fs::read(&skill).unwrap(), skill_before);
        assert!(store_dir.join("skill-meta/demo.toml").is_file());

        // Idempotent.
        let after = folder.snapshot();
        assert_eq!(folder.prepare(&registry).unwrap(), None, "v{version}");
        assert!(folder.snapshot() == after, "v{version}: second run wrote");

        // This build (schema 1) refuses what the "newer" registry wrote.
        let err = folder.prepare(&Registry::builtin()).unwrap_err();
        assert_eq!(err.code(), ErrorCode::UnsupportedSchema);
        assert!(folder.snapshot() == after);
    }
}

#[test]
fn a_newer_store_file_is_refused_and_left_alone() {
    for version in FIXTURES {
        let folder = Folder::open(version);
        folder.bump("store/servers/everything.toml");
        let before = folder.snapshot();
        let registry = Registry::builtin();

        let err = folder.prepare(&registry).unwrap_err();
        assert_eq!(err.code(), ErrorCode::UnsupportedSchema, "v{version}");
        assert_eq!(
            err.message(),
            "This data folder was written by a newer Surjection (schema 2; this version reads up to \
             1). Update Surjection."
        );
        assert_eq!(
            err.path(),
            Some(
                folder
                    .home
                    .path
                    .join("store/servers/everything.toml")
                    .as_path()
            )
        );
        assert_eq!(
            folder.prepared(&registry).unwrap(),
            Prepared::Newer(NewerData {
                kind: "store",
                file: "store/servers/everything.toml".to_owned(),
                found: 2,
                supported: 1,
            })
        );
        // Also with a migration pending: nothing is migrated around it.
        let pending = Registry::builtin().with_step("trust", Step { rewrite: mark });
        let err = folder.prepare(&pending).unwrap_err();
        assert_eq!(err.code(), ErrorCode::UnsupportedSchema);
        assert!(
            folder.snapshot() == before,
            "v{version}: a refused folder changed"
        );
    }
}

#[test]
fn a_newer_state_file_is_refused_and_left_alone() {
    for version in FIXTURES {
        let folder = Folder::open(version);
        folder.bump("state/machine.toml");
        let before = folder.snapshot();
        // A pending store migration does not run past the refusal either.
        let registry = Registry::builtin().with_step("store", Step { rewrite: mark });

        let err = folder.prepare(&registry).unwrap_err();
        assert_eq!(err.code(), ErrorCode::UnsupportedSchema, "v{version}");
        assert!(
            err.message()
                .contains("(schema 2; this version reads up to 1)")
        );
        assert_eq!(
            err.path(),
            Some(folder.home.path.join("state/machine.toml").as_path())
        );
        assert!(
            folder.snapshot() == before,
            "v{version}: a refused folder changed"
        );
    }
}

/// A sibling machine in the fixture's folder remote: a copy of this
/// machine's `store.git` with one more commit holding `servers/<id>.toml`
/// at `schema`, and a `machine.json` at `manifest_schema`.
fn add_sibling(folder: &Folder, id: &str, schema: i64, manifest_schema: u32) -> PathBuf {
    let store = folder.store();
    let store_dir = folder.root.join("remote").join(store.store_id());
    let own = std::fs::read_dir(&store_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .next()
        .unwrap();
    let mut manifest = MachineManifest::load(&folder.fs, &own).unwrap();
    let dir = store_dir.join(id);
    copy_dir(&own.join("store.git"), &dir.join("store.git"));

    let repo = git2::Repository::open_bare(dir.join("store.git")).unwrap();
    let head = repo
        .find_commit(git2::Oid::from_str(manifest.head.as_deref().unwrap()).unwrap())
        .unwrap();
    let text =
        format!("schema = {schema}\nid = \"sibling\"\ntransport = \"stdio\"\ncommand = \"npx\"\n");
    let blob = repo.blob(text.as_bytes()).unwrap();
    let servers = head.tree().unwrap().get_name("servers").unwrap().id();
    let mut servers = repo
        .treebuilder(Some(&repo.find_tree(servers).unwrap()))
        .unwrap();
    servers.insert("sibling.toml", blob, 0o100_644).unwrap();
    let servers = servers.write().unwrap();
    let mut root = repo.treebuilder(Some(&head.tree().unwrap())).unwrap();
    root.insert("servers", servers, 0o040_000).unwrap();
    let tree = repo.find_tree(root.write().unwrap()).unwrap();
    let signature = git2::Signature::new(
        "surjection sibling",
        "sibling@surjection.invalid",
        &git2::Time::new(1_800_000_000, 0),
    )
    .unwrap();
    let commit = repo
        .commit(
            Some("refs/heads/main"),
            &signature,
            &signature,
            "server: add sibling",
            &tree,
            &[&head],
        )
        .unwrap();

    manifest.schema = manifest_schema;
    manifest.machine_id = id.to_owned();
    manifest.label = "newer-host".to_owned();
    manifest.head = Some(commit.to_string());
    manifest.tags.clear();
    std::fs::write(
        dir.join(MANIFEST_FILE),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();
    dir
}

fn pull_refused(folder: &Folder) -> CoreError {
    let store = folder.store();
    let head = store.head().unwrap();
    let tags = store.tags().unwrap().len();
    let worktree = store.worktree_changes().unwrap();
    let config = RemotesFile::load(&folder.fs, &folder.home.state_dir()).unwrap();
    let report = folder::pull(&store, config.get("backup").unwrap(), &NoUnc).unwrap();
    assert_eq!(report.siblings.len(), 1);
    assert_eq!(report.head_after, head);
    assert_eq!(report.tag, None);
    assert!(report.tags_imported.is_empty());
    assert_eq!(store.tags().unwrap().len(), tags);
    assert_eq!(store.worktree_changes().unwrap(), worktree);
    let store = folder.store();
    assert_eq!(store.head().unwrap(), head);
    report.siblings[0].outcome.clone().unwrap_err()
}

#[test]
fn a_pull_refuses_a_newer_machine_and_a_newer_store() {
    let folder = Folder::open("0.9.0");
    let sibling = add_sibling(&folder, "01M8V1HPT0AM54XTWS0H1KJAAA", 1, 2);
    let err = pull_refused(&folder);
    assert_eq!(err.code(), ErrorCode::UnsupportedSchema);
    assert_eq!(
        err.message(),
        "Machine \"newer-host\" on the remote \"backup\" was pushed by a newer Surjection (schema \
         2; this version reads up to 1). Update Surjection."
    );
    std::fs::remove_dir_all(sibling).unwrap();

    add_sibling(&folder, "01M8V1HPT0AM54XTWS0H1KJAAB", 2, 1);
    let err = pull_refused(&folder);
    assert_eq!(err.code(), ErrorCode::UnsupportedSchema);
    assert_eq!(
        err.message(),
        "Machine \"newer-host\" on the remote \"backup\" holds data written by a newer Surjection \
         (schema 2; this version reads up to 1). Update Surjection."
    );
}

#[test]
fn a_pull_from_a_same_version_sibling_still_merges() {
    let folder = Folder::open("0.9.0");
    add_sibling(&folder, "01M8V1HPT0AM54XTWS0H1KJAAC", 1, 1);
    let store = folder.store();
    let head = store.head().unwrap();
    let config = RemotesFile::load(&folder.fs, &folder.home.state_dir()).unwrap();
    let report = folder::pull(&store, config.get("backup").unwrap(), &NoUnc).unwrap();
    report.siblings[0].outcome.clone().unwrap();
    assert_ne!(report.head_after, head);
    assert!(
        store
            .read_to_string("servers/sibling.toml")
            .unwrap()
            .is_some()
    );
}

/// The bytes of `relative` in the store's HEAD commit, read with git.
fn head_blob(folder: &Folder, relative: &str) -> Vec<u8> {
    let repo = git2::Repository::open(folder.home.store_dir()).unwrap();
    let tree = repo.head().unwrap().peel_to_tree().unwrap();
    let entry = tree.get_path(Path::new(relative)).unwrap();
    repo.find_blob(entry.id()).unwrap().content().to_vec()
}

fn head_summary(folder: &Folder) -> String {
    let repo = git2::Repository::open(folder.home.store_dir()).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    head.summary().unwrap().unwrap().to_owned()
}

#[test]
fn hand_edits_are_upgraded_in_place_and_left_uncommitted() {
    let folder = Folder::open("0.9.0");
    let path = folder.home.store_dir().join("servers/everything.toml");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("# a hand edit\n");
    std::fs::write(&path, &text).unwrap();

    folder.prepare(&test_registry()).unwrap().expect("migrated");

    let committed = String::from_utf8(head_blob(&folder, "servers/everything.toml")).unwrap();
    assert!(committed.starts_with("schema = 2"), "{committed}");
    assert!(committed.contains("migrated_by"));
    assert!(
        !committed.contains("# a hand edit"),
        "the hand edit was committed"
    );
    let worktree = std::fs::read_to_string(&path).unwrap();
    assert!(worktree.starts_with("schema = 2"), "{worktree}");
    assert!(worktree.contains("migrated_by") && worktree.contains("# a hand edit"));
}

static STOP_AFTER_COMMIT: AtomicBool = AtomicBool::new(true);

fn stop_after_commit() -> Result<(), CoreError> {
    if STOP_AFTER_COMMIT.swap(false, Ordering::SeqCst) {
        return Err(CoreError::new(ErrorCode::IoError, "simulated crash"));
    }
    Ok(())
}

#[test]
fn a_migration_stopped_after_its_commit_converges() {
    let folder = Folder::open("0.9.0");
    let path = folder.home.store_dir().join("servers/remote-api.toml");
    let before = std::fs::read(&path).unwrap();
    let registry = test_registry().with_after_commit(stop_after_commit);

    let err = folder.prepare(&registry).unwrap_err();
    assert_eq!(err.message(), "simulated crash");
    // Committed, but the working tree still holds the old files.
    assert!(head_summary(&folder).starts_with("migrate: store schema 1 -> 2"));
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let migration = folder
        .prepare(&registry)
        .unwrap()
        .expect("the rest migrated");
    assert_eq!(migration.commit, None, "nothing left to commit");
    assert_eq!(
        std::fs::read(&path).unwrap(),
        head_blob(&folder, "servers/remote-api.toml")
    );
    let after = folder.snapshot();
    assert_eq!(folder.prepare(&registry).unwrap(), None);
    assert!(folder.snapshot() == after);
}

static FAIL_ONCE: AtomicBool = AtomicBool::new(true);

fn fail_once(relative: &str, doc: &mut Doc) -> Result<(), CoreError> {
    if FAIL_ONCE.swap(false, Ordering::SeqCst) {
        return Err(CoreError::new(ErrorCode::InvalidValue, "simulated failure"));
    }
    mark(relative, doc)
}

#[test]
fn a_migration_failing_before_its_commit_converges() {
    let folder = Folder::open("0.2.0");
    let head = head_summary(&folder);
    let registry = Registry::builtin()
        .with_step("store", Step { rewrite: fail_once })
        .with_step("ledger", Step { rewrite: mark });

    assert!(folder.prepare(&registry).is_err());
    assert_eq!(head_summary(&folder), head, "nothing committed");

    let migration = folder.prepare(&registry).unwrap().expect("migrated");
    assert!(migration.commit.is_some());
    assert!(head_summary(&folder).starts_with("migrate: store schema 1 -> 2"));
    assert_eq!(folder.prepare(&registry).unwrap(), None);
}

#[test]
fn versions_below_the_first_are_left_to_their_readers() {
    let folder = Folder::open("0.9.0");
    let ledger = folder.home.state_dir().join("ledger.json");
    let text = std::fs::read_to_string(&ledger).unwrap();
    std::fs::write(&ledger, text.replacen("\"schema\": 1", "\"schema\": 0", 1)).unwrap();
    let before = folder.snapshot();
    let registry = Registry::builtin().with_step("ledger", Step { rewrite: mark });
    assert_eq!(folder.prepared(&registry).unwrap(), Prepared::Ready(None));
    assert!(folder.snapshot() == before);
}

#[test]
fn state_caches_a_newer_surjection_wrote_are_not_overwritten() {
    let folder = Folder::open("0.9.0");
    let state = folder.home.state_dir();
    let status = state.join(STATUS_FILE);
    std::fs::write(&status, "schema = 2\n[remote.backup]\nfuture = true\n").unwrap();
    StatusFile::default().save(&folder.fs, &state).unwrap();
    assert_eq!(
        std::fs::read_to_string(&status).unwrap(),
        "schema = 2\n[remote.backup]\nfuture = true\n"
    );

    let merge = state.join("merge").join(MERGE_STATE);
    std::fs::create_dir_all(merge.parent().unwrap()).unwrap();
    std::fs::write(&merge, "{\"schema\": 2, \"merges\": []}").unwrap();
    write_merge_state(&folder.fs, &state, &["backup".to_owned()], &[]).unwrap();
    assert_eq!(
        std::fs::read_to_string(&merge).unwrap(),
        "{\"schema\": 2, \"merges\": []}"
    );
}

#[test]
fn an_older_incoming_store_is_refused_after_a_bump() {
    let folder = Folder::open("0.9.0");
    let store = folder.store();
    let head = store.head().unwrap();
    store
        .check_incoming_with(&head, "The remote \"backup\"", &Registry::builtin())
        .unwrap();
    // With the test migration's version 2 as this build's.
    let err = store
        .check_incoming_with(&head, "The remote \"backup\"", &test_registry())
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::UnsupportedSchema);
    assert_eq!(
        err.message(),
        "The remote \"backup\" holds data written by an older Surjection (schema 1; this version \
         reads 2). Update Surjection on that machine and push again."
    );
}

/// The 1.0.1 data folder (the last release named Loadout): its log files
/// get their new names once, the synced store keeps `loadout.toml`, and its
/// project's `.loadout` folder is still found.
#[test]
fn the_loadout_1_0_1_folder_gets_its_new_names_once() {
    let folder = Folder::open("1.0.1");
    let logs = folder.home.logs_dir();
    assert!(logs.join("loadout.log").is_file());
    let planned = versions::legacy_names(&folder.fs, &folder.home);
    assert!(
        planned
            .iter()
            .any(|name| name.from == "logs/loadout.log" && name.to == "logs/surjection.log"),
        "{planned:?}"
    );
    let before = std::fs::read(logs.join("loadout.log")).unwrap();
    folder.prepare(&Registry::builtin()).unwrap();
    assert!(!logs.join("loadout.log").exists());
    assert!(!logs.join("loadout.log.lock").exists());
    assert_eq!(std::fs::read(logs.join("surjection.log")).unwrap(), before);
    assert!(folder.home.store_dir().join("loadout.toml").is_file());
    assert!(versions::legacy_names(&folder.fs, &folder.home).is_empty());
    let after = folder.snapshot();
    folder.prepare(&Registry::builtin()).unwrap();
    assert!(folder.snapshot() == after, "a second run wrote");
    // The ledger is at schema 2 now: a Loadout 1.0.x binary (which reads
    // schema 1) refuses the folder with `unsupported_schema`.
    let ledger = folder.home.state_dir().join("ledger.json");
    let text = std::fs::read_to_string(&ledger).unwrap();
    assert!(text.contains("\"schema\": 2"), "{text}");
    assert!(versions::written_by_newer(
        &folder.fs,
        &ledger,
        versions::Format::Json,
        1
    ));
    // Its history's `Loadout-*` trailers still read.
    let log = folder.store().log(&LogFilter::default()).unwrap();
    assert!(
        log.iter().any(|entry| entry.trailers.op.is_some()),
        "{log:#?}"
    );
    let project = folder.root.join("project");
    assert_eq!(
        surjection_core::layering::manifest::manifest_dir(&folder.fs, &project),
        project.join(".loadout")
    );
}
