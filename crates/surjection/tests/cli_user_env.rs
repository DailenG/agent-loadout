//! `surject secrets user-env set|remove|ls` (#58) against the test user
//! environment file (`TempHome::user_env_file`, read by debug builds instead
//! of `HKCU\Environment`) and the test keyring file: nothing here touches
//! the real registry or keyring. Windows only; elsewhere the commands are
//! `not_supported_on_os`.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Output, Stdio};

use serde_json::Value;
use surjection_testkit::TempHome;

const VALUE: &str = "fake-user-env-value-0123456789";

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

    fn run_with(&self, args: &[&str], stdin: Option<&str>) -> Output {
        let mut child = self
            .th
            .command(env!("CARGO_BIN_EXE_surject"))
            .arg("--home")
            .arg(&self.home)
            .args(args)
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("run surject");
        if let Some(text) = stdin {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(text.as_bytes())
                .unwrap();
        }
        child.wait_with_output().unwrap()
    }

    fn json_with(&self, args: &[&str], stdin: Option<&str>) -> (i32, Value) {
        let output = self.run_with(&[&["--json"], args].concat(), stdin);
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            !stdout.contains(VALUE) && !stderr.contains(VALUE),
            "{args:?} printed the value"
        );
        let doc = serde_json::from_str(&stdout).unwrap_or_else(|err| {
            panic!("{args:?}: stdout is not JSON ({err}):\n{stdout}\nstderr:\n{stderr}")
        });
        (output.status.code().unwrap(), doc)
    }

    #[cfg(windows)]
    fn ok(&self, args: &[&str], stdin: Option<&str>) -> Value {
        let (code, doc) = self.json_with(args, stdin);
        assert_eq!(code, 0, "{args:?}: {doc:#}");
        doc
    }

    #[cfg(windows)]
    fn user_env(&self) -> Value {
        std::fs::read_to_string(self.th.user_env_file())
            .map(|text| serde_json::from_str(&text).unwrap())
            .unwrap_or(Value::Null)
    }

    #[cfg(windows)]
    fn keyring(&self) -> Value {
        std::fs::read_to_string(self.th.keyring_file())
            .map(|text| serde_json::from_str(&text).unwrap())
            .unwrap_or(Value::Null)
    }
}

#[cfg(windows)]
#[test]
fn set_check_ls_and_remove_a_user_variable() {
    let cli = Cli::new();
    let doc = cli.ok(
        &[
            "secrets",
            "user-env",
            "set",
            "GITHUB_PAT",
            "--name",
            "GITHUB_TOKEN",
        ],
        Some(&format!("{VALUE}\r\n")),
    );
    assert_eq!(doc["name"], "GITHUB_TOKEN");
    assert_eq!(doc["ref"], "env:GITHUB_TOKEN");
    assert_eq!(doc["replaced"], false);
    assert!(doc["commit"].is_string(), "{doc:#}");
    // The value (without its line break) went to the user environment,
    // followed by one broadcast.
    let vars = cli.user_env();
    assert_eq!(vars["vars"]["GITHUB_TOKEN"], VALUE);
    assert_eq!(vars["broadcasts"], 1);
    // The record in the state folder holds no value.
    let record = std::fs::read_to_string(cli.home.join("state").join("user-env.json")).unwrap();
    assert!(!record.contains(VALUE), "{record}");
    assert!(record.contains("GITHUB_TOKEN") && record.contains("hmac-sha256:"));

    let listed = cli.ok(&["secrets", "ls"], None);
    let alias = &listed["aliases"][0];
    assert_eq!(
        (
            alias["alias"].as_str(),
            alias["ref"].as_str(),
            alias["source"].as_str()
        ),
        (
            Some("GITHUB_PAT"),
            Some("env:GITHUB_TOKEN"),
            Some("machine")
        )
    );
    // `surject` itself never had the variable; check reads the user
    // environment for it.
    let checked = cli.ok(&["secrets", "check", "GITHUB_PAT"], None);
    assert_eq!(checked["aliases"][0]["status"], "resolved", "{checked:#}");

    let variables = cli.ok(&["secrets", "user-env", "ls"], None);
    let variable = &variables["variables"][0];
    assert_eq!(
        (
            variable["name"].as_str(),
            variable["alias"].as_str(),
            variable["state"].as_str()
        ),
        (Some("GITHUB_TOKEN"), Some("GITHUB_PAT"), Some("unchanged"))
    );

    let removed = cli.ok(&["secrets", "user-env", "remove", "GITHUB_PAT"], None);
    assert_eq!(removed["deleted"], true);
    assert_eq!(removed["moved_to_keyring"], false);
    let vars = cli.user_env();
    assert!(vars["vars"].get("GITHUB_TOKEN").is_none(), "{vars:#}");
    assert_eq!(vars["broadcasts"], 2);
    let variables = cli.ok(&["secrets", "user-env", "ls"], None);
    assert_eq!(variables["variables"], Value::Array(Vec::new()));
}

