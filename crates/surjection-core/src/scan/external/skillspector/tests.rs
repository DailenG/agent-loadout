//! Unit tests of SkillSpector: the adapter on the hand-made fixtures
//! (`fixtures/skillspector/output`), version parsing, the argument list,
//! the scrubbed environment and the settings. No process runs here
//! (`tests/skillspector_scan.rs` runs the stub).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::*;
use crate::env::Os;
use crate::error::ErrorCode;
use crate::paths::HomeSource;
use crate::scan::external::{ExternalStatus, gate};
use crate::scan::{Severity, Verdict};

/// Never passed to SkillSpector.
const FORBIDDEN: &[&str] = &[
    "--output",
    "-o",
    "--transitive",
    "--transitive-depth",
    "--transitive-allow-prefix",
    "--transitive-deny-prefix",
    "--inspect-dependencies",
    "--use-shipped-baseline",
    "--baseline",
    "-b",
    "--mcp-registry",
    "--mcp-registry-compare",
    "--yara-rules-dir",
    "--recursive",
    "-r",
    "--llm",
    "--model",
    "--provider",
];

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/skillspector/output")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

fn root() -> &'static Path {
    Path::new(if cfg!(windows) {
        r"C:\Users\someone\surjection\cache\scan-external\run-1\skill"
    } else {
        "/home/someone/surjection/cache/scan-external/run-1/skill"
    })
}

fn output(name: &str, exit: i32) -> ExternalReport {
    parse(&fixture(name), b"", Some(exit), root(), VERSION)
}

fn rules(report: &ExternalReport) -> Vec<(&str, Severity)> {
    report
        .findings
        .iter()
        .map(|f| (f.rule.as_str(), f.severity))
        .collect()
}

#[test]
fn a_safe_report_is_scanned_clean() {
    let report = output("safe.json", 0);
    assert_eq!(report.status, ExternalStatus::Scanned, "{report:?}");
    assert_eq!(report.scanner, Scanner::SkillSpector);
    assert_eq!(report.version, "2.13.7");
    assert_eq!(report.verdict, Verdict::Clean);
    assert!(!report.incomplete);
    assert!(report.findings.is_empty());
    assert_eq!(report.summary(), "clean (0 findings)");
    assert!(gate(&report, false).is_ok());
}

#[test]
fn high_and_medium_are_warnings() {
    let report = output("caution.json", 0);
    assert_eq!(report.status, ExternalStatus::Scanned, "{report:?}");
    assert_eq!(report.verdict, Verdict::Warning);
    assert_eq!(
        rules(&report),
        [("P3", Severity::Warning), ("E2", Severity::Warning)]
    );
    let e2 = &report.findings[1];
    assert_eq!(e2.scanner, "skillspector");
    assert_eq!(e2.file.as_deref(), Some("scripts/sync.py"));
    assert_eq!(e2.line, Some(23));
    assert_eq!(
        e2.message,
        "The script reads every environment variable, which can include API keys and tokens."
    );
    assert_eq!(
        e2.excerpt.as_deref(),
        Some("for key, val in os.environ.items():")
    );
    assert!(gate(&report, false).is_ok(), "warnings never block");
}

#[test]
fn critical_is_dangerous_and_gates() {
    let report = output("do-not-install.json", 1);
    assert_eq!(report.status, ExternalStatus::Scanned, "{report:?}");
    assert_eq!(report.verdict, Verdict::Dangerous);
    assert_eq!(
        rules(&report),
        [("E2", Severity::Warning), ("E1", Severity::Dangerous)]
    );
    // A CRITICAL issue already makes it dangerous: no extra finding.
    assert!(report.findings.iter().all(|f| f.rule != "DO_NOT_INSTALL"));
    // Excerpts are masked like the built-in scan's.
    let e1 = &report.findings[1];
    let shown = e1.excerpt.as_deref().unwrap();
    assert!(
        !shown.contains("sk-live-abcdefghijklmnopqrstuvwx"),
        "{shown}"
    );
    assert!(shown.contains("****"), "{shown}");
    let err = gate(&report, false).unwrap_err();
    assert_eq!(err.code(), ErrorCode::ScanBlocked);
    assert!(
        err.message()
            .starts_with("SkillSpector found 1 dangerous finding: E1 (scripts/sync.py:41)"),
        "{}",
        err.message()
    );
    assert!(gate(&report, true).is_ok());
}

