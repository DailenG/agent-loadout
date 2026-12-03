//! The `skillspector-stub` binary as a fake SkillSpector, uv and uvx
//! (#30), and as the private uv Surjection downloads (M52).
//!
//! [`SkillSpectorStub::new`] makes a `bin` folder; [`SkillSpectorStub::add`]
//! copies the stub into it as `skillspector`, `uvx` or `uv` (plus the
//! platform's executable suffix), so a test puts that folder alone on
//! `PATH`. A `skillspector-stub.json` beside the copies says what they do
//! ([`StubConfig`]). Every call appends one JSON line to
//! `skillspector-stub.log`: the program it ran as, its arguments, its
//! whole environment, the bytes it read on stdin and the files below its
//! last argument. Tests use it to assert what Surjection passes: never a
//! forbidden flag, never a provider key, stdin closed.
//!
//! As `uvx` (or `uv tool run`) it acts like uv's tool runner: with
//! `--offline` it answers only once "prepared" (the `prepared` file, made
//! by a run without `--offline` or by [`SkillSpectorStub::set_prepared`]),
//! else it fails like uv without its cache; then it runs the arguments
//! after `skillspector` as SkillSpector would. With [`StubConfig::hang`]
//! a scan starts a child of its own (a heartbeat every 50 ms) and never
//! exits, so a test can check that a timeout kills the whole tree.
//!
//! The stub's folder (config, log, `prepared`) is the one beside it when
//! that holds a `skillspector-stub.json`, else its parent folder when that
//! does ([`stub_dir`]): so the private uv, installed in
//! `tools/uv/<version>/`, uses `tools/uv/` ([`SkillSpectorStub::private`]).
//! [`uv_archive`] packs the stub as uv and uvx into a release-like archive
//! with its pin ([`UvPin`], `<archive>.pin.json`), and [`FakeDownload`]
//! serves bytes (or fails, cancels or redirects) instead of GitHub.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use surjection_core::paths::SurjectionHome;
use surjection_core::scan::external::download::{Download, check_download_url, copy};
use surjection_core::scan::external::skillspector::uv::{self, UvFile, UvPin};
use surjection_core::{CoreError, ErrorCode};

use crate::op_stub::{built_binary, copy_executable};

/// Config file beside the copies.
pub const CONFIG_FILE: &str = "skillspector-stub.json";
/// Call log beside the copies (one JSON object per line).
pub const LOG_FILE: &str = "skillspector-stub.log";
/// Made once uv "downloaded" SkillSpector.
pub const PREPARED_FILE: &str = "prepared";
/// First argument of the stub's own heartbeat child.
pub const HEARTBEAT_ARG: &str = "__heartbeat";
/// What uv prints when `--offline` finds nothing in its cache.
pub const UV_OFFLINE_ERROR: &str = "  x No solution found when resolving tool dependencies:\n  \
    `-> Because skillspector==2.13.7 was not found in the cache and you require \
    skillspector==2.13.7, we can conclude that your requirements are unsatisfiable.\n\n      \
    hint: Packages were unavailable because the network was disabled. When the network is \
    disabled, registry packages may only be read from the cache.\n";
/// In [`StubConfig::stderr`], replaced by the scanned folder (the last
/// argument), as SkillSpector names it in its errors.
pub const SKILL_PLACEHOLDER: &str = "{skill}";
/// In [`StubConfig::stderr`], replaced by the scanned folder with every
/// backslash doubled, as Python's error reprs and JSON-escaped text print
/// a Windows path.
pub const SKILL_ESCAPED_PLACEHOLDER: &str = "{skill_escaped}";

/// What the stub does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StubConfig {
    /// A scan prints this on stdout.
    #[serde(default)]
    pub stdout: String,
    /// A scan's exit code.
    #[serde(default)]
    pub exit: i32,
    /// A scan prints this on stderr instead of the default line
    /// ([`SKILL_PLACEHOLDER`] and [`SKILL_ESCAPED_PLACEHOLDER`] become the
    /// scanned folder).
    #[serde(default)]
    pub stderr: Option<String>,
    /// Spaces a scan prints on stdout after `stdout`.
    #[serde(default)]
    pub pad: usize,
    /// A scan starts a heartbeat child writing to `heartbeat`, then never
    /// exits.
    #[serde(default)]
    pub hang: bool,
    #[serde(default)]
    pub heartbeat: Option<PathBuf>,
    /// Every call starts a heartbeat child writing here first thing, before
    /// anything else (as `uvx` starts `uv`), so a test can check it never
    /// escapes the kill.
    #[serde(default)]
    pub early_heartbeat: Option<PathBuf>,
    /// `--version` prints this (as SkillSpector).
    pub version: String,
    /// `--version`'s exit code.
    #[serde(default)]
    pub version_exit: i32,
    /// uv's progress lines while preparing (stderr).
    #[serde(default)]
    pub prepare_lines: Vec<String>,
    /// uv's exit code while preparing; not 0: nothing is prepared.
    #[serde(default)]
    pub prepare_exit: i32,
    /// Preparing never ends.
    #[serde(default)]
    pub prepare_hang: bool,
}

