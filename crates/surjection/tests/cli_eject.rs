//! `surject eject` (M57): the plan as JSON (`--dry-run`), the confirmation
//! without `--yes` (exit 4, nothing written), the run's JSON, the note
//! `apply` prints afterwards, `rollback` of an eject run and `--resume`.
//! Every process runs with `TempHome::command` (cleared environment,
//! `PATH` = the temp `bin/` holding the `op` stub).

use std::path::PathBuf;
use std::process::{Output, Stdio};

use serde_json::Value;
use surjection_testkit::TempHome;
use surjection_testkit::op_stub::OpStub;

const BIN: &str = env!("CARGO_BIN_EXE_surject");
const ITEM: &str = "op://Example Vault/Fake PAT/credential";
const ITEM_VALUE: &str = "fake-item-value-0001";

struct Cli {
    th: TempHome,
    home: PathBuf,
}

impl Cli {
    fn new() -> Self {
        let th = TempHome::new();
        let home = th.root().join("lh");
        Self { th, home }
    }

    fn run(&self, args: &[&str]) -> Output {
        self.th
            .command(BIN)
            .arg("--home")
            .arg(&self.home)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("run surjection")
    }

    fn json(&self, args: &[&str]) -> (i32, Value) {
        let output = self.run(&[&["--json"], args].concat());
        let doc = serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
            panic!(
                "{args:?}: stdout is not JSON ({err}):\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        });
        (output.status.code().unwrap(), doc)
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (code, doc) = self.json(args);
        assert_eq!(code, 0, "{args:?}: {doc:#}");
        doc
    }

    fn claude(&self) -> PathBuf {
        self.th.home().join(".claude.json")
    }

    fn github(&self) -> Value {
        let text = std::fs::read_to_string(self.claude()).unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        doc["mcpServers"]["github"].clone()
    }

    /// A Claude Code entry started through `surject exec` with a 1Password
    /// reference.
    fn launched(&self) -> OpStub {
        let mut stub = OpStub::install(&self.th.bin());
        stub.add_item(ITEM, ITEM_VALUE);
        self.ok(&["secrets", "set", "GITHUB_PAT", "--ref", ITEM]);
        self.ok(&[
            "server",
            "add",
            "github",
            "--env",
            "GITHUB_PERSONAL_ACCESS_TOKEN=${secret:GITHUB_PAT}",
            "--client",
            "claude-code",
            "--",
            "npx",
            "-y",
            "@modelcontextprotocol/server-github",
        ]);
        assert_eq!(self.github()["args"][0], "exec");
        stub
    }
}

#[test]
fn eject_plans_confirms_runs_and_rolls_back() {
    let cli = Cli::new();
    let _stub = cli.launched();
    let before = std::fs::read(cli.claude()).unwrap();

    // The plan: nothing written.
    let plan = cli.ok(&["eject", "--dry-run"]);
    assert_eq!(plan["schema"], 1);
    assert_eq!(plan["dry_run"], true);
    assert_eq!(plan["eject_id"], Value::Null);
    assert_eq!(plan["all"], true);
    let target = &plan["targets"][0];
    assert_eq!(target["outcome"], "planned");
    assert_eq!(target["written"], false);
    assert_eq!(target["clients"][0], "claude-code");
    let entry = &target["entries"][0];
    assert_eq!(entry["name"], "github");
    assert_eq!(entry["action"], "rewrite");
    assert_eq!(entry["needs_env"][0]["name"], "GITHUB_PAT");
    assert_eq!(entry["needs_env"][0]["secret"], "GITHUB_PAT");
    assert_eq!(entry["needs_manual_secret"].as_array().unwrap().len(), 0);
    assert_eq!(plan["env"][0]["name"], "GITHUB_PAT");
    assert_eq!(plan["env"][0]["entries"][0], "claude-code: github");
    assert_eq!(plan["resume_command"], "surject eject --resume");
    assert_eq!(std::fs::read(cli.claude()).unwrap(), before);

    // Without --yes and without a terminal: exit 4, nothing written.
    let (code, doc) = cli.json(&["eject"]);
    assert_eq!(code, 4, "{doc:#}");
    assert_eq!(doc["error"]["code"], "confirmation_required");
    assert_eq!(std::fs::read(cli.claude()).unwrap(), before);

    // The run.
    let done = cli.ok(&["--yes", "eject"]);
    assert_eq!(done["dry_run"], false);
    assert_eq!(done["failed"], false);
    let id = done["eject_id"].as_str().unwrap().to_owned();
    assert_eq!(done["targets"][0]["outcome"], "written");
    assert!(done["targets"][0]["backup"].is_string());
    let github = cli.github();
    assert_eq!(github["command"], "npx");
    assert_eq!(github["args"][0], "-y");
    assert_eq!(
        github["env"]["GITHUB_PERSONAL_ACCESS_TOKEN"],
        "${GITHUB_PAT}"
    );
    let text = std::fs::read_to_string(cli.claude()).unwrap();
    assert!(!text.contains(ITEM_VALUE) && !text.contains("op://"));

    // Apply leaves the handed-back file alone, and says why.
    let ejected = std::fs::read(cli.claude()).unwrap();
    let output = cli.run(&["--json", "apply"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("not managing this machine"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(std::fs::read(cli.claude()).unwrap(), ejected);

    // `rollback last` rolls the eject back.
    let rolled = cli.ok(&["rollback", "last"]);
    assert_eq!(rolled["rolled_back_eject"], id.as_str());
    assert_eq!(rolled["restored"].as_array().unwrap().len(), 1);
    assert_eq!(std::fs::read(cli.claude()).unwrap(), before);
    let status = cli.run(&["status"]);
    assert!(!String::from_utf8_lossy(&status.stderr).contains("not managing"));
}

#[test]
fn resume_lets_apply_manage_again() {
    let cli = Cli::new();
    let _stub = cli.launched();
    cli.ok(&["--yes", "eject", "--client", "claude-code"]);
    let resumed = cli.ok(&["eject", "--resume"]);
    assert_eq!(resumed["resumed"], 1);
    let resumed = cli.ok(&["eject", "--resume"]);
    assert_eq!(resumed["resumed"], 0);
    // The ejected entry is foreign now and differs from the store: apply
    // asks (exit 4) and leaves it.
    let ejected = std::fs::read(cli.claude()).unwrap();
    let (code, _) = cli.json(&["apply"]);
    assert_eq!(code, 4);
    assert_eq!(std::fs::read(cli.claude()).unwrap(), ejected);
}

#[test]
fn an_unknown_client_is_refused() {
    let cli = Cli::new();
    let (code, doc) = cli.json(&["eject", "--dry-run", "--client", "nope"]);
    assert_eq!(code, 1, "{doc:#}");
    assert_eq!(doc["error"]["code"], "unknown_client");
}

#[test]
fn a_failed_import_leaves_the_machine_ejected() {
    let cli = Cli::new();
    let _stub = cli.launched();
    cli.ok(&["--yes", "eject"]);
    // An import that takes nothing back (no such foreign entry) leaves the
    // eject as it was, like one that fails.
    let (_, doc) = cli.json(&["import", "no-such-entry"]);
    assert!(
        doc["imported"].as_array().is_none_or(Vec::is_empty),
        "{doc:#}"
    );
    let status = cli.run(&["status"]);
    assert!(
        String::from_utf8_lossy(&status.stderr).contains("not managing this machine"),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
}

#[test]
fn the_result_lists_what_still_needs_surjection() {
    let cli = Cli::new();
    let _stub = cli.launched();
    let done = cli.ok(&["--yes", "eject"]);
    // Everything was handed back: nothing still needs Surjection.
    assert_eq!(done["still_needs_surjection"].as_array().unwrap().len(), 0);
    assert_eq!(done["conflicts"].as_array().unwrap().len(), 0);
    assert_eq!(done["unfinished"], Value::Null);
    let text = cli.run(&["--yes", "eject"]);
    let out = String::from_utf8_lossy(&text.stdout);
    assert!(out.contains("To remove Surjection completely"), "{out}");
}