#[test]
fn do_not_install_without_a_critical_issue_is_dangerous() {
    let report = output("do-not-install-high.json", 1);
    assert_eq!(report.status, ExternalStatus::Scanned, "{report:?}");
    assert_eq!(report.verdict, Verdict::Dangerous);
    let forced: Vec<_> = report.dangerous().collect();
    assert_eq!(forced.len(), 1, "{report:?}");
    assert_eq!(forced[0].rule, "DO_NOT_INSTALL");
    assert_eq!(
        forced[0].message,
        "SkillSpector recommends not installing this skill (risk score 78 of 100)"
    );
    assert_eq!(forced[0].file, None);
    assert!(gate(&report, false).is_err());
    // The repeated rule keeps one finding per location.
    assert_eq!(report.findings.iter().filter(|f| f.rule == "E2").count(), 2);
}

#[test]
fn incomplete_coverage_is_never_clean() {
    let report = output("incomplete.json", 1);
    assert_eq!(report.status, ExternalStatus::Scanned, "{report:?}");
    assert!(report.incomplete);
    // Only info findings: the verdict reads clean, the summary doesn't.
    assert_eq!(report.verdict, Verdict::Clean);
    assert_eq!(report.summary(), "not fully scanned (2 findings)");
    let note = report
        .findings
        .iter()
        .find(|f| f.rule == "incomplete")
        .unwrap();
    assert_eq!(note.severity, Severity::Info);
    assert_eq!(note.message, "not fully scanned (partial, 87.5% coverage)");
    assert!(gate(&report, false).is_ok());
}

#[test]
fn osv_unreachable_is_shown_as_is() {
    let report = output("osv-unreachable.json", 0);
    assert_eq!(report.status, ExternalStatus::Scanned, "{report:?}");
    assert_eq!(rules(&report), [("SC4", Severity::Info)]);
    let sc4 = &report.findings[0];
    assert!(sc4.message.starts_with("OSV.dev unreachable"), "{sc4:?}");
    assert_eq!(sc4.file.as_deref(), Some("requirements.txt"));
}

#[test]
fn unsuccessful_llm_and_malformed_reports_are_not_understood() {
    for (name, why) in [
        ("execution-failed.json", "execution_successful is not true"),
        ("llm-requested.json", "metadata.llm_requested is not false"),
        ("malformed.txt", "the output is not JSON"),
    ] {
        let report = output(name, 0);
        assert_eq!(report.status, ExternalStatus::NotUnderstood, "{name}");
        assert!(report.detail.as_deref().unwrap().ends_with(why), "{name}");
        assert_eq!(
            report.summary(),
            "scanner output not understood (version 2.13.7)"
        );
        assert!(gate(&report, false).is_ok(), "{name}");
    }
    let safe = String::from_utf8(fixture("safe.json")).unwrap();
    for (from, to) in [
        ("\"SAFE\"", "\"FINE\""),
        ("\"issues\": []", "\"issues\": {}"),
        ("\"is_complete\": true", "\"is_complete\": \"yes\""),
    ] {
        let text = safe.replace(from, to);
        assert_ne!(text, safe, "{from}");
        let report = parse(text.as_bytes(), b"", Some(0), root(), VERSION);
        assert_eq!(report.status, ExternalStatus::NotUnderstood, "{to}");
    }
    let caution = String::from_utf8(fixture("caution.json")).unwrap();
    for (from, to) in [
        ("\"severity\": \"HIGH\"", "\"severity\": \"INFO\""),
        ("\"id\": \"E2\"", "\"id\": \"\""),
    ] {
        let text = caution.replacen(from, to, 1);
        assert_ne!(text, caution, "{from}");
        let report = parse(text.as_bytes(), b"", Some(0), root(), VERSION);
        assert_eq!(report.status, ExternalStatus::NotUnderstood, "{to}");
    }
    for text in ["", "  \n", "[]", "{}", "null"] {
        let report = parse(text.as_bytes(), b"", Some(1), root(), VERSION);
        assert_eq!(report.status, ExternalStatus::NotUnderstood, "{text:?}");
    }
}