impl Default for StubConfig {
    fn default() -> Self {
        Self {
            stdout: String::new(),
            exit: 0,
            stderr: None,
            pad: 0,
            hang: false,
            heartbeat: None,
            early_heartbeat: None,
            version: "skillspector 2.13.7".to_owned(),
            version_exit: 0,
            prepare_lines: Vec::new(),
            prepare_exit: 0,
            prepare_hang: false,
        }
    }
}

/// One call, as the stub saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StubCall {
    /// `skillspector`, `uvx` or `uv`.
    pub program: String,
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// Bytes read from stdin before EOF.
    pub stdin_bytes: usize,
    /// Files below the last argument, relative, `/`-separated.
    pub files: Vec<String>,
}

impl StubCall {
    /// A scan (not a `--version` probe or Prepare).
    pub fn is_scan(&self) -> bool {
        self.argv.iter().any(|arg| arg == "scan")
    }
}

/// A `bin` folder of stub copies.
#[derive(Debug)]
pub struct SkillSpectorStub {
    bin: PathBuf,
}

impl SkillSpectorStub {
    /// An empty `<root>/bin` (no program yet), with the default config.
    pub fn new(root: &Path) -> Self {
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin)
            .unwrap_or_else(|err| panic!("create {}: {err}", bin.display()));
        let stub = Self { bin };
        stub.set(&StubConfig::default());
        stub
    }

    /// A stub folder over the private uv's `tools/uv` of `home` (created,
    /// with the default config): the stub installed there as uv and uvx
    /// reads its config and writes its log and `prepared` here.
    pub fn private(home: &SurjectionHome) -> Self {
        let bin = uv::root(home);
        std::fs::create_dir_all(&bin)
            .unwrap_or_else(|err| panic!("create {}: {err}", bin.display()));
        let stub = Self { bin };
        stub.set(&StubConfig::default());
        stub
    }

    /// The folder to put on `PATH`.
    pub fn bin(&self) -> &Path {
        &self.bin
    }

    /// Copies the stub in as `program` (`skillspector`, `uvx`, `uv`).
    pub fn add(&self, program: &str) -> PathBuf {
        let path = self
            .bin
            .join(format!("{program}{}", std::env::consts::EXE_SUFFIX));
        copy_executable(&binary(), &path);
        path
    }

    pub fn set(&self, config: &StubConfig) {
        let path = self.bin.join(CONFIG_FILE);
        let text = serde_json::to_string_pretty(config).expect("config serializes");
        std::fs::write(&path, text).unwrap_or_else(|err| panic!("write {}: {err}", path.display()));
    }

    /// A scan prints `stdout` and exits with `exit`.
    pub fn answer(&self, stdout: &str, exit: i32) {
        self.set(&StubConfig {
            stdout: stdout.to_owned(),
            exit,
            ..StubConfig::default()
        });
    }

    /// Whether uv "has" SkillSpector in its cache.
    pub fn set_prepared(&self, prepared: bool) {
        let path = self.bin.join(PREPARED_FILE);
        if prepared {
            std::fs::write(&path, b"").expect("write the prepared marker");
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }

    pub fn prepared(&self) -> bool {
        self.bin.join(PREPARED_FILE).is_file()
    }

    /// Every call so far.
    pub fn calls(&self) -> Vec<StubCall> {
        std::fs::read_to_string(self.bin.join(LOG_FILE))
            .unwrap_or_default()
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str(line).expect("a stub log line"))
            .collect()
    }

    /// Every scan so far.
    pub fn scans(&self) -> Vec<StubCall> {
        self.calls().into_iter().filter(StubCall::is_scan).collect()
    }
}

/// The built `skillspector-stub` binary.
pub fn binary() -> PathBuf {
    built_binary("skillspector-stub")
}

