//! NVIDIA SkillSpector (#30), the optional external scanner since 0.8.0:
//! a local second opinion on a skill before it is installed or updated,
//! or on a library skill on request. Off by default.
//!
//! It runs, in this order of preference ([`detect`]):
//!
//! 1. the pinned uvx form, `uvx --python 3.13 --exclude-newer <date>
//!    --from skillspector==2.13.7 skillspector ...` (or `uv tool run ...`
//!    when only `uv` is on `PATH`), once [`prepare`] downloaded it into
//!    uv's cache; every uvx call passes the same [`EXCLUDE_NEWER`], and
//!    scans pass uv's `--offline`, so a scan never downloads anything. The uv is the
//!    user's own on `PATH`, else the private uv "Set up SkillSpector"
//!    ([`setup`]) put in Surjection's data folder ([`uv::PrivateUv`]);
//! 2. a `skillspector` the user installed on `PATH` (any version; one
//!    that is not [`VERSION`] gets a visible "not tested" note);
//! 3. a uv without the download yet: "needs Prepare".
//!
//! **What leaves the machine** ([`DISCLOSURE`]): only the names and
//! versions of the skill's dependencies, sent to OSV.dev when the skill
//! has a dependency manifest (SkillSpector 2.13.7 has no switch to turn
//! that off), and the one-time download of [`prepare`]. Skill content is
//! never uploaded.
//!
//! One scan ([`Runner::scan_files`]) stages exactly the content that will
//! be written, runs `skillspector scan --no-llm --format json
//! --fail-on-incomplete -- <staged folder>` with stdin closed, a scrubbed
//! environment ([`child_env`]: no provider keys, LangSmith tracing off)
//! and a timeout, kills the whole process tree on timeout or cancel, and
//! maps the JSON report into M40 findings ([`parse`]).

mod adapter;
pub mod progress;
pub mod results;
#[cfg(test)]
mod tests;
pub mod uv;
pub mod uv_pin;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub use adapter::{parse, version_of};
pub use uv::uv_download;

use super::download::Download;
use super::process::{self, Drained, Ended, MAX_STDOUT, RunDir, passed};
use super::{Choice, ExternalReport, NotScanned, Scanner, snyk_leftover, text};
use crate::env::{Env, Os};
use crate::error::{CoreError, ErrorCode};
use crate::fs::Fs;
pub use crate::local_settings::InstallChoice;
use crate::local_settings::{LocalSettings, SkillSpectorSettings};
use crate::paths::SurjectionHome;
use crate::skills::{SkillFiles, content_hash};
use uv::PrivateUv;

/// The `scanner` of SkillSpector's findings and reports.
pub const SCANNER: Scanner = Scanner::SkillSpector;
/// The version this Surjection is tested with; the uvx form pins it.
pub const VERSION: &str = "2.13.7";
/// uv's `--exclude-newer` for every uvx call (probe, Prepare, scan): the
/// day after [`VERSION`] was uploaded to PyPI (2026-11-24T20:58:45Z), so
/// its whole dependency resolution is pinned to what existed then. Every
/// call must pass the same value, or uv resolves (and downloads) again.
pub const EXCLUDE_NEWER: &str = "2026-11-25T00:00:00Z";
/// The uvx form's interpreter (yara-python has no wheels for 3.14+).
pub const PYTHON: &str = "3.13";
/// Seconds per scan unless `[skillspector] timeout_secs` says otherwise.
/// An ordinary skill with Python scripts and a dependency manifest took
/// 231 s on a first scan and 135 s after that (#42).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);
/// The longest a scan may run whatever `timeout_secs` says: a run folder
/// older than an hour is swept as abandoned, so a scan must end before.
pub const MAX_TIMEOUT: Duration = Duration::from_secs(59 * 60);
const _: () = assert!(
    MAX_TIMEOUT.as_secs() < process::STALE_RUN.as_secs()
        && PREPARE_TIMEOUT.as_secs() < process::STALE_RUN.as_secs()
);
/// How long [`prepare`] may take: the first run downloads a few hundred
/// MB (and maybe a Python build).
pub const PREPARE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// How long a `--version` probe may take (a first start compiles
/// Python's bytecode).
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);
/// The most a probe's or Prepare's stdout is read.
const PROBE_STDOUT: usize = 64 * 1024;
/// The longest progress line passed on.
const MAX_PROGRESS_LINE: usize = 300;

/// A scan's arguments after the runtime's prefix; the staged folder
/// follows the `--`. Never `--output` (POSIX-only), `--transitive*`,
/// `--inspect-dependencies`, `--use-shipped-baseline`, `--baseline`,
/// `--mcp-registry*`, `--yara-rules-dir`, `--recursive`, a URL or an LLM
/// flag.
pub const SCAN_ARGS: &[&str] = &[
    "scan",
    "--no-llm",
    "--format",
    "json",
    "--fail-on-incomplete",
    "--",
];

