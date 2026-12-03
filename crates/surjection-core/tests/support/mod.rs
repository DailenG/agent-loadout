//! Shared fixture of the apply tests: a `TempHome` with a store in
//! `<root>/lh`, a `RootedFs`, and helpers to edit the store without applying
//! (review mode), apply, and inspect plans, files and the ledger.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use surjection_core::adapters::detect::NoRegistry;
use surjection_core::apply::ledger::Ledger;
use surjection_core::apply::{
    self, ApplyEnv, ApplyReport, ApplyRequest, EntryPlan, Plan, PlanOptions,
};
use surjection_core::layering::{self, Project, TrustStore};
use surjection_core::model::TomlDocument;
use surjection_core::model::applied::ApplyTrigger;
use surjection_core::model::clients::ClientSelection;
use surjection_core::model::server::{Enable, Server, Transport};
use surjection_core::paths::{SurjectionHome, surjection_home};
use surjection_core::secrets::delivery::DeliveryEnv;
use surjection_core::store::{
    CommitId, LogEntry, LogFilter, Operation, Store, Transaction, server_path,
};
use surjection_core::{CoreError, Env, Os};
use surjection_testkit::{MemKeyring, RootedFs, TempHome};

pub const CLIENT: &str = "surjection-test/0.0.0";

static NO_REGISTRY: NoRegistry = NoRegistry;

pub fn host_os() -> Os {
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Linux
    }
}

/// The fake `surject` binary path of a temp home.
pub fn launcher(th: &TempHome) -> PathBuf {
    th.bin()
        .join(format!("surject{}", std::env::consts::EXE_SUFFIX))
}

/// A stdio server enabled for `clients`.
pub fn stdio(id: &str, clients: &[&str], args: &[&str]) -> Server {
    let mut server = Server::new(id);
    server.body.transport = Some(Transport::Stdio);
    server.body.command = Some("npx".to_owned());
    server.body.args = Some(args.iter().map(|arg| (*arg).to_owned()).collect());
    if !clients.is_empty() {
        server.enable = Some(Enable {
            clients: Some(ClientSelection::List(
                clients.iter().map(|client| (*client).to_owned()).collect(),
            )),
            ..Enable::default()
        });
    }
    server
}

pub struct Fx {
    pub th: TempHome,
    pub env: Env,
    pub fs: RootedFs,
    pub home: SurjectionHome,
    /// The in-memory keyring every apply uses.
    pub keyring: Arc<MemKeyring>,
    /// No `op` on `PATH` (the env has no `PATH`): 1Password is not found.
    pub delivery: DeliveryEnv,
}

impl Fx {
    pub fn new() -> Self {
        let th = TempHome::new();
        let env = th.env_builder(host_os()).hostname("test-desk").build();
        let fs = th.fs();
        let home = surjection_home(&env, &fs, Some(&th.root().join("lh"))).unwrap();
        let keyring = Arc::new(MemKeyring::new());
        let delivery = DeliveryEnv::new(Some(launcher(&th)), keyring.clone());
        Self {
            th,
            env,
            fs,
            home,
            keyring,
            delivery,
        }
    }

