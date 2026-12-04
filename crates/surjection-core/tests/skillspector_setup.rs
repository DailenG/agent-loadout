//! "Set up SkillSpector" (M52): the private uv Surjection downloads into
//! `<SURJECTION_HOME>/tools/uv/` when no uv is on `PATH`, against
//! `skillspector-stub` packed as uv and uvx into a `.zip` or `.tar.gz`,
//! served by a fake `Download` (no network). Verification of the archive
//! and of each file in it, entries never written, cancel, reuse, tamper
//! detection, detection order, the environment of every process the
//! private uv starts, `setup`, `remove` and `status`.

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use support::{Fx, host_os};
use surjection_core::brand::TEST_UV_ARCHIVE_ENV_VAR;
use surjection_core::scan::external::skillspector::uv::{self, PrivateUv, UvPin};
use surjection_core::scan::external::skillspector::{
    self, Availability, Runner, RuntimeKind, SetupStep, UvSource, uv_pin,
};
use surjection_core::scan::external::{ExternalStatus, NotScanned};
use surjection_core::skills::SkillFiles;
use surjection_core::{CoreError, Env, ErrorCode};
use surjection_testkit::skillspector_stub::{
    ArchiveKind, Entry, FakeDownload, SkillSpectorStub, StubCall, StubConfig, binary, output,
    uv_archive_as, uv_file, write_uv_archive,
};

const KINDS: [ArchiveKind; 2] = [ArchiveKind::Zip, ArchiveKind::TarGz];

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn stub_bytes() -> Vec<u8> {
    std::fs::read(binary()).expect("read skillspector-stub")
}

/// Test archives live outside the data folder.
fn archives(fx: &Fx) -> PathBuf {
    fx.th.root().join("archives")
}

fn private(fx: &Fx, pin: &UvPin) -> PrivateUv {
    PrivateUv::new(&fx.home, uv_pin::VERSION, pin.clone())
}

fn install(private: &PrivateUv, download: &FakeDownload) -> Result<(), CoreError> {
    private.install(download, &mut |_, _| {}, None)
}

