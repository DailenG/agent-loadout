//! `surject migrate loadout` (SPEC 15.3): the data folder move with its
//! link, `LOADOUT_HOME` left alone, a folder in use, the launcher repair
//! (only entries whose sole difference is the launcher, one commit, other
//! pending changes untouched), the agent skill swap, and second runs that
//! do nothing.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use support::{Fx, entry, host_os};
use surjection_core::adapters::detect::NoRegistry;
use surjection_core::agent;
use surjection_core::apply::{ApplyEnv, EntryState};
use surjection_core::formats::NativeValue;
use surjection_core::migrate::loadout::{self, StepKind, StepStatus};
use surjection_core::model::clients::ClientSelection;
use surjection_core::model::skill_meta::{BundledCopy, SkillEnable, SkillMeta};
use surjection_core::paths;
use surjection_core::remote::git::SystemRunner;
use surjection_core::secrets::delivery::DeliveryEnv;
use surjection_core::secrets::providers::onepassword::{OpCli, OpVersion};
use surjection_core::skills::{LinkKind, SkillsEnv, store as skill_store};
use surjection_core::store::Operation;
use surjection_core::{Env, Os};
use surjection_testkit::{MemKeyring, TempHome};

static RUNNER: SystemRunner = SystemRunner {
    idle_timeout: Duration::from_secs(60),
};
static NO_REGISTRY: NoRegistry = NoRegistry;

// ----------------------------------------------------------- data folder

fn env_of(th: &TempHome) -> Env {
    th.env_builder(host_os()).build()
}

fn old_folder(env: &Env) -> PathBuf {
    let old = paths::legacy_default_home(env);
    std::fs::create_dir_all(old.join("state")).unwrap();
    std::fs::create_dir_all(old.join("store")).unwrap();
    std::fs::write(old.join("store").join("loadout.toml"), "schema = 1\n").unwrap();
    old
}

#[test]
fn the_data_folder_moves_and_a_link_stays_at_the_old_path() {
    let th = TempHome::new();
    let env = env_of(&th);
    let old = old_folder(&env);
    let new = paths::default_surjection_home(&env);

    // Before the move the old folder is the one in use.
    let resolved = paths::surjection_home(&env, &th.fs(), None).unwrap();
    assert_eq!(resolved.path, old);

    let dry = loadout::data_folder(&env, true);
    assert_eq!(dry.status, StepStatus::Planned, "{dry:?}");
    assert!(!new.exists());

    let step = loadout::data_folder(&env, false);
    assert_eq!(step.status, StepStatus::Done, "{step:?}");
    assert!(new.join("store").join("loadout.toml").is_file());
    // The old path is a link to the new folder: a 1.0.x binary finds it.
    assert!(old.join("store").join("loadout.toml").is_file());
    assert_eq!(
        std::fs::canonicalize(&old).unwrap(),
        std::fs::canonicalize(&new).unwrap()
    );
    let resolved = paths::surjection_home(&env, &th.fs(), None).unwrap();
    assert_eq!(resolved.path, new);

    let again = loadout::data_folder(&env, false);
    assert_eq!(again.status, StepStatus::NotNeeded, "{again:?}");
}

#[test]
fn a_loadout_home_folder_is_never_moved() {
    let th = TempHome::new();
    let custom = th.root().join("custom-home");
    std::fs::create_dir_all(&custom).unwrap();
    let env = th
        .env_builder(host_os())
        .var("LOADOUT_HOME", custom.as_os_str())
        .build();
    let old = old_folder(&env);
    let step = loadout::data_folder(&env, false);
    assert_eq!(step.status, StepStatus::Skipped, "{step:?}");
    assert!(step.detail.contains("LOADOUT_HOME"), "{step:?}");
    assert!(old.is_dir() && !paths::default_surjection_home(&env).exists());
    // And it is the data folder while SURJECTION_HOME is unset.
    let resolved = paths::surjection_home(&env, &th.fs(), None).unwrap();
    assert_eq!(resolved.path, custom);
}

#[test]
fn a_folder_in_use_is_left_for_the_next_start() {
    let th = TempHome::new();
    let env = env_of(&th);
    let old = old_folder(&env);
    let lock = old.join("state").join("loadout.lock");
    let file = std::fs::File::create(&lock).unwrap();
    file.lock().unwrap();
    let step = loadout::data_folder(&env, false);
    assert_eq!(step.status, StepStatus::Failed, "{step:?}");
    assert!(step.detail.contains("in use"), "{step:?}");
    assert!(old.join("store").is_dir());
    assert!(!paths::default_surjection_home(&env).exists());
    drop(file);
    let step = loadout::data_folder(&env, false);
    assert_eq!(step.status, StepStatus::Done, "{step:?}");
}

