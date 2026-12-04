//! M50, M52: NVIDIA SkillSpector in the app (#30), hermetic: a stub stands
//! in for `skillspector`, `uvx` and `uv` (testkit `skillspector_stub`) on a
//! `PATH` of its own, and for the pinned uv Set up downloads (a test
//! archive behind the debug-only `SURJECTION_TEST_UV_ARCHIVE`, served from
//! disk); nothing is downloaded from the network. Status per availability,
//! Prepare (progress, failure, cancel, one at a time), Set up (download
//! progress, then uv's lines; cancel; sharing Prepare's slot) and removing
//! the private uv, the switch dropping reports, scans of a local review,
//! the gates (`scan_blocked`, `external_scan_required`) and not-scanned
//! reports that never block.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use surjection_core::brand;
use surjection_core::scan::external::ExternalReport;
use surjection_core::scan::external::download::Download;
use surjection_core::scan::external::skillspector;
use surjection_core::skills::install::Prepared;
use surjection_core::skills::{content_hash, install};
use surjection_core::{CoreError, ErrorCode};
use surjection_testkit::git_env::{git_vars, init_bare, system_git_or_skip};
use surjection_testkit::skillspector_stub::{
    FakeDownload, SkillSpectorStub, StubConfig, output, uv_archive,
};

use super::scan::ScanVerdict;
use super::scanner::{
    self, BackgroundScanDangerous, BackgroundScanEvent, BackgroundScanState, ExternalNotScanned,
    ExternalScanMode, ExternalScanProgress, ExternalScanResult, ExternalScanState,
    ExternalScanStatus, ExternalScanner, Run, ScanEvents, ScannerAvailability, ScannerRuntime,
    ScannerState, ScannerUvSource,
};
use super::skills;
use super::sources::{SourceScope, TrustGrantArg};
use super::tests::Fx;
use super::{AppState, CmdResult, Reviews, scrub};

const CLEAN: &str = "---\nname: tidy\ndescription: Tidies.\n---\n\n# Tidy\n\nSort the imports.\n";
/// How long a test waits for the stub scanner process to start. Generous: a
/// loaded Windows machine (a release build beside the suite) took over 30 s;
/// a passing run stops waiting as soon as the stub has started.
const STUB_START_LIMIT: Duration = Duration::from_secs(180);

/// The app is a workspace of its own, so its test build does not make the
/// testkit's binaries: build the stub once in the root workspace (its own
/// target folder, so no build lock is shared) and copy it where
/// `built_binary` looks (beside the test executable's `deps`).
fn ensure_stub_binary() {
    static BUILT: LazyLock<()> = LazyLock::new(build_stub_binary);
    LazyLock::force(&BUILT);
}

fn build_stub_binary() {
    let name = format!("skillspector-stub{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().unwrap();
    let profile_dir = exe.parent().and_then(Path::parent).unwrap();
    let wanted = profile_dir.join(&name);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let target = root.join("target").join("app-test-stubs");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let status = std::process::Command::new(cargo)
        .current_dir(&root)
        .args([
            "build",
            "--quiet",
            "-p",
            "surjection-testkit",
            "--bin",
            "skillspector-stub",
            "--target-dir",
        ])
        .arg(&target)
        .status()
        .expect("run cargo build for the stub");
    assert!(status.success(), "building skillspector-stub failed");
    std::fs::copy(target.join("debug").join(&name), &wanted)
        .expect("copy the stub beside the tests");
}

/// A stub `bin` folder holding `programs`, alone on `PATH` (in front of
/// what `PATH` held, with `keep_path`).
fn stub(fx: &mut Fx, programs: &[&str], keep_path: bool) -> SkillSpectorStub {
    ensure_stub_binary();
    let stub = SkillSpectorStub::new(&fx.th.root().join("stub"));
    for program in programs {
        stub.add(program);
    }
    let mut paths = vec![stub.bin().to_path_buf()];
    if keep_path && let Some(path) = fx.core.env.var("PATH") {
        paths.extend(std::env::split_paths(path));
    }
    let path = std::env::join_paths(paths).unwrap();
    fx.core.env = fx.core.env.with_var("PATH", path);
    stub
}

/// uvx with SkillSpector already prepared: Ready.
fn ready(fx: &mut Fx) -> SkillSpectorStub {
    let stub = stub(fx, &["uvx"], false);
    stub.set_prepared(true);
    stub
}

fn folder(fx: &Fx, name: &str) -> PathBuf {
    let dir = fx.th.projects().join("downloads").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("SKILL.md"), CLEAN.replace("tidy", name)).unwrap();
    dir
}

fn dangerous(root: &Path) -> ExternalReport {
    skillspector::parse(
        output("do-not-install.json").as_bytes(),
        b"",
        Some(1),
        root,
        skillspector::VERSION,
    )
}

/// A review scan with no switch-off meanwhile.
fn review_scan(
    fx: &Fx,
    prepared: &mut Prepared,
    cancel: &AtomicBool,
) -> CmdResult<ExternalScanResult> {
    let generation = AtomicU64::new(0);
    scanner::scan_review(&fx.core, prepared, Run::new(cancel, &generation, 0))
        .map(|scanned| scanned.result(&fx.core.env))
}

/// A library scan with no switch-off meanwhile.
fn library_scan(fx: &Fx, id: &str, cancel: &AtomicBool) -> CmdResult<ExternalScanResult> {
    let generation = AtomicU64::new(0);
    scanner::scan_library(&fx.core, id, Run::new(cancel, &generation, 0))
        .map(|scanned| scanned.result(&fx.core.env))
}

fn app_state() -> AppState {
    AppState {
        core: Err(CoreError::new(ErrorCode::NotFound, "no core in this test")),
        picked: Mutex::new(HashMap::new()),
        reviews: Mutex::new(Reviews::default()),
        scanner: Default::default(),
        newer: None,
        legacy_notice: std::sync::Mutex::new(None),
    }
}

/// The home folder goes in every form a message may carry it: as is,
/// with forward slashes, and with backslashes doubled (JSON, debug output).
#[test]
fn scrub_replaces_every_form_of_the_home_folder() {
    let fx = Fx::new();
    let home = fx.core.env.home().to_string_lossy().into_owned();
    let forward = home.replace('\\', "/");
    let doubled = home.replace('\\', "\\\\");
    let text = format!("a {home}/x b {forward}/y c {doubled}\\\\z");
    let out = scrub(&fx.core.env, &text, None);
    assert_eq!(out, "a ~/x b ~/y c ~\\\\z");
    assert_eq!(
        scrub(&fx.core.env, r"C:\\Elsewhere\\file", None),
        r"C:\\Elsewhere\\file"
    );
}