/// Every file below `dir`, relative and `/`-separated (empty when it does
/// not exist).
fn files_below(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(next) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = path.strip_prefix(dir).unwrap();
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// Nothing at all was left in the data folder's `tools/uv`.
fn assert_nothing_installed(fx: &Fx, private: &PrivateUv) {
    assert!(!private.installed());
    assert_eq!(files_below(&uv::root(&fx.home)), Vec::<String>::new());
}

/// An empty folder alone on `PATH`.
fn empty_bin(fx: &Fx) -> PathBuf {
    let bin = fx.th.root().join("empty-bin");
    std::fs::create_dir_all(&bin).unwrap();
    bin
}

/// `PATH` = `bin`, the test archive as the pinned uv, and `UV_*` settings
/// of the user's that the private uv must never see.
fn env_with(fx: &Fx, bin: &Path, archive: &Path) -> Env {
    fx.th
        .env_builder(host_os())
        .var("PATH", bin)
        .var(TEST_UV_ARCHIVE_ENV_VAR, archive)
        .var("UV_CACHE_DIR", fx.th.root().join("user-uv-cache"))
        .var("UV_PYTHON_INSTALL_DIR", fx.th.root().join("user-uv-python"))
        .var("UV_TOOL_DIR", fx.th.root().join("user-uv-tools"))
        .build()
}

fn uv_vars(call: &StubCall) -> Vec<(String, String)> {
    call.env
        .iter()
        .filter(|(name, _)| name.to_ascii_uppercase().starts_with("UV_"))
        .map(|(name, value)| (name.to_ascii_uppercase(), value.clone()))
        .collect()
}

/// Exactly `PrivateUv::env` (which depends on the data folder only),
/// nothing of the user's.
fn assert_private_env(fx: &Fx, call: &StubCall) {
    let any_pin = pin_of(&uv_pin::PINNED[0]);
    let mut expected: Vec<(String, String)> = PrivateUv::new(&fx.home, uv_pin::VERSION, any_pin)
        .env()
        .into_iter()
        .map(|(name, value)| (name, value.to_string_lossy().into_owned()))
        .collect();
    expected.sort();
    let mut got = uv_vars(call);
    got.sort();
    assert_eq!(got, expected, "{call:?}");
    for (_, value) in &got {
        assert!(!value.contains("user-uv"), "{value}");
    }
}

fn pin_of(pinned: &uv_pin::PinnedUv) -> UvPin {
    UvPin::from(pinned)
}

#[test]
fn a_verified_archive_installs_only_uv_and_uvx() {
    for kind in KINDS {
        let fx = Fx::new();
        let stub = stub_bytes();
        let (uv_name, uvx_name) = (exe("uv"), exe("uvx"));
        // A real layout: a folder, and files beside uv that are not taken.
        let (uv_path, uvx_path) = (format!("uv-test/{uv_name}"), format!("uv-test/{uvx_name}"));
        let entries = [
            Entry::Dir {
                name: "uv-test/".to_owned(),
            },
            Entry::file(&uv_path, &stub),
            Entry::file(&uvx_path, &stub),
            Entry::file("uv-test/README.md", b"extra"),
            Entry::file("../escaped.txt", b"escaped"),
            Entry::file("/absolute.txt", b"absolute"),
            Entry::link("uv-test/uvw", "/etc/passwd"),
        ];
        let (archive, pin) = write_uv_archive(
            &archives(&fx),
            kind,
            &entries,
            uv_file(&uv_path, &stub),
            uv_file(&uvx_path, &stub),
        );
        let private = private(&fx, &pin);
        // An older version is cleaned up; uv's own folders stay.
        let root = uv::root(&fx.home);
        std::fs::create_dir_all(root.join("0.9.0")).unwrap();
        std::fs::write(root.join("0.9.0").join(&uv_name), b"old").unwrap();
        std::fs::create_dir_all(root.join("cache")).unwrap();
        std::fs::write(root.join("cache").join("kept"), b"cache").unwrap();
        let download = FakeDownload::file(&archive);
        let mut seen = Vec::new();
        private
            .install(
                &download,
                &mut |received, total| seen.push((received, total)),
                None,
            )
            .unwrap();
        assert!(private.installed(), "{kind:?}");
        private.verify().unwrap();
        assert_eq!(std::fs::read(private.uv()).unwrap(), stub);
        assert_eq!(std::fs::read(private.uvx()).unwrap(), stub);
        assert_eq!(
            download.asked(),
            [uv_pin::download_url(uv_pin::VERSION, &pin.archive)]
        );
        assert!(
            download.asked()[0]
                .starts_with("https://github.com/astral-sh/uv/releases/download/0.13.10/")
        );
        assert_eq!(seen.last(), Some(&(pin.archive_size, pin.archive_size)));
        assert_eq!(
            files_below(&root),
            [
                format!("{}/installed.json", uv_pin::VERSION),
                format!("{}/{uv_name}", uv_pin::VERSION),
                format!("{}/{uvx_name}", uv_pin::VERSION),
                "cache/kept".to_owned(),
            ]
        );
        // Nothing outside it either.
        assert!(!fx.home.path.join("tools").join("escaped.txt").exists());
        assert!(!root.join("escaped.txt").exists());
        assert!(!fx.home.path.join("absolute.txt").exists());
        assert!(!Path::new("/absolute.txt").exists());
        assert_eq!(private.root(), root);
        assert!(private.uvx().starts_with(root.join(uv_pin::VERSION)));
    }
}

#[test]
fn a_download_that_is_not_the_pinned_archive_is_refused() {
    for kind in KINDS {
        let fx = Fx::new();
        let (archive, pin) = uv_archive_as(&archives(&fx), kind);
        let bytes = std::fs::read(&archive).unwrap();
        // Another SHA-256.
        let other = UvPin {
            archive_sha256: "0".repeat(64),
            ..pin.clone()
        };
        let private = private(&fx, &other);
        let err = install(&private, &FakeDownload::new(bytes.clone())).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{err}");
        assert!(err.message().contains("nothing was installed"), "{err}");
        assert_nothing_installed(&fx, &private);
        // Another size: one byte more, and one byte less.
        let private = self::private(&fx, &pin);
        let mut longer = bytes.clone();
        longer.push(0);
        let err = install(&private, &FakeDownload::new(longer)).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{err}");
        assert_nothing_installed(&fx, &private);
        let err = install(
            &private,
            &FakeDownload::new(bytes[..bytes.len() - 1].to_vec()),
        )
        .unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{err}");
        assert_nothing_installed(&fx, &private);
        // A pin whose size says otherwise.
        let private = self::private(
            &fx,
            &UvPin {
                archive_size: pin.archive_size + 1,
                ..pin.clone()
            },
        );
        let err = install(&private, &FakeDownload::new(bytes)).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{err}");
        assert_nothing_installed(&fx, &private);
    }
}

#[test]
fn a_file_in_the_archive_that_is_not_pinned_is_refused() {
    for kind in KINDS {
        let fx = Fx::new();
        let stub = stub_bytes();
        let (uv_name, uvx_name) = (exe("uv"), exe("uvx"));
        let mut tampered = stub.clone();
        tampered[100] ^= 0xff;
        // uvx in the archive differs from its pin (same size).
        let (archive, pin) = write_uv_archive(
            &archives(&fx),
            kind,
            &[
                Entry::file(&uv_name, &stub),
                Entry::file(&uvx_name, &tampered),
            ],
            uv_file(&uv_name, &stub),
            uv_file(&uvx_name, &stub),
        );
        let private = private(&fx, &pin);
        let err = install(&private, &FakeDownload::file(&archive)).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{err}");
        assert!(err.message().contains(&uvx_name), "{err}");
        assert_nothing_installed(&fx, &private);

        // Larger than its pin: refused without reading on.
        let mut larger = stub.clone();
        larger.extend_from_slice(&[0; 4096]);
        let (archive, pin) = write_uv_archive(
            &archives(&fx),
            kind,
            &[
                Entry::file(&uv_name, &larger),
                Entry::file(&uvx_name, &stub),
            ],
            uv_file(&uv_name, &stub),
            uv_file(&uvx_name, &stub),
        );
        let private = self::private(&fx, &pin);
        let err = install(&private, &FakeDownload::file(&archive)).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{err}");
        assert!(err.message().contains("larger"), "{err}");
        assert_nothing_installed(&fx, &private);

        // uvx missing from the archive.
        let (archive, pin) = write_uv_archive(
            &archives(&fx),
            kind,
            &[Entry::file(&uv_name, &stub)],
            uv_file(&uv_name, &stub),
            uv_file(&uvx_name, &stub),
        );
        let private = self::private(&fx, &pin);
        let err = install(&private, &FakeDownload::file(&archive)).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{err}");
        assert!(err.message().contains("has no"), "{err}");
        assert_nothing_installed(&fx, &private);
    }
}

#[test]
fn a_pinned_entry_that_is_a_link_is_never_written() {
    for kind in KINDS {
        let fx = Fx::new();
        let stub = stub_bytes();
        let (uv_name, uvx_name) = (exe("uv"), exe("uvx"));
        let outside = fx.th.root().join("outside");
        let (archive, pin) = write_uv_archive(
            &archives(&fx),
            kind,
            &[
                Entry::file(&uv_name, &stub),
                Entry::link(&uvx_name, &outside.to_string_lossy()),
            ],
            uv_file(&uv_name, &stub),
            uv_file(&uvx_name, &stub),
        );
        let private = private(&fx, &pin);
        let err = install(&private, &FakeDownload::file(&archive)).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{err}");
        assert!(err.message().contains("not a regular file"), "{err}");
        assert_nothing_installed(&fx, &private);
        assert!(!outside.exists());
    }
}

#[test]
fn unsafe_pins_are_refused_before_anything_is_downloaded() {
    let fx = Fx::new();
    let (_, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    for path in ["../uv", "/uv", "a/../../uv", r"..\uv"] {
        let mut bad = pin.clone();
        bad.uv.path = path.to_owned();
        let private = private(&fx, &bad);
        let download = FakeDownload::new(Vec::new());
        let err = install(&private, &download).unwrap_err();
        assert_eq!(err.code(), ErrorCode::ScannerVerificationFailed, "{path}");
        assert!(download.asked().is_empty());
        assert_nothing_installed(&fx, &private);
    }
}

#[test]
fn a_failed_or_redirected_download_installs_nothing() {
    let fx = Fx::new();
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let private = private(&fx, &pin);
    let err = install(
        &private,
        &FakeDownload::file(&archive).failing("HTTP status 503"),
    )
    .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ScannerDownloadFailed);
    assert_nothing_installed(&fx, &private);
    let err = install(
        &private,
        &FakeDownload::file(&archive).redirecting("https://evil.example/uv.zip"),
    )
    .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ScannerDownloadFailed);
    assert!(
        err.message()
            .contains("could not be downloaded from evil.example"),
        "{err}"
    );
    assert_nothing_installed(&fx, &private);
    // A redirect to GitHub's asset storage is fine.
    install(
        &private,
        &FakeDownload::file(&archive)
            .redirecting("https://release-assets.githubusercontent.com/x?sig=1"),
    )
    .unwrap();
    assert!(private.installed());
}