/// Variables passed through to SkillSpector (and uv) when set (any case
/// on Windows): what Python and uv need to start, find uv's cache and
/// reach OSV.dev through a proxy. Never a provider key (`OPENAI_*`,
/// `ANTHROPIC_*`, `AWS_*`, `NVIDIA_*`, `GOOGLE_*`, `LANGSMITH_*`,
/// `LANGCHAIN_*`), never `SKILLSPECTOR_*`, nothing else; the temp folder
/// is the run's own ([`TEMP_VARS`]).
pub const PASSED_VARS: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "SYSTEMDRIVE",
    "WINDIR",
    "COMSPEC",
    "PROGRAMDATA",
    "PROCESSOR_ARCHITECTURE",
    "HOME",
    "USERPROFILE",
    "USERNAME",
    "USER",
    "LOGNAME",
    "APPDATA",
    "LOCALAPPDATA",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "LANG",
    "LC_ALL",
    "HTTPS_PROXY",
    "https_proxy",
    "HTTP_PROXY",
    "http_proxy",
    "ALL_PROXY",
    "all_proxy",
    "NO_PROXY",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "REQUESTS_CA_BUNDLE",
    "UV_CACHE_DIR",
    "UV_PYTHON_INSTALL_DIR",
    "UV_TOOL_DIR",
];

/// Temp-folder variables, always the run's own `tmp` folder (removed with
/// the run).
pub const TEMP_VARS: &[&str] = &["TEMP", "TMP", "TMPDIR"];

/// Set for a scan whose progress is asked for ([`Runner::scan_files_with`]):
/// SkillSpector then logs one line per analyzer on stderr
/// ([`progress::Progress`]). Nothing else of `SKILLSPECTOR_*` is passed.
pub const PROGRESS_VARS: &[(&str, &str)] = &[("SKILLSPECTOR_LOG_LEVEL", "INFO")];

/// Always set: UTF-8 output, no colors, and LangSmith tracing off (the
/// scan runs as a LangGraph graph; a user's tracing setting must never
/// send it anywhere).
pub const SET_VARS: &[(&str, &str)] = &[
    ("PYTHONIOENCODING", "utf-8"),
    ("PYTHONUTF8", "1"),
    ("NO_COLOR", "1"),
    ("LANGSMITH_TRACING", "false"),
    ("LANGCHAIN_TRACING_V2", "false"),
];

/// The child's whole environment (after `env_clear`): [`PASSED_VARS`]
/// that are set, [`TEMP_VARS`] set to `tmp`, and [`SET_VARS`].
pub fn child_env(env: &Env, tmp: &Path) -> Vec<(String, OsString)> {
    let mut vars = passed(env, PASSED_VARS);
    for name in TEMP_VARS {
        vars.push(((*name).to_owned(), tmp.as_os_str().to_owned()));
    }
    for (name, value) in SET_VARS {
        vars.push(((*name).to_owned(), (*value).into()));
    }
    vars
}

/// Where the uv of the uvx form comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UvSource {
    /// The user's own, on `PATH`.
    System,
    /// The one "Set up SkillSpector" put in Surjection's data folder
    /// ([`uv::PrivateUv`]).
    Private,
}

impl UvSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            UvSource::System => "system",
            UvSource::Private => "private",
        }
    }
}

/// The environment of a process `source`'s uv starts (or a `skillspector`
/// on `PATH`, `None`): [`child_env`], and for the private uv any `UV_*`
/// dropped and [`uv::PrivateUv::env`] added. A system uv gets nothing of
/// the private one's.
fn run_env(
    env: &Env,
    home: &SurjectionHome,
    tmp: &Path,
    source: Option<UvSource>,
) -> Vec<(String, OsString)> {
    let mut vars = child_env(env, tmp);
    if source == Some(UvSource::Private) {
        vars.retain(|(name, _)| !name.to_ascii_uppercase().starts_with("UV_"));
        vars.extend(uv::env_in(&uv::root(home)));
    }
    vars
}

/// SkillSpector's settings on this machine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    /// Seconds per scan; 0 or unset is [`DEFAULT_TIMEOUT`], more than
    /// [`MAX_TIMEOUT`] is [`MAX_TIMEOUT`].
    pub timeout_secs: Option<u64>,
    /// The app's install review: wait for the report, or install and scan
    /// in the background (M62).
    pub install: InstallChoice,
}

impl Settings {
    /// The effective scan timeout (see [`Settings::timeout_secs`]).
    pub fn timeout(&self) -> Duration {
        self.timeout_secs
            .filter(|secs| *secs > 0)
            .map_or(DEFAULT_TIMEOUT, Duration::from_secs)
            .min(MAX_TIMEOUT)
    }
}

pub fn settings(fs: &dyn Fs, home: &SurjectionHome) -> Result<Settings, CoreError> {
    let saved = LocalSettings::load(fs, &home.state_dir())?
        .skillspector
        .unwrap_or_default();
    Ok(Settings {
        enabled: saved.enabled == Some(true),
        timeout_secs: saved.timeout_secs,
        install: saved.install.unwrap_or_default(),
    })
}