#[test]
fn status_follows_availability() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &[], false);
    let status = scanner::status(&fx.core).unwrap();
    assert_eq!(status.scanner, ExternalScanner::SkillSpector);
    assert_eq!(status.tested_version, "2.13.7");
    assert_eq!(status.python, "3.13");
    assert_eq!(status.availability, ScannerAvailability::NotAvailable);
    assert_eq!((status.runtime, status.version.as_deref()), (None, None));
    assert!(status.version_tested && !status.enabled && !status.snyk_installed);
    assert_eq!(status.timeout_secs, 600);
    assert!(!status.private_uv_present);
    assert_eq!(
        (status.uv_source, status.private_uv.as_deref()),
        (None, None)
    );
    assert_eq!(
        status.setup_supported,
        skillspector::uv_pin::pinned().is_some()
    );

    stub.add("uvx");
    let status = scanner::status(&fx.core).unwrap();
    assert_eq!(status.availability, ScannerAvailability::NeedsPrepare);
    assert_eq!(status.runtime, Some(ScannerRuntime::Uvx));
    assert_eq!(status.version, None);
    assert_eq!(status.uv_source, Some(ScannerUvSource::System));

    stub.set_prepared(true);
    let status = scanner::status(&fx.core).unwrap();
    assert_eq!(status.availability, ScannerAvailability::Ready);
    assert_eq!(status.runtime, Some(ScannerRuntime::Uvx));
    assert_eq!(status.version.as_deref(), Some("2.13.7"));
    assert!(status.version_tested);
    assert_eq!(status.uv_source, Some(ScannerUvSource::System));
    let json = serde_json::to_string(&status).unwrap();
    for key in [
        "\"scanner\":\"skillspector\"",
        "\"testedVersion\"",
        "\"versionTested\":true",
        "\"timeoutSecs\":600",
        "\"snykInstalled\":false",
        "\"availability\":\"ready\"",
        "\"runtime\":\"uvx\"",
        "\"uvSource\":\"system\"",
        "\"privateUv\":null",
        "\"privateUvPresent\":false",
        "\"setupSupported\":",
    ] {
        assert!(json.contains(key), "{key} in {json}");
    }
    fx.assert_no_root(&json);
}

#[test]
fn an_untested_skillspector_on_path_is_ready() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &["skillspector"], false);
    stub.set(&StubConfig {
        version: "skillspector 2.14.0".to_owned(),
        ..StubConfig::default()
    });
    let status = scanner::status(&fx.core).unwrap();
    assert_eq!(status.availability, ScannerAvailability::Ready);
    assert_eq!(status.runtime, Some(ScannerRuntime::Path));
    assert_eq!(status.version.as_deref(), Some("2.14.0"));
    assert!(!status.version_tested);
    assert_eq!(status.uv_source, None, "no uv runs it");
}

#[test]
fn prepare_reports_progress_scrubbed_and_does_not_turn_it_on() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &["uvx"], false);
    let home = fx.core.env.home().display().to_string();
    stub.set(&StubConfig {
        prepare_lines: vec![
            "Resolved 42 packages".to_owned(),
            format!("Installed into {home}\u{1b}[0m cache"),
        ],
        ..StubConfig::default()
    });
    let cancel = AtomicBool::new(false);
    let mut lines = Vec::new();
    let status =
        scanner::prepare(&fx.core, &mut |line| lines.push(line.to_owned()), &cancel).unwrap();
    assert_eq!(status.availability, ScannerAvailability::Ready);
    assert!(!status.enabled, "Prepare does not turn it on");
    assert!(stub.prepared());
    assert!(
        lines.iter().any(|line| line == "Resolved 42 packages"),
        "{lines:?}"
    );
    for line in &lines {
        assert!(!line.contains(&home), "{line}");
        assert!(!line.chars().any(char::is_control), "{line:?}");
    }
    fx.assert_no_root(&lines.join("\n"));
}

#[test]
fn prepare_fails_without_uv_or_when_uv_fails() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &[], false);
    let cancel = AtomicBool::new(false);
    let err = scanner::prepare(&fx.core, &mut |_| {}, &cancel).unwrap_err();
    assert_eq!(err.code, ErrorCode::ScannerUnavailable);

    stub.add("uvx");
    stub.set(&StubConfig {
        prepare_exit: 1,
        ..StubConfig::default()
    });
    let err = scanner::prepare(&fx.core, &mut |_| {}, &cancel).unwrap_err();
    assert_eq!(err.code, ErrorCode::ScannerDownloadFailed);
    assert!(!stub.prepared());
    fx.assert_no_root(&err.message);
}

#[test]
fn prepare_is_canceled() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &["uvx"], false);
    stub.set(&StubConfig {
        prepare_hang: true,
        heartbeat: Some(fx.th.root().join("heartbeat")),
        ..StubConfig::default()
    });
    let state = ScannerState::default();
    let running = state.begin_prepare().unwrap();
    let err = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(500));
            // `cancel_external_scan(null)`.
            state.cancel(None);
        });
        scanner::prepare(&fx.core, &mut |_| {}, &running.flag).unwrap_err()
    });
    assert_eq!(err.code, ErrorCode::Canceled);
    assert!(!stub.prepared());
}

#[test]
fn one_prepare_at_a_time() {
    let state = ScannerState::default();
    let first = state.begin_prepare().unwrap();
    assert_eq!(
        state.begin_prepare().err().map(|err| err.code),
        Some(ErrorCode::Locked)
    );
    drop(first);
    assert!(state.begin_prepare().is_ok());
}

/// The GUI's Cancel may reach the backend before `prepare_scanner` does:
/// the next Prepare is then canceled before it starts, once.
#[test]
fn a_cancel_before_prepare_starts_cancels_it() {
    let state = ScannerState::default();
    state.cancel(None);
    assert_eq!(
        state.begin_prepare().err().map(|err| err.code),
        Some(ErrorCode::Canceled)
    );
    let preparing = state.begin_prepare().unwrap();
    // While one runs, a cancel reaches it and is not kept for later.
    state.cancel(None);
    assert!(preparing.flag.load(Ordering::SeqCst));
    drop(preparing);
    assert!(state.begin_prepare().is_ok());
}

#[test]
fn cancel_reaches_one_run_or_every_run() {
    let state = ScannerState::default();
    let first = state.start(Some("run-1".to_owned())).unwrap();
    let second = state.start(Some("run-2".to_owned())).unwrap();
    let prepare = state.begin_prepare().unwrap();
    state.cancel(Some("run-1"));
    assert!(first.flag.load(Ordering::SeqCst));
    assert!(!second.flag.load(Ordering::SeqCst), "another run goes on");
    assert!(!prepare.flag.load(Ordering::SeqCst));
    state.cancel(None);
    assert!(second.flag.load(Ordering::SeqCst));
    assert!(
        prepare.flag.load(Ordering::SeqCst),
        "null cancels Prepare too"
    );
    drop((first, second, prepare));
    let later = state.start(Some("run-1".to_owned())).unwrap();
    assert!(
        !later.flag.load(Ordering::SeqCst),
        "a new run starts uncanceled"
    );
}

/// Off cancels every run (not a Prepare) and drops remembered reports.
#[test]
fn turning_the_scanner_off_cancels_runs_and_forgets_update_reports() {
    let fx = Fx::new();
    let status = scanner::set_enabled(&fx.core, true).unwrap();
    assert!(status.enabled);
    let state = ScannerState::default();
    let run = state.start(Some("run-1".to_owned())).unwrap();
    let prepare = state.begin_prepare().unwrap();
    state.remember_update("tidy", dangerous(&fx.th.root().join("run")));
    let status = scanner::set_enabled(&fx.core, false).unwrap();
    assert!(!status.enabled);
    state.turned_off();
    assert!(run.flag.load(Ordering::SeqCst), "the run was canceled");
    assert!(!prepare.flag.load(Ordering::SeqCst), "Prepare goes on");
    assert!(state.take_update("tidy").is_none());
    // A run that began before the switch-off remembers nothing.
    let since = state.generation();
    state.turned_off();
    assert!(!state.remember_update_since("tidy", dangerous(&fx.th.root().join("run")), since));
    assert!(state.take_update("tidy").is_none());
    assert!(state.remember_update_since(
        "tidy",
        dangerous(&fx.th.root().join("run")),
        state.generation()
    ));
}