#[test]
fn a_cancel_mid_download_leaves_nothing() {
    for kind in KINDS {
        let fx = Fx::new();
        let (archive, pin) = uv_archive_as(&archives(&fx), kind);
        let private = private(&fx, &pin);
        let cancel = AtomicBool::new(false);
        let download = FakeDownload::file(&archive)
            .slow(64 * 1024, Duration::ZERO)
            .canceling_after(256 * 1024);
        let mut last = 0;
        let err = private
            .install(&download, &mut |received, _| last = received, Some(&cancel))
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::Canceled, "{err}");
        assert!(last < pin.archive_size, "{last}");
        assert_nothing_installed(&fx, &private);
        assert!(!uv::root(&fx.home).exists());
    }
}

#[test]
fn an_installed_uv_is_not_downloaded_again_until_it_is_tampered_with() {
    let fx = Fx::new();
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let private = private(&fx, &pin);
    install(&private, &FakeDownload::file(&archive)).unwrap();
    let again = FakeDownload::file(&archive).failing("no network");
    install(&private, &again).unwrap();
    assert!(again.asked().is_empty(), "downloaded again");

    // A changed byte, same size: installed() still reads true (sizes
    // only), verify() fails and makes it read as not installed.
    let mut bytes = std::fs::read(private.uv()).unwrap();
    bytes[200] ^= 0xff;
    std::fs::write(private.uv(), &bytes).unwrap();
    assert!(private.installed());
    let why = private.verify().unwrap_err();
    assert!(why.contains("not the pinned build"), "{why}");
    assert!(!private.installed());
    // Install repairs it.
    let repair = FakeDownload::file(&archive);
    install(&private, &repair).unwrap();
    assert_eq!(repair.asked().len(), 1);
    private.verify().unwrap();
}

