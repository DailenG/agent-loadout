//! Stop managing (M57, `surject eject`): owned entries handed back in the
//! clients' own form (launcher, `!command` hooks and `headersHelper`
//! replaced by variable references, never a value), plain entries byte for
//! byte, skill links turned into copies, the agent skill removed, ownership
//! dropped and later applies kept away, read-only targets blocked, dry runs
//! writing nothing, and rollback bringing everything back.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use support::{Fx, copy_dir, fixtures, launcher};
use surjection_core::adapters::detect::NoRegistry;
use surjection_core::agent;
use surjection_core::eject::{
    self, EjectOptions, EjectReport, EntryAction, SkillAction, TargetOutcome,
};
use surjection_core::remote::git::SystemRunner;
use surjection_core::secrets::delivery::DeliveryEnv;
use surjection_core::secrets::providers::onepassword::{OpCli, OpVersion};
use surjection_core::skills::install::{self, InstallRequest, Source};
use surjection_core::skills::link::{self, SkillLedger};
use surjection_core::skills::{LinkKind, SkillsEnv, read_folder, store as skill_store};
use surjection_core::store::restore::restore_files;
use surjection_core::{Env, ErrorCode};
use surjection_testkit::MemKeyring;

static RUNNER: SystemRunner = SystemRunner {
    idle_timeout: Duration::from_secs(60),
};
static NO_REGISTRY: NoRegistry = NoRegistry;

const LINEAR_VALUE: &str = "lin_fake_value_0123456789abcdef";

const SECRETS: &str = r#"schema = 1

[secrets.GITHUB_PAT]
ref = "op://Example Vault/Fake PAT/credential"

[secrets.LINEAR_TOKEN]
ref = "keyring://surjection/LINEAR_TOKEN"
"#;

/// `github` (a stdio `env` value from 1Password: `launch` delivery),
/// `linear` (a header from the keyring: `headersHelper` on Claude Code, a
/// `!command` on omp and Pi) and `plain` (no reference).
fn servers(github: &[&str], linear: &[&str], plain: &[&str]) -> Vec<(&'static str, String)> {
    let list = |clients: &[&str]| {
        clients
            .iter()
            .map(|c| format!("{c:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    vec![
        (
            "github",
            format!(
                "schema = 1\nid = \"github\"\ntransport = \"stdio\"\ncommand = \"npx\"\n\
                 args = [\"-y\", \"@modelcontextprotocol/server-github\"]\n[env]\n\
                 GITHUB_PERSONAL_ACCESS_TOKEN = \"${{secret:GITHUB_PAT}}\"\n\
                 GITHUB_TOOLSETS = \"repos,issues\"\n[enable]\nclients = [{}]\n",
                list(github)
            ),
        ),
        (
            "linear",
            format!(
                "schema = 1\nid = \"linear\"\ntransport = \"http\"\n\
                 url = \"https://mcp.example.test/mcp\"\n[headers]\n\
                 Authorization = \"Bearer ${{secret:LINEAR_TOKEN}}\"\nX-Team = \"fake-team\"\n\
                 [enable]\nclients = [{}]\n",
                list(linear)
            ),
        ),
        (
            "plain",
            format!(
                "schema = 1\nid = \"plain\"\ntransport = \"stdio\"\ncommand = \"plain-mcp\"\n\
                 args = [\"--verbose\"]\n[enable]\nclients = [{}]\n",
                list(plain)
            ),
        ),
    ]
}

/// A fixture whose deliveries find `op` (never run) and the keyring value.
fn fixture() -> Fx {
    let mut fx = Fx::new();
    let keyring = Arc::new(MemKeyring::with("surjection", "LINEAR_TOKEN", LINEAR_VALUE));
    fx.delivery = DeliveryEnv::new(Some(launcher(&fx.th)), keyring).with_op(OpCli::Found {
        path: PathBuf::from("/usr/bin/op"),
        version: Ok(OpVersion::new(2, 42, 0)),
    });
    fx
}

fn setup(fx: &Fx, github: &[&str], linear: &[&str], plain: &[&str]) {
    let servers = servers(github, linear, plain);
    fx.edit("secrets and servers", |tx| {
        tx.write("secrets.toml", SECRETS)?;
        for (id, text) in &servers {
            tx.write(&format!("servers/{id}.toml"), text.clone())?;
        }
        Ok(())
    });
    let (report, _) = fx.apply();
    assert!(report.writes() > 0, "{report:#?}");
}

fn sx<'a>(fx: &'a Fx, env: &'a Env) -> SkillsEnv<'a> {
    SkillsEnv {
        env,
        fs: &fx.fs,
        home: &fx.home,
        registry: &NO_REGISTRY,
        runner: &RUNNER,
        link_kind: LinkKind::Junction,
    }
}

fn run(fx: &Fx, options: EjectOptions) -> EjectReport {
    let store = fx.store();
    eject::eject(Some(&store), &fx.ax(), &options).unwrap()
}

fn execute() -> EjectOptions {
    EjectOptions {
        execute: true,
        ..EjectOptions::default()
    }
}

/// The client file of `client` the ledger records.
fn file_of(fx: &Fx, client: &str) -> PathBuf {
    let ledger = fx.ledger();
    let row = ledger
        .entries
        .iter()
        .find(|row| row.client == client)
        .unwrap_or_else(|| panic!("{client} owns nothing: {ledger:#?}"));
    PathBuf::from(&row.file)
}

fn json_entry(fx: &Fx, file: &Path, name: &str) -> Value {
    let doc: Value = serde_json::from_str(&fx.read(file)).unwrap();
    doc["mcpServers"][name].clone()
}

/// Every file's bytes, by path.
fn snapshot(files: &[&Path]) -> BTreeMap<PathBuf, Vec<u8>> {
    files
        .iter()
        .map(|file| (file.to_path_buf(), std::fs::read(file).unwrap()))
        .collect()
}

fn entry<'r>(report: &'r EjectReport, client: &str, name: &str) -> &'r eject::EjectEntry {
    report
        .targets
        .iter()
        .flat_map(|target| &target.entries)
        .find(|entry| entry.client == client && entry.name == name)
        .unwrap_or_else(|| panic!("no {client} {name} in {report:#?}"))
}

