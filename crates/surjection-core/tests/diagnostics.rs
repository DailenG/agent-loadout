//! The log file and the diagnostic report (M55, SPEC 4.5): rotation,
//! redaction, concurrent appends and the report's sections. Temp homes
//! only; nothing outside the temp root is read or written.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use surjection_core::diagnostics::log::{self, LOG_FILE, Logger, Rotation};
use surjection_core::diagnostics::report::{self, ReportOptions};
use surjection_core::paths::{self, SurjectionHome};
use surjection_core::secrets::scanner::SecretMemory;
use surjection_core::store::Store;
use surjection_core::{CoreError, Env, ErrorCode, Os};
use surjection_testkit::TempHome;

const CLIENT: &str = "surjection-test/0.0.0";

fn host_os() -> Os {
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Linux
    }
}

/// A data folder inside the temp root, created.
fn data_home(th: &TempHome, env: &Env) -> SurjectionHome {
    let path = th.root().join("data");
    std::fs::create_dir_all(&path).unwrap();
    paths::surjection_home(env, &th.fs(), Some(&path)).unwrap()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

fn log_text(home: &SurjectionHome) -> String {
    read(&home.logs_dir().join(LOG_FILE))
}

/// Every spelling of `path` a line could carry.
fn spellings(path: &Path) -> Vec<String> {
    let native = path.to_string_lossy().into_owned();
    vec![
        native.replace('\\', "/"),
        native.replace('\\', "\\\\"),
        native,
    ]
}

#[test]
fn the_log_rotates_at_its_cap_and_keeps_two_older_files() {
    let th = TempHome::new();
    let env = th.env(host_os());
    let home = data_home(&th, &env);
    let logger = Logger::for_home(&env, &home, "cli")
        .unwrap()
        .with_rotation(Rotation {
            max_bytes: 400,
            keep: 2,
        });
    for n in 0..50 {
        logger.write("test.line", &[("n", &n), ("pad", &"x".repeat(40))]);
    }
    // Dropping the logger writes what is still queued.
    drop(logger);
    let dir = home.logs_dir();
    let current = std::fs::metadata(dir.join(LOG_FILE)).unwrap().len();
    assert!(current <= 400, "current file is {current} bytes");
    assert!(dir.join(format!("{LOG_FILE}.1")).is_file());
    assert!(dir.join(format!("{LOG_FILE}.2")).is_file());
    assert!(
        !dir.join(format!("{LOG_FILE}.3")).exists(),
        "only two older files stay"
    );
    let text = log_text(&home);
    assert!(text.lines().last().unwrap().contains(" n=49 "), "{text}");
    let older = read(&dir.join(format!("{LOG_FILE}.1")));
    assert!(
        !older.contains(" n=49 "),
        "the newest line is in the current file"
    );
    assert_eq!(log::tail(&home, 3).len(), 3);
    assert!(log::tail(&home, 3)[2].contains(" n=49 "));
}

#[test]
fn secrets_env_values_paths_and_url_credentials_never_reach_the_log() {
    let th = TempHome::new();
    let env = th
        .env_builder(host_os())
        .var("GITHUB_TOKEN", "envsecret-value-4711")
        .build();
    let home = data_home(&th, &env);
    // A value resolved from a secret reference in this process.
    let memory = SecretMemory::new().unwrap();
    memory.record("resolved-secret-ref-value-0815");
    let logger = Logger::for_home(&env, &home, "cli").unwrap();

    let client_file = th.home().join(".claude.json");
    let store_file = home.store_dir().join("servers").join("github.toml");
    let token = format!("ghp_{}", "a1B2c3D4e5F6g7H8i9J0".repeat(2));
    let url = "https://alice:pa55word@example.com/v0/servers?token=abc123&q=hello";
    logger.write(
        "test.redact",
        &[
            ("secret", &"value resolved-secret-ref-value-0815 here"),
            ("env", &"envsecret-value-4711"),
            ("client", &client_file.display()),
            ("store", &store_file.display()),
            ("url", &url),
            ("token", &token),
            ("random", &"k=Zx81Qa9vLr02mWq7TbYc"),
            ("apply", &"01JDKQ7Z8M3N4P5Q6R7S8T9V0W"),
            ("code", &"scanner_download_failed"),
        ],
    );
    drop(logger);

    let text = log_text(&home);
    for leaked in [
        "resolved-secret-ref-value-0815",
        "envsecret-value-4711",
        "alice",
        "pa55word",
        "abc123",
        "hello",
        token.as_str(),
        "Zx81Qa9vLr02mWq7TbYc",
    ] {
        assert!(!text.contains(leaked), "{leaked:?} leaked: {text}");
    }
    for root in spellings(&th.home()).iter().chain(&spellings(&home.path)) {
        assert!(!text.contains(root.as_str()), "{root:?} leaked: {text}");
    }
    assert!(text.contains("~"), "{text}");
    assert!(text.contains("<SURJECTION_HOME>"), "{text}");
    assert!(text.contains("example.com/v0/servers?***"), "{text}");
    assert!(
        text.contains("01JDKQ7Z8M3N4P5Q6R7S8T9V0W"),
        "ULIDs stay: {text}"
    );
    assert!(text.contains("code=scanner_download_failed"), "{text}");
}

#[test]
fn two_writers_at_once_keep_whole_lines() {
    let th = TempHome::new();
    let env = th.env(host_os());
    let home = data_home(&th, &env);
    // Two loggers over the same file, as the CLI and the app would be.
    let writers: Vec<Arc<Logger>> = (0..2)
        .map(|_| Arc::new(Logger::for_home(&env, &home, "cli").unwrap()))
        .collect();
    let threads: Vec<_> = writers
        .iter()
        .enumerate()
        .map(|(writer, logger)| {
            let logger = Arc::clone(logger);
            std::thread::spawn(move || {
                for n in 0..300 {
                    logger.write(
                        "test.concurrent",
                        &[
                            ("writer", &writer),
                            ("n", &n),
                            ("pad", &"y".repeat(200)),
                            ("end", &1),
                        ],
                    );
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    drop(writers);
    let text = log_text(&home);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 600, "every line is there");
    for line in lines {
        assert!(
            line.contains(" test.concurrent writer="),
            "broken line: {line}"
        );
        assert!(line.ends_with(" end=1"), "broken line: {line}");
        assert_eq!(line.matches("pid=").count(), 1, "interleaved line: {line}");
    }
}

#[test]
fn the_log_can_be_turned_off_and_never_creates_the_data_folder() {
    let th = TempHome::new();
    let off = th
        .env_builder(host_os())
        .var("SURJECTION_LOG", "off")
        .build();
    let home = data_home(&th, &off);
    assert!(Logger::for_home(&off, &home, "cli").is_none());

    let env = th.env(host_os());
    let missing: PathBuf = th.root().join("not-created");
    let home = paths::surjection_home(&env, &th.fs(), Some(&missing)).unwrap();
    Logger::for_home(&env, &home, "cli")
        .unwrap()
        .write("test.line", &[]);
    assert!(
        !missing.exists(),
        "a log line must not create SURJECTION_HOME"
    );
}

#[test]
fn network_requests_are_logged_by_host_only() {
    let th = TempHome::new();
    let env = th.env(host_os());
    let home = data_home(&th, &env);
    log::install(Logger::for_home(&env, &home, "app").unwrap());
    log::http(
        "catalog",
        "https://registry.example.com/v0/servers?search=private-words",
        Ok(200),
        Instant::now(),
    );
    let failure = CoreError::new(ErrorCode::CatalogUnreachable, "down");
    log::http(
        "catalog",
        "https://registry.example.com/v0/x",
        Err(&failure),
        Instant::now(),
    );
    log::uninstall();
    log::event("test.after", &[]);

    let text = log_text(&home);
    assert!(text.contains(" app pid="), "{text}");
    assert!(
        text.contains("host=registry.example.com status=200"),
        "{text}"
    );
    assert!(text.contains("code=catalog_unreachable"), "{text}");
    assert!(
        !text.contains("private-words") && !text.contains("/v0"),
        "{text}"
    );
    assert!(
        !text.contains("test.after"),
        "nothing is logged once uninstalled"
    );
}

#[test]
fn the_report_has_every_section_and_no_absolute_path() {
    let th = TempHome::new();
    let env = th.env(host_os());
    let home = data_home(&th, &env);
    let fs = th.fs();
    Store::open_or_init(&env, &fs, &home, CLIENT).unwrap();
    let logger = Logger::for_home(&env, &home, "cli").unwrap();
    logger.write(
        "command.end",
        &[
            ("name", &"apply"),
            ("outcome", &"error"),
            ("code", &"locked"),
        ],
    );
    drop(logger);

    let text = report::build(
        &env,
        &fs,
        &home,
        &ReportOptions {
            program: "surject-cli/0.0.0",
            channel: None,
            log_lines: 10,
        },
    );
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
    assert!(text.contains("Program: surject-cli/0.0.0"), "{text}");
    assert!(text.contains("Install channel: unknown"), "{text}");
    assert!(text.contains("Store schema: 1"), "{text}");
    assert!(text.contains("Written by a newer Surjection: no"), "{text}");
    assert!(text.contains("Store commits: 1"), "{text}");
    assert!(text.contains("- Servers: 0"), "{text}");
    assert!(text.contains("- Remotes: none"), "{text}");
    assert!(text.contains("`locked` (1x)"), "{text}");
    assert!(text.contains("Nothing was sent anywhere."), "{text}");
    for root in spellings(th.root()) {
        assert!(
            !text.contains(root.as_str()),
            "{root:?} in the report:\n{text}"
        );
    }
}

#[test]
fn queued_lines_are_written_when_the_logger_drops_or_flushes() {
    let th = TempHome::new();
    let env = th.env(host_os());
    let home = data_home(&th, &env);
    let logger = Logger::for_home(&env, &home, "cli").unwrap();
    for n in 0..500 {
        logger.write("test.queued", &[("n", &n)]);
    }
    logger.flush();
    assert!(
        log_text(&home).contains(" n=499\n"),
        "flush writes the queue"
    );
    logger.write("command.end", &[("name", &"last")]);
    drop(logger);
    let text = log_text(&home);
    assert!(
        text.lines()
            .last()
            .unwrap()
            .ends_with("command.end name=last"),
        "{text}"
    );
    assert_eq!(text.lines().count(), 501);
}