/// Changes `[skillspector]` of this machine's settings with `change`.
fn change_settings(
    fs: &dyn Fs,
    home: &SurjectionHome,
    change: impl FnOnce(&mut SkillSpectorSettings),
) -> Result<(), CoreError> {
    let state = home.state_dir();
    let mut settings = LocalSettings::load(fs, &state)?;
    let mut scanner = settings.skillspector.take().unwrap_or_default();
    change(&mut scanner);
    settings.skillspector = (scanner != SkillSpectorSettings::default()).then_some(scanner);
    settings.save(fs, &state)
}

/// Turns SkillSpector on or off on this machine.
pub fn set_enabled(fs: &dyn Fs, home: &SurjectionHome, enabled: bool) -> Result<(), CoreError> {
    change_settings(fs, home, |scanner| scanner.enabled = Some(enabled))
}

/// Remembers the install review's choice on this machine (M62).
pub fn set_install_choice(
    fs: &dyn Fs,
    home: &SurjectionHome,
    choice: InstallChoice,
) -> Result<(), CoreError> {
    change_settings(fs, home, |scanner| scanner.install = Some(choice))
}

/// Whether to run: [`Choice::On`], or [`Choice::Default`] with SkillSpector
/// turned on.
pub fn wanted(settings: &Settings, choice: Choice) -> bool {
    choice.wants(settings.enabled)
}

/// How SkillSpector is run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuntimeKind {
    /// The pinned uvx form (`uvx`, or `uv tool run`).
    Uvx,
    /// A `skillspector` on `PATH`.
    Path,
}

impl RuntimeKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            RuntimeKind::Uvx => "uvx",
            RuntimeKind::Path => "path",
        }
    }
}

/// A SkillSpector that answers: ready to run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runtime {
    pub kind: RuntimeKind,
    /// `uvx`, `uv` or `skillspector`, absolute.
    pub program: PathBuf,
    /// What it reported (the uvx form: [`VERSION`]).
    pub version: String,
    /// Where the uv comes from (the uvx form only).
    pub uv: Option<UvSource>,
}

impl Runtime {
    /// The version is the one this Surjection is tested with.
    pub fn tested(&self) -> bool {
        self.version == VERSION
    }

    /// "SkillSpector X is not tested with this Surjection (tested: 2.13.7)"
    /// for another version.
    pub fn note(&self) -> Option<String> {
        (!self.tested()).then(|| untested_note(&self.version))
    }

    /// Every argument of a scan of `skill` (the staged folder).
    pub fn argv(&self, skill: &Path) -> Vec<OsString> {
        let mut argv: Vec<OsString> = match self.kind {
            RuntimeKind::Uvx => uvx_prefix(&self.program, true)
                .into_iter()
                .map(OsString::from)
                .collect(),
            RuntimeKind::Path => Vec::new(),
        };
        argv.extend(SCAN_ARGS.iter().map(OsString::from));
        argv.push(skill.as_os_str().to_owned());
        argv
    }

    /// How it is started, for `scanner status`: `uvx --python 3.13
    /// --exclude-newer <date> --from skillspector==2.13.7 skillspector` or
    /// the program's path.
    pub fn command_line(&self) -> String {
        let program = self.program.display().to_string();
        match self.kind {
            RuntimeKind::Uvx => {
                let prefix = uvx_prefix(&self.program, false).join(" ");
                format!("{program} {prefix}")
            }
            RuntimeKind::Path => program,
        }
    }
}

/// "SkillSpector X is not tested with this Surjection (tested: 2.13.7)".
pub fn untested_note(version: &str) -> String {
    format!("SkillSpector {version} is not tested with this Surjection (tested: {VERSION})")
}

/// The arguments before SkillSpector's own: `[tool run] [--offline]
/// --python 3.13 --exclude-newer <EXCLUDE_NEWER> --from
/// skillspector==2.13.7 skillspector`. `tool run` when `program` is `uv`
/// rather than `uvx`.
fn uvx_prefix(program: &Path, offline: bool) -> Vec<String> {
    let mut prefix = Vec::new();
    if is_uv(program) {
        prefix.extend(["tool".to_owned(), "run".to_owned()]);
    }
    if offline {
        prefix.push("--offline".to_owned());
    }
    prefix.extend([
        "--python".to_owned(),
        PYTHON.to_owned(),
        "--exclude-newer".to_owned(),
        EXCLUDE_NEWER.to_owned(),
        "--from".to_owned(),
        format!("skillspector=={VERSION}"),
        "skillspector".to_owned(),
    ]);
    prefix
}

/// `program` is `uv` (not `uvx`).
fn is_uv(program: &Path) -> bool {
    program
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("uv"))
}

/// Whether SkillSpector can run on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Availability {
    Ready(Runtime),
    /// A uv (`uvx`, or `uv` itself; the user's on `PATH`, else Surjection's
    /// private one) but the pinned SkillSpector is not in its cache:
    /// [`prepare`] downloads it.
    NeedsPrepare {
        uv: PathBuf,
        source: UvSource,
    },
    /// Neither a uv nor a usable `skillspector` ([`SETUP`]).
    NotAvailable,
}

