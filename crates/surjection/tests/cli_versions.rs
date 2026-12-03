//! A data folder written by a newer Surjection (M56): every command fails early
//! with `unsupported_schema` and leaves the folder as it was.

use std::path::PathBuf;
use std::process::Output;

use serde_json::Value;
use surjection_testkit::TempHome;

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
            .command(env!("CARGO_BIN_EXE_surject"))
            .arg("--home")
            .arg(&self.home)
            .args(args)
            .output()
            .expect("run surjection")
    }
}

/// Every file below `dir` with its bytes, sorted by path.
fn snapshot(dir: &std::path::Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            snapshot(&path, files);
        } else {
            files.push((path.clone(), std::fs::read(&path).unwrap()));
        }
    }
}

#[test]
fn every_command_refuses_a_newer_data_folder() {
    let cli = Cli::new();
    let added = cli.run(&["server", "add", "demo", "--", "npx", "demo-server"]);
    assert_eq!(added.status.code(), Some(0), "{added:?}");
    let server = cli.home.join("store").join("servers").join("demo.toml");
    let text = std::fs::read_to_string(&server).unwrap();
    std::fs::write(&server, text.replacen("schema = 1", "schema = 2", 1)).unwrap();
    let mut before = Vec::new();
    snapshot(&cli.home, &mut before);

    for args in [
        &["--json", "status"][..],
        &["--json", "server", "ls"],
        &["--json", "history"],
        &["--json", "doctor"],
        &["--json", "server", "add", "other", "--", "npx", "other"],
    ] {
        let output = cli.run(args);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        let doc: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|err| panic!("{args:?}: {err}: {output:?}"));
        assert_eq!(doc["error"]["code"], "unsupported_schema", "{args:?}");
        assert_eq!(
            doc["error"]["message"],
            "This data folder was written by a newer Surjection (schema 2; this version reads up \
             to 1). Update Surjection."
        );
        assert!(
            doc["error"]["path"]
                .as_str()
                .is_some_and(|path| path.ends_with("demo.toml")),
            "{doc}"
        );
    }

    let output = cli.run(&["status"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error[unsupported_schema]: This data folder was written by a newer"),
        "{stderr}"
    );

    // Logs are not data; everything else is byte for byte as it was.
    let mut after = Vec::new();
    snapshot(&cli.home, &mut after);
    let data = |files: Vec<(PathBuf, Vec<u8>)>| -> Vec<(PathBuf, Vec<u8>)> {
        files
            .into_iter()
            .filter(|(path, _)| !path.starts_with(cli.home.join("logs")))
            .collect()
    };
    assert!(data(after) == data(before), "a refused data folder changed");
}

/// `secret get` and `secret-header` are client hooks, like `exec`: they
/// resolve a reference given on the command line and never survey the data
/// folder, so a newer one does not break a client's server start.
#[test]
fn client_hooks_work_on_a_newer_data_folder() {
    let cli = Cli::new();
    let added = cli.run(&["server", "add", "demo", "--", "npx", "demo-server"]);
    assert_eq!(added.status.code(), Some(0), "{added:?}");
    let identity = cli.home.join("store").join("loadout.toml");
    let text = std::fs::read_to_string(&identity).unwrap();
    std::fs::write(&identity, text.replacen("schema = 1", "schema = 2", 1)).unwrap();

    let output = cli
        .th
        .command(env!("CARGO_BIN_EXE_surject"))
        .arg("--home")
        .arg(&cli.home)
        .args(["secret", "get", "--ref", "env:M56_HOOK_VALUE"])
        .env("M56_HOOK_VALUE", "hook-value")
        .output()
        .expect("run surjection");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "hook-value");

    let refused = cli.run(&["status"]);
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
}