#[test]
fn launcher_and_hooks_become_the_clients_own_references() {
    let fx = fixture();
    // A foreign entry next to the owned ones.
    fx.write(
        &fx.claude(),
        "{\n  \"mcpServers\": {\n    \"mine\": { \"command\": \"mine-mcp\" }\n  }\n}\n",
    );
    setup(
        &fx,
        &["claude-code", "omp", "antigravity", "codex"],
        &["claude-code", "omp", "pi"],
        &["claude-code", "antigravity", "cursor"],
    );
    let claude = fx.claude();
    let omp = fx.omp();
    let antigravity = file_of(&fx, "antigravity");
    let codex = file_of(&fx, "codex");
    let pi = file_of(&fx, "pi");
    let cursor = file_of(&fx, "cursor");
    let launcher = fx.launcher();
    assert!(fx.read(&claude).contains("headersHelper"));
    assert!(fx.read(&omp).contains("secret get"));
    let plain_before = json_entry(&fx, &claude, "plain");
    let mine_before = json_entry(&fx, &claude, "mine");
    let files = [
        claude.as_path(),
        omp.as_path(),
        antigravity.as_path(),
        codex.as_path(),
        pi.as_path(),
        cursor.as_path(),
    ];
    let before = snapshot(&files);
    let ledger_before = fx.ledger();

    // A dry run plans and writes nothing.
    let plan = run(&fx, EjectOptions::default());
    assert!(!plan.executed && plan.eject_id.is_none());
    assert_eq!(snapshot(&files), before);
    assert_eq!(fx.ledger(), ledger_before);
    assert!(!fx.home.state_dir().join(eject::EJECT_FILE).exists());
    assert!(eject::status(&fx.fs, &fx.home).unwrap().is_none());
    let github = entry(&plan, "claude-code", "github");
    assert_eq!(github.action, EntryAction::Rewrite);
    assert_eq!(github.needs_env.len(), 1);
    assert_eq!(github.needs_env[0].name, "GITHUB_PAT");
    assert_eq!(github.needs_env[0].secret.as_deref(), Some("GITHUB_PAT"));
    let no_env = entry(&plan, "antigravity", "github");
    assert_eq!(no_env.action, EntryAction::Rewrite);
    assert!(no_env.needs_env.is_empty());
    assert_eq!(no_env.needs_manual_secret.len(), 1);
    assert_eq!(no_env.needs_manual_secret[0].field, "env");
    assert_eq!(
        no_env.needs_manual_secret[0].key,
        "GITHUB_PERSONAL_ACCESS_TOKEN"
    );
    assert_eq!(no_env.needs_manual_secret[0].secret, "GITHUB_PAT");
    assert_eq!(
        entry(&plan, "claude-code", "plain").action,
        EntryAction::Keep
    );
    let cursor_target = plan.targets.iter().find(|t| t.file == cursor).unwrap();
    assert_eq!(cursor_target.outcome, TargetOutcome::Unchanged);

    let report = run(&fx, execute());
    assert!(report.executed && !report.failed(), "{report:#?}");
    let id = report.eject_id.clone().unwrap();

    // Claude Code: the launcher unwrapped, the variable in its syntax; the
    // headersHelper replaced by the header; plain and foreign entries as
    // they were.
    let github = json_entry(&fx, &claude, "github");
    assert_eq!(github["command"], "npx");
    assert_eq!(
        github["args"],
        serde_json::json!(["-y", "@modelcontextprotocol/server-github"])
    );
    assert_eq!(
        github["env"]["GITHUB_PERSONAL_ACCESS_TOKEN"],
        "${GITHUB_PAT}"
    );
    assert_eq!(github["env"]["GITHUB_TOOLSETS"], "repos,issues");
    let linear = json_entry(&fx, &claude, "linear");
    assert!(linear.get("headersHelper").is_none(), "{linear}");
    assert_eq!(linear["headers"]["Authorization"], "Bearer ${LINEAR_TOKEN}");
    assert_eq!(linear["headers"]["X-Team"], "fake-team");
    assert_eq!(json_entry(&fx, &claude, "plain"), plain_before);
    assert_eq!(json_entry(&fx, &claude, "mine"), mine_before);
    // omp and Pi: the `!command` hooks became references.
    assert_eq!(
        json_entry(&fx, &omp, "github")["env"]["GITHUB_PERSONAL_ACCESS_TOKEN"],
        "${GITHUB_PAT}"
    );
    assert_eq!(
        json_entry(&fx, &omp, "linear")["headers"]["Authorization"],
        "Bearer ${LINEAR_TOKEN}"
    );
    assert_eq!(
        json_entry(&fx, &pi, "linear")["headers"]["Authorization"],
        "Bearer ${LINEAR_TOKEN}"
    );
    // A client without variable references: the value is left out for the
    // user to paste, never written.
    let github = json_entry(&fx, &antigravity, "github");
    assert_eq!(github["command"], "npx");
    assert!(github["env"].get("GITHUB_PERSONAL_ACCESS_TOKEN").is_none());
    assert_eq!(github["env"]["GITHUB_TOOLSETS"], "repos,issues");
    // Codex forwards the variable by name.
    let codex_text = fx.read(&codex);
    assert!(codex_text.contains("env_vars"), "{codex_text}");
    assert!(codex_text.contains("GITHUB_PERSONAL_ACCESS_TOKEN"));
    // A file with plain entries only is byte for byte the same.
    assert_eq!(std::fs::read(&cursor).unwrap(), before[&cursor]);
    // No file starts Surjection or holds a value.
    for file in files {
        let text = fx.read(file);
        assert!(!text.contains(&launcher), "{}: {text}", file.display());
        assert!(!text.contains("secret get") && !text.contains("secret-header"));
        assert!(!text.contains(LINEAR_VALUE));
        assert!(!text.contains("op://"), "{}: {text}", file.display());
    }
    let mut env: Vec<String> = report.env().into_iter().map(|e| e.name).collect();
    env.sort();
    assert_eq!(
        env,
        ["GITHUB_PAT", "GITHUB_PERSONAL_ACCESS_TOKEN", "LINEAR_TOKEN"]
    );
    assert_eq!(report.manual().len(), 1);
    // Backups of the written files, under the eject id.
    let written = report
        .targets
        .iter()
        .filter(|t| t.outcome == TargetOutcome::Written)
        .count();
    assert_eq!(written, 5, "{report:#?}");
    assert!(report.targets.iter().all(|t| {
        t.outcome != TargetOutcome::Written
            || t.backup
                .as_ref()
                .is_some_and(|b| b.to_string_lossy().contains(&id))
    }));

    // Ownership is gone and the marker keeps applies away.
    assert!(fx.ledger().entries.is_empty(), "{:#?}", fx.ledger());
    assert!(eject::status(&fx.fs, &fx.home).unwrap().unwrap().all());
    let after = snapshot(&files);
    let (report, commit) = fx.apply();
    assert_eq!(report.writes(), 0, "{report:#?}");
    assert!(commit.is_none());
    assert_eq!(snapshot(&files), after);
    assert!(fx.plan().targets.is_empty());
}