    pub fn store(&self) -> Store<'_> {
        Store::open_or_init(&self.env, &self.fs, &self.home, CLIENT).unwrap()
    }

    pub fn ax(&self) -> ApplyEnv<'_> {
        ApplyEnv {
            env: &self.env,
            fs: &self.fs,
            home: &self.home,
            registry: &NO_REGISTRY,
            delivery: &self.delivery,
        }
    }

    /// The launcher path entries start (`<root>/bin/surject`, never run).
    pub fn launcher(&self) -> String {
        launcher(&self.th).to_string_lossy().into_owned()
    }

    /// `~/.claude.json`.
    pub fn claude(&self) -> PathBuf {
        self.th.home().join(".claude.json")
    }

    /// `~/.omp/agent/mcp.json`.
    pub fn omp(&self) -> PathBuf {
        self.th.home().join(".omp").join("agent").join("mcp.json")
    }

    pub fn read(&self, path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    pub fn write(&self, path: &Path, text: &str) {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }

    /// A store commit that does not apply (review mode).
    pub fn edit(
        &self,
        summary: &str,
        f: impl FnOnce(&mut Transaction<'_>) -> Result<(), CoreError>,
    ) -> Option<CommitId> {
        self.store()
            .transaction(Operation::new("test.edit", summary), f)
            .unwrap()
            .commit
    }

    /// Adds or replaces a server, without applying.
    pub fn put_server(&self, server: Server) -> Option<CommitId> {
        let relative = server_path(&server.id).unwrap();
        let text = TomlDocument::new(server).to_text().unwrap();
        self.edit("put server", |tx| tx.write(&relative, text))
    }

    pub fn remove_server(&self, id: &str) -> Option<CommitId> {
        self.edit("remove server", |tx| tx.remove_server(id))
    }

    /// A standalone apply run (review trigger).
    pub fn apply(&self) -> (ApplyReport, Option<CommitId>) {
        self.apply_with(PlanOptions::default())
    }

    pub fn apply_with(&self, options: PlanOptions) -> (ApplyReport, Option<CommitId>) {
        let request = ApplyRequest {
            options,
            trigger: ApplyTrigger::Review,
        };
        apply::run(&self.store(), &self.ax(), &request).unwrap()
    }

    /// An instant-mode edit: the change and its apply in one commit.
    pub fn instant(
        &self,
        summary: &str,
        f: impl FnOnce(&mut Transaction<'_>) -> Result<(), CoreError>,
    ) -> (ApplyReport, Option<CommitId>) {
        let store = self.store();
        let ax = self.ax();
        let committed = store
            .transaction(Operation::new("test.edit", summary), |tx| {
                f(tx)?;
                let request = ApplyRequest {
                    options: PlanOptions::default(),
                    trigger: ApplyTrigger::Instant,
                };
                apply::apply_in(tx, &ax, &request)
            })
            .unwrap();
        (committed.value, committed.commit)
    }

    pub fn plan(&self) -> Plan {
        self.plan_with(&PlanOptions::default())
    }

    pub fn plan_with(&self, options: &PlanOptions) -> Plan {
        let store = self.store();
        apply::preview(Some(&store), &self.ax(), options).unwrap()
    }

    pub fn ledger(&self) -> Ledger {
        Ledger::load(&self.fs, &self.home.state_dir()).unwrap()
    }

    pub fn log(&self) -> Vec<LogEntry> {
        self.store().log(&LogFilter::default()).unwrap()
    }

    pub fn commit_count(&self) -> usize {
        self.log().len()
    }

    pub fn machine_id(&self) -> String {
        surjection_core::store::Machine::load(&self.fs, &self.home.state_dir())
            .unwrap()
            .unwrap()
            .id
    }

    /// A project folder `<root>/projects/<name>` holding a copy of
    /// `fixtures/projects/<fixture>`.
    pub fn project_from(&self, fixture: &str, name: &str) -> PathBuf {
        let root = self.th.projects().join(name);
        copy_dir(&fixtures().join("projects").join(fixture), &root);
        root
    }

    /// Writes `<P>/.surjection/<file>`.
    pub fn manifest(&self, root: &Path, file: &str, text: &str) {
        self.write(
            &layering::manifest::manifest_dir(&self.fs, root).join(file),
            text,
        );
    }

    /// Makes this machine know exactly `projects` (id, folder), without
    /// applying.
    pub fn know_projects(&self, projects: &[(&str, &Path)]) {
        self.store();
        let machine = self.machine_id();
        let mut text = format!(
            "schema = 1\nmachine_id = \"{machine}\"\nlabel = \"test-desk\"\nos = \"{}\"\n",
            host_os().as_str()
        );
        for (id, root) in projects {
            let path = toml::Value::String(root.to_string_lossy().into_owned());
            text.push_str(&format!("\n[projects.{id}]\npath = {path}\n"));
        }
        self.edit("projects", |tx| {
            tx.write(&format!("machines/{machine}.toml"), text)
        });
    }

    /// Trusts the manifests `root` holds now.
    pub fn trust(&self, root: &Path) {
        let project = Project::load(&self.fs, root).unwrap().unwrap();
        let state = self.home.state_dir();
        let mut store = TrustStore::load(&self.fs, &state).unwrap();
        store.trust(&project);
        store.save(&self.fs, &state).unwrap();
    }
}

/// The repository's `fixtures/` folder.
pub fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("fixtures")
}

/// Copies the tree `from` into `to`.
pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// A git repository in `root` (no commits).
pub fn git_init(root: &Path) -> git2::Repository {
    git2::Repository::init(root).unwrap()
}

/// Stages `relative` (a `/`-separated path under the work tree) and commits
/// the index.
pub fn git_commit(repo: &git2::Repository, relative: &str) {
    let mut index = repo.index().unwrap();
    index.add_path(Path::new(relative)).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let signature =
        git2::Signature::new("test", "test@example.invalid", &git2::Time::new(0, 0)).unwrap();
    let parents: Vec<git2::Commit<'_>> = repo
        .head()
        .ok()
        .and_then(|head| head.peel_to_commit().ok())
        .into_iter()
        .collect();
    let parents: Vec<&git2::Commit<'_>> = parents.iter().collect();
    repo.commit(
        Some("HEAD"),
        &signature,
        &signature,
        "fixture",
        &tree,
        &parents,
    )
    .unwrap();
}

/// The plan of entry `name` in `file`.
pub fn entry<'a>(plan: &'a Plan, file: &Path, name: &str) -> &'a EntryPlan {
    plan.targets
        .iter()
        .filter(|target| target.file == file)
        .flat_map(|target| &target.entries)
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("no entry {name:?} for {} in {plan:#?}", file.display()))
}

/// The result entry `name` in `file` of an apply report.
pub fn result_entry<'a>(report: &'a ApplyReport, file: &Path, name: &str) -> &'a EntryPlan {
    report
        .targets
        .iter()
        .filter(|target| target.file == file)
        .flat_map(|target| &target.entries)
        .find(|entry| entry.name == name)
        .unwrap_or_else(|| panic!("no entry {name:?} for {}", file.display()))
}

/// The JSON object of `mcpServers.<name>` in a file, if any.
pub fn json_entry(text: &str, name: &str) -> Option<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_str(text).unwrap();
    value.get("mcpServers")?.get(name).cloned()
}