/// Switching off drops the report attached to an open review.
#[test]
fn turning_the_scanner_off_drops_attached_review_reports() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    stub.answer(&output("safe.json"), 0);
    scanner::set_enabled(&fx.core, true).unwrap();
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    review_scan(&fx, &mut prepared, &AtomicBool::new(false)).unwrap();
    assert!(prepared.external().is_some());
    let state = app_state();
    let (token, _) = state.remember_review(prepared);
    scanner::turned_off(&state);
    let review = state.review(&token).unwrap();
    assert!(review.lock().unwrap().external().is_none());
}

/// Switched off while a review scan runs (holding the review's lock):
/// the run is canceled and nothing stays attached, not even an earlier
/// report.
#[test]
fn a_switch_off_during_a_review_scan_leaves_nothing_attached() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    stub.set(&StubConfig {
        hang: true,
        heartbeat: Some(fx.th.root().join("heartbeat")),
        ..StubConfig::default()
    });
    scanner::set_enabled(&fx.core, true).unwrap();
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    let mut earlier = dangerous(&fx.th.root().join("run"));
    earlier.content_hash = Some(content_hash(prepared.files()));
    prepared.set_external(Some(earlier));
    let state = app_state();
    let (token, _) = state.remember_review(prepared);
    let review = state.review(&token).unwrap();
    let err = std::thread::scope(|scope| {
        let scan = scope.spawn(|| {
            // What `external_scan_review` does.
            let since = state.scanner.generation();
            let generation = state.scanner.generation_counter();
            let running = state.scanner.start(Some("run-1".to_owned())).unwrap();
            let mut prepared = review.lock().unwrap();
            scanner::scan_review(
                &fx.core,
                &mut prepared,
                Run::new(&running.flag, &generation, since),
            )
        });
        let deadline = std::time::Instant::now() + STUB_START_LIMIT;
        while stub.scans().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        scanner::turned_off(&state);
        scan.join().unwrap().unwrap_err()
    });
    assert_eq!(err.code, ErrorCode::ScannerUnavailable);
    assert!(review.lock().unwrap().external().is_none());
}

/// Off: every run is refused and nothing starts.
#[test]
fn runs_are_refused_while_off() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    let cancel = AtomicBool::new(false);
    let err = review_scan(&fx, &mut prepared, &cancel).unwrap_err();
    assert_eq!(err.code, ErrorCode::ScannerUnavailable);
    assert!(prepared.external().is_none());
    skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap();
    let err = library_scan(&fx, "tidy", &cancel).unwrap_err();
    assert_eq!(err.code, ErrorCode::ScannerUnavailable);
    assert!(stub.scans().is_empty());
}

#[test]
fn a_local_review_is_scanned_and_installed() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    stub.answer(&output("safe.json"), 0);
    scanner::set_enabled(&fx.core, true).unwrap();
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    let cancel = AtomicBool::new(false);
    let result = review_scan(&fx, &mut prepared, &cancel).unwrap();
    assert_eq!(result.scanner, ExternalScanner::SkillSpector);
    assert_eq!(result.status, ExternalScanStatus::Scanned);
    assert_eq!(result.version, "2.13.7");
    assert!(!result.incomplete);
    let scans = stub.scans();
    assert_eq!(scans.len(), 1);
    assert_eq!(scans[0].files, vec!["SKILL.md".to_owned()]);
    assert!(scans[0].argv.iter().any(|arg| arg == "--offline"));
    let json = serde_json::to_string(&result).unwrap();
    assert!(json.contains("\"scanner\":\"skillspector\""), "{json}");
    assert!(json.contains("\"incomplete\":false"), "{json}");
    fx.assert_no_root(&json);
    assert!(prepared.external().is_some());
    let installed = skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap();
    assert!(installed.external.is_some());

    // A library skill's store content, report only ("Scan again": the
    // review's result is remembered for this content).
    stub.answer(&output("incomplete.json"), 0);
    let generation = AtomicU64::new(0);
    let result = scanner::scan_library(
        &fx.core,
        "tidy",
        Run {
            rescan: true,
            ..Run::new(&cancel, &generation, 0)
        },
    )
    .unwrap()
    .result(&fx.core.env);
    assert!(!result.cached);
    assert!(result.incomplete);
    assert!(
        result
            .findings
            .iter()
            .any(|finding| finding.rule == "incomplete")
    );
}

#[test]
fn a_dangerous_report_needs_install_anyway() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    stub.answer(&output("do-not-install.json"), 1);
    scanner::set_enabled(&fx.core, true).unwrap();
    let (mut prepared, review) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    assert_eq!(review.scan.verdict, ScanVerdict::Clean);
    let cancel = AtomicBool::new(false);
    let result = review_scan(&fx, &mut prepared, &cancel).unwrap();
    assert_eq!(result.status, ExternalScanStatus::Scanned);
    assert_eq!(result.verdict, ScanVerdict::Dangerous);
    assert!(result.findings.iter().all(|f| f.scanner == "skillspector"));

    let err = skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::ScanBlocked);
    assert!(
        err.message.starts_with("SkillSpector found"),
        "{}",
        err.message
    );
    let installed = skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        true,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap();
    assert_eq!(
        installed.external.map(|external| external.verdict),
        Some(ScanVerdict::Dangerous)
    );
}

/// On but not ready: `not_prepared` without running anything; a failed
/// run: `failed`. Neither blocks.
#[test]
fn not_scanned_never_blocks() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &["uvx"], false);
    scanner::set_enabled(&fx.core, true).unwrap();
    let cancel = AtomicBool::new(false);
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    let result = review_scan(&fx, &mut prepared, &cancel).unwrap();
    assert_eq!(result.status, ExternalScanStatus::NotScanned);
    assert_eq!(result.reason, Some(ExternalNotScanned::NotPrepared));
    assert!(stub.scans().is_empty(), "nothing ran");
    skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap();

    stub.set_prepared(true);
    stub.answer("", 2);
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "neat")).unwrap();
    let result = review_scan(&fx, &mut prepared, &cancel).unwrap();
    assert_eq!(result.reason, Some(ExternalNotScanned::Failed));
    fx.assert_no_root(&serde_json::to_string(&result).unwrap());
    skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap();

    let report = ExternalScanResult::of(&fx.core.env, prepared.external().unwrap());
    assert_eq!(report.status, ExternalScanStatus::NotScanned);
}

/// On and ready: every review (a local folder too) must carry its report,
/// and an install without a review is refused. Off, or not ready: no
/// report is needed.
#[test]
fn installs_need_a_report_while_on_and_ready() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &["uvx"], false);
    scanner::set_enabled(&fx.core, true).unwrap();
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    // Not ready yet: nothing required.
    assert!(scanner::require_report(&fx.core, false).is_ok());

    stub.set_prepared(true);
    let err = skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::ExternalScanRequired);
    let err = skills::install_git(
        &fx.core,
        "https://github.com/acme/skills",
        None,
        None,
        None,
        false,
        None,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::ExternalScanRequired);
    let err = skills::install_local(&fx.core, &folder(&fx, "plain"), None, false).unwrap_err();
    assert_eq!(err.code, ErrorCode::ExternalScanRequired);
    let err = skills::update(&fx.core, "tidy", "0123abc", false, None, None, None).unwrap_err();
    assert_eq!(err.code, ErrorCode::ExternalScanRequired);

    stub.answer(&output("safe.json"), 0);
    let cancel = AtomicBool::new(false);
    review_scan(&fx, &mut prepared, &cancel).unwrap();
    skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap();

    scanner::set_enabled(&fx.core, false).unwrap();
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "neat")).unwrap();
    skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap();
    skills::install_local(&fx.core, &folder(&fx, "plain"), None, false).unwrap();
}