impl Availability {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Availability::Ready(_) => "ready",
            Availability::NeedsPrepare { .. } => "needs_prepare",
            Availability::NotAvailable => "not_available",
        }
    }

    pub fn runtime(&self) -> Option<&Runtime> {
        match self {
            Availability::Ready(runtime) => Some(runtime),
            _ => None,
        }
    }
}

/// The first `PATH` folder holding `name` (on Windows `name.exe`; batch
/// files and other `PATHEXT` kinds are not run). Relative entries are
/// skipped.
fn find_program(env: &Env, name: &str) -> Option<PathBuf> {
    let path = env.var("PATH")?.to_string_lossy().into_owned();
    let windows = env.os() == Os::Windows;
    let separator = if windows { ';' } else { ':' };
    let file = if windows {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    path.split(separator)
        .map(|dir| Path::new(dir.trim().trim_matches('"')))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
}

/// `uvx`, else `uv`, on `PATH`.
fn find_system_uv(env: &Env) -> Option<PathBuf> {
    find_program(env, "uvx").or_else(|| find_program(env, "uv"))
}

/// The private uv, when installed and verified (one that fails
/// [`PrivateUv::verify`] is treated as absent).
fn find_private_uv(env: &Env, home: &SurjectionHome) -> Option<PrivateUv> {
    PrivateUv::for_env(env, home)
        .ok()
        .filter(|private| private.installed() && private.verify().is_ok())
}

/// The uv [`prepare`] runs: `uvx`, else `uv`, on `PATH`; else the
/// installed and verified private `uvx`.
pub fn find_uv(env: &Env, home: &SurjectionHome) -> Option<(PathBuf, UvSource)> {
    if let Some(uv) = find_system_uv(env) {
        return Some((uv, UvSource::System));
    }
    find_private_uv(env, home).map(|private| (private.uvx(), UvSource::Private))
}

/// Runs `program args...` once, bounded, in a run folder of its own with
/// the scrubbed environment; its stdout when it exits 0.
fn probe(
    env: &Env,
    home: &SurjectionHome,
    program: &Path,
    source: Option<UvSource>,
    args: &[String],
    timeout: Duration,
) -> Result<String, String> {
    let run = process::stage(home, &SkillFiles::new())?;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(&run.dir)
        .env_clear()
        .envs(run_env(env, home, &run.tmp, source));
    let executed = process::execute(command, timeout, None, PROBE_STDOUT, None)?;
    match executed.ended {
        Ended::Exited(Some(0)) => Ok(executed
            .stdout
            .map(|drained| String::from_utf8_lossy(&drained.kept).into_owned())
            .unwrap_or_default()),
        Ended::Exited(code) => Err(format!(
            "exit code {}: {}",
            code.map_or_else(|| "none".to_owned(), |code| code.to_string()),
            executed.last_stderr_line().unwrap_or_default()
        )),
        Ended::TimedOut => Err(format!("no answer in {} seconds", timeout.as_secs())),
        Ended::Canceled => Err("canceled".to_owned()),
        Ended::Failed(why) => Err(why),
    }
}

/// A `skillspector` on `PATH` that answers `--version` with a version.
fn path_runtime(env: &Env, home: &SurjectionHome) -> Option<Runtime> {
    let program = find_program(env, "skillspector")?;
    let stdout = probe(
        env,
        home,
        &program,
        None,
        &["--version".to_owned()],
        PROBE_TIMEOUT,
    )
    .ok()?;
    let version = version_of(&stdout)?;
    Some(Runtime {
        kind: RuntimeKind::Path,
        program,
        version,
        uv: None,
    })
}

/// The uvx form through `uv`, when its `--offline` probe answers.
fn uvx_runtime(env: &Env, home: &SurjectionHome, uv: &Path, source: UvSource) -> Option<Runtime> {
    let mut args = uvx_prefix(uv, true);
    args.push("--version".to_owned());
    let stdout = probe(env, home, uv, Some(source), &args, PROBE_TIMEOUT).ok()?;
    Some(Runtime {
        kind: RuntimeKind::Uvx,
        program: uv.to_owned(),
        version: version_of(&stdout).unwrap_or_else(|| VERSION.to_owned()),
        uv: Some(source),
    })
}

/// Which SkillSpector runs here ([`Availability`]). What the user installed
/// always wins: the uvx form through a uv on `PATH` when it is ready, then
/// a `skillspector` on `PATH`, then the uvx form through the private uv
/// when it is ready; else "needs Prepare" (the uv on `PATH`, else the
/// private one) or not available. No network: the uvx probes run with
/// `--offline`. Starts up to three `--version` probes.
pub fn detect(env: &Env, home: &SurjectionHome) -> Availability {
    let system = find_system_uv(env);
    if let Some(uv) = &system
        && let Some(runtime) = uvx_runtime(env, home, uv, UvSource::System)
    {
        return Availability::Ready(runtime);
    }
    if let Some(runtime) = path_runtime(env, home) {
        return Availability::Ready(runtime);
    }
    let private = find_private_uv(env, home);
    if let Some(private) = &private
        && let Some(runtime) = uvx_runtime(env, home, &private.uvx(), UvSource::Private)
    {
        return Availability::Ready(runtime);
    }
    match (system, private) {
        (Some(uv), _) => Availability::NeedsPrepare {
            uv,
            source: UvSource::System,
        },
        (None, Some(private)) => Availability::NeedsPrepare {
            uv: private.uvx(),
            source: UvSource::Private,
        },
        (None, None) => Availability::NotAvailable,
    }
}

/// What `scanner status` and Settings show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub availability: Availability,
    pub enabled: bool,
    pub timeout: Duration,
    /// A 0.7.0 Snyk Agent Scan install or its settings remain (`surjection
    /// scanner remove` deletes them).
    pub snyk_installed: bool,
    /// The version of the private uv [`setup`] installed, when it is
    /// installed ([`remove_private_uv`] deletes it).
    pub private_uv: Option<String>,
    /// `tools/uv/` exists, installed or not (a leftover of a failed or
    /// tampered install, or uv's cache): [`remove_private_uv`] deletes it.
    pub private_uv_present: bool,
    /// [`setup`] can install a private uv on this platform.
    pub setup_supported: bool,
    /// The app's install review choice (M62).
    pub install: InstallChoice,
}