#[test]
fn exit_2_and_kills_are_not_scanned() {
    let stderr = format!(
        "Analyzing...\nError: cannot read {}/SKILL.md: unsupported primary content\n",
        root().display()
    );
    let report = parse(
        &fixture("safe.json"),
        stderr.as_bytes(),
        Some(2),
        root(),
        VERSION,
    );
    assert_eq!(report.status, ExternalStatus::NotScanned);
    assert_eq!(report.reason, Some(NotScanned::Failed));
    let detail = report.detail.unwrap();
    assert_eq!(
        detail,
        "SkillSpector exited with code 2: Error: cannot read <skill>/SKILL.md: unsupported primary content"
    );
    let report = parse(b"", b"", None, root(), VERSION);
    assert_eq!(report.reason, Some(NotScanned::Failed));
    assert_eq!(
        report.detail.as_deref(),
        Some("SkillSpector was stopped by the system")
    );
    assert!(gate(&report, false).is_ok());
    // uv without its cache (`--offline`): not prepared.
    let uv = b"  x No solution found when resolving tool dependencies:\n  hint: Packages were \
               unavailable because the network was disabled.\n";
    let report = parse(b"", uv, Some(2), root(), VERSION);
    assert_eq!(report.reason, Some(NotScanned::NotPrepared));
}

#[test]
fn paths_outside_the_skill_are_dropped() {
    let root_text = root().to_string_lossy().replace('\\', "\\\\");
    let caution = String::from_utf8(fixture("caution.json")).unwrap();
    let text = caution
        .replacen(
            "\"file\": \"scripts/sync.py\"",
            &format!("\"file\": \"{root_text}/scripts/sync.py\""),
            1,
        )
        .replacen(
            "\"file\": \"SKILL.md\"",
            "\"file\": \"../../etc/passwd\"",
            1,
        );
    let report = parse(text.as_bytes(), b"", Some(0), root(), VERSION);
    let files: Vec<Option<&str>> = report.findings.iter().map(|f| f.file.as_deref()).collect();
    assert!(files.contains(&Some("scripts/sync.py")), "{files:?}");
    assert!(files.contains(&None), "{files:?}");
}

#[test]
fn versions_are_read_defensively() {
    for (text, version) in [
        ("skillspector 2.13.7\n", Some("2.13.7")),
        ("SkillSpector version 2.14.0rc1", Some("2.14.0rc1")),
        ("v2.13.7", Some("2.13.7")),
        ("2.13.7.", Some("2.13.7")),
        ("skillspector, version 3.0.0 (python 3.13)", Some("3.0.0")),
        ("skillspector", None),
        ("", None),
        ("built 2026", None),
    ] {
        assert_eq!(version_of(text).as_deref(), version, "{text:?}");
    }
    let runtime = |version: &str| Runtime {
        kind: RuntimeKind::Path,
        program: PathBuf::from("/usr/bin/skillspector"),
        version: version.to_owned(),
        uv: None,
    };
    assert_eq!(runtime(VERSION).note(), None);
    assert_eq!(
        runtime("2.14.0").note().as_deref(),
        Some("SkillSpector 2.14.0 is not tested with this Surjection (tested: 2.13.7)")
    );
}