fn git_run(fx: &Fx, git: &Path, cwd: &Path, args: &[&str]) {
    let status = fx
        .th
        .command(git)
        .envs(git_vars(&fx.th, git))
        .current_dir(cwd)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

/// `update_skill` with a remembered report, driven as the command does
/// (take, update, restore on failure): with SkillSpector on and ready an
/// update needs a report, a dangerous one blocks until allowed and is kept
/// for the retry, a report of other content is `entry_changed`, and once
/// the scanner is turned off the old report is gone and the update goes
/// through.
#[test]
fn update_skill_gates_on_the_remembered_report() {
    let Some(git) = system_git_or_skip("update_skill_gates_on_the_remembered_report") else {
        return;
    };
    let mut fx = Fx::with_git("test-desk", &git);
    let home = fx.th.home();
    let bare = home.join("up.git");
    init_bare(&fx.th, &git, &bare);
    git_run(
        &fx,
        &git,
        &home,
        &["init", "--quiet", "--initial-branch=main", "work"],
    );
    let work = home.join("work");
    git_run(&fx, &git, &work, &["remote", "add", "origin", "../up.git"]);
    let skill = work.join("skills").join("alpha");
    std::fs::create_dir_all(&skill).unwrap();
    let push = |fx: &Fx, text: &str, message: &str| {
        std::fs::write(skill.join("SKILL.md"), CLEAN.replace("tidy", text)).unwrap();
        git_run(fx, &git, &work, &["add", "-A"]);
        git_run(fx, &git, &work, &["commit", "--quiet", "-m", message]);
        git_run(fx, &git, &work, &["push", "--quiet", "origin", "HEAD:main"]);
    };
    push(&fx, "alpha", "initial");
    let url = format!(
        "file:///{}",
        bare.to_string_lossy()
            .replace('\\', "/")
            .trim_start_matches('/')
    );
    skills::install_git(
        &fx.core,
        &url,
        Some("skills/alpha".to_owned()),
        None,
        Some("alpha".to_owned()),
        false,
        Some(TrustGrantArg::Always {
            scope: SourceScope::Repo,
        }),
    )
    .unwrap();
    push(&fx, "alpha v2", "v2");
    let checks = skills::check_updates(&fx.core, &["alpha".to_owned()]).unwrap();
    let latest = checks[0].latest.clone().unwrap();
    let files = {
        let store = fx.core.open_store().unwrap().unwrap();
        install::cached_latest(&store, &skills::sx(&fx.core), "alpha")
            .unwrap()
            .unwrap()
    };
    let run_root = fx.th.root().join("run");
    let scanned = |hash: String| {
        let mut report = dangerous(&run_root);
        report.content_hash = Some(hash);
        report
    };

    // On and ready (git stays on PATH).
    let _stub = {
        let stub = stub(&mut fx, &["uvx"], true);
        stub.set_prepared(true);
        stub
    };
    scanner::set_enabled(&fx.core, true).unwrap();
    // What `update_skill` does around `skills::update`.
    let state = ScannerState::default();
    let update_skill = |fx: &Fx, allow: bool| {
        let external = state.take_update("alpha");
        let kept = external.clone();
        let result = skills::update(&fx.core, "alpha", &latest, allow, None, None, external);
        if result.is_err()
            && let Some(report) = kept
        {
            state.restore_update("alpha", report);
        }
        result
    };

    assert_eq!(
        update_skill(&fx, false).unwrap_err().code,
        ErrorCode::ExternalScanRequired
    );
    state.remember_update("alpha", scanned(content_hash(&files)));
    let err = update_skill(&fx, false).unwrap_err();
    assert_eq!(err.code, ErrorCode::ScanBlocked);
    let err = update_skill(&fx, false).unwrap_err();
    assert_eq!(err.code, ErrorCode::ScanBlocked, "kept for the retry");
    // A report of other content does not gate this update.
    state.remember_update("alpha", scanned("sha256:other".to_owned()));
    assert_eq!(
        update_skill(&fx, false).unwrap_err().code,
        ErrorCode::EntryChanged
    );

    // Dangerous again, then the scanner turned off: the old report is
    // gone and the update goes through.
    state.remember_update("alpha", scanned(content_hash(&files)));
    scanner::set_enabled(&fx.core, false).unwrap();
    state.turned_off();
    let updated = update_skill(&fx, false).unwrap();
    assert_eq!(updated.to, latest);
    assert!(updated.external.is_none());
}

/// A [`Download`] that must not be used: with uv on `PATH`, Set up never
/// downloads uv.
struct NoDownload;

impl Download for NoDownload {
    fn fetch(
        &self,
        url: &str,
        _out: &mut dyn Write,
        _max: u64,
        _progress: &mut dyn FnMut(u64, u64),
        _cancel: Option<&AtomicBool>,
    ) -> Result<u64, CoreError> {
        panic!("nothing is downloaded with uv on PATH, yet {url} was asked for");
    }
}

/// `setup_scanner` takes Prepare's slot (`begin_prepare`), so a Set up
/// while a Prepare runs (and the reverse) is `locked`, and so is
/// `remove_private_uv`; a removal holds the slot too and leaves a cancel
/// kept for the next Prepare or Set up as it is.
#[test]
fn setup_and_remove_share_the_prepare_slot() {
    let state = ScannerState::default();
    let prepare = state.begin_prepare().unwrap();
    for code in [
        state.begin_prepare().err().map(|err| err.code),
        state.begin_remove().err().map(|err| err.code),
    ] {
        assert_eq!(code, Some(ErrorCode::Locked));
    }
    drop(prepare);

    let removing = state.begin_remove().unwrap();
    assert_eq!(
        state.begin_prepare().err().map(|err| err.code),
        Some(ErrorCode::Locked)
    );
    drop(removing);

    // A Cancel that beat `setup_scanner` to the backend outlives a removal
    // and cancels the next Set up before it starts, once.
    state.cancel(None);
    drop(state.begin_remove().unwrap());
    assert_eq!(
        state.begin_prepare().err().map(|err| err.code),
        Some(ErrorCode::Canceled)
    );
    assert!(state.begin_prepare().is_ok());
}

/// A scan may run through the private uvx: Remove is `locked` while one
/// is registered, and no scan starts while Remove deletes it (on Windows a
/// running uvx would leave a half-deleted folder).
#[test]
fn remove_and_scans_exclude_each_other() {
    let state = ScannerState::default();
    let scan = state.start(Some("run-1".to_owned())).unwrap();
    let err = state.begin_remove().err().unwrap();
    assert_eq!(err.code, ErrorCode::Locked);
    assert!(err.message.contains("scan is running"), "{}", err.message);
    drop(scan);

    let removing = state.begin_remove().unwrap();
    assert_eq!(
        state
            .start(Some("run-2".to_owned()))
            .err()
            .map(|err| err.code),
        Some(ErrorCode::Locked)
    );
    drop(removing);
    let scan = state.start(Some("run-2".to_owned())).unwrap();
    assert!(!scan.flag.load(Ordering::SeqCst));
    drop(scan);
    // A Prepare running (id `None`) still locks Remove as before; a scan
    // runs beside a Prepare.
    let prepare = state.begin_prepare().unwrap();
    assert!(state.start(Some("run-3".to_owned())).is_ok());
    assert_eq!(
        state.begin_remove().err().map(|err| err.code),
        Some(ErrorCode::Locked)
    );
    drop(prepare);
}

/// uv on `PATH`: Set up prepares with it and downloads nothing; every
/// event is one of uv's lines.
#[test]
fn setup_with_uv_on_path_only_prepares() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &["uvx"], false);
    stub.set(&StubConfig {
        prepare_lines: vec!["Resolved 42 packages".to_owned()],
        ..StubConfig::default()
    });
    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
    let status = scanner::setup(
        &fx.core,
        &NoDownload,
        &mut |progress| events.push(progress),
        &cancel,
    )
    .unwrap();
    assert_eq!(status.availability, ScannerAvailability::Ready);
    assert_eq!(status.uv_source, Some(ScannerUvSource::System));
    assert_eq!(status.private_uv, None);
    assert!(!status.enabled, "Set up does not turn it on");
    assert!(stub.prepared());
    assert!(
        events
            .iter()
            .all(|event| event.received.is_none() && event.total.is_none()),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| event.line == "Resolved 42 packages"),
        "{events:?}"
    );
    assert!(!skillspector::uv::root(&fx.core.home).exists());
}