pub fn status(env: &Env, fs: &dyn Fs, home: &SurjectionHome) -> Result<Status, CoreError> {
    let settings = settings(fs, home)?;
    let snyk_installed = snyk_leftover::present(fs, home)?;
    let availability = detect(env, home);
    let private = PrivateUv::for_env(env, home).ok();
    Ok(Status {
        availability,
        enabled: settings.enabled,
        timeout: settings.timeout(),
        snyk_installed,
        private_uv: private
            .as_ref()
            .filter(|private| private.installed())
            .map(|private| private.version().to_owned()),
        private_uv_present: uv::root(home).exists(),
        setup_supported: private.is_some(),
        install: settings.install,
    })
}

/// Whether an install or update must carry an external report: SkillSpector
/// is on and ready (a not-scanned report still counts as a report).
pub fn required(env: &Env, fs: &dyn Fs, home: &SurjectionHome) -> Result<bool, CoreError> {
    Ok(required_runtime(env, fs, home)?.is_some())
}

/// [`required`] with the runtime that would scan (its version keys the
/// result cache, [`results`]).
pub fn required_runtime(
    env: &Env,
    fs: &dyn Fs,
    home: &SurjectionHome,
) -> Result<Option<Runtime>, CoreError> {
    if !settings(fs, home)?.enabled {
        return Ok(None);
    }
    Ok(match detect(env, home) {
        Availability::Ready(runtime) => Some(runtime),
        _ => None,
    })
}

/// Downloads the pinned SkillSpector into uv's cache: runs `uvx --python
/// 3.13 --exclude-newer <date> --from skillspector==2.13.7 skillspector
/// --version` once (PyPI, and a Python 3.13 build when uv has none), at
/// most [`PREPARE_TIMEOUT`], with the uv [`find_uv`] finds (never
/// downloads uv itself). Then warms it up ([`warm_up`]): one scan of a
/// built-in sample skill, so the first real scan does not pay for the
/// first start (about 70 s against 20 s measured). `progress` gets each
/// line uv prints (one line, control characters removed) and one line
/// for the warm-up. `scanner_unavailable` without a uv;
/// `scanner_download_failed` when uv fails or takes too long; `canceled`
/// once `cancel` is set (the process tree is killed), also during the
/// warm-up. A warm-up that fails or times out does not fail Prepare.
pub fn prepare(
    env: &Env,
    home: &SurjectionHome,
    progress: &mut dyn FnMut(&str),
    cancel: Option<&AtomicBool>,
) -> Result<Runtime, CoreError> {
    let Some((uv, source)) = find_uv(env, home) else {
        return Err(CoreError::new(
            ErrorCode::ScannerUnavailable,
            format!(
                "uv is not on PATH, so there is nothing to prepare. {}",
                setup_text(setup_supported(env, home))
            ),
        ));
    };
    prepare_with(env, home, uv, source, progress, cancel)
}