#[test]
fn a_scan_passes_exactly_the_documented_arguments() {
    let skill = root();
    let uvx = Runtime {
        kind: RuntimeKind::Uvx,
        program: PathBuf::from("/usr/local/bin/uvx"),
        version: VERSION.to_owned(),
        uv: Some(UvSource::System),
    };
    let argv: Vec<String> = uvx
        .argv(skill)
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let mut expected: Vec<String> = [
        "--offline",
        "--python",
        "3.13",
        "--exclude-newer",
        EXCLUDE_NEWER,
        "--from",
        "skillspector==2.13.7",
        "skillspector",
        "scan",
        "--no-llm",
        "--format",
        "json",
        "--fail-on-incomplete",
        "--",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect();
    expected.push(skill.to_string_lossy().into_owned());
    assert_eq!(argv, expected);
    let uv = Runtime {
        program: PathBuf::from("/usr/local/bin/uv"),
        ..uvx.clone()
    };
    let argv: Vec<String> = uv
        .argv(skill)
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(argv[..3], ["tool", "run", "--offline"]);
    let path = Runtime {
        kind: RuntimeKind::Path,
        program: PathBuf::from("/usr/bin/skillspector"),
        version: VERSION.to_owned(),
        uv: None,
    };
    let argv: Vec<String> = path
        .argv(skill)
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(argv, expected[8..]);
    for runtime in [&uvx, &uv, &path] {
        let argv = runtime.argv(skill);
        for flag in FORBIDDEN {
            assert!(
                !argv.iter().any(|arg| arg == *flag),
                "{flag} passed: {argv:?}"
            );
        }
        assert!(!argv.iter().any(|arg| arg.to_string_lossy().contains("://")));
    }
    assert_eq!(
        uvx.command_line(),
        "/usr/local/bin/uvx --python 3.13 --exclude-newer 2026-11-25T00:00:00Z --from \
         skillspector==2.13.7 skillspector"
    );
}

/// The pin date is the day after 2.13.7's PyPI upload (2026-11-24T20:58Z),
/// in a form uv reads without a time zone of its own.
#[test]
fn the_resolution_is_pinned_to_the_release_day() {
    assert_eq!(EXCLUDE_NEWER, "2026-11-25T00:00:00Z");
    assert!(results::fingerprint().contains(EXCLUDE_NEWER));
    assert!(
        results::fingerprint().contains(env!("CARGO_PKG_VERSION")),
        "another build maps again"
    );
}

fn scanned(hash: &str) -> ExternalReport {
    let mut report = output("caution.json", 0);
    report.content_hash = Some(hash.to_owned());
    report
}

#[test]
fn results_are_cached_by_content_runtime_and_version() {
    let (_dir, home) = temp_home();
    let fs = crate::fs::RealFs;
    let uvx = results::Ran::pinned();
    let report = scanned("sha256:aa");
    assert_eq!(results::get(&fs, &home, "sha256:aa", &uvx), None);
    let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_796_000_000);
    let put = results::put_at(&fs, &home, &uvx, &report, time).unwrap();
    assert_eq!(put.scanned_at, "2026-11-30T00:53:20Z");
    let hit = results::get(&fs, &home, "sha256:aa", &uvx).unwrap();
    assert_eq!(hit, put);
    assert_eq!(hit.report, report);
    // Other content, another version, another runtime: a miss.
    assert_eq!(results::get(&fs, &home, "sha256:bb", &uvx), None);
    let newer = results::Ran {
        version: "2.14.0".to_owned(),
        ..uvx.clone()
    };
    assert_eq!(results::get(&fs, &home, "sha256:aa", &newer), None);
    let on_path = results::Ran {
        kind: RuntimeKind::Path,
        ..uvx.clone()
    };
    assert_eq!(
        results::get(&fs, &home, "sha256:aa", &on_path),
        None,
        "a skillspector on PATH resolves without the pin"
    );
    // Machine-local cache, never the store.
    let dir = home.cache_dir().join(results::RESULTS_DIR);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    assert!(!dir.starts_with(home.store_dir()));
    // Forgotten on request.
    results::remove(&fs, &home, "sha256:aa", &uvx);
    assert_eq!(results::get(&fs, &home, "sha256:aa", &uvx), None);
}

#[test]
fn only_finished_scans_are_cached() {
    let (_dir, home) = temp_home();
    let fs = crate::fs::RealFs;
    let ran = results::Ran::pinned();
    let mut not_scanned = ExternalReport::not_scanned(SCANNER, VERSION, NotScanned::Canceled, None);
    not_scanned.content_hash = Some("sha256:aa".to_owned());
    assert_eq!(results::put(&fs, &home, &ran, &not_scanned), None);
    let mut not_understood = ExternalReport::not_understood(SCANNER, VERSION, "garbled");
    not_understood.content_hash = Some("sha256:aa".to_owned());
    assert_eq!(results::put(&fs, &home, &ran, &not_understood), None);
    let mut unknown = scanned("sha256:aa");
    unknown.content_hash = None;
    assert_eq!(results::put(&fs, &home, &ran, &unknown), None);
    assert_eq!(results::get(&fs, &home, "sha256:aa", &ran), None);
    assert!(!home.cache_dir().join(results::RESULTS_DIR).exists());
}