#[test]
fn a_tampered_private_uv_is_treated_as_absent() {
    let fx = Fx::new();
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let env = env_with(&fx, &empty_bin(&fx), &archive);
    let stub = SkillSpectorStub::private(&fx.home);
    let private = private(&fx, &pin);
    install(&private, &FakeDownload::file(&archive)).unwrap();
    stub.set_prepared(true);
    let Availability::Ready(runtime) = skillspector::detect(&env, &fx.home) else {
        panic!("the private uv is ready");
    };
    assert_eq!(runtime.uv, Some(UvSource::Private));
    // `uv` (the probe ran `uvx`, which Windows may still hold for a moment
    // after it exits): verify checks both.
    let mut bytes = std::fs::read(private.uv()).unwrap();
    bytes[300] ^= 0xff;
    std::fs::write(private.uv(), &bytes).unwrap();
    assert_eq!(skillspector::find_uv(&env, &fx.home), None);
    assert_eq!(
        skillspector::detect(&env, &fx.home),
        Availability::NotAvailable
    );
    let status = skillspector::status(&env, &fx.fs, &fx.home).unwrap();
    assert_eq!(status.private_uv, None);
    // The folder is still there: Remove deletes it.
    assert!(status.private_uv_present);
    assert!(status.setup_supported);
}