/// [`prepare`] with `uv` from `source`.
fn prepare_with(
    env: &Env,
    home: &SurjectionHome,
    uv: PathBuf,
    source: UvSource,
    progress: &mut dyn FnMut(&str),
    cancel: Option<&AtomicBool>,
) -> Result<Runtime, CoreError> {
    let failed = |why: String| CoreError::new(ErrorCode::ScannerDownloadFailed, why);
    let run = process::stage(home, &SkillFiles::new())
        .map_err(|why| failed(format!("cannot prepare SkillSpector: {why}")))?;
    let mut args = uvx_prefix(&uv, false);
    args.push("--version".to_owned());
    let mut command = Command::new(&uv);
    command
        .args(&args)
        .current_dir(&run.dir)
        .env_clear()
        .envs(run_env(env, home, &run.tmp, Some(source)));
    let mut on_line = |line: &str| {
        let line = text::clean(line, MAX_PROGRESS_LINE);
        if !line.is_empty() {
            progress(&line);
        }
    };
    let executed = process::execute(
        command,
        PREPARE_TIMEOUT,
        cancel,
        PROBE_STDOUT,
        Some(&mut on_line),
    )
    .map_err(failed)?;
    let runtime = match executed.ended {
        Ended::Exited(Some(0)) => {
            let stdout = executed
                .stdout
                .map(|drained| String::from_utf8_lossy(&drained.kept).into_owned())
                .unwrap_or_default();
            Runtime {
                kind: RuntimeKind::Uvx,
                program: uv,
                version: version_of(&stdout).unwrap_or_else(|| VERSION.to_owned()),
                uv: Some(source),
            }
        }
        Ended::Exited(code) => {
            let how = code.map_or_else(
                || "uv was stopped by the system".to_owned(),
                |code| format!("uv exited with code {code}"),
            );
            let detail = executed
                .last_stderr_line()
                .map(|line| format!(": {}", text::clean(&line, MAX_PROGRESS_LINE)))
                .unwrap_or_default();
            return Err(failed(format!(
                "uv could not download SkillSpector {VERSION} ({how}){detail}"
            )));
        }
        Ended::TimedOut => {
            return Err(failed(format!(
                "preparing SkillSpector did not finish in {} minutes",
                PREPARE_TIMEOUT.as_secs() / 60
            )));
        }
        Ended::Canceled => return Err(prepare_canceled()),
        Ended::Failed(why) => return Err(failed(why)),
    };
    drop(run);
    progress(WARM_UP_LINE);
    warm_up(env, home, &runtime, cancel)?;
    Ok(runtime)
}

fn prepare_canceled() -> CoreError {
    CoreError::new(ErrorCode::Canceled, "preparing SkillSpector was canceled")
}

/// "SkillSpector 2.13.7 is not prepared for this version of Surjection
/// yet (...)": why a uv without the pinned download needs Prepare, also
/// after an update that changed the pins.
pub fn not_prepared_text() -> String {
    format!(
        "SkillSpector {VERSION} is not prepared for this version of Surjection yet (needed \
         once, and again after an update that changes its pinned dependencies)"
    )
}

/// The progress line of [`warm_up`].
pub const WARM_UP_LINE: &str =
    "Warming up SkillSpector with a small sample skill, so the first real scan starts faster";
/// The longest a warm-up may take.
pub const WARM_UP_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// The warm-up's sample skill: one harmless `SKILL.md`, no dependency
/// manifest (so nothing goes to OSV.dev).
pub const WARM_UP_SKILL: &str = "---\nname: surjection-warm-up\ndescription: A sample skill \
Surjection scans once after Prepare.\n---\n\n# Warm-up\n\nSay hello.\n";

/// Scans [`WARM_UP_SKILL`] once with `runtime` (at most
/// [`WARM_UP_TIMEOUT`]), so Python's bytecode and SkillSpector's imports
/// are compiled and cached before the first real scan. The report is
/// dropped: never cached, never shown. Only a cancel is an error
/// (`canceled`); any other outcome is logged and Prepare goes on.
fn warm_up(
    env: &Env,
    home: &SurjectionHome,
    runtime: &Runtime,
    cancel: Option<&AtomicBool>,
) -> Result<(), CoreError> {
    let mut sample = SkillFiles::new();
    sample.insert("SKILL.md".to_owned(), WARM_UP_SKILL.as_bytes().to_vec());
    let started = std::time::Instant::now();
    let report =
        Runner::new(runtime.clone(), WARM_UP_TIMEOUT).scan_files(env, home, &sample, cancel);
    crate::diagnostics::log::event(
        "scanner.warm_up",
        &[
            ("status", &report.status.as_str()),
            ("reason", &report.reason.map_or("none", NotScanned::as_str)),
            ("duration_ms", &started.elapsed().as_millis()),
        ],
    );
    let canceled = report.reason == Some(NotScanned::Canceled)
        || cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed));
    if canceled {
        return Err(prepare_canceled());
    }
    Ok(())
}

/// One step of [`setup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStep<'a> {
    /// The private uv is downloading (`total` its pinned size when the
    /// server sends none).
    Download { received: u64, total: u64 },
    /// A line uv printed while preparing (as [`prepare`]'s).
    Prepare { line: &'a str },
}