#[test]
fn codex_drops_the_forward_only_surject_exec_needed() {
    let fx = fixture();
    // `API_KEY` from the variable `HASS_TOKEN`: Codex cannot rename a
    // forwarded variable, so the entry launches and forwards `HASS_TOKEN`
    // for `surject exec` to read (#57).
    fx.edit("secrets and servers", |tx| {
        tx.write(
            "secrets.toml",
            "schema = 1\n\n[secrets.HASS_TOKEN]\nref = \"env:HASS_TOKEN\"\n",
        )?;
        tx.write(
            "servers/renamed.toml",
            "schema = 1\nid = \"renamed\"\ntransport = \"stdio\"\ncommand = \"hass-mcp\"\n\
             [env]\nAPI_KEY = \"${secret:HASS_TOKEN}\"\n[enable]\nclients = [\"codex\"]\n",
        )
    });
    let (report, _) = fx.apply();
    assert!(report.writes() > 0, "{report:#?}");
    let codex = file_of(&fx, "codex");
    let text = fx.read(&codex);
    assert!(text.contains("env_vars = [\"HASS_TOKEN\"]"), "{text}");

    // Without `surject exec`, Codex forwards the key the server reads, and
    // the variable only exec needed goes.
    let report = run(&fx, execute());
    assert!(report.executed && !report.failed(), "{report:#?}");
    let text = fx.read(&codex);
    assert!(text.contains("env_vars = [\"API_KEY\"]"), "{text}");
    assert!(!text.contains("HASS_TOKEN"), "{text}");
    let env: Vec<String> = report.env().into_iter().map(|e| e.name).collect();
    assert_eq!(env, ["API_KEY"]);
}