#[test]
fn a_uv_that_cannot_be_read_fails_verify_but_stays_installed() {
    let fx = Fx::new();
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let private = private(&fx, &pin);
    install(&private, &FakeDownload::file(&archive)).unwrap();
    let marker = private.uv().with_file_name("installed.json");
    assert!(marker.is_file());
    // A folder where uv was: opening it to hash it fails (an I/O error,
    // not a mismatch).
    let bytes = std::fs::read(private.uv()).unwrap();
    std::fs::remove_file(private.uv()).unwrap();
    std::fs::create_dir(private.uv()).unwrap();
    let why = private.verify().unwrap_err();
    assert!(why.contains("cannot be read"), "{why}");
    assert!(marker.is_file(), "an I/O error dropped installed.json");
    // Readable again: verified and installed, no repair needed.
    std::fs::remove_dir(private.uv()).unwrap();
    std::fs::write(private.uv(), &bytes).unwrap();
    private.verify().unwrap();
    assert!(private.installed());
    // A real mismatch drops it.
    let mut changed = bytes.clone();
    changed[200] ^= 0xff;
    std::fs::write(private.uv(), &changed).unwrap();
    assert!(
        private
            .verify()
            .unwrap_err()
            .contains("not the pinned build")
    );
    assert!(!marker.exists());
}

/// What `setup` reported: download steps, uv's lines, and the order of
/// the two kinds.
#[derive(Default)]
struct Steps {
    downloads: Vec<(u64, u64)>,
    lines: Vec<String>,
    order: Vec<&'static str>,
}

fn setup(
    fx: &Fx,
    env: &Env,
    download: &FakeDownload,
    cancel: Option<&AtomicBool>,
) -> (Result<skillspector::Runtime, CoreError>, Steps) {
    let Steps {
        mut downloads,
        mut lines,
        mut order,
    } = Steps::default();
    let result = skillspector::setup(
        env,
        &fx.home,
        download,
        &mut |step: SetupStep<'_>| match step {
            SetupStep::Download { received, total } => {
                downloads.push((received, total));
                order.push("download");
            }
            SetupStep::Prepare { line } => {
                lines.push(line.to_owned());
                order.push("prepare");
            }
        },
        cancel,
    );
    order.dedup();
    (
        result,
        Steps {
            downloads,
            lines,
            order,
        },
    )
}

fn prepare_config() -> StubConfig {
    StubConfig {
        prepare_lines: vec![
            "Downloading cpython-3.13".to_owned(),
            "Installed 42 packages in 310ms".to_owned(),
        ],
        stdout: output("safe.json"),
        ..StubConfig::default()
    }
}

#[test]
fn setup_without_uv_downloads_it_then_prepares_with_it() {
    let fx = Fx::new();
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let env = env_with(&fx, &empty_bin(&fx), &archive);
    let stub = SkillSpectorStub::private(&fx.home);
    stub.set(&prepare_config());
    let status = skillspector::status(&env, &fx.fs, &fx.home).unwrap();
    assert_eq!(status.availability, Availability::NotAvailable);
    assert_eq!(status.private_uv, None);
    assert!(status.setup_supported);

    let download = FakeDownload::file(&archive);
    let (
        result,
        Steps {
            downloads,
            lines,
            order,
        },
    ) = setup(&fx, &env, &download, None);
    let runtime = result.unwrap();
    assert_eq!(order, ["download", "prepare"]);
    assert_eq!(downloads.first(), Some(&(0, pin.archive_size)));
    assert_eq!(
        downloads.last(),
        Some(&(pin.archive_size, pin.archive_size))
    );
    assert_eq!(
        lines,
        [
            "Downloading cpython-3.13",
            "Installed 42 packages in 310ms",
            skillspector::WARM_UP_LINE,
        ]
    );
    assert_eq!(runtime.kind, RuntimeKind::Uvx);
    assert_eq!(runtime.uv, Some(UvSource::Private));
    assert_eq!(runtime.program, private(&fx, &pin).uvx());
    assert_eq!(runtime.version, skillspector::VERSION);
    assert!(stub.prepared());
    assert_eq!(download.asked().len(), 1);
    // It does not turn SkillSpector on.
    assert!(!skillspector::settings(&fx.fs, &fx.home).unwrap().enabled);

    let status = skillspector::status(&env, &fx.fs, &fx.home).unwrap();
    assert_eq!(status.availability, Availability::Ready(runtime.clone()));
    assert_eq!(status.private_uv.as_deref(), Some(uv_pin::VERSION));
    assert_eq!(
        skillspector::find_uv(&env, &fx.home),
        Some((runtime.program.clone(), UvSource::Private))
    );

    // A scan through it.
    let mut files = SkillFiles::new();
    files.insert(
        "SKILL.md".to_owned(),
        b"---\nname: tidy\ndescription: Tidies.\n---\n".to_vec(),
    );
    let runner = skillspector::prepare_run(&env, &fx.fs, &fx.home).unwrap();
    let report = runner.scan_files(&env, &fx.home, &files, None);
    assert_eq!(report.status, ExternalStatus::Scanned, "{report:?}");

    // Probes, Prepare and the scan all ran as the private uvx, with
    // exactly its variables.
    let calls = stub.calls();
    assert!(calls.len() >= 4, "{calls:?}");
    assert!(calls.iter().any(|call| call.is_scan()));
    assert!(
        calls
            .iter()
            .any(|call| !call.argv.iter().any(|arg| arg == "--offline"))
    );
    for call in &calls {
        assert_eq!(call.program, "uvx");
        assert_private_env(&fx, call);
    }

    // Setup again: nothing downloaded, prepared again.
    let again = FakeDownload::file(&archive).failing("no network");
    let (result, Steps { downloads, .. }) = setup(&fx, &env, &again, None);
    assert_eq!(result.unwrap(), runtime);
    assert!(downloads.is_empty());
    assert!(again.asked().is_empty());
}