#[test]
fn an_existing_new_folder_is_kept_and_the_old_one_left_alone() {
    let th = TempHome::new();
    let env = env_of(&th);
    let old = old_folder(&env);
    let new = paths::default_surjection_home(&env);
    std::fs::create_dir_all(&new).unwrap();
    let step = loadout::data_folder(&env, false);
    assert_eq!(step.status, StepStatus::Skipped, "{step:?}");
    assert!(old.join("store").is_dir());
}

#[test]
fn the_webview_profile_is_copied_once() {
    let th = TempHome::new();
    let env = env_of(&th);
    let old = loadout::webview_dir(&env, "dev.dailen.loadout");
    std::fs::create_dir_all(old.join("EBWebView")).unwrap();
    std::fs::write(old.join("EBWebView").join("prefs"), "theme=dark").unwrap();
    let step = loadout::webview_profile(&env, false);
    assert_eq!(step.status, StepStatus::Done, "{step:?}");
    let new = loadout::webview_dir(&env, "dev.surject.surjection");
    assert_eq!(
        std::fs::read_to_string(new.join("EBWebView").join("prefs")).unwrap(),
        "theme=dark"
    );
    assert!(old.join("EBWebView").join("prefs").is_file());
    let again = loadout::webview_profile(&env, false);
    assert_eq!(again.status, StepStatus::NotNeeded, "{again:?}");
}

// ------------------------------------------------------------ file names

#[test]
fn machine_local_names_are_renamed_once() {
    let fx = Fx::new();
    let logs = fx.home.logs_dir();
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::create_dir_all(fx.home.state_dir()).unwrap();
    std::fs::write(logs.join("loadout.log"), "current\n").unwrap();
    std::fs::write(logs.join("loadout.log.1"), "older\n").unwrap();
    std::fs::write(logs.join("loadout-notes.txt"), "not a log\n").unwrap();

    let step = loadout::file_names(&fx.fs, &fx.home, false);
    assert_eq!(step.status, StepStatus::Done, "{step:?}");
    assert_eq!(
        std::fs::read_to_string(logs.join("surjection.log")).unwrap(),
        "current\n"
    );
    assert_eq!(
        std::fs::read_to_string(logs.join("surjection.log.1")).unwrap(),
        "older\n"
    );
    assert!(logs.join("loadout-notes.txt").is_file());
    let again = loadout::file_names(&fx.fs, &fx.home, false);
    assert_eq!(again.status, StepStatus::NotNeeded, "{again:?}");
}

// -------------------------------------------------------------- launchers

#[test]
fn only_the_launcher_counts_as_a_launcher_difference() {
    let s = |text: &str| NativeValue::String(text.to_owned());
    assert!(loadout::launcher_only(&s("loadout"), &s("surject")));
    assert!(loadout::launcher_only(
        &s(r"C:\Users\me\AppData\Local\Programs\Loadout\loadout.exe"),
        &s(r"C:\Users\me\AppData\Local\Programs\Surjection\surject.exe"),
    ));
    assert!(loadout::launcher_only(
        &s("/opt/loadout/bin/loadout secret-header github"),
        &s("/usr/bin/surject secret-header github"),
    ));
    // Bare names in shared project files.
    assert!(loadout::launcher_only(
        &s("loadout secret get A"),
        &s("surject secret get A")
    ));
    assert!(!loadout::launcher_only(
        &s("loadout-notes"),
        &s("surject-notes")
    ));
    assert!(!loadout::launcher_only(
        &s("loadout secret get A"),
        &s("surject secret get B")
    ));
    assert!(!loadout::launcher_only(&s("npx"), &s("npx")));
}

const SECRETS: &str = r#"schema = 1

[secrets.GITHUB_PAT]
ref = "op://Example Vault/Fake PAT/credential"

[secrets.LINEAR_TOKEN]
ref = "keyring://loadout/LINEAR_TOKEN"
"#;

const GITHUB: &str = "schema = 1\nid = \"github\"\ntransport = \"stdio\"\ncommand = \"npx\"\n\
    args = [\"-y\", \"@modelcontextprotocol/server-github\"]\n[env]\n\
    GITHUB_PERSONAL_ACCESS_TOKEN = \"${secret:GITHUB_PAT}\"\n[enable]\nclients = [\"claude-code\"]\n";