#[test]
fn rollback_and_restore_bring_the_files_and_ownership_back() {
    let fx = fixture();
    setup(
        &fx,
        &["claude-code", "omp"],
        &["claude-code"],
        &["claude-code"],
    );
    let files = [fx.claude(), fx.omp()];
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let before = snapshot(&paths);
    let mut ledger_before = fx.ledger().entries;
    ledger_before.sort_by(|a, b| (&a.file, &a.key).cmp(&(&b.file, &b.key)));

    let report = run(&fx, execute());
    assert_ne!(snapshot(&paths), before);
    let env = fx.env.clone();
    let store = fx.store();
    let rolled = eject::rollback(Some(&store), &sx(&fx, &env), None).unwrap();
    assert_eq!(Some(rolled.eject_id), report.eject_id);
    assert_eq!(rolled.restored.len(), 2);
    assert!(rolled.changed_since.is_empty());
    assert_eq!(snapshot(&paths), before);
    let mut ledger_after = fx.ledger().entries;
    ledger_after.sort_by(|a, b| (&a.file, &a.key).cmp(&(&b.file, &b.key)));
    assert_eq!(ledger_after.len(), ledger_before.len());
    for (a, b) in ledger_after.iter().zip(&ledger_before) {
        assert_eq!(
            (&a.file, &a.key, &a.written_hash),
            (&b.file, &b.key, &b.written_hash)
        );
    }
    // Managed again: nothing pending.
    assert!(eject::status(&fx.fs, &fx.home).unwrap().is_none());
    let plan = fx.plan();
    assert!(!plan.has_work(), "{plan:#?}");
    // A rolled-back run is not rolled back twice.
    let err = eject::rollback(Some(&store), &sx(&fx, &env), None).unwrap_err();
    assert_eq!(err.code(), ErrorCode::NotFound);

    // `restore --files <eject-id>` brings the content back too.
    let report = run(&fx, execute());
    assert_ne!(snapshot(&paths), before);
    let restored = restore_files(&fx.ax(), &report.eject_id.unwrap(), None).unwrap();
    assert_eq!(restored.len(), 2);
    assert_eq!(snapshot(&paths), before);
}