#[test]
fn a_private_uv_without_the_download_needs_prepare() {
    let fx = Fx::new();
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let env = env_with(&fx, &empty_bin(&fx), &archive);
    let stub = SkillSpectorStub::private(&fx.home);
    let private = private(&fx, &pin);
    install(&private, &FakeDownload::file(&archive)).unwrap();
    assert_eq!(
        skillspector::detect(&env, &fx.home),
        Availability::NeedsPrepare {
            uv: private.uvx(),
            source: UvSource::Private
        }
    );
    let report = skillspector::prepare_run(&env, &fx.fs, &fx.home).unwrap_err();
    assert_eq!(report.reason, Some(NotScanned::NotPrepared));
    assert!(
        report
            .detail
            .as_deref()
            .unwrap()
            .contains("surject scanner setup"),
        "{report:?}"
    );
    // `prepare` uses it (never downloading uv).
    let runtime = skillspector::prepare(&env, &fx.home, &mut |_| {}, None).unwrap();
    assert_eq!(runtime.uv, Some(UvSource::Private));
    assert!(stub.prepared());
    for call in stub.calls() {
        assert_private_env(&fx, &call);
    }
}

#[test]
fn a_system_uv_wins_and_never_sees_the_private_variables() {
    let fx = Fx::new();
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    // The private uv is installed and prepared...
    let private_stub = SkillSpectorStub::private(&fx.home);
    install(&private(&fx, &pin), &FakeDownload::file(&archive)).unwrap();
    private_stub.set_prepared(true);
    // ...and the user has uvx on PATH.
    let system = SkillSpectorStub::new(&fx.th.root().join("system"));
    let uvx = system.add("uvx");
    system.set(&prepare_config());
    let env = env_with(&fx, system.bin(), &archive);
    assert_eq!(
        skillspector::find_uv(&env, &fx.home),
        Some((uvx.clone(), UvSource::System))
    );
    // A ready private uv runs while the user's uv is not prepared...
    let Availability::Ready(before) = skillspector::detect(&env, &fx.home) else {
        panic!("the private uv is ready");
    };
    assert_eq!(before.uv, Some(UvSource::Private));
    let private_runs = private_stub.calls().len();
    // Setup prepares with it and downloads nothing.
    let download = FakeDownload::file(&archive);
    let (
        result,
        Steps {
            downloads,
            lines,
            order,
        },
    ) = setup(&fx, &env, &download, None);
    let runtime = result.unwrap();
    assert_eq!(order, ["prepare"]);
    assert!(downloads.is_empty());
    assert!(download.asked().is_empty());
    assert_eq!(
        lines.len(),
        3,
        "uv's two lines and the warm-up's: {lines:?}"
    );
    assert_eq!(runtime.program, uvx);
    assert_eq!(runtime.uv, Some(UvSource::System));
    // ...and the user's uv wins once it is ready.
    assert_eq!(
        skillspector::detect(&env, &fx.home),
        Availability::Ready(runtime.clone())
    );
    let runner = Runner::new(runtime, Duration::from_secs(60));
    let mut files = SkillFiles::new();
    files.insert("SKILL.md".to_owned(), b"# Tidy\n".to_vec());
    let report = runner.scan_files(&env, &fx.home, &files, None);
    assert_eq!(report.status, ExternalStatus::Scanned, "{report:?}");
    // The user's UV_* as before; none of the private uv's.
    let calls = system.calls();
    assert!(calls.len() >= 3, "{calls:?}");
    for call in &calls {
        let names: Vec<String> = uv_vars(call).into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            ["UV_CACHE_DIR", "UV_PYTHON_INSTALL_DIR", "UV_TOOL_DIR"],
            "{call:?}"
        );
        for (_, value) in uv_vars(call) {
            assert!(value.contains("user-uv"), "{value}");
        }
    }
    assert_eq!(
        private_stub.calls().len(),
        private_runs,
        "the private uv ran after the user's was ready"
    );
}