const LINEAR: &str = "schema = 1\nid = \"linear\"\ntransport = \"http\"\n\
    url = \"https://mcp.example.test/mcp\"\n[headers]\n\
    Authorization = \"Bearer ${secret:LINEAR_TOKEN}\"\n[enable]\nclients = [\"claude-code\"]\n";
const PLAIN: &str = "schema = 1\nid = \"plain\"\ntransport = \"stdio\"\ncommand = \"plain-mcp\"\n\
    args = [\"--verbose\"]\n[enable]\nclients = [\"claude-code\"]\n";

fn delivery(fx: &Fx, binary: &str) -> DeliveryEnv {
    // The 1.0.x entries a keyring reference under the former service still
    // resolves.
    let keyring = Arc::new(MemKeyring::with(
        "loadout",
        "LINEAR_TOKEN",
        "lin_fake_value_0001",
    ));
    let launcher = fx
        .th
        .bin()
        .join(format!("{binary}{}", std::env::consts::EXE_SUFFIX));
    DeliveryEnv::new(Some(launcher), keyring).with_op(OpCli::Found {
        path: PathBuf::from("/usr/bin/op"),
        version: Ok(OpVersion::new(2, 42, 0)),
    })
}

fn ax<'a>(fx: &'a Fx, delivery: &'a DeliveryEnv) -> ApplyEnv<'a> {
    ApplyEnv {
        env: &fx.env,
        fs: &fx.fs,
        home: &fx.home,
        registry: &NO_REGISTRY,
        delivery,
    }
}

fn sx<'a>(fx: &'a Fx) -> SkillsEnv<'a> {
    SkillsEnv {
        env: &fx.env,
        fs: &fx.fs,
        home: &fx.home,
        registry: &NO_REGISTRY,
        runner: &RUNNER,
        link_kind: LinkKind::Junction,
    }
}

fn claude_entry(fx: &Fx, name: &str) -> Value {
    let doc: Value = serde_json::from_str(&fx.read(&fx.claude())).unwrap();
    doc["mcpServers"][name].clone()
}

/// Entries Loadout 1.0.x wrote with its launcher: applied through a
/// delivery environment whose launcher is `loadout`.
fn written_by_loadout(fx: &mut Fx) {
    fx.delivery = delivery(fx, "loadout");
    fx.edit("secrets and servers", |tx| {
        tx.write("secrets.toml", SECRETS)?;
        tx.write("servers/github.toml", GITHUB)?;
        tx.write("servers/linear.toml", LINEAR)?;
        tx.write("servers/plain.toml", PLAIN)?;
        Ok(())
    });
    let (report, _) = fx.apply();
    assert!(report.writes() > 0, "{report:#?}");
    assert!(fx.read(&fx.claude()).contains("loadout"));
}

#[test]
fn launcher_entries_are_repaired_in_one_commit_and_the_rest_stays_pending() {
    let mut fx = Fx::new();
    written_by_loadout(&mut fx);
    // A change that is not the launcher's: stays pending.
    fx.edit("plain args", |tx| {
        tx.write("servers/plain.toml", PLAIN.replace("--verbose", "--quiet"))
    });
    let plain_before = claude_entry(&fx, "plain");
    let surject = delivery(&fx, "surject");
    let ax = ax(&fx, &surject);
    let store = fx.store();

    let (dry, commit) = loadout::launchers(Some(&store), &ax, true).unwrap();
    assert_eq!(dry.status, StepStatus::Planned, "{dry:?}");
    assert!(commit.is_none());
    assert_eq!(dry.items.len(), 2, "{dry:?}");
    assert!(fx.read(&fx.claude()).contains("loadout"));

    let commits = fx.commit_count();
    let (step, commit) = loadout::launchers(Some(&store), &ax, false).unwrap();
    assert_eq!(step.status, StepStatus::Done, "{step:?}");
    assert_eq!(step.items.len(), 2, "{step:?}");
    assert!(commit.is_some());
    assert_eq!(fx.commit_count(), commits + 1, "one History commit");

    let launcher = surject
        .launcher_path()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(claude_entry(&fx, "github")["command"], launcher.as_str());
    let helper = claude_entry(&fx, "linear")["headersHelper"].clone();
    assert!(helper.as_str().unwrap().contains(&launcher), "{helper}");
    assert_eq!(claude_entry(&fx, "plain"), plain_before);
    let plan = surjection_core::apply::preview(Some(&store), &ax, &Default::default()).unwrap();
    assert_eq!(
        entry(&plan, &fx.claude(), "plain").state,
        EntryState::PendingUpdate
    );
    assert_eq!(
        entry(&plan, &fx.claude(), "github").state,
        EntryState::Synced
    );
    // Backups of the file as it was.
    assert!(fx.home.backups_dir().is_dir());

    let (again, commit) = loadout::launchers(Some(&store), &ax, false).unwrap();
    assert_eq!(again.status, StepStatus::NotNeeded, "{again:?}");
    assert!(commit.is_none());
}