/// No uv on `PATH` (an empty stub folder alone on it), the test uv
/// archive behind the debug hook; the archive and a handle over the
/// private uv's folder (the installed stub's config, log and `prepared`).
fn no_uv(fx: &mut Fx) -> (PathBuf, SkillSpectorStub) {
    let _ = stub(fx, &[], false);
    let archive = uv_archive(&fx.th.root().join("uv-release"));
    fx.core.env = fx
        .core
        .env
        .with_var(brand::TEST_UV_ARCHIVE_ENV_VAR, archive.clone());
    (archive, SkillSpectorStub::private(&fx.core.home))
}

/// No uv on `PATH`: the uv download's progress (`received` of `total`,
/// no line), then uv's lines (scrubbed, no byte counts); ready through
/// the private uv, not turned on.
#[test]
fn setup_downloads_uv_then_prepares_with_it() {
    let mut fx = Fx::new();
    let (archive, private) = no_uv(&mut fx);
    let home = fx.core.env.home().display().to_string();
    private.set(&StubConfig {
        prepare_lines: vec![
            "Resolved 42 packages".to_owned(),
            format!("Installed into {home}\u{1b}[0m cache"),
        ],
        ..StubConfig::default()
    });
    let size = u32::try_from(std::fs::metadata(&archive).unwrap().len()).unwrap();
    let download = FakeDownload::file(&archive).slow(16 * 1024, Duration::from_millis(1));
    let cancel = AtomicBool::new(false);
    let mut events = Vec::new();
    let status = scanner::setup(
        &fx.core,
        &download,
        &mut |progress| events.push(progress),
        &cancel,
    )
    .unwrap();
    assert_eq!(download.asked().len(), 1);
    assert_eq!(status.availability, ScannerAvailability::Ready);
    assert_eq!(status.runtime, Some(ScannerRuntime::Uvx));
    assert_eq!(status.uv_source, Some(ScannerUvSource::Private));
    assert_eq!(
        status.private_uv.as_deref(),
        Some(skillspector::uv_pin::VERSION)
    );
    assert!(status.setup_supported);
    assert!(!status.enabled, "Set up does not turn it on");
    assert!(private.prepared());

    let split = events
        .iter()
        .position(|event| event.received.is_none())
        .expect("uv's lines follow the download");
    let (downloads, lines) = events.split_at(split);
    assert!(downloads.len() > 1, "{downloads:?}");
    for event in downloads {
        assert_eq!((event.line.as_str(), event.total), ("", Some(size)));
    }
    assert_eq!(
        downloads.last().and_then(|event| event.received),
        Some(size)
    );
    assert!(
        lines
            .iter()
            .all(|event| event.received.is_none() && event.total.is_none()),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|event| event.line == "Resolved 42 packages"),
        "{lines:?}"
    );
    for event in lines {
        assert!(!event.line.contains(&home), "{event:?}");
        assert!(!event.line.chars().any(char::is_control), "{event:?}");
    }
    let json = serde_json::to_string(&downloads[0]).unwrap();
    assert!(
        json.contains("\"received\":") && json.contains(&format!("\"total\":{size}")),
        "{json}"
    );
    let json = serde_json::to_string(&status).unwrap();
    for key in [
        "\"uvSource\":\"private\"",
        &format!("\"privateUv\":\"{}\"", skillspector::uv_pin::VERSION),
        "\"setupSupported\":true",
    ] {
        assert!(json.contains(key), "{key} in {json}");
    }
    fx.assert_no_root(&json);

    // Set up again: already installed, nothing downloaded.
    let again = FakeDownload::file(&archive);
    scanner::setup(&fx.core, &again, &mut |_| {}, &cancel).unwrap();
    assert!(again.asked().is_empty());
}

/// `cancel_external_scan(null)` mid-download: `canceled`, no private uv.
#[test]
fn setup_is_canceled_mid_download() {
    let mut fx = Fx::new();
    let (archive, _private) = no_uv(&mut fx);
    let download = FakeDownload::file(&archive).slow(4 * 1024, Duration::from_millis(20));
    let state = ScannerState::default();
    let preparing = state.begin_prepare().unwrap();
    let mut received = Vec::new();
    let err = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            state.cancel(None);
        });
        scanner::setup(
            &fx.core,
            &download,
            &mut |progress| received.extend(progress.received),
            &preparing.flag,
        )
        .unwrap_err()
    });
    assert_eq!(err.code, ErrorCode::Canceled);
    assert!(!received.is_empty(), "it was downloading");
    let status = scanner::status(&fx.core).unwrap();
    assert_eq!(status.availability, ScannerAvailability::NotAvailable);
    assert_eq!(status.private_uv, None);
}

/// A failed uv download: `scanner_download_failed`, nothing installed, no
/// home folder in the message.
#[test]
fn setup_fails_when_uv_cannot_be_downloaded() {
    let mut fx = Fx::new();
    let (_, private) = no_uv(&mut fx);
    let home = fx.core.env.home().display().to_string();
    let download = FakeDownload::default().failing(&format!("no route from {home}"));
    let err =
        scanner::setup(&fx.core, &download, &mut |_| {}, &AtomicBool::new(false)).unwrap_err();
    assert_eq!(err.code, ErrorCode::ScannerDownloadFailed);
    assert!(!err.message.contains(&home), "{}", err.message);
    assert!(!private.prepared());
    assert_eq!(scanner::status(&fx.core).unwrap().private_uv, None);
}