#[test]
fn a_file_changed_since_the_eject_is_not_rolled_back() {
    let fx = fixture();
    setup(&fx, &["claude-code"], &[], &[]);
    run(&fx, execute());
    let claude = fx.claude();
    let edited = fx.read(&claude).replace("repos,issues", "repos");
    fx.write(&claude, &edited);
    let env = fx.env.clone();
    let store = fx.store();
    let rolled = eject::rollback(Some(&store), &sx(&fx, &env), None).unwrap();
    assert!(rolled.restored.is_empty());
    assert_eq!(rolled.changed_since, std::slice::from_ref(&claude));
    assert_eq!(fx.read(&claude), edited);
}

#[test]
fn a_read_only_target_is_blocked_and_stays_owned() {
    let fx = fixture();
    setup(&fx, &["claude-code", "omp"], &[], &[]);
    let claude = fx.claude();
    let before = std::fs::read(&claude).unwrap();
    set_readonly(&claude, true);
    if std::fs::OpenOptions::new()
        .write(true)
        .open(&claude)
        .is_ok()
    {
        set_readonly(&claude, false);
        return;
    }
    let report = run(&fx, execute());
    set_readonly(&claude, false);
    let target = report.targets.iter().find(|t| t.file == claude).unwrap();
    assert_eq!(target.outcome, TargetOutcome::Blocked, "{target:#?}");
    assert!(target.read_only.is_some());
    assert!(!report.failed());
    assert_eq!(std::fs::read(&claude).unwrap(), before);
    let ledger = fx.ledger();
    assert!(ledger.entries.iter().any(|row| row.client == "claude-code"));
    assert!(!ledger.entries.iter().any(|row| row.client == "omp"));
    // Writable again: a second eject finishes it.
    let report = run(&fx, execute());
    let target = report.targets.iter().find(|t| t.file == claude).unwrap();
    assert_eq!(target.outcome, TargetOutcome::Written);
    assert!(fx.ledger().entries.is_empty());
}

#[test]
fn a_client_filter_leaves_the_other_clients_managed() {
    let fx = fixture();
    setup(&fx, &["claude-code", "omp"], &[], &[]);
    let claude = fx.claude();
    let omp = fx.omp();
    let omp_before = std::fs::read(&omp).unwrap();
    let options = EjectOptions {
        clients: Some(vec!["claude-code".to_owned()]),
        ..execute()
    };
    let report = run(&fx, options);
    assert!(report.targets.iter().all(|t| t.file == claude));
    assert_eq!(std::fs::read(&omp).unwrap(), omp_before);
    let status = eject::status(&fx.fs, &fx.home).unwrap().unwrap();
    assert!(!status.all());
    assert!(status.covers("claude-code", None));
    assert!(!status.covers("omp", None));
    // A new server reaches omp only.
    let claude_after = std::fs::read(&claude).unwrap();
    fx.put_server(support::stdio(
        "notes",
        &["claude-code", "omp"],
        &["-y", "notes"],
    ));
    let (report, _) = fx.apply();
    assert_eq!(report.writes(), 1, "{report:#?}");
    assert!(fx.read(&omp).contains("notes"));
    assert_eq!(std::fs::read(&claude).unwrap(), claude_after);

    // An unknown client is refused.
    let store = fx.store();
    let err = eject::eject(
        Some(&store),
        &fx.ax(),
        &EjectOptions {
            clients: Some(vec!["nope".to_owned()]),
            ..EjectOptions::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), ErrorCode::UnknownClient);
    // Resuming lets the next apply manage Claude Code again.
    assert_eq!(eject::resume(&fx.fs, &fx.home).unwrap().len(), 1);
    assert!(eject::status(&fx.fs, &fx.home).unwrap().is_none());
}