#[test]
fn an_edited_launcher_entry_is_not_repaired() {
    let mut fx = Fx::new();
    written_by_loadout(&mut fx);
    // The user edited the entry since it was written: drift, not ours.
    let text = fx
        .read(&fx.claude())
        .replace("@modelcontextprotocol/server-github", "@me/server-github");
    fx.write(&fx.claude(), &text);
    let surject = delivery(&fx, "surject");
    let ax = ax(&fx, &surject);
    let store = fx.store();
    let (step, _) = loadout::launchers(Some(&store), &ax, false).unwrap();
    assert!(
        !step.items.iter().any(|item| item.ends_with(": github")),
        "{step:?}"
    );
    assert!(fx.read(&fx.claude()).contains("@me/server-github"));
}

// ------------------------------------------------------------ agent skill

/// The `loadout` skill as Loadout 1.0.1 bundled it, enabled for Claude Code
/// (`edited`: changed since).
fn legacy_skill(fx: &Fx, edited: bool) {
    let store = fx.store();
    let mut files = agent::bundled_files();
    files.insert(
        "SKILL.md".to_owned(),
        b"---\nname: loadout\ndescription: Read-only guide to Loadout.\n---\n\n# Loadout\n"
            .to_vec(),
    );
    let hash = agent::normalized_hash(&files);
    if edited {
        files.insert(
            "SKILL.md".to_owned(),
            b"---\nname: loadout\ndescription: Mine.\n---\n".to_vec(),
        );
    }
    store
        .transaction(Operation::new("test.edit", "test: loadout skill"), |tx| {
            skill_store::stage_content(tx, "loadout", &files)?;
            let mut meta = SkillMeta::new("loadout");
            meta.name = Some("loadout".to_owned());
            meta.bundled = Some(BundledCopy {
                version: "1.0.1".to_owned(),
                hash: hash.clone(),
                extra: toml::Table::new(),
            });
            meta.enable = Some(SkillEnable {
                clients: Some(ClientSelection::List(vec!["claude-code".to_owned()])),
                ..SkillEnable::default()
            });
            skill_store::stage_meta(tx, &meta)
        })
        .unwrap();
}

#[test]
fn the_bundled_loadout_skill_becomes_the_surjection_skill() {
    let fx = Fx::new();
    std::fs::create_dir_all(fx.th.home().join(".claude")).unwrap();
    legacy_skill(&fx, false);
    let store = fx.store();
    let sx = sx(&fx);
    let dry = loadout::agent_skill(Some(&store), &sx, true).unwrap();
    assert_eq!(dry.status, StepStatus::Planned, "{dry:?}");
    assert!(skill_store::get(&store, "loadout").unwrap().is_some());

    let step = loadout::agent_skill(Some(&store), &sx, false).unwrap();
    assert_eq!(step.status, StepStatus::Done, "{step:?}");
    assert!(skill_store::get(&store, "loadout").unwrap().is_none());
    let new = skill_store::get(&store, agent::SKILL_ID).unwrap().unwrap();
    let meta = new.meta.unwrap();
    assert!(agent::is_bundled(&meta));
    assert_eq!(
        meta.enable.unwrap().clients,
        Some(ClientSelection::List(vec!["claude-code".to_owned()]))
    );
    let skills = fx.th.home().join(".claude").join("skills");
    assert!(skills.join(agent::SKILL_ID).join("SKILL.md").is_file());
    assert!(!skills.join("loadout").exists());

    let again = loadout::agent_skill(Some(&store), &sx, false).unwrap();
    assert_eq!(again.status, StepStatus::NotNeeded, "{again:?}");
}