/// A hand-made report of `fixtures/skillspector/output`.
pub fn output(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/skillspector/output")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// The folder whose config, log and `prepared` the stub at `exe` uses: the
/// one beside it when that holds [`CONFIG_FILE`], else its parent when that
/// does, else the one beside it.
pub fn stub_dir(exe: &Path) -> PathBuf {
    let beside = exe.parent().expect("stub directory").to_owned();
    if !beside.join(CONFIG_FILE).is_file()
        && let Some(parent) = beside.parent()
        && parent.join(CONFIG_FILE).is_file()
    {
        return parent.to_owned();
    }
    beside
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The pin of one file inside an archive.
pub fn uv_file(path: &str, bytes: &[u8]) -> UvFile {
    UvFile {
        path: path.to_owned(),
        sha256: sha256(bytes),
        size: bytes.len() as u64,
    }
}

/// One entry of a test archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A regular file (the name is written verbatim: absolute and `..`
    /// names too).
    File { name: String, bytes: Vec<u8> },
    /// A symbolic link to `target`.
    Link { name: String, target: String },
    /// A folder.
    Dir { name: String },
}

impl Entry {
    pub fn file(name: &str, bytes: &[u8]) -> Self {
        Entry::File {
            name: name.to_owned(),
            bytes: bytes.to_vec(),
        }
    }

    pub fn link(name: &str, target: &str) -> Self {
        Entry::Link {
            name: name.to_owned(),
            target: target.to_owned(),
        }
    }
}

/// The archive format of a release asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    TarGz,
}

impl ArchiveKind {
    /// What uv publishes for this platform: `.zip` on Windows, `.tar.gz`
    /// elsewhere.
    pub fn native() -> Self {
        if cfg!(windows) {
            ArchiveKind::Zip
        } else {
            ArchiveKind::TarGz
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ArchiveKind::Zip => "zip",
            ArchiveKind::TarGz => "tar.gz",
        }
    }
}

/// Writes `entries` as a `kind` archive; its bytes.
pub fn archive_bytes(kind: ArchiveKind, entries: &[Entry]) -> Vec<u8> {
    match kind {
        ArchiveKind::Zip => zip_bytes(entries),
        ArchiveKind::TarGz => tar_gz_bytes(entries),
    }
}

fn zip_bytes(entries: &[Entry]) -> Vec<u8> {
    use zip::write::SimpleFileOptions;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o755);
    for entry in entries {
        match entry {
            Entry::File { name, bytes } => {
                zip.start_file(name.as_str(), options).expect("zip entry");
                zip.write_all(bytes).expect("zip write");
            }
            Entry::Link { name, target } => {
                zip.add_symlink(name.as_str(), target.as_str(), options)
                    .expect("zip link");
            }
            Entry::Dir { name } => {
                zip.add_directory(name.as_str(), options).expect("zip dir");
            }
        }
    }
    zip.finish().expect("zip finish").into_inner()
}

fn tar_gz_bytes(entries: &[Entry]) -> Vec<u8> {
    let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(gz);
    for entry in entries {
        let mut header = tar::Header::new_gnu();
        // The name goes in as is (`set_path` refuses `..` and absolute
        // names, which a hostile archive has).
        let name = match entry {
            Entry::File { name, .. } | Entry::Link { name, .. } | Entry::Dir { name } => name,
        };
        let field = &mut header.as_old_mut().name;
        assert!(name.len() < field.len(), "tar name too long: {name}");
        field[..name.len()].copy_from_slice(name.as_bytes());
        header.set_mode(0o755);
        header.set_mtime(0);
        let data: &[u8] = match entry {
            Entry::File { bytes, .. } => {
                header.set_entry_type(tar::EntryType::Regular);
                header.set_size(bytes.len() as u64);
                bytes
            }
            Entry::Link { target, .. } => {
                header.set_entry_type(tar::EntryType::Symlink);
                header.set_size(0);
                header.set_link_name(target).expect("link name");
                &[]
            }
            Entry::Dir { .. } => {
                header.set_entry_type(tar::EntryType::Directory);
                header.set_size(0);
                &[]
            }
        };
        header.set_cksum();
        tar.append(&header, data).expect("tar entry");
    }
    tar.into_inner()
        .expect("tar finish")
        .finish()
        .expect("gzip finish")
}

/// A release-like archive of uv `<dir>/uv-test.<ext>`: `entries` written
/// as `kind`, pinned with `uv` and `uvx` (the entries' own pins); the
/// archive's path and pin. The pin is also written to `<archive>.pin.json`
/// (what `SURJECTION_TEST_UV_ARCHIVE` reads).
pub fn write_uv_archive(
    dir: &Path,
    kind: ArchiveKind,
    entries: &[Entry],
    uv: UvFile,
    uvx: UvFile,
) -> (PathBuf, UvPin) {
    std::fs::create_dir_all(dir).unwrap_or_else(|err| panic!("create {}: {err}", dir.display()));
    let bytes = archive_bytes(kind, entries);
    let name = format!("uv-test.{}", kind.extension());
    let path = dir.join(&name);
    std::fs::write(&path, &bytes).unwrap_or_else(|err| panic!("write {}: {err}", path.display()));
    let pin = UvPin {
        archive: name,
        archive_sha256: sha256(&bytes),
        archive_size: bytes.len() as u64,
        uv,
        uvx,
    };
    let sidecar = uv::test_pin_path(&path);
    std::fs::write(
        &sidecar,
        serde_json::to_string_pretty(&pin).expect("pin serializes"),
    )
    .unwrap_or_else(|err| panic!("write {}: {err}", sidecar.display()));
    (path, pin)
}