/// "Set up SkillSpector". No uv on `PATH`: installs the private uv
/// ([`PrivateUv::install`], [`SetupStep::Download`] steps), then prepares
/// with it ([`SetupStep::Prepare`] steps). uv on `PATH`: prepares with it
/// only (never downloads uv). No uv on `PATH` but a ready `skillspector`
/// there (which [`detect`] prefers to the private uv):
/// `scanner_unavailable` ("already set up"). No pin for this platform:
/// `not_supported_on_os`. Does not turn SkillSpector on. The ready
/// runtime.
pub fn setup(
    env: &Env,
    home: &SurjectionHome,
    download: &dyn Download,
    progress: &mut dyn FnMut(SetupStep<'_>),
    cancel: Option<&AtomicBool>,
) -> Result<Runtime, CoreError> {
    if let Some(uv) = find_system_uv(env) {
        return prepare_with(
            env,
            home,
            uv,
            UvSource::System,
            &mut |line| progress(SetupStep::Prepare { line }),
            cancel,
        );
    }
    if path_runtime(env, home).is_some() {
        return Err(CoreError::new(
            ErrorCode::ScannerUnavailable,
            "SkillSpector is already set up (on PATH)",
        ));
    }
    let private = PrivateUv::for_env(env, home)?;
    private.install(
        download,
        &mut |received, total| progress(SetupStep::Download { received, total }),
        cancel,
    )?;
    prepare_with(
        env,
        home,
        private.uvx(),
        UvSource::Private,
        &mut |line| progress(SetupStep::Prepare { line }),
        cancel,
    )
}

/// Deletes the private uv with everything it wrote (`tools/uv`: uv, its
/// cache with SkillSpector's environment, its Python); `false` when there
/// was nothing. The SkillSpector switch is left as is.
pub fn remove_private_uv(home: &SurjectionHome) -> Result<bool, CoreError> {
    uv::remove_root(&uv::root(home))
}

/// A ready run, or the `not_scanned` report every skill of the command
/// gets: `not_available` (nothing on `PATH`) or `not_prepared` (uv without
/// the download).
// The `Err` is the report every skill of the command gets, built once per
// command, not an error on a hot path.
#[allow(clippy::result_large_err)]
pub fn prepare_run(
    env: &Env,
    fs: &dyn Fs,
    home: &SurjectionHome,
) -> Result<Runner, ExternalReport> {
    let timeout = settings(fs, home)
        .map_err(|err| {
            ExternalReport::not_scanned(
                SCANNER,
                VERSION,
                NotScanned::Failed,
                Some(err.message().to_owned()),
            )
        })?
        .timeout();
    match detect(env, home) {
        Availability::Ready(runtime) => Ok(Runner::new(runtime, timeout)),
        Availability::NeedsPrepare { source, .. } => Err(ExternalReport::not_scanned(
            SCANNER,
            VERSION,
            NotScanned::NotPrepared,
            Some(match source {
                UvSource::System => format!(
                    "{}; prepare it (`surject scanner prepare`, or Prepare in Settings > \
                     Security)",
                    not_prepared_text()
                ),
                UvSource::Private => format!(
                    "{}; set it up (`surject scanner setup`, or Set up in Settings > Security)",
                    not_prepared_text()
                ),
            }),
        )),
        Availability::NotAvailable => Err(ExternalReport::not_scanned(
            SCANNER,
            VERSION,
            NotScanned::NotAvailable,
            Some("neither uv nor skillspector is on PATH".to_owned()),
        )),
    }
}

/// A SkillSpector that answered: ready to scan.
#[derive(Debug, Clone)]
pub struct Runner {
    runtime: Runtime,
    timeout: Duration,
}

impl Runner {
    pub fn new(runtime: Runtime, timeout: Duration) -> Self {
        Self { runtime, timeout }
    }

    pub fn runtime(&self) -> &Runtime {
        &self.runtime
    }

    /// How long one scan may run.
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Scans `files` (a skill, by relative `/`-separated path): one run,
    /// at most the timeout. Never an error: what went wrong is the
    /// report's `not_scanned` reason.
    pub fn scan_files(
        &self,
        env: &Env,
        home: &SurjectionHome,
        files: &SkillFiles,
        cancel: Option<&AtomicBool>,
    ) -> ExternalReport {
        self.scan_files_with(env, home, files, cancel, None)
    }

    /// [`Runner::scan_files`] that reports its steps: with `progress`,
    /// the run also gets [`PROGRESS_VARS`] and each stderr line is read
    /// against the analyzer allowlist ([`progress::Progress`]); only
    /// allowlisted steps reach `progress`, never a line.
    pub fn scan_files_with(
        &self,
        env: &Env,
        home: &SurjectionHome,
        files: &SkillFiles,
        cancel: Option<&AtomicBool>,
        progress: Option<&mut dyn FnMut(progress::Step)>,
    ) -> ExternalReport {
        let started = std::time::Instant::now();
        let hash = content_hash(files);
        let mut report = match process::stage(home, files) {
            // The run folder goes when `run` drops.
            Ok(run) => self.run(env, home, &run, cancel, progress),
            Err(why) => ExternalReport::not_scanned(
                SCANNER,
                &self.runtime.version,
                NotScanned::Failed,
                Some(format!(
                    "the skill could not be prepared for the scanner: {why}"
                )),
            ),
        };
        report.content_hash = Some(hash);
        crate::diagnostics::log::event(
            "scanner.run",
            &[
                ("scanner", &SCANNER.as_str()),
                ("runtime", &self.runtime.kind.as_str()),
                ("status", &report.status.as_str()),
                ("findings", &report.findings.len()),
                ("duration_ms", &started.elapsed().as_millis()),
            ],
        );
        report
    }

    fn run(
        &self,
        env: &Env,
        home: &SurjectionHome,
        run: &RunDir,
        cancel: Option<&AtomicBool>,
        progress: Option<&mut dyn FnMut(progress::Step)>,
    ) -> ExternalReport {
        let version = self.runtime.version.as_str();
        let not_scanned = |reason, detail: Option<String>| {
            ExternalReport::not_scanned(SCANNER, version, reason, detail)
        };
        let mut command = Command::new(&self.runtime.program);
        command
            .args(self.runtime.argv(&run.skill))
            .current_dir(&run.dir)
            .env_clear()
            .envs(run_env(env, home, &run.tmp, self.runtime.uv));
        if progress.is_some() {
            command.envs(PROGRESS_VARS.iter().copied());
        }
        let mut steps = progress::Progress::default();
        let mut on_line = progress.map(|progress| {
            move |line: &str| {
                if let Some(step) = steps.line(line) {
                    progress(step);
                }
            }
        });
        let executed = match process::execute(
            command,
            self.timeout,
            cancel,
            MAX_STDOUT,
            on_line
                .as_mut()
                .map(|on_line| on_line as &mut dyn FnMut(&str)),
        ) {
            Ok(executed) => executed,
            Err(why) => return not_scanned(NotScanned::Failed, Some(why)),
        };
        match executed.ended {
            Ended::Exited(code) => match executed.stdout {
                Some(Drained { overflow: true, .. }) if matches!(code, Some(0 | 1)) => {
                    ExternalReport::not_understood(
                        SCANNER,
                        version,
                        "the output is larger than 16 MiB",
                    )
                }
                Some(Drained { kept, .. }) => {
                    parse(&kept, &executed.stderr, code, &run.skill, version)
                }
                None => not_scanned(
                    NotScanned::Failed,
                    Some("the scanner's output did not end after it exited".to_owned()),
                ),
            },
            Ended::TimedOut => not_scanned(
                NotScanned::Timeout,
                Some(format!(
                    "SkillSpector did not finish in {} seconds",
                    self.timeout.as_secs()
                )),
            ),
            Ended::Canceled => not_scanned(NotScanned::Canceled, None),
            Ended::Failed(why) => not_scanned(NotScanned::Failed, Some(why)),
        }
    }
}

/// What leaves the machine, verbatim as `docs/security.md` lists it; the
/// CLI prints it when SkillSpector is turned on and in `scanner status`.
pub const DISCLOSURE: &str = "SkillSpector runs on this computer and never uploads the skill. \
Nothing leaves this machine except the names and versions of the skill's dependencies, sent to \
OSV.dev (api.osv.dev) to look up known vulnerabilities, when the skill has a dependency manifest \
(requirements.txt, package.json, pyproject.toml or Pipfile). Preparing the uvx form once \
downloads SkillSpector 2.13.7 and its dependencies (a few hundred MB) from PyPI, and a Python \
3.13 build when uv has none; scans themselves never download anything. Set up (when uv is \
missing) also downloads uv 0.13.10 (about 16 MB) from GitHub once, checked against SHA-256 values \
built into Surjection, and keeps it, its cache and the Python it downloads inside Surjection's data \
folder; Remove deletes them. No account, no token, no upload of skill content. Surjection runs it \
only on skills, never on MCP servers (SkillSpector does not read MCP client configs), and only \
when you turn it on (or pass --external).";

/// The manual routes of [`SETUP`] (a macro, so `SETUP` stays a `const`).
macro_rules! manual_setup {
    () => {
        "install uv (https://docs.astral.sh/uv/getting-started/installation/) and run `surject \
         scanner prepare` (or Prepare in Settings > Security), or install SkillSpector with \
         `pipx install skillspector==2.13.7 --python 3.13`. It needs Python 3.12 or 3.13: Python \
         3.14 and later don't work yet (yara-python has no wheels for them)."
    };
}

/// How to get SkillSpector when nothing is found.
pub const SETUP: &str = concat!(
    "Choose Set up in Settings > Security, or run `surject scanner setup`: when uv is missing, \
     Surjection downloads its own copy into its data folder (Remove deletes it). Or set it up \
     yourself: ",
    manual_setup!()
);

/// [`SETUP`] where [`setup`] is `supported`; else only its manual routes
/// ("Set it up yourself: ...").
pub fn setup_text(supported: bool) -> String {
    if supported {
        SETUP.to_owned()
    } else {
        concat!("Set it up yourself: ", manual_setup!()).to_owned()
    }
}

/// [`setup`] can install a private uv here ([`Status::setup_supported`]):
/// there is a pin for this platform (in debug builds, the test archive's).
pub fn setup_supported(env: &Env, home: &SurjectionHome) -> bool {
    PrivateUv::for_env(env, home).is_ok()
}