#[test]
fn an_edited_loadout_skill_is_kept() {
    let fx = Fx::new();
    legacy_skill(&fx, true);
    let store = fx.store();
    let step = loadout::agent_skill(Some(&store), &sx(&fx), false).unwrap();
    assert_eq!(step.status, StepStatus::Skipped, "{step:?}");
    assert!(skill_store::get(&store, "loadout").unwrap().is_some());
    assert!(skill_store::get(&store, agent::SKILL_ID).unwrap().is_none());
}

// -------------------------------------------------------------------- run

#[test]
fn a_whole_run_marks_the_machine_and_a_second_run_does_nothing() {
    let mut fx = Fx::new();
    written_by_loadout(&mut fx);
    let surject = delivery(&fx, "surject");
    let ax = ax(&fx, &surject);
    let store = fx.store();
    let sx = sx(&fx);
    assert!(!loadout::is_done(&fx.fs, &fx.home));
    let first = loadout::data_folder(&fx.env, false);
    let report = loadout::run_in_home(vec![first], Some(&store), &ax, &sx, false).unwrap();
    assert!(report.changed() && !report.failed(), "{report:#?}");
    assert!(report.commit.is_some());
    assert!(loadout::is_done(&fx.fs, &fx.home));
    assert_eq!(
        report.step(StepKind::Launchers).unwrap().status,
        StepStatus::Done
    );

    let commits = fx.commit_count();
    let first = loadout::data_folder(&fx.env, false);
    let report = loadout::run_in_home(vec![first], Some(&store), &ax, &sx, false).unwrap();
    assert!(!report.changed(), "{report:#?}");
    assert_eq!(fx.commit_count(), commits);
}

#[test]
fn a_dry_run_writes_nothing() {
    let mut fx = Fx::new();
    written_by_loadout(&mut fx);
    let surject = delivery(&fx, "surject");
    let ax = ax(&fx, &surject);
    let store = fx.store();
    let before = fx.read(&fx.claude());
    let commits = fx.commit_count();
    let report = loadout::run_in_home(
        vec![loadout::data_folder(&fx.env, true)],
        Some(&store),
        &ax,
        &sx(&fx),
        true,
    )
    .unwrap();
    assert!(report.dry_run && report.changed(), "{report:#?}");
    assert_eq!(fx.read(&fx.claude()), before);
    assert_eq!(fx.commit_count(), commits);
    assert!(!loadout::is_done(&fx.fs, &fx.home));
}

// ------------------------------------------------------- compatibility

/// A server Loadout 1.0.1 drafted from a git source names its checkout
/// with `${loadout_home}` (a synced store file): it still validates and
/// renders, to this data folder.
#[test]
fn a_server_written_with_loadout_home_validates_and_renders() {
    let fx = Fx::new();
    fx.edit("a 1.0.1 server", |tx| {
        tx.write(
            "servers/notes.toml",
            "schema = 1\nid = \"notes\"\ntransport = \"stdio\"\ncommand = \"node\"\n\
             args = [\"${loadout_home}/servers/notes/index.js\"]\n\
             [enable]\nclients = [\"claude-code\"]\n",
        )
    });
    let store = fx.store();
    let servers = store.servers().unwrap();
    let notes = servers.iter().find(|entry| entry.id == "notes").unwrap();
    assert!(notes.document.is_ok(), "{:?}", notes.document);
    let (report, _) = fx.apply();
    assert!(report.writes() > 0, "{report:#?}");
    let entry = claude_entry(&fx, "notes");
    let home = fx.home.path.to_string_lossy().into_owned();
    let arg = entry["args"][0].as_str().unwrap();
    assert!(arg.starts_with(&home), "{arg} under {home}");
    assert!(!arg.contains("${"), "{arg}");
}

/// The store lock also holds Loadout 1.0.x's `state/loadout.lock`, which
/// is never renamed or deleted.
#[test]
fn the_store_lock_holds_the_loadout_lock_too() {
    let fx = Fx::new();
    let state = fx.home.state_dir();
    let lock =
        surjection_core::store::StoreLock::acquire(&fx.fs, &state, Duration::from_secs(1)).unwrap();
    let legacy = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(state.join("loadout.lock"))
        .unwrap();
    assert!(matches!(
        legacy.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    drop(lock);
    legacy.try_lock().unwrap();
    legacy.unlock().unwrap();
    let step = loadout::file_names(&fx.fs, &fx.home, false);
    assert_eq!(step.status, StepStatus::NotNeeded, "{step:?}");
    assert!(state.join("loadout.lock").is_file());
}

#[allow(dead_code)]
fn unused(_: &Path, _: Os) {}