#[test]
fn the_install_choice_is_machine_local_and_waits_by_default() {
    let (_dir, home) = temp_home();
    let fs = crate::fs::RealFs;
    assert_eq!(settings(&fs, &home).unwrap().install, InstallChoice::Wait);
    set_install_choice(&fs, &home, InstallChoice::Background).unwrap();
    set_enabled(&fs, &home, true).unwrap();
    let saved = settings(&fs, &home).unwrap();
    assert_eq!(saved.install, InstallChoice::Background);
    assert!(saved.enabled, "one key does not reset the other");
    let text = std::fs::read_to_string(home.state_dir().join("local-settings.toml")).unwrap();
    assert!(text.contains("install = \"background\""), "{text}");
    assert!(!home.store_dir().exists(), "no store, no commit");
}

#[test]
fn the_child_environment_has_no_provider_keys_and_no_tracing() {
    let env = crate::env::Env::builder(Os::Linux, "/home/someone")
        .var("PATH", "/usr/bin")
        .var("HOME", "/home/someone")
        .var("TMPDIR", "/tmp/x")
        .var("HTTPS_PROXY", "http://proxy:3128")
        .var("UV_CACHE_DIR", "/data/uv")
        .var("OPENAI_API_KEY", "sk-openai")
        .var("ANTHROPIC_API_KEY", "sk-ant")
        .var("AWS_SECRET_ACCESS_KEY", "aws")
        .var("NVIDIA_API_KEY", "nv")
        .var("LANGSMITH_API_KEY", "ls")
        .var("LANGSMITH_TRACING", "true")
        .var("LANGCHAIN_TRACING_V2", "true")
        .var("SKILLSPECTOR_OSV_TIMEOUT", "0")
        .var("GITHUB_TOKEN", "ghp_x")
        .build();
    let tmp = Path::new("/home/someone/surjection/cache/scan-external/run-1/tmp");
    let vars = child_env(&env, tmp);
    let names: Vec<&str> = vars.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "PATH",
            "HOME",
            "HTTPS_PROXY",
            "UV_CACHE_DIR",
            "TEMP",
            "TMP",
            "TMPDIR",
            "PYTHONIOENCODING",
            "PYTHONUTF8",
            "NO_COLOR",
            "LANGSMITH_TRACING",
            "LANGCHAIN_TRACING_V2",
        ]
    );
    let value = |name: &str| {
        vars.iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.to_string_lossy().into_owned())
    };
    assert_eq!(value("LANGSMITH_TRACING").as_deref(), Some("false"));
    assert_eq!(value("LANGCHAIN_TRACING_V2").as_deref(), Some("false"));
    assert_eq!(value("TMPDIR"), Some(tmp.to_string_lossy().into_owned()));
}

/// A temp data directory, removed on drop.
struct TempHome {
    root: PathBuf,
}

impl Drop for TempHome {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn temp_home() -> (TempHome, SurjectionHome) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "surjection-skillspector-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let home = SurjectionHome {
        path: root.join("surjection"),
        source: HomeSource::Flag,
        sync_root: None,
    };
    (TempHome { root }, home)
}

#[test]
fn settings_are_machine_local_and_off_by_default() {
    let (_dir, home) = temp_home();
    let fs = crate::fs::RealFs;
    assert_eq!(settings(&fs, &home).unwrap(), Settings::default());
    assert_eq!(settings(&fs, &home).unwrap().timeout(), DEFAULT_TIMEOUT);
    assert_eq!(DEFAULT_TIMEOUT.as_secs(), 600);
    set_enabled(&fs, &home, true).unwrap();
    let saved = settings(&fs, &home).unwrap();
    assert!(saved.enabled);
    let text = std::fs::read_to_string(home.state_dir().join("local-settings.toml")).unwrap();
    assert!(text.contains("[skillspector]"), "{text}");
    assert!(wanted(&saved, Choice::Default));
    assert!(!wanted(&saved, Choice::Off));
    set_enabled(&fs, &home, false).unwrap();
    let saved = settings(&fs, &home).unwrap();
    assert!(!wanted(&saved, Choice::Default));
    assert!(wanted(&saved, Choice::On));
    // Off: nothing is required, and detection is not even started.
    let env = crate::env::Env::builder(Os::Linux, "/home/someone").build();
    assert!(!required(&env, &fs, &home).unwrap());
}