#[test]
fn setup_with_skillspector_on_path_and_no_uv_says_so() {
    let fx = Fx::new();
    let (archive, _) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let bin = SkillSpectorStub::new(&fx.th.root().join("system"));
    bin.add("skillspector");
    let env = env_with(&fx, bin.bin(), &archive);
    let download = FakeDownload::file(&archive);
    let (result, Steps { downloads, .. }) = setup(&fx, &env, &download, None);
    let err = result.unwrap_err();
    assert_eq!(err.code(), ErrorCode::ScannerUnavailable);
    assert_eq!(err.message(), "SkillSpector is already set up (on PATH)");
    assert!(downloads.is_empty() && download.asked().is_empty());
    assert!(!uv::root(&fx.home).exists());
}

#[test]
fn a_skillspector_on_path_wins_over_the_private_uv() {
    let fx = Fx::new();
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let private_stub = SkillSpectorStub::private(&fx.home);
    let private = private(&fx, &pin);
    install(&private, &FakeDownload::file(&archive)).unwrap();
    let bin = SkillSpectorStub::new(&fx.th.root().join("system"));
    let path = bin.add("skillspector");
    let env = env_with(&fx, bin.bin(), &archive);
    // Not prepared: the skillspector on PATH runs.
    let Availability::Ready(runtime) = skillspector::detect(&env, &fx.home) else {
        panic!("skillspector on PATH is ready");
    };
    assert_eq!((runtime.kind, &runtime.program), (RuntimeKind::Path, &path));
    // Prepared: still the one on PATH.
    private_stub.set_prepared(true);
    let Availability::Ready(runtime) = skillspector::detect(&env, &fx.home) else {
        panic!("skillspector on PATH is ready");
    };
    assert_eq!(runtime.kind, RuntimeKind::Path);
    assert_eq!(runtime.uv, None);
    assert!(private_stub.calls().is_empty(), "the private uv was probed");
    // Setup says so, even with the private uv installed.
    let download = FakeDownload::file(&archive);
    let (result, _) = setup(&fx, &env, &download, None);
    let err = result.unwrap_err();
    assert_eq!(err.code(), ErrorCode::ScannerUnavailable);
    assert_eq!(err.message(), "SkillSpector is already set up (on PATH)");
    assert!(download.asked().is_empty());
    // A skillspector that does not answer: the private uv runs.
    bin.set(&StubConfig {
        version_exit: 1,
        ..StubConfig::default()
    });
    let Availability::Ready(runtime) = skillspector::detect(&env, &fx.home) else {
        panic!("the private uv is ready");
    };
    assert_eq!(runtime.uv, Some(UvSource::Private));
    assert_eq!(runtime.program, private.uvx());
}