fn set_readonly(path: &Path, readonly: bool) {
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(readonly);
    std::fs::set_permissions(path, permissions).unwrap();
}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// `repo-conventions` linked into Claude Code's folder, and the agent
/// skill installed there.
fn skills_setup(fx: &Fx, env: &Env) -> (PathBuf, PathBuf) {
    let src = fx.th.root().join("src").join("repo-conventions");
    copy_dir(&fixtures().join("skills").join("repo-conventions"), &src);
    let store = fx.store();
    let sx = sx(fx, env);
    install::install(&store, &sx, &InstallRequest::new(Source::Local(src))).unwrap();
    link::set_enabled(
        &store,
        &sx,
        "repo-conventions",
        &["claude-code".to_owned()],
        true,
        None,
    )
    .unwrap();
    agent::install(&store, &sx, &["claude-code".to_owned()], false).unwrap();
    let dir = fx.th.home().join(".claude").join("skills");
    let skill = dir.join("repo-conventions");
    let agent_skill = dir.join(agent::SKILL_ID);
    assert!(is_link(&skill));
    assert!(agent_skill.exists());
    (skill, agent_skill)
}

#[test]
fn linked_skills_become_copies_and_the_agent_skill_goes() {
    let fx = fixture();
    let env = fx.env.clone();
    let (skill, agent_skill) = skills_setup(&fx, &env);
    let store = fx.store();
    let content = skill_store::content_dir(&store, "repo-conventions").unwrap();
    let files = read_folder(&fx.fs, &content).unwrap();

    let plan = run(&fx, EjectOptions::default());
    let action = |report: &EjectReport, path: &Path| {
        report
            .skills
            .iter()
            .find(|s| s.path == path)
            .map(|s| s.action)
    };
    assert_eq!(action(&plan, &skill), Some(SkillAction::Copy));
    assert_eq!(action(&plan, &agent_skill), Some(SkillAction::Remove));
    assert!(is_link(&skill));

    let report = run(&fx, execute());
    assert!(!report.failed(), "{report:#?}");
    assert!(!is_link(&skill) && skill.is_dir());
    assert_eq!(read_folder(&fx.fs, &skill).unwrap(), files);
    assert!(!agent_skill.exists());
    // The store keeps its content; nothing is owned any more.
    assert!(content.join("SKILL.md").exists());
    let ledger = SkillLedger::load(&fx.fs, &fx.home.state_dir()).unwrap();
    assert!(ledger.links.is_empty());
    // A skill sync leaves the handed-back folders alone.
    let sync = link::sync(&store, &sx(&fx, &env)).unwrap();
    assert!(sync.results.is_empty(), "{sync:#?}");
    assert!(!agent_skill.exists());

    // Rollback: links and the agent skill come back through the sync.
    let rolled = eject::rollback(Some(&store), &sx(&fx, &env), None).unwrap();
    assert!(rolled.skills.is_some());
    assert!(is_link(&skill), "{rolled:#?}");
    assert!(agent_skill.exists());
}

#[test]
fn the_agent_skill_can_be_kept() {
    let fx = fixture();
    let env = fx.env.clone();
    let (_, agent_skill) = skills_setup(&fx, &env);
    let report = run(
        &fx,
        EjectOptions {
            keep_agent_skill: true,
            ..execute()
        },
    );
    assert!(!report.failed(), "{report:#?}");
    assert!(agent_skill.is_dir() && !is_link(&agent_skill));
    assert!(agent_skill.join("SKILL.md").exists());
}

fn hooked(hooks: eject::EjectHooks) -> EjectOptions {
    EjectOptions { hooks, ..execute() }
}