#[test]
fn nothing_on_path_is_not_available() {
    let (_dir, home) = temp_home();
    let fs = crate::fs::RealFs;
    let empty = home.path.join("empty-bin");
    std::fs::create_dir_all(&empty).unwrap();
    let os = if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
    let env = crate::env::Env::builder(os, "/home/someone")
        .var("PATH", empty.as_os_str())
        .build();
    assert_eq!(detect(&env, &home), Availability::NotAvailable);
    set_enabled(&fs, &home, true).unwrap();
    assert!(!required(&env, &fs, &home).unwrap());
    let report = prepare_run(&env, &fs, &home).unwrap_err();
    assert_eq!(report.reason, Some(NotScanned::NotAvailable));
    let err = prepare(&env, &home, &mut |_| {}, None).unwrap_err();
    assert_eq!(err.code(), ErrorCode::ScannerUnavailable);
    assert!(err.message().contains("pipx install skillspector==2.13.7"));
}

#[test]
fn the_disclosure_and_setup_name_the_private_uv() {
    assert!(
        DISCLOSURE.contains(&format!(
            "Set up (when uv is missing) also downloads uv {} (about 16 MB) from GitHub once",
            uv_pin::VERSION
        )),
        "{DISCLOSURE}"
    );
    assert!(DISCLOSURE.contains("Remove deletes them."), "{DISCLOSURE}");
    assert!(
        SETUP.starts_with("Choose Set up in Settings > Security, or run `surject scanner setup`"),
        "{SETUP}"
    );
    assert!(SETUP.contains("pipx install skillspector==2.13.7"));
    assert_eq!(setup_text(true), SETUP);
    let manual = setup_text(false);
    assert!(
        manual.starts_with("Set it up yourself: install uv (https://docs.astral.sh/uv/"),
        "{manual}"
    );
    assert!(!manual.contains("Set up in Settings"), "{manual}");
    assert!(!manual.contains("surject scanner setup"), "{manual}");
    assert!(SETUP.ends_with(manual.trim_start_matches("Set it up yourself: ")));
    assert!(manual.contains("pipx install skillspector==2.13.7"));
    assert_eq!(UvSource::System.as_str(), "system");
    assert_eq!(UvSource::Private.as_str(), "private");
}