#[cfg(windows)]
#[test]
fn the_value_comes_from_stdin_only() {
    let cli = Cli::new();
    // Nothing piped: refused before anything is written.
    let (code, doc) = cli.json_with(&["secrets", "user-env", "set", "GITHUB_PAT"], None);
    assert_eq!(
        (code, doc["error"]["code"].as_str()),
        (1, Some("invalid_value"))
    );
    assert!(!cli.th.user_env_file().exists());
    // There is no argument for it.
    let usage = cli.run_with(
        &["secrets", "user-env", "set", "GITHUB_PAT", "--value", VALUE],
        None,
    );
    assert_eq!(usage.status.code(), Some(2));
    assert!(!cli.th.user_env_file().exists());
}

#[cfg(windows)]
#[test]
fn a_foreign_variable_needs_overwrite() {
    let cli = Cli::new();
    std::fs::write(
        cli.th.user_env_file(),
        r#"{"vars": {"GITHUB_TOKEN": "someone-elses-value"}, "broadcasts": 0}"#,
    )
    .unwrap();
    let args = [
        "secrets",
        "user-env",
        "set",
        "GITHUB_PAT",
        "--name",
        "GITHUB_TOKEN",
    ];
    let (code, doc) = cli.json_with(&args, Some(VALUE));
    assert_eq!(
        (code, doc["error"]["code"].as_str()),
        (4, Some("confirmation_required")),
        "{doc:#}"
    );
    assert_eq!(
        cli.user_env()["vars"]["GITHUB_TOKEN"],
        "someone-elses-value"
    );

    let doc = cli.ok(&[&args[..], &["--overwrite"]].concat(), Some(VALUE));
    assert_eq!(doc["replaced"], true);
    assert_eq!(cli.user_env()["vars"]["GITHUB_TOKEN"], VALUE);
}

#[cfg(windows)]
#[test]
fn from_the_keyring_and_back() {
    let cli = Cli::new();
    std::fs::write(
        cli.th.keyring_file(),
        format!(r#"{{"surjection/GITHUB_PAT": "{VALUE}"}}"#),
    )
    .unwrap();
    cli.ok(
        &[
            "secrets",
            "set",
            "GITHUB_PAT",
            "--ref",
            "keyring://surjection/GITHUB_PAT",
        ],
        None,
    );
    cli.ok(
        &["secrets", "user-env", "set", "GITHUB_PAT", "--from-keyring"],
        None,
    );
    assert_eq!(cli.user_env()["vars"]["GITHUB_PAT"], VALUE);
    // Moving back: the value goes to the keyring first, then the variable
    // is deleted.
    std::fs::write(cli.th.keyring_file(), "{}").unwrap();
    let removed = cli.ok(
        &[
            "secrets",
            "user-env",
            "remove",
            "GITHUB_PAT",
            "--to-keyring",
        ],
        None,
    );
    assert_eq!(removed["moved_to_keyring"], true);
    assert_eq!(cli.keyring()["surjection/GITHUB_PAT"], VALUE);
    assert!(cli.user_env()["vars"].get("GITHUB_PAT").is_none());
    let listed = cli.ok(&["secrets", "ls"], None);
    assert_eq!(
        listed["aliases"][0]["ref"],
        "keyring://surjection/GITHUB_PAT"
    );
}

#[cfg(windows)]
#[test]
fn a_changed_value_is_removed_only_with_force() {
    let cli = Cli::new();
    cli.ok(&["secrets", "user-env", "set", "GITHUB_PAT"], Some(VALUE));
    std::fs::write(
        cli.th.user_env_file(),
        r#"{"vars": {"GITHUB_PAT": "changed-by-hand"}, "broadcasts": 1}"#,
    )
    .unwrap();
    let (code, doc) = cli.json_with(&["secrets", "user-env", "remove", "GITHUB_PAT"], None);
    assert_eq!(
        (code, doc["error"]["code"].as_str()),
        (4, Some("confirmation_required"))
    );
    let variables = cli.ok(&["secrets", "user-env", "ls"], None);
    assert_eq!(variables["variables"][0]["state"], "changed");
    let removed = cli.ok(
        &["secrets", "user-env", "remove", "GITHUB_PAT", "--force"],
        None,
    );
    assert_eq!(removed["deleted"], true);
}

#[cfg(not(windows))]
#[test]
fn other_oses_are_pointed_to_the_docs() {
    let cli = Cli::new();
    for args in [
        &["secrets", "user-env", "ls"][..],
        &["secrets", "user-env", "remove", "GITHUB_PAT"][..],
    ] {
        let (code, doc) = cli.json_with(args, None);
        assert_eq!(
            (code, doc["error"]["code"].as_str()),
            (1, Some("not_supported_on_os")),
            "{doc:#}"
        );
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("docs/how-to/secrets.md"), "{message}");
    }
    let (code, doc) = cli.json_with(&["secrets", "user-env", "set", "GITHUB_PAT"], Some(VALUE));
    assert_eq!(
        (code, doc["error"]["code"].as_str()),
        (1, Some("not_supported_on_os"))
    );
    assert!(!cli.th.user_env_file().exists());
}