/// `remove_private_uv` deletes the private uv with its cache and Python
/// (the whole folder) and leaves the switch on; again, nothing to do.
#[test]
fn remove_private_uv_deletes_its_folder_and_leaves_the_switch() {
    let mut fx = Fx::new();
    let (archive, _private) = no_uv(&mut fx);
    let cancel = AtomicBool::new(false);
    scanner::setup(
        &fx.core,
        &FakeDownload::file(&archive),
        &mut |_| {},
        &cancel,
    )
    .unwrap();
    scanner::set_enabled(&fx.core, true).unwrap();
    assert!(scanner::status(&fx.core).unwrap().private_uv_present);
    let root = skillspector::uv::root(&fx.core.home);
    for folder in ["cache", "python"] {
        std::fs::create_dir_all(root.join(folder).join("left")).unwrap();
    }
    let status = scanner::remove_uv(&fx.core).unwrap();
    assert!(!root.exists());
    assert_eq!(status.availability, ScannerAvailability::NotAvailable);
    assert_eq!(
        (status.uv_source, status.private_uv.as_deref()),
        (None, None)
    );
    assert!(!status.private_uv_present);
    assert!(status.enabled, "the switch is left as is");
    let status = scanner::remove_uv(&fx.core).unwrap();
    assert_eq!(status.private_uv, None);
}

/// Surjection's uv folder without an installed uv (a failed or canceled Set
/// up, uv's cache): present but no version; Remove deletes it too.
#[test]
fn a_leftover_uv_folder_is_present_and_removed() {
    let mut fx = Fx::new();
    let (_, _private) = no_uv(&mut fx);
    let root = skillspector::uv::root(&fx.core.home);
    std::fs::create_dir_all(root.join("cache").join("left")).unwrap();
    let status = scanner::status(&fx.core).unwrap();
    assert_eq!(status.availability, ScannerAvailability::NotAvailable);
    assert_eq!(status.private_uv, None);
    assert!(status.private_uv_present);
    let json = serde_json::to_string(&status).unwrap();
    assert!(json.contains("\"privateUvPresent\":true"), "{json}");

    let status = scanner::remove_uv(&fx.core).unwrap();
    assert!(!root.exists());
    assert!(!status.private_uv_present);
}

/// Another `Core` over `fx`'s home, for the background worker (which owns
/// its `Arc`).
fn shared_core(fx: &Fx) -> Arc<super::Core> {
    Arc::new(super::Core {
        env: fx.core.env.clone(),
        fs: Box::new(fx.th.fs()),
        home: fx.core.home.clone(),
        delivery: surjection_core::secrets::delivery::DeliveryEnv::new(None, fx.keyring.clone()),
        plan_cache: surjection_core::apply::cache::PlanCache::new(),
    })
}

/// The hand-made INFO stderr of a 2.13.7 scan.
fn info_lines() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/skillspector/stderr/info-2.13.7.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// What the background queue sent; with `watch`, also which skills a
/// last event (finished, failed) found still `scanning` in the queue.
#[derive(Default)]
struct Collected {
    progress: Mutex<Vec<ExternalScanProgress>>,
    background: Mutex<Vec<BackgroundScanEvent>>,
    dangerous: Mutex<Vec<BackgroundScanDangerous>>,
    watch: std::sync::OnceLock<Arc<ScannerState>>,
    stale: Mutex<Vec<String>>,
}

impl ScanEvents for Collected {
    fn progress(&self, event: ExternalScanProgress) {
        self.progress.lock().unwrap().push(event);
    }

    fn background(&self, event: BackgroundScanEvent) {
        let last = matches!(
            event.state,
            BackgroundScanState::Finished | BackgroundScanState::Failed
        );
        if last
            && let Some(state) = self.watch.get()
            && let Some((ExternalScanState::Scanning, _)) = state.background_of(&event.id)
        {
            self.stale.lock().unwrap().push(event.id.clone());
        }
        self.background.lock().unwrap().push(event);
    }

    fn dangerous(&self, event: BackgroundScanDangerous) {
        if let Some(state) = self.watch.get()
            && let Some((ExternalScanState::Scanning, _)) = state.background_of(&event.id)
        {
            self.stale.lock().unwrap().push(event.id.clone());
        }
        self.dangerous.lock().unwrap().push(event);
    }
}

impl Collected {
    /// Waits (at most a minute) until `count` scans finished or failed.
    fn wait_for_ends(&self, count: usize) {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            let ends = self
                .background
                .lock()
                .unwrap()
                .iter()
                .filter(|event| {
                    matches!(
                        event.state,
                        BackgroundScanState::Finished | BackgroundScanState::Failed
                    )
                })
                .count();
            if ends >= count {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{ends} of {count} ended"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn states(&self) -> Vec<(String, BackgroundScanState)> {
        self.background
            .lock()
            .unwrap()
            .iter()
            .map(|event| (event.id.clone(), event.state))
            .collect()
    }
}

/// "Install after both scans" still needs the report; "Install now"
/// installs without one and asks for the background scan, and the choice
/// is remembered on this machine.
#[test]
fn wait_needs_a_report_and_background_installs_at_once() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    scanner::set_enabled(&fx.core, true).unwrap();
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    let err = skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::ExternalScanRequired);
    let mut installed = skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Background,
    )
    .unwrap();
    assert!(installed.external.is_none());
    assert!(stub.scans().is_empty(), "nothing ran before the install");
    assert!(skills::after_install(
        &fx.core,
        &mut installed,
        ExternalScanMode::Background
    ));
    assert!(installed.warnings.is_empty(), "{:?}", installed.warnings);
    assert_eq!(
        scanner::status(&fx.core).unwrap().install_choice,
        ExternalScanMode::Background
    );

    // A review that carries its report gates on it and queues nothing.
    stub.answer(&output("safe.json"), 0);
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "neat")).unwrap();
    review_scan(&fx, &mut prepared, &AtomicBool::new(false)).unwrap();
    let mut installed = skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Background,
    )
    .unwrap();
    assert!(installed.external.is_some());
    assert!(!skills::after_install(
        &fx.core,
        &mut installed,
        ExternalScanMode::Background
    ));

    // Off: nothing to queue. Wait: never queues, and is remembered.
    scanner::set_enabled(&fx.core, false).unwrap();
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, "plain")).unwrap();
    let mut installed = skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Background,
    )
    .unwrap();
    assert!(!skills::after_install(
        &fx.core,
        &mut installed,
        ExternalScanMode::Background
    ));
    assert!(!skills::after_install(
        &fx.core,
        &mut installed,
        ExternalScanMode::Wait
    ));
    assert_eq!(
        scanner::status(&fx.core).unwrap().install_choice,
        ExternalScanMode::Wait
    );
}