#[test]
fn the_uv_pins_are_well_formed() {
    let hex = |text: &str| {
        text.len() == 64
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    };
    assert_eq!(uv_pin::VERSION, "0.13.10");
    assert_eq!(uv_pin::PINNED.len(), 5);
    for (index, pin) in uv_pin::PINNED.iter().enumerate() {
        assert!(
            uv_pin::PINNED[..index]
                .iter()
                .all(|other| (other.os, other.arch) != (pin.os, pin.arch)),
            "{pin:?} twice"
        );
        let windows = pin.os == "windows";
        assert_eq!(pin.archive.ends_with(".zip"), windows, "{pin:?}");
        assert_eq!(pin.archive.ends_with(".tar.gz"), !windows, "{pin:?}");
        assert!(hex(pin.archive_sha256), "{pin:?}");
        assert!(pin.archive_size <= uv_pin::MAX_DOWNLOAD, "{pin:?}");
        let suffix = if windows { ".exe" } else { "" };
        for (file, name) in [(&pin.uv, "uv"), (&pin.uvx, "uvx")] {
            assert!(hex(file.sha256), "{file:?}");
            assert!(file.size <= uv_pin::MAX_FILE, "{file:?}");
            assert!(
                file.path == format!("{name}{suffix}")
                    || file.path.ends_with(&format!("/{name}{suffix}")),
                "{file:?}"
            );
            uv::check_entry_path(file.path).unwrap();
        }
        let url = uv_pin::download_url(uv_pin::VERSION, pin.archive);
        assert!(crate::scan::external::download::check_download_url(&url).is_ok());
        assert_eq!(uv_pin::pinned_for(pin.os, pin.arch), Some(pin));
    }
    assert_eq!(
        uv_pin::download_url("0.13.10", "uv-x86_64-pc-windows-msvc.zip"),
        "https://github.com/astral-sh/uv/releases/download/0.13.10/uv-x86_64-pc-windows-msvc.zip"
    );
    // Windows on Arm: SkillSpector has no yara-python wheel there.
    assert_eq!(uv_pin::pinned_for("windows", "aarch64"), None);
    let host = matches!(
        (std::env::consts::OS, std::env::consts::ARCH),
        ("windows" | "linux" | "macos", "x86_64") | ("linux" | "macos", "aarch64")
    );
    assert_eq!(uv_pin::pinned().is_some(), host);
    for bad in [
        "", "/uv", "../uv", "a/../uv", "./uv", "a//uv", r"a\uv", "C:uv",
    ] {
        assert!(uv::check_entry_path(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_private_uv_alone_gets_its_own_folders() {
    let (_dir, home) = temp_home();
    let env = crate::env::Env::builder(Os::Linux, "/home/someone")
        .var("PATH", "/usr/bin")
        .var("UV_CACHE_DIR", "/data/uv-cache")
        .var("UV_PYTHON_INSTALL_DIR", "/data/uv-python")
        .var("UV_TOOL_DIR", "/data/uv-tools")
        .var("UV_INDEX_URL", "https://index.example")
        .build();
    let tmp = Path::new("/home/someone/surjection/cache/scan-external/run-1/tmp");
    let uv_names = |vars: &[(String, OsString)]| -> Vec<String> {
        vars.iter()
            .filter(|(name, _)| name.starts_with("UV_"))
            .map(|(name, _)| name.clone())
            .collect()
    };
    // A system uv (and a skillspector on PATH): the user's own, as before.
    for source in [Some(UvSource::System), None] {
        let vars = run_env(&env, &home, tmp, source);
        assert_eq!(vars, child_env(&env, tmp));
        assert_eq!(
            uv_names(&vars),
            ["UV_CACHE_DIR", "UV_PYTHON_INSTALL_DIR", "UV_TOOL_DIR"]
        );
    }
    // The private uv: exactly `PrivateUv::env`, nothing of the user's.
    let private = run_env(&env, &home, tmp, Some(UvSource::Private));
    let expected = uv::env_in(&uv::root(&home));
    let ours: Vec<(String, OsString)> = private
        .iter()
        .filter(|(name, _)| name.starts_with("UV_"))
        .cloned()
        .collect();
    assert_eq!(ours, expected);
    assert_eq!(
        uv_names(&expected),
        [
            "UV_CACHE_DIR",
            "UV_PYTHON_INSTALL_DIR",
            "UV_PYTHON_BIN_DIR",
            "UV_PYTHON_INSTALL_BIN",
            "UV_PYTHON_INSTALL_REGISTRY",
            "UV_TOOL_DIR",
            "UV_TOOL_BIN_DIR",
            "UV_CREDENTIALS_DIR",
            "UV_NO_CONFIG",
            "UV_MANAGED_PYTHON",
        ]
    );
    let root = home.path.join("tools").join("uv");
    for (name, value) in &expected {
        let value = value.to_string_lossy();
        assert!(!value.contains("/data/"), "{name}={value}");
        if value.len() > 1 {
            assert!(
                Path::new(value.as_ref()).starts_with(&root),
                "{name}={value}"
            );
        }
    }
    // Everything else is the same scrubbed environment.
    let rest: Vec<_> = private
        .iter()
        .filter(|(name, _)| !name.starts_with("UV_"))
        .cloned()
        .collect();
    let scrubbed: Vec<_> = child_env(&env, tmp)
        .into_iter()
        .filter(|(name, _)| !name.starts_with("UV_"))
        .collect();
    assert_eq!(rest, scrubbed);
    let private_uv = uv::PrivateUv::new(&home, "0.13.10", uv::UvPin::from(&uv_pin::PINNED[0]));
    assert_eq!(private_uv.env(), expected);
    assert_eq!(private_uv.root(), root);
}
