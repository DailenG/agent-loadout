use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};
use surjection_testkit::TempHome;

fn surjection(th: &TempHome, args: &[&str]) -> Output {
    th.command(env!("CARGO_BIN_EXE_surject"))
        .args(args)
        .output()
        .expect("run surjection")
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON ({err}):\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn s(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn host_os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// The default `SURJECTION_HOME` for the host OS inside a `TempHome::command`.
fn host_default_home(th: &TempHome) -> PathBuf {
    if cfg!(windows) {
        th.local_appdata().join("Surjection")
    } else if cfg!(target_os = "macos") {
        th.home()
            .join("Library")
            .join("Application Support")
            .join("Surjection")
    } else {
        th.xdg().join("data").join("surjection")
    }
}

fn expected_paths(th: &TempHome, home: &Path, source: &str) -> Value {
    let (local, roaming) = if cfg!(windows) {
        (json!(s(&th.local_appdata())), json!(s(&th.appdata())))
    } else {
        (Value::Null, Value::Null)
    };
    json!({
        "os": host_os(),
        "profile": s(&th.home()),
        "local_app_data": local,
        "roaming_app_data": roaming,
        "surjection_home": s(home),
        "surjection_home_source": source,
        "store": s(&home.join("store")),
        "state": s(&home.join("state")),
        "backups": s(&home.join("backups")),
        "cache": s(&home.join("cache")),
        "imports": s(&home.join("imports")),
        "logs": s(&home.join("logs")),
    })
}

#[test]
fn version_prints_binary_name_and_version() {
    let th = TempHome::new();
    let output = surjection(&th, &["--version"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim_end(),
        format!("surject {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn doctor_paths_json_reports_flag_home_and_layout() {
    let th = TempHome::new();
    let home = th.root().join("data").join("lh");
    let home_arg = s(&home);

    // `--json` and `--home` are global: accepted before or after the subcommand.
    for args in [
        vec!["--home", &home_arg, "doctor", "--paths", "--json"],
        vec!["--json", "doctor", "--paths", "--home", &home_arg],
    ] {
        let output = surjection(&th, &args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        assert_eq!(
            stdout_json(&output),
            json!({
                "schema": 1,
                "paths": expected_paths(&th, &home, "flag"),
                "findings": [],
            }),
            "{args:?}"
        );
    }
    assert!(!home.exists(), "doctor must not create SURJECTION_HOME");
}

#[test]
fn doctor_default_home_uses_os_folders() {
    let th = TempHome::new();
    let mut command = th.command(env!("CARGO_BIN_EXE_surject"));
    command.args(["doctor", "--paths", "--json"]);
    if cfg!(windows) {
        // A Git Bash style HOME must not move the profile or the data dir.
        command.env("HOME", th.root().join("gitbash-home"));
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        stdout_json(&output)["paths"],
        expected_paths(&th, &host_default_home(&th), "default")
    );
}

#[test]
fn doctor_honors_surjection_home_var() {
    let th = TempHome::new();
    let home = th.root().join("from-env");
    let output = th
        .command(env!("CARGO_BIN_EXE_surject"))
        .args(["doctor", "--paths", "--json"])
        .env("SURJECTION_HOME", &home)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        stdout_json(&output)["paths"],
        expected_paths(&th, &home, "env")
    );
}

#[test]
fn doctor_reports_sync_root_detected() {
    let th = TempHome::new();
    let sync = th.root().join("Sync");
    std::fs::create_dir_all(sync.join(".sync")).unwrap();
    std::fs::write(sync.join(".sync").join("ID"), b"").unwrap();
    let home = s(&sync.join("surjection"));

    let output = surjection(&th, &["--home", &home, "doctor", "--json"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        stdout_json(&output),
        json!({
            "schema": 1,
            "findings": [{
                "code": "sync_root_detected",
                "severity": "warning",
                "kind": "resilio",
                "root": s(&sync),
            }],
        })
    );

    let output = surjection(&th, &["--home", &home, "doctor"]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("warning[sync_root_detected]") && text.contains("Resilio Sync"),
        "{text}"
    );
}

#[test]
fn relative_surjection_home_var_fails_with_invalid_path() {
    let th = TempHome::new();
    let output = th
        .command(env!("CARGO_BIN_EXE_surject"))
        .args(["doctor", "--json"])
        .env("SURJECTION_HOME", "relative")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let doc = stdout_json(&output);
    assert_eq!(doc["schema"], 1);
    assert_eq!(doc["error"]["code"], "invalid_path");
    assert_eq!(doc["error"]["path"], "relative");
}

/// Every spelling of `path` output could carry.
fn spellings(path: &Path) -> Vec<String> {
    let native = s(path);
    vec![
        native.replace('\\', "/"),
        native.replace('\\', "\\\\"),
        native,
    ]
}

#[test]
fn commands_are_logged_and_doctor_report_is_redacted() {
    let th = TempHome::new();
    let home = th.root().join("data");
    std::fs::create_dir_all(&home).unwrap();
    let home_arg = s(&home);
    let run = |args: &[&str]| {
        th.command(env!("CARGO_BIN_EXE_surject"))
            .args(args)
            .env("MY_API_TOKEN", "cli-env-secret-4711")
            .output()
            .expect("run surjection")
    };

    let output = run(&["--home", &home_arg, "history"]);
    assert!(output.status.success(), "{output:?}");
    let output = run(&["--home", &home_arg, "show", "no-such-commit"]);
    assert!(!output.status.success(), "{output:?}");

    let log = std::fs::read_to_string(home.join("logs").join("surjection.log")).unwrap();
    assert!(log.contains(" cli pid="), "{log}");
    assert!(log.contains("command.start name=history"), "{log}");
    assert!(
        log.contains("command.end name=history outcome=ok duration_ms="),
        "{log}"
    );
    assert!(
        log.contains("command.end name=show outcome=error code="),
        "{log}"
    );
    assert!(
        !log.contains("no-such-commit"),
        "arguments are never logged: {log}"
    );

    let output = run(&["--home", &home_arg, "doctor", "--report"]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    for section in [
        "# Surjection diagnostic report",
        "## Version",
        "## Data folder",
        "## Clients",
        "## Counts",
        "## Scanners",
        "## Online catalogs",
        "## Recent error codes",
        "## Recent log lines",
    ] {
        assert!(text.contains(section), "{section} missing:\n{text}");
    }
    assert!(
        text.contains(&format!(
            "Program: surject-cli/{}",
            env!("CARGO_PKG_VERSION")
        )),
        "{text}"
    );
    assert!(
        text.contains("command.end name=show outcome=error"),
        "{text}"
    );
    assert!(!text.contains("cli-env-secret-4711"), "{text}");
    for root in spellings(th.root()) {
        assert!(
            !text.contains(root.as_str()),
            "{root:?} in the report:\n{text}"
        );
    }

    let output = run(&["--home", &home_arg, "--json", "doctor", "--report"]);
    assert!(output.status.success(), "{output:?}");
    let doc = stdout_json(&output);
    assert_eq!(doc["schema"], 1);
    assert!(
        doc["report"]
            .as_str()
            .unwrap()
            .starts_with("# Surjection diagnostic report")
    );

    let output = run(&["--home", &home_arg, "doctor", "--report", "--paths"]);
    assert!(!output.status.success(), "--report conflicts with --paths");
}

#[test]
fn doctor_report_without_a_data_folder_creates_nothing() {
    let th = TempHome::new();
    let home = th.root().join("data").join("missing");
    let output = surjection(&th, &["--home", &s(&home), "doctor", "--report"]);
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("Not created yet."));
    assert!(
        !home.exists(),
        "doctor --report must not create SURJECTION_HOME"
    );
}

/// Every file below `dir` with its bytes, except the log (`logs/`).
fn snapshot_without_logs(dir: &Path, files: &mut Vec<(PathBuf, Vec<u8>)>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.file_name() == Some("logs".as_ref()) {
            continue;
        }
        if path.is_dir() {
            snapshot_without_logs(&path, files);
        } else {
            files.push((path.clone(), std::fs::read(&path).unwrap()));
        }
    }
}

#[test]
fn doctor_report_reads_a_newer_data_folder_without_changing_it() {
    let th = TempHome::new();
    let home = th.root().join("data");
    let home_arg = s(&home);
    let added = surjection(
        &th,
        &[
            "--home",
            &home_arg,
            "server",
            "add",
            "demo",
            "--",
            "npx",
            "demo-server",
        ],
    );
    assert!(added.status.success(), "{added:?}");
    let identity = home.join("store").join("loadout.toml");
    let text = std::fs::read_to_string(&identity).unwrap();
    std::fs::write(&identity, text.replacen("schema = 1", "schema = 2", 1)).unwrap();
    let mut before = Vec::new();
    snapshot_without_logs(&home, &mut before);

    let output = surjection(&th, &["--home", &home_arg, "doctor", "--report"]);
    assert!(output.status.success(), "{output:?}");
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(
        report.contains(
            "Written by a newer Surjection: yes (`store/loadout.toml` has schema 2; this build reads up to 1)"
        ),
        "{report}"
    );

    let mut after = Vec::new();
    snapshot_without_logs(&home, &mut after);
    assert!(before == after, "doctor --report changed the data folder");
    let log = std::fs::read_to_string(home.join("logs").join("surjection.log")).unwrap();
    assert!(
        log.lines()
            .last()
            .unwrap()
            .contains("command.end name=doctor outcome=ok"),
        "the last line is on disk when the command exits: {log}"
    );
}