/// A result is remembered by content: the same content again answers at
/// once (review, install, card, library), "Scan again" runs, and the
/// store copy hashes exactly like the reviewed content.
#[test]
fn remembered_results_answer_reviews_installs_and_cards() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    stub.answer(&output("safe.json"), 0);
    scanner::set_enabled(&fx.core, true).unwrap();
    let source = folder(&fx, "tidy");
    let cancel = AtomicBool::new(false);
    let generation = AtomicU64::new(0);

    let (mut prepared, _) = skills::review_local(&fx.core, &source).unwrap();
    let reviewed = content_hash(prepared.files());
    let first = review_scan(&fx, &mut prepared, &cancel).unwrap();
    assert!(!first.cached);
    assert!(first.scanned_at.is_some(), "{first:?}");
    assert_eq!(stub.scans().len(), 1);

    let (mut again, _) = skills::review_local(&fx.core, &source).unwrap();
    let second = review_scan(&fx, &mut again, &cancel).unwrap();
    assert!(second.cached);
    assert_eq!(second.scanned_at, first.scanned_at);
    assert_eq!(stub.scans().len(), 1, "answered from the cache");
    assert!(again.external().is_some());

    let rescan = scanner::scan_review(
        &fx.core,
        &mut again,
        Run {
            rescan: true,
            ..Run::new(&cancel, &generation, 0)
        },
    )
    .unwrap();
    assert!(!rescan.cached);
    assert_eq!(stub.scans().len(), 2, "Scan again runs");

    // A review that opens: the remembered result, no probe, no run.
    let (mut opened, _) = skills::review_local(&fx.core, &source).unwrap();
    let calls = stub.calls().len();
    let remembered = scanner::remembered_review(
        &fx.core,
        &mut opened,
        &surjection_core::scan::external::skillspector::results::Ran::pinned(),
        &generation,
        0,
    )
    .unwrap()
    .unwrap();
    assert!(remembered.cached);
    assert!(opened.external().is_some());
    assert_eq!(stub.calls().len(), calls, "nothing started");

    // "Install after both scans" of a review without a report takes it.
    let (mut fresh, _) = skills::review_local(&fx.core, &source).unwrap();
    let installed = skills::install_reviewed(
        &fx.core,
        &mut fresh,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Wait,
    )
    .unwrap();
    assert!(installed.external.is_some());
    assert_eq!(stub.scans().len(), 2);

    // The store copy is exactly the reviewed content.
    let store = fx.core.open_store().unwrap().unwrap();
    let stored = surjection_core::skills::store::read_content(&store, &installed.id).unwrap();
    assert_eq!(content_hash(&stored), reviewed);
    drop(store);

    let state = ScannerState::default();
    let statuses = scanner::statuses(
        &fx.core,
        &state,
        &[installed.id.clone(), "missing".to_owned()],
    )
    .unwrap();
    assert_eq!(statuses[0].state, ExternalScanState::Scanned);
    let card = statuses[0].result.as_ref().unwrap();
    assert!(card.cached);
    assert_eq!(card.scanned_at, rescan.scanned_at);
    assert_eq!(statuses[1].state, ExternalScanState::NotScanned);
    assert!(statuses[1].result.is_none());

    let library = library_scan(&fx, &installed.id, &cancel).unwrap();
    assert!(library.cached);
    assert_eq!(stub.scans().len(), 2);
    fx.assert_no_root(&serde_json::to_string(&statuses).unwrap());
}

/// Background scans run one at a time, report allowlisted steps, are
/// remembered, and a dangerous result raises its own event.
#[test]
fn background_scans_run_one_at_a_time_and_flag_dangerous_content() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    stub.set(&StubConfig {
        stdout: output("do-not-install.json"),
        exit: 1,
        stderr: Some(info_lines()),
        ..StubConfig::default()
    });
    scanner::set_enabled(&fx.core, true).unwrap();
    for name in ["tidy", "neat"] {
        let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, name)).unwrap();
        skills::install_reviewed(
            &fx.core,
            &mut prepared,
            None,
            false,
            false,
            None,
            None,
            ExternalScanMode::Background,
        )
        .unwrap();
    }
    assert!(stub.scans().is_empty());

    let core = shared_core(&fx);
    let state = Arc::new(ScannerState::default());
    let events = Arc::new(Collected::default());
    let _ = events.watch.set(Arc::clone(&state));
    let tidy = state.enqueue(Arc::clone(&core), events.clone(), "tidy", false);
    let neat = state.enqueue(Arc::clone(&core), events.clone(), "neat", false);
    assert_ne!(tidy, neat);
    assert_eq!(
        state.enqueue(Arc::clone(&core), events.clone(), "tidy", false),
        tidy,
        "queued or running once"
    );
    events.wait_for_ends(2);

    assert!(
        events.stale.lock().unwrap().is_empty(),
        "a last event went out while the scan still read as scanning"
    );
    use BackgroundScanState::{Finished, Queued, Started};
    let states = events.states();
    assert_eq!(
        states,
        [
            ("tidy".to_owned(), Queued),
            ("neat".to_owned(), Queued),
            ("tidy".to_owned(), Started),
            ("tidy".to_owned(), Finished),
            ("neat".to_owned(), Started),
            ("neat".to_owned(), Finished),
        ]
    );
    let background = events.background.lock().unwrap().clone();
    let finished = background
        .iter()
        .find(|event| event.state == Finished)
        .unwrap();
    assert_eq!(finished.run_id, tidy);
    assert_eq!(
        finished.result.as_ref().unwrap().verdict,
        ScanVerdict::Dangerous
    );
    let dangerous = events.dangerous.lock().unwrap().clone();
    let named: Vec<(&str, &str)> = dangerous
        .iter()
        .map(|event| (event.id.as_str(), event.name.as_str()))
        .collect();
    assert_eq!(named, [("tidy", "tidy"), ("neat", "neat")]);

    let progress = events.progress.lock().unwrap().clone();
    let total = surjection_core::scan::external::skillspector::progress::ANALYZERS.len();
    for run in [&tidy, &neat] {
        let steps: Vec<&ExternalScanProgress> =
            progress.iter().filter(|step| &step.run_id == run).collect();
        assert_eq!(steps.len(), total, "{run}");
        assert!(steps.iter().all(|step| step.total as usize == total));
        assert!(steps.iter().all(|step| {
            surjection_core::scan::external::skillspector::progress::ANALYZERS
                .contains(&step.analyzer.as_str())
        }));
    }
    let json = serde_json::to_string(&progress).unwrap();
    assert!(!json.contains("OSV"), "no raw line crosses: {json}");
    assert!(!json.contains("requests"), "no raw line crosses: {json}");

    // Remembered: the card reads it, and queueing again takes the cache.
    let statuses = scanner::statuses(&fx.core, &state, &["tidy".to_owned()]).unwrap();
    assert_eq!(statuses[0].state, ExternalScanState::Scanned);
    let scans = stub.scans().len();
    assert_eq!(scans, 2);
    state.enqueue(Arc::clone(&core), events.clone(), "tidy", false);
    events.wait_for_ends(3);
    assert_eq!(stub.scans().len(), scans, "answered from the cache");
    let last = events.background.lock().unwrap().last().cloned().unwrap();
    assert!(last.result.unwrap().cached);
}