#[test]
fn a_canceled_setup_download_leaves_nothing() {
    let fx = Fx::new();
    let (archive, _) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let env = env_with(&fx, &empty_bin(&fx), &archive);
    let cancel = AtomicBool::new(false);
    let download = FakeDownload::file(&archive)
        .slow(32 * 1024, Duration::ZERO)
        .canceling_after(64 * 1024);
    let (
        result,
        Steps {
            downloads, lines, ..
        },
    ) = setup(&fx, &env, &download, Some(&cancel));
    assert_eq!(result.unwrap_err().code(), ErrorCode::Canceled);
    assert!(!downloads.is_empty());
    assert!(lines.is_empty());
    assert!(!uv::root(&fx.home).exists());
    let status = skillspector::status(&env, &fx.fs, &fx.home).unwrap();
    assert_eq!(status.private_uv, None);
    assert_eq!(status.availability, Availability::NotAvailable);
}

#[test]
fn remove_deletes_uv_its_cache_and_its_python() {
    let fx = Fx::new();
    let (archive, _) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let env = env_with(&fx, &empty_bin(&fx), &archive);
    assert!(!skillspector::remove_private_uv(&fx.home).unwrap());
    let (result, _) = setup(&fx, &env, &FakeDownload::file(&archive), None);
    result.unwrap();
    let root = uv::root(&fx.home);
    for (folder, file) in [
        ("cache", "archive-v0/skillspector.whl"),
        ("python", "cpython-3.13/python.exe"),
        ("python-bin", "python3.13"),
        ("tool", "skillspector/bin"),
    ] {
        let path = root.join(folder).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"x").unwrap();
    }
    let before = skillspector::status(&env, &fx.fs, &fx.home).unwrap();
    assert!(before.private_uv_present && before.private_uv.is_some());
    skillspector::set_enabled(&fx.fs, &fx.home, true).unwrap();
    assert!(skillspector::remove_private_uv(&fx.home).unwrap());
    assert!(!root.exists());
    assert!(!skillspector::remove_private_uv(&fx.home).unwrap());
    // The switch is left as is; SkillSpector is simply not available.
    let status = skillspector::status(&env, &fx.fs, &fx.home).unwrap();
    assert!(status.enabled);
    assert_eq!(status.private_uv, None);
    assert!(!status.private_uv_present);
    assert_eq!(status.availability, Availability::NotAvailable);
    // PrivateUv::remove is the same.
    let (archive, pin) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let private = private(&fx, &pin);
    install(&private, &FakeDownload::file(&archive)).unwrap();
    assert!(private.remove().unwrap());
    assert!(!private.remove().unwrap());
}

#[test]
fn status_reports_setup_support_from_the_pin() {
    let fx = Fx::new();
    let env = fx
        .th
        .env_builder(host_os())
        .var("PATH", empty_bin(&fx))
        .build();
    let status = skillspector::status(&env, &fx.fs, &fx.home).unwrap();
    assert_eq!(status.setup_supported, uv_pin::pinned().is_some());
    assert_eq!(status.private_uv, None);
    match PrivateUv::pinned(&fx.home) {
        Ok(private) => {
            assert_eq!(private.version(), uv_pin::VERSION);
            assert_eq!(private.pin(), &pin_of(uv_pin::pinned().unwrap()));
            assert!(!private.installed());
        }
        Err(err) => assert_eq!(err.code(), ErrorCode::NotSupportedOnOs),
    }
    // A test archive pin that cannot be read: not supported.
    let missing = fx.th.root().join("missing.zip");
    let env = env_with(&fx, &empty_bin(&fx), &missing);
    let unsupported = skillspector::status(&env, &fx.fs, &fx.home).unwrap();
    assert!(!unsupported.setup_supported);
    assert!(!unsupported.private_uv_present);
    assert!(!skillspector::setup_supported(&env, &fx.home));
    // Prepare then names only the manual routes.
    let err = skillspector::prepare(&env, &fx.home, &mut |_| {}, None).unwrap_err();
    assert_eq!(err.code(), ErrorCode::ScannerUnavailable);
    assert!(
        err.message().ends_with(&skillspector::setup_text(false)),
        "{err}"
    );
    assert!(!err.message().contains("surject scanner setup"), "{err}");
    // With a pin, the whole text.
    let (archive, _) = uv_archive_as(&archives(&fx), ArchiveKind::native());
    let env = env_with(&fx, &empty_bin(&fx), &archive);
    let err = skillspector::prepare(&env, &fx.home, &mut |_| {}, None).unwrap_err();
    assert!(err.message().ends_with(skillspector::SETUP), "{err}");
}