#[test]
fn a_run_stopped_midway_is_journaled_and_rolled_back() {
    let fx = fixture();
    setup(&fx, &["claude-code", "omp"], &[], &[]);
    let files = [fx.claude(), fx.omp()];
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let before = snapshot(&paths);
    let ledger_before = fx.ledger();

    let store = fx.store();
    let stopped = eject::eject(
        Some(&store),
        &fx.ax(),
        &hooked(eject::EjectHooks {
            crash_after_files: Some(1),
            ..Default::default()
        }),
    );
    assert!(stopped.is_err());
    // One file was written and journaled; the ledger was never saved.
    assert_ne!(snapshot(&paths), before);
    assert_eq!(fx.ledger(), ledger_before);
    let record = eject::EjectFile::load(&fx.fs, &fx.home.state_dir()).unwrap();
    let stopped = record.runs.last().unwrap();
    assert!(!stopped.finished);
    assert_eq!(stopped.files.len(), 1);
    let status = eject::status(&fx.fs, &fx.home).unwrap().unwrap();
    assert_eq!(
        status.unfinished().map(|r| r.id.as_str()),
        Some(stopped.id.as_str())
    );
    // Ejecting again is refused until the stopped run is rolled back.
    let plan = run_plan(&fx);
    assert_eq!(plan.unfinished.as_deref(), Some(stopped.id.as_str()));
    let err = eject::eject(Some(&store), &fx.ax(), &execute()).unwrap_err();
    assert_eq!(err.code(), ErrorCode::UnfinishedApply);

    let env = fx.env.clone();
    let rolled = eject::rollback(Some(&store), &sx(&fx, &env), None).unwrap();
    assert_eq!(rolled.restored.len(), 1);
    assert!(rolled.errors.is_empty());
    assert_eq!(snapshot(&paths), before);
    assert_eq!(fx.ledger().entries.len(), ledger_before.entries.len());
    assert!(eject::status(&fx.fs, &fx.home).unwrap().is_none());
    assert!(!fx.plan().has_work());
    // And a new eject runs.
    assert!(!run(&fx, execute()).failed());
}

fn run_plan(fx: &Fx) -> EjectReport {
    run(fx, EjectOptions::default())
}

#[test]
fn a_pruned_backup_leaves_the_rollback_open_and_a_retry_finishes_it() {
    let fx = fixture();
    setup(&fx, &["claude-code", "omp"], &[], &[]);
    let files = [fx.claude(), fx.omp()];
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let before = snapshot(&paths);
    run(&fx, execute());
    let record = eject::EjectFile::load(&fx.fs, &fx.home.state_dir()).unwrap();
    let pruned = record.runs.last().unwrap().files[0].clone();
    let backup = PathBuf::from(pruned.backup.unwrap());
    let saved = std::fs::read(&backup).unwrap();
    std::fs::remove_file(&backup).unwrap();

    let env = fx.env.clone();
    let store = fx.store();
    let rolled = eject::rollback(Some(&store), &sx(&fx, &env), None).unwrap();
    assert_eq!(rolled.errors.len(), 1, "{rolled:#?}");
    assert_eq!(rolled.errors[0].0, PathBuf::from(&pruned.file));
    assert_eq!(rolled.restored.len(), 1);
    // Still active: the rollback can be run again.
    assert!(eject::status(&fx.fs, &fx.home).unwrap().is_some());
    std::fs::write(&backup, saved).unwrap();
    let rolled = eject::rollback(Some(&store), &sx(&fx, &env), None).unwrap();
    // The file restored the first time counts as restored.
    assert_eq!(rolled.restored.len(), 2, "{rolled:#?}");
    assert!(rolled.errors.is_empty() && rolled.changed_since.is_empty());
    assert_eq!(snapshot(&paths), before);
    assert!(eject::status(&fx.fs, &fx.home).unwrap().is_none());
    assert!(!fx.plan().has_work());
}