/// Turned off mid-run: the run is canceled, its result and the queued
/// scans are dropped, and nothing is remembered (as after a quit).
#[test]
fn a_background_scan_turned_off_midway_keeps_nothing() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    let heartbeat = fx.th.root().join("heartbeat");
    stub.set(&StubConfig {
        hang: true,
        heartbeat: Some(heartbeat),
        ..StubConfig::default()
    });
    scanner::set_enabled(&fx.core, true).unwrap();
    for name in ["tidy", "neat"] {
        let (mut prepared, _) = skills::review_local(&fx.core, &folder(&fx, name)).unwrap();
        skills::install_reviewed(
            &fx.core,
            &mut prepared,
            None,
            false,
            false,
            None,
            None,
            ExternalScanMode::Background,
        )
        .unwrap();
    }
    let core = shared_core(&fx);
    let state = Arc::new(ScannerState::default());
    let events = Arc::new(Collected::default());
    let _ = events.watch.set(Arc::clone(&state));
    state.enqueue(Arc::clone(&core), events.clone(), "tidy", false);
    state.enqueue(Arc::clone(&core), events.clone(), "neat", false);
    let deadline = std::time::Instant::now() + STUB_START_LIMIT;
    while stub.scans().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        state.background_of("tidy").map(|(state, _)| state),
        Some(ExternalScanState::Scanning)
    );
    assert_eq!(
        state.background_of("neat").map(|(state, _)| state),
        Some(ExternalScanState::Queued)
    );
    // What `set_scanner_enabled(false)` does.
    scanner::set_enabled(&fx.core, false).unwrap();
    state.turned_off();
    events.wait_for_ends(2);

    let background = events.background.lock().unwrap().clone();
    let failed: Vec<(&str, ErrorCode)> = background
        .iter()
        .filter(|event| event.state == BackgroundScanState::Failed)
        .map(|event| (event.id.as_str(), event.error.as_ref().unwrap().code))
        .collect();
    assert_eq!(
        failed,
        [
            ("tidy", ErrorCode::ScannerUnavailable),
            ("neat", ErrorCode::ScannerUnavailable)
        ]
    );
    assert!(events.dangerous.lock().unwrap().is_empty());
    assert!(
        !fx.core
            .home
            .cache_dir()
            .join(surjection_core::scan::external::skillspector::results::RESULTS_DIR)
            .exists(),
        "nothing remembered"
    );
    // After a restart (a fresh state), the card reads "not scanned".
    let statuses =
        scanner::statuses(&fx.core, &ScannerState::default(), &["tidy".to_owned()]).unwrap();
    assert_eq!(statuses[0].state, ExternalScanState::NotScanned);
}

/// Each skill's background events, in order.
fn states_of(events: &Collected, id: &str) -> Vec<BackgroundScanState> {
    events
        .states()
        .into_iter()
        .filter(|(event_id, _)| event_id == id)
        .map(|(_, state)| state)
        .collect()
}

/// Installs `name` from a review without a report, "Install now".
fn install_now(fx: &Fx, name: &str) -> skills::SkillInstalled {
    let (mut prepared, _) = skills::review_local(&fx.core, &folder(fx, name)).unwrap();
    skills::install_reviewed(
        &fx.core,
        &mut prepared,
        None,
        false,
        false,
        None,
        None,
        ExternalScanMode::Background,
    )
    .unwrap()
}

/// On but not ready (needs Prepare): nothing is queued, so nothing
/// promises a scan; once ready, it is.
#[test]
fn background_installs_queue_only_when_skillspector_is_ready() {
    let mut fx = Fx::new();
    let stub = stub(&mut fx, &["uvx"], false);
    scanner::set_enabled(&fx.core, true).unwrap();
    let mut installed = install_now(&fx, "tidy");
    assert!(!skills::after_install(
        &fx.core,
        &mut installed,
        ExternalScanMode::Background
    ));
    assert!(installed.warnings.is_empty(), "{:?}", installed.warnings);
    stub.set_prepared(true);
    assert!(skills::after_install(
        &fx.core,
        &mut installed,
        ExternalScanMode::Background
    ));
}

/// "Install now" during the review's scan: the dialog cancels it, the
/// review is free again at once (not after the scan's minutes), the
/// canceled report gates nothing, and the background scan is still queued.
#[test]
fn a_canceled_review_scan_frees_the_review_and_the_background_scan_still_runs() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    stub.set(&StubConfig {
        hang: true,
        heartbeat: Some(fx.th.root().join("heartbeat")),
        ..StubConfig::default()
    });
    scanner::set_enabled(&fx.core, true).unwrap();
    let (prepared, _) = skills::review_local(&fx.core, &folder(&fx, "tidy")).unwrap();
    let review = Mutex::new(prepared);
    let state = ScannerState::default();
    let since = state.generation();
    let generation = state.generation_counter();
    std::thread::scope(|scope| {
        let scan = scope.spawn(|| {
            // What `external_scan_review` does.
            let running = state.start(Some("run-1".to_owned())).unwrap();
            let mut prepared = review.lock().unwrap();
            scanner::scan_review(
                &fx.core,
                &mut prepared,
                Run::new(&running.flag, &generation, since),
            )
            .map(|_| ())
        });
        let deadline = std::time::Instant::now() + STUB_START_LIMIT;
        while stub.scans().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(stub.scans().len(), 1, "the review's scan runs");
        let canceled = std::time::Instant::now();
        state.cancel(Some("run-1"));
        // What `install_reviewed_skill` does next: take the review.
        let mut prepared = review.lock().unwrap();
        let waited = canceled.elapsed();
        assert!(waited < Duration::from_secs(20), "waited {waited:?}");
        assert_eq!(
            prepared.external().and_then(|report| report.reason),
            Some(surjection_core::scan::external::NotScanned::Canceled)
        );
        let mut installed = skills::install_reviewed(
            &fx.core,
            &mut prepared,
            None,
            false,
            false,
            None,
            None,
            ExternalScanMode::Background,
        )
        .unwrap();
        assert_eq!(
            installed.external.as_ref().map(|report| report.status),
            Some(ExternalScanStatus::NotScanned)
        );
        assert!(
            skills::after_install(&fx.core, &mut installed, ExternalScanMode::Background),
            "a canceled run never stands in for the background scan"
        );
        drop(prepared);
        scan.join().unwrap().unwrap();
    });
}

/// Cancel on a waiting card: the scan leaves the queue at once, finishes
/// as `not_scanned` (`canceled`) and never runs; the running one cancels
/// the same way.
#[test]
fn canceling_a_waiting_background_scan_takes_it_out_of_the_queue() {
    let mut fx = Fx::new();
    let stub = ready(&mut fx);
    stub.set(&StubConfig {
        hang: true,
        heartbeat: Some(fx.th.root().join("heartbeat")),
        ..StubConfig::default()
    });
    scanner::set_enabled(&fx.core, true).unwrap();
    install_now(&fx, "tidy");
    install_now(&fx, "neat");
    let core = shared_core(&fx);
    let state = Arc::new(ScannerState::default());
    let events = Arc::new(Collected::default());
    let _ = events.watch.set(Arc::clone(&state));
    let tidy = state.enqueue(Arc::clone(&core), events.clone(), "tidy", false);
    let neat = state.enqueue(Arc::clone(&core), events.clone(), "neat", false);
    let deadline = std::time::Instant::now() + STUB_START_LIMIT;
    while stub.scans().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }

    state.cancel(Some(&neat));
    assert_eq!(state.background_of("neat"), None, "out of the queue");
    use BackgroundScanState::{Finished, Queued, Started};
    assert_eq!(states_of(&events, "neat"), [Queued, Finished]);
    state.cancel(Some(&tidy));
    events.wait_for_ends(2);
    assert_eq!(states_of(&events, "tidy"), [Queued, Started, Finished]);
    assert_eq!(stub.scans().len(), 1, "the canceled waiting scan never ran");
    for event in events.background.lock().unwrap().iter() {
        if event.state == Finished {
            let result = event.result.as_ref().unwrap();
            assert_eq!(result.status, ExternalScanStatus::NotScanned, "{event:?}");
            assert_eq!(
                result.reason,
                Some(ExternalNotScanned::Canceled),
                "{event:?}"
            );
        }
    }
    assert!(events.stale.lock().unwrap().is_empty());
    assert!(events.dangerous.lock().unwrap().is_empty());
}