/// The stub as `uv[.exe]` and `uvx[.exe]` at the root of a `kind` archive
/// in `dir`, pinned (also `<archive>.pin.json`); the archive's path and
/// pin.
pub fn uv_archive_as(dir: &Path, kind: ArchiveKind) -> (PathBuf, UvPin) {
    let stub = std::fs::read(binary()).expect("read skillspector-stub");
    let exe = std::env::consts::EXE_SUFFIX;
    let (uv, uvx) = (format!("uv{exe}"), format!("uvx{exe}"));
    write_uv_archive(
        dir,
        kind,
        &[Entry::file(&uv, &stub), Entry::file(&uvx, &stub)],
        uv_file(&uv, &stub),
        uv_file(&uvx, &stub),
    )
}

/// [`uv_archive_as`] in this platform's format (`.zip` on Windows,
/// `.tar.gz` elsewhere): the path to put in `SURJECTION_TEST_UV_ARCHIVE`.
pub fn uv_archive(dir: &Path) -> PathBuf {
    uv_archive_as(dir, ArchiveKind::native()).0
}

/// A [`Download`] without network: serves `body` (in `chunk`-sized reads,
/// `delay` apart), or fails, after an optional redirect checked like a
/// real one, and can set the cancel flag partway. Records every URL asked
/// for.
#[derive(Debug, Default)]
pub struct FakeDownload {
    body: Vec<u8>,
    fail: Option<String>,
    redirect: Option<String>,
    cancel_after: Option<u64>,
    chunk: Option<usize>,
    delay: Duration,
    asked: Mutex<Vec<String>>,
}

impl FakeDownload {
    pub fn new(body: Vec<u8>) -> Self {
        Self {
            body,
            ..Self::default()
        }
    }

    /// Serves the file at `path`.
    pub fn file(path: &Path) -> Self {
        Self::new(std::fs::read(path).unwrap_or_else(|err| panic!("{}: {err}", path.display())))
    }

    /// Fails with `scanner_download_failed` and `why`.
    pub fn failing(mut self, why: &str) -> Self {
        self.fail = Some(why.to_owned());
        self
    }

    /// Redirects to `url` first (refused unless https on a download host).
    pub fn redirecting(mut self, url: &str) -> Self {
        self.redirect = Some(url.to_owned());
        self
    }

    /// Sets the cancel flag once `bytes` were served.
    pub fn canceling_after(mut self, bytes: u64) -> Self {
        self.cancel_after = Some(bytes);
        self
    }

    /// Serves `chunk` bytes per read, `delay` apart.
    pub fn slow(mut self, chunk: usize, delay: Duration) -> Self {
        self.chunk = Some(chunk.max(1));
        self.delay = delay;
        self
    }

    /// Every URL asked for so far.
    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("asked").clone()
    }
}

/// Reads `body` for [`FakeDownload`].
struct Paced<'a> {
    body: &'a [u8],
    served: u64,
    chunk: usize,
    delay: Duration,
    cancel_after: Option<u64>,
    cancel: Option<&'a AtomicBool>,
}

impl Read for Paced<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if let (Some(after), Some(flag)) = (self.cancel_after, self.cancel)
            && self.served >= after
        {
            flag.store(true, Ordering::SeqCst);
        }
        if !self.delay.is_zero() && self.served > 0 {
            std::thread::sleep(self.delay);
        }
        let n = self.body.len().min(self.chunk).min(buf.len());
        buf[..n].copy_from_slice(&self.body[..n]);
        self.body = &self.body[n..];
        self.served += n as u64;
        Ok(n)
    }
}

impl Download for FakeDownload {
    fn fetch(
        &self,
        url: &str,
        out: &mut dyn Write,
        max: u64,
        progress: &mut dyn FnMut(u64, u64),
        cancel: Option<&AtomicBool>,
    ) -> Result<u64, CoreError> {
        self.asked.lock().expect("asked").push(url.to_owned());
        if let Some(target) = &self.redirect {
            check_download_url(target)?;
        }
        if let Some(why) = &self.fail {
            return Err(CoreError::new(
                ErrorCode::ScannerDownloadFailed,
                why.clone(),
            ));
        }
        let mut reader = Paced {
            body: &self.body,
            served: 0,
            chunk: self.chunk.unwrap_or(64 * 1024),
            delay: self.delay,
            cancel_after: self.cancel_after,
            cancel,
        };
        copy(
            &mut reader,
            out,
            max,
            self.body.len() as u64,
            progress,
            cancel,
        )
        .map_err(|err| {
            if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
                CoreError::new(ErrorCode::Canceled, "the download was canceled")
            } else {
                CoreError::new(ErrorCode::ScannerDownloadFailed, err.to_string())
            }
        })
    }
}