#[test]
fn a_failed_move_keeps_the_skill_link_and_its_ownership() {
    let fx = fixture();
    let env = fx.env.clone();
    let (skill, _) = skills_setup(&fx, &env);
    let report = run(
        &fx,
        hooked(eject::EjectHooks {
            fail_skill_move: true,
            ..Default::default()
        }),
    );
    let failed = report.skills.iter().find(|s| s.path == skill).unwrap();
    assert!(!failed.done && failed.error.is_some(), "{failed:#?}");
    assert!(report.failed());
    assert!(is_link(&skill));
    assert!(skill.join("SKILL.md").exists());
    let still = report.still_needs_surjection();
    assert!(
        still
            .iter()
            .any(|s| s.reason == eject::StillReason::SkillLink && s.file == skill)
    );
    let ledger = SkillLedger::load(&fx.fs, &fx.home.state_dir()).unwrap();
    assert!(ledger.get(&skill).is_some());
    let dir = skill.parent().unwrap();
    let leftovers: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("surjection-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn one_variable_name_for_two_secrets_is_a_conflict() {
    let fx = fixture();
    let secrets = "schema = 1\n\n[secrets.OPENAI]\nref = \"op://Vault/openai/key\"\nenv_name = \
                   \"API_KEY\"\n\n[secrets.ANTHROPIC]\nref = \"op://Vault/anthropic/key\"\n\
                   env_name = \"API_KEY\"\n";
    let server = |id: &str, alias: &str| {
        format!(
            "schema = 1\nid = \"{id}\"\ntransport = \"stdio\"\ncommand = \"{id}-mcp\"\n[env]\n\
             API_KEY = \"${{secret:{alias}}}\"\n[enable]\nclients = [\"claude-code\"]\n"
        )
    };
    fx.edit("conflict", |tx| {
        tx.write("secrets.toml", secrets)?;
        tx.write("servers/alpha.toml", server("alpha", "OPENAI"))?;
        tx.write("servers/beta.toml", server("beta", "ANTHROPIC"))
    });
    fx.apply();
    let report = run(&fx, execute());
    let conflicts = report.conflicts();
    assert_eq!(conflicts.len(), 1, "{report:#?}");
    assert_eq!(conflicts[0].name, "API_KEY");
    assert_eq!(conflicts[0].secrets, ["OPENAI", "ANTHROPIC"]);
    assert_eq!(report.env().len(), 1);
    let manual = report.manual();
    assert_eq!(manual.len(), 1);
    assert_eq!(manual[0].entry, "beta");
    assert_eq!(manual[0].secret.conflicts_with.as_deref(), Some("API_KEY"));
    let claude = fx.claude();
    assert_eq!(
        json_entry(&fx, &claude, "alpha")["env"]["API_KEY"],
        "${API_KEY}"
    );
    assert!(
        json_entry(&fx, &claude, "beta")["env"]
            .get("API_KEY")
            .is_none()
    );
}

#[test]
fn a_missing_project_folder_is_blocked_and_stays_owned() {
    use surjection_core::apply::ledger::{EntryKind, Ledger, LedgerEntry, Origin};
    use surjection_core::model::applied::Scope;
    let fx = fixture();
    setup(&fx, &["claude-code"], &[], &[]);
    let state = fx.home.state_dir();
    let mut ledger = Ledger::load(&fx.fs, &state).unwrap();
    let gone = fx.th.projects().join("unplugged").join(".mcp.json");
    ledger.upsert(LedgerEntry {
        kind: EntryKind::McpEntry,
        client: "claude-code".to_owned(),
        scope: Scope::Project,
        project_id: Some("unplugged".to_owned()),
        file: gone.to_string_lossy().into_owned(),
        container: "/mcpServers".to_owned(),
        key: "github".to_owned(),
        server_id: Some("github".to_owned()),
        origin: Some(Origin::Created),
        written_hash: None,
        written_at: None,
        store_commit: None,
        delivery: Some("launch".to_owned()),
        extra: serde_json::Map::new(),
    });
    ledger.save(&fx.fs, &state).unwrap();
    let report = run(&fx, execute());
    let target = report.targets.iter().find(|t| t.file == gone).unwrap();
    assert_eq!(target.outcome, TargetOutcome::Blocked, "{target:#?}");
    assert_eq!(target.error.as_ref().unwrap().code(), ErrorCode::NotFound);
    assert!(
        report
            .still_needs_surjection()
            .iter()
            .any(|s| s.file == gone && s.reason == eject::StillReason::Blocked)
    );
    assert!(
        fx.ledger()
            .entries
            .iter()
            .any(|row| row.project_id.as_deref() == Some("unplugged"))
    );
}
