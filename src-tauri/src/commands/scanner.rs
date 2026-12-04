//! The optional external scanner, NVIDIA SkillSpector (#30), for
//! Settings > Security and the install and update reviews: status,
//! Prepare (the one-time uvx download, with progress events, cancelable),
//! Set up (M52: with no uv on `PATH`, the pinned uv downloaded into
//! Surjection's data folder, then Prepare with it) and removing that uv,
//! the switch, and one run on an install review, an available update or a
//! library skill. Nothing runs unless the user turned the scanner on.
//! Details and progress lines are scrubbed of the home folder.
//!
//! M62: results are remembered machine-local by content and version
//! (`skillspector::results`), so a review or library scan of content
//! already scanned answers at once ("Scan again" runs anyway); every run
//! reports its analyzer steps (`ExternalScanProgress`, allowlisted keys
//! only); and an install may go ahead at once with SkillSpector checking
//! the installed copy in the background, one scan at a time
//! (`BackgroundScanEvent`, `BackgroundScanDangerous`).

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use serde::{Deserialize, Serialize};
use specta::Type;
use surjection_core::scan::Verdict;
use surjection_core::scan::external::download::Download;
use surjection_core::scan::external::skillspector::progress::Step;
use surjection_core::scan::external::skillspector::{
    self, Availability, InstallChoice, RuntimeKind, SetupStep, UvSource,
    results::{self, Ran},
};
use surjection_core::scan::external::{ExternalReport, ExternalStatus, NotScanned, Scanner};
use surjection_core::skills::install::{self, Prepared};
use surjection_core::skills::{SkillFiles, content_hash, store as skill_store};
use surjection_core::{CoreError, Env, ErrorCode};
use tauri_specta::Event;

use super::diagnostics::logged;
use super::scan::{ScanFinding, ScanVerdict};
use super::{AppState, CmdResult, Core, IpcError, blocking, run_blocking, scrub, scrubbed};

/// Which external scanner made a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub enum ExternalScanner {
    #[serde(rename = "skillspector")]
    SkillSpector,
}

impl From<Scanner> for ExternalScanner {
    fn from(scanner: Scanner) -> Self {
        match scanner {
            Scanner::SkillSpector => Self::SkillSpector,
        }
    }
}

/// Whether the run happened and was understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ExternalScanStatus {
    Scanned,
    NotScanned,
    NotUnderstood,
}

impl From<ExternalStatus> for ExternalScanStatus {
    fn from(status: ExternalStatus) -> Self {
        match status {
            ExternalStatus::Scanned => Self::Scanned,
            ExternalStatus::NotScanned => Self::NotScanned,
            ExternalStatus::NotUnderstood => Self::NotUnderstood,
        }
    }
}

/// Why the content was not scanned; never blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ExternalNotScanned {
    NotAvailable,
    NotPrepared,
    Timeout,
    Canceled,
    Failed,
}

impl From<NotScanned> for ExternalNotScanned {
    fn from(reason: NotScanned) -> Self {
        match reason {
            NotScanned::NotAvailable => Self::NotAvailable,
            NotScanned::NotPrepared => Self::NotPrepared,
            NotScanned::Timeout => Self::Timeout,
            NotScanned::Canceled => Self::Canceled,
            NotScanned::Failed => Self::Failed,
        }
    }
}

/// One external scan, shown beside the built-in scan.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExternalScanResult {
    pub scanner: ExternalScanner,
    /// The version that ran.
    pub version: String,
    pub status: ExternalScanStatus,
    pub reason: Option<ExternalNotScanned>,
    /// Meaningful only when `status` is `scanned`.
    pub verdict: ScanVerdict,
    /// The scanner did not fully scan the content: never "clean" then.
    pub incomplete: bool,
    pub findings: Vec<ScanFinding>,
    /// English, one line, no paths or values.
    pub detail: Option<String>,
    /// Read from the machine-local result cache: no run happened (M62).
    pub cached: bool,
    /// When the run that made it ended (RFC 3339, UTC): set for every
    /// result the cache keeps (`scanned`), cached or fresh.
    pub scanned_at: Option<String>,
}

impl ExternalScanResult {
    pub fn of(env: &Env, report: &ExternalReport) -> Self {
        Self {
            scanner: report.scanner.into(),
            version: report.version.clone(),
            status: report.status.into(),
            reason: report.reason.map(ExternalNotScanned::from),
            verdict: report.verdict.into(),
            incomplete: report.incomplete,
            findings: report.findings.iter().map(ScanFinding::from).collect(),
            detail: report
                .detail
                .as_deref()
                .map(|detail| scrub(env, detail, None)),
            cached: false,
            scanned_at: None,
        }
    }
}

/// Whether SkillSpector can run on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScannerAvailability {
    Ready,
    NeedsPrepare,
    NotAvailable,
}

/// How SkillSpector runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScannerRuntime {
    Uvx,
    Path,
}

impl From<RuntimeKind> for ScannerRuntime {
    fn from(kind: RuntimeKind) -> Self {
        match kind {
            RuntimeKind::Uvx => Self::Uvx,
            RuntimeKind::Path => Self::Path,
        }
    }
}

/// Where the uv that runs SkillSpector comes from: the user's own (on
/// `PATH`) or the one Surjection installed in its data folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScannerUvSource {
    System,
    Private,
}

impl From<UvSource> for ScannerUvSource {
    fn from(source: UvSource) -> Self {
        match source {
            UvSource::System => Self::System,
            UvSource::Private => Self::Private,
        }
    }
}

/// SkillSpector on this machine.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExternalScannerStatus {
    pub scanner: ExternalScanner,
    /// The version this Surjection is tested with.
    pub tested_version: String,
    /// The uvx form's interpreter.
    pub python: String,
    pub availability: ScannerAvailability,
    /// Ready: the form that runs; needs_prepare: `uvx`; not_available: none.
    pub runtime: Option<ScannerRuntime>,
    /// Ready only: the version that will run.
    pub version: Option<String>,
    /// `version == testedVersion` (true unless ready with another version).
    pub version_tested: bool,
    pub enabled: bool,
    /// Seconds one scan may take (`[skillspector] timeout_secs`, default
    /// 600).
    pub timeout_secs: u32,
    /// A 0.7.0 Snyk Agent Scan install remains (`surject scanner remove`
    /// deletes it).
    pub snyk_installed: bool,
    /// Ready through uvx or needs_prepare: where that uv comes from;
    /// otherwise none.
    pub uv_source: Option<ScannerUvSource>,
    /// The version of the uv Surjection installed in its data folder, if any
    /// (`remove_private_uv` deletes it).
    pub private_uv: Option<String>,
    /// Surjection's uv folder exists, installed or not (a leftover of a failed
    /// or canceled Set up, or uv's cache): `remove_private_uv` deletes it.
    pub private_uv_present: bool,
    /// This platform has a pinned uv, so `setup_scanner` can download it.
    pub setup_supported: bool,
    /// The install review's remembered choice (M62); `wait` on a new
    /// machine.
    pub install_choice: ExternalScanMode,
}

/// The install review's choice for SkillSpector (M62): "Install after both
/// scans" or "Install now; SkillSpector checks in the background".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ExternalScanMode {
    Wait,
    Background,
}

impl ExternalScanMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wait => "wait",
            Self::Background => "background",
        }
    }
}

impl From<InstallChoice> for ExternalScanMode {
    fn from(choice: InstallChoice) -> Self {
        match choice {
            InstallChoice::Wait => Self::Wait,
            InstallChoice::Background => Self::Background,
        }
    }
}

impl From<ExternalScanMode> for InstallChoice {
    fn from(mode: ExternalScanMode) -> Self {
        match mode {
            ExternalScanMode::Wait => Self::Wait,
            ExternalScanMode::Background => Self::Background,
        }
    }
}

/// One more analyzer of a scan finished (M62): `done` distinct analyzers
/// of `total` so far, in no fixed order; `analyzer` (the one that just
/// finished) is one of SkillSpector's allowlisted analyzer keys
/// (`skillspector::progress::ANALYZERS`); no output line ever crosses.
/// None arrives during the first ~25 s of a run (SkillSpector starting).
#[derive(Debug, Clone, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct ExternalScanProgress {
    pub run_id: String,
    pub done: u32,
    pub total: u32,
    pub analyzer: String,
}

impl ExternalScanProgress {
    fn of(run_id: &str, step: Step) -> Self {
        Self {
            run_id: run_id.to_owned(),
            done: step.done,
            total: step.total,
            analyzer: step.analyzer.to_owned(),
        }
    }
}

/// Where a background scan is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundScanState {
    Queued,
    Started,
    Finished,
    Failed,
}

/// A background scan of an installed skill moved on: queued, started,
/// finished (`result`) or failed (`error`: `scanner_unavailable` when the
/// scanner was turned off, `not_found` when the skill is gone).
#[derive(Debug, Clone, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundScanEvent {
    pub id: String,
    pub run_id: String,
    pub state: BackgroundScanState,
    pub result: Option<ExternalScanResult>,
    pub error: Option<IpcError>,
}

/// A background scan found the installed skill `dangerous`: the window
/// raises a notification (View, Disable everywhere).
#[derive(Debug, Clone, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundScanDangerous {
    pub id: String,
    /// Frontmatter `name`, else the id.
    pub name: String,
    pub run_id: String,
    pub result: ExternalScanResult,
}

/// A skill's SkillSpector state for its card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ExternalScanState {
    /// A remembered result exists for the skill's current content.
    Scanned,
    Scanning,
    Queued,
    NotScanned,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SkillExternalScanStatus {
    pub id: String,
    pub state: ExternalScanState,
    /// The background run, while queued or scanning.
    pub run_id: Option<String>,
    /// The remembered result (`cached`, with `scannedAt`), if any.
    pub result: Option<ExternalScanResult>,
}

/// Where the background queue's events go: the window, or a test.
pub(crate) trait ScanEvents: Send + Sync {
    fn progress(&self, event: ExternalScanProgress);
    fn background(&self, event: BackgroundScanEvent);
    fn dangerous(&self, event: BackgroundScanDangerous);
}

impl<R: tauri::Runtime> ScanEvents for tauri::AppHandle<R> {
    fn progress(&self, event: ExternalScanProgress) {
        let _ = event.emit(self);
    }

    fn background(&self, event: BackgroundScanEvent) {
        let _ = event.emit(self);
    }

    fn dangerous(&self, event: BackgroundScanDangerous) {
        let _ = event.emit(self);
    }
}

/// Progress of `prepare_scanner` and `setup_scanner`: one line of uv's
/// output (control characters removed, the home folder scrubbed), or,
/// while `setup_scanner` downloads uv, the bytes received of `total`
/// (`line` empty then).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct ScannerPrepareProgress {
    pub line: String,
    pub received: Option<u32>,
    pub total: Option<u32>,
}

impl ScannerPrepareProgress {
    fn line(line: String) -> Self {
        Self {
            line,
            received: None,
            total: None,
        }
    }
}

/// Runs in flight (each cancelable, by the caller's run id; Prepare and
/// Set up have none) and the external reports of update reviews, by skill
/// id, until `update_skill` uses them.
#[derive(Default)]
pub(crate) struct ScannerState {
    /// Runs and the Prepare or Set up (id `None`); `preparing`,
    /// `removing` and `cancel_pending` change only under this lock.
    running: Mutex<Vec<(Option<String>, Arc<AtomicBool>)>>,
    /// The Prepare slot is taken: a Prepare, a Set up or a removal of the
    /// private uv runs (one at a time).
    preparing: AtomicBool,
    /// The private uv is being removed: no scan starts (it could run
    /// through the uvx being deleted).
    removing: AtomicBool,
    /// Held for reading while the status probes SkillSpector (possibly
    /// through the private uvx), for writing while Remove deletes the
    /// private uv: a status asked for meanwhile waits for the removal.
    uv_files: Arc<RwLock<()>>,
    /// `cancel_external_scan(null)` arrived while no Prepare or Set up was
    /// registered (the GUI's Cancel can beat `prepare_scanner` or
    /// `setup_scanner` to the backend): the next one is canceled before it
    /// starts.
    cancel_pending: AtomicBool,
    /// Bumped each time the scanner is turned off: a run attaches or
    /// remembers its report only if it did not change since the run began.
    generation: Arc<AtomicU64>,
    updates: Mutex<HashMap<String, ExternalReport>>,
    /// What the last detection found (runtime kind and version): keys the
    /// result cache for lookups that start nothing (cards, a review that
    /// opens). Unknown until then: the pinned uvx form.
    ran: Mutex<Option<Ran>>,
    /// The background scans (M62), one at a time.
    background: Mutex<Queue>,
}

/// One background scan.
#[derive(Debug, Clone)]
struct Job {
    id: String,
    run_id: String,
    /// The switch-off generation when it was queued.
    since: u64,
    rescan: bool,
}

/// The background scans waiting and the one running; `worker` while a
/// thread works through them; `events`: where the last enqueue sends
/// them (for a cancel of a waiting scan).
#[derive(Default)]
struct Queue {
    next: u64,
    pending: VecDeque<Job>,
    current: Option<Job>,
    worker: bool,
    events: Option<Arc<dyn ScanEvents>>,
}

impl ScannerState {
    fn running(&self) -> std::sync::MutexGuard<'_, Vec<(Option<String>, Arc<AtomicBool>)>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A cancel flag for one run (`run_id`: the caller's, for a per-run
    /// cancel), registered until the guard drops; `locked` while the
    /// private uv is being removed.
    pub(crate) fn start(&self, run_id: Option<String>) -> CmdResult<Running<'_>> {
        let mut running = self.running();
        if self.removing.load(Ordering::SeqCst) {
            return Err(IpcError {
                code: ErrorCode::Locked,
                message:
                    "the uv installed by Surjection is being removed; scan again once that ends"
                        .to_owned(),
            });
        }
        let flag = Arc::new(AtomicBool::new(false));
        running.push((run_id, Arc::clone(&flag)));
        Ok(Running { state: self, flag })
    }

    /// Cancels the run `run_id`, or every run and the Prepare or Set up
    /// with `None` (the next one too, when none is registered yet). A
    /// background scan `run_id` that still waits leaves the queue and
    /// finishes as `not_scanned` (`canceled`).
    pub(crate) fn cancel(&self, run_id: Option<&str>) {
        {
            let running = self.running();
            for (id, flag) in running.iter() {
                if run_id.is_none() || id.as_deref() == run_id {
                    flag.store(true, Ordering::SeqCst);
                }
            }
            if run_id.is_none() && !self.preparing.load(Ordering::SeqCst) {
                self.cancel_pending.store(true, Ordering::SeqCst);
            }
        }
        let Some(run_id) = run_id else {
            return;
        };
        let (dropped, events) = {
            let mut queue = self.queue();
            let at = queue.pending.iter().position(|job| job.run_id == run_id);
            (
                at.and_then(|at| queue.pending.remove(at)),
                queue.events.clone(),
            )
        };
        if let (Some(job), Some(events)) = (dropped, events) {
            events.background(BackgroundScanEvent {
                result: Some(canceled_result(&self.ran().version)),
                ..BackgroundScanEvent::of(&job, BackgroundScanState::Finished)
            });
        }
    }

    /// The Prepare slot with its cancel flag, for a Prepare or a Set up;
    /// `locked` while either runs (or the private uv is being removed),
    /// `canceled` when a cancel arrived before it.
    pub(crate) fn begin_prepare(&self) -> CmdResult<Preparing<'_>> {
        let mut running = self.running();
        if self.preparing.load(Ordering::SeqCst) {
            return Err(IpcError {
                code: ErrorCode::Locked,
                message: "SkillSpector is already being prepared or set up".to_owned(),
            });
        }
        if self.cancel_pending.swap(false, Ordering::SeqCst) {
            return Err(IpcError {
                code: ErrorCode::Canceled,
                message: "preparing SkillSpector was canceled".to_owned(),
            });
        }
        self.preparing.store(true, Ordering::SeqCst);
        let flag = Arc::new(AtomicBool::new(false));
        running.push((None, Arc::clone(&flag)));
        Ok(Preparing { state: self, flag })
    }

    /// The Prepare slot for removing the private uv (nothing to cancel; a
    /// cancel kept for the next Prepare stays kept): `locked` while a
    /// Prepare or Set up runs, or a scan (which may run through that uv).
    /// No scan starts until the guard drops.
    pub(crate) fn begin_remove(&self) -> CmdResult<Removing<'_>> {
        let running = self.running();
        if self.preparing.load(Ordering::SeqCst) {
            return Err(IpcError {
                code: ErrorCode::Locked,
                message: "SkillSpector is being prepared or set up; remove its uv once that ends"
                    .to_owned(),
            });
        }
        if running.iter().any(|(id, _)| id.is_some()) {
            return Err(IpcError {
                code: ErrorCode::Locked,
                message: "a SkillSpector scan is running; remove its uv once it ends".to_owned(),
            });
        }
        self.preparing.store(true, Ordering::SeqCst);
        self.removing.store(true, Ordering::SeqCst);
        Ok(Removing { state: self })
    }

    /// The lock status probes take for reading and Remove for writing.
    pub(crate) fn uv_files(&self) -> Arc<RwLock<()>> {
        Arc::clone(&self.uv_files)
    }

    /// The current switch-off generation.
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// The generation counter, for a worker thread.
    pub(crate) fn generation_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.generation)
    }

    pub(crate) fn remember_update(&self, id: &str, report: ExternalReport) {
        self.updates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.to_owned(), report);
    }

    /// Remembers `report` unless the scanner was turned off since
    /// `generation` (checked under the lock [`Self::turned_off`] clears).
    pub(crate) fn remember_update_since(
        &self,
        id: &str,
        report: ExternalReport,
        generation: u64,
    ) -> bool {
        let mut updates = self.updates.lock().unwrap_or_else(PoisonError::into_inner);
        if self.generation() != generation {
            return false;
        }
        updates.insert(id.to_owned(), report);
        true
    }

    /// The external report of `id`'s update review, taken out.
    pub(crate) fn take_update(&self, id: &str) -> Option<ExternalReport> {
        self.updates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id)
    }

    /// Puts a report back (the update failed and may be retried).
    pub(crate) fn restore_update(&self, id: &str, report: ExternalReport) {
        self.remember_update(id, report);
    }

    /// Drops every remembered update report.
    pub(crate) fn forget_updates(&self) {
        self.updates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// The scanner was turned off: the generation moves on (runs still
    /// going attach nothing), every run is canceled (a Prepare goes on)
    /// and the remembered update reports are dropped.
    pub(crate) fn turned_off(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        for (id, flag) in self.running().iter() {
            if id.is_some() {
                flag.store(true, Ordering::SeqCst);
            }
        }
        self.forget_updates();
    }

    /// What the last detection found, else the pinned uvx form.
    pub(crate) fn ran(&self) -> Ran {
        self.ran
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(Ran::pinned)
    }

    /// Remembers what a detection found.
    pub(crate) fn detected(&self, ran: Option<&Ran>) {
        if let Some(ran) = ran {
            *self.ran.lock().unwrap_or_else(PoisonError::into_inner) = Some(ran.clone());
        }
    }

    fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.background
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Where skill `id`'s background scan is, with its run id.
    pub(crate) fn background_of(&self, id: &str) -> Option<(ExternalScanState, String)> {
        let queue = self.queue();
        if let Some(job) = queue.current.as_ref().filter(|job| job.id == id) {
            return Some((ExternalScanState::Scanning, job.run_id.clone()));
        }
        queue
            .pending
            .iter()
            .find(|job| job.id == id)
            .map(|job| (ExternalScanState::Queued, job.run_id.clone()))
    }

    /// Queues a background scan of skill `id`'s store copy and starts the
    /// worker when none runs; its run id. Already queued or running: that
    /// run's id (a queued one scans again when `rescan` asks for it).
    pub(crate) fn enqueue(
        self: &Arc<Self>,
        core: Arc<Core>,
        events: Arc<dyn ScanEvents>,
        id: &str,
        rescan: bool,
    ) -> String {
        let mut queue = self.queue();
        queue.events = Some(Arc::clone(&events));
        if let Some(job) = queue.current.as_ref().filter(|job| job.id == id) {
            return job.run_id.clone();
        }
        if let Some(job) = queue.pending.iter_mut().find(|job| job.id == id) {
            job.rescan |= rescan;
            return job.run_id.clone();
        }
        queue.next += 1;
        let job = Job {
            id: id.to_owned(),
            run_id: format!("background-{}", queue.next),
            since: self.generation(),
            rescan,
        };
        let run_id = job.run_id.clone();
        events.background(BackgroundScanEvent::of(&job, BackgroundScanState::Queued));
        queue.pending.push_back(job);
        if !queue.worker {
            queue.worker = true;
            let state = Arc::clone(self);
            std::thread::spawn(move || state.work(&core, events.as_ref()));
        }
        run_id
    }

    /// The worker: one background scan after the other until none waits.
    /// A scan's last events go out once it is no longer `current`, so a
    /// card that reads its status then never sees it still scanning.
    fn work(&self, core: &Core, events: &dyn ScanEvents) {
        loop {
            let job = {
                let mut queue = self.queue();
                queue.current = queue.pending.pop_front();
                match &queue.current {
                    Some(job) => job.clone(),
                    None => {
                        queue.worker = false;
                        return;
                    }
                }
            };
            let (last, dangerous) = self.run_job(core, events, &job);
            self.queue().current = None;
            events.background(last);
            if let Some(dangerous) = dangerous {
                events.dangerous(dangerous);
            }
        }
    }

    /// One background scan: a cached result of exactly this content, else
    /// a run, kept only while the scanner stays on. Emits `started` and the
    /// progress; answers the last event (`finished` or `failed`) and, for
    /// a dangerous result, the notification's.
    fn run_job(
        &self,
        core: &Core,
        events: &dyn ScanEvents,
        job: &Job,
    ) -> (BackgroundScanEvent, Option<BackgroundScanDangerous>) {
        let failed = |error: IpcError| {
            (
                BackgroundScanEvent {
                    error: Some(error),
                    ..BackgroundScanEvent::of(job, BackgroundScanState::Failed)
                },
                None,
            )
        };
        if self.generation() != job.since {
            return failed(turned_off_meanwhile());
        }
        let running = match self.start(Some(job.run_id.clone())) {
            Ok(running) => running,
            Err(err) => return failed(err),
        };
        events.background(BackgroundScanEvent::of(job, BackgroundScanState::Started));
        let mut progress = |step| events.progress(ExternalScanProgress::of(&job.run_id, step));
        let scanned = scan_installed(
            core,
            &job.id,
            Run {
                cancel: &running.flag,
                generation: &self.generation,
                since: job.since,
                rescan: job.rescan,
                progress: Some(&mut progress),
            },
        );
        drop(running);
        let (name, scanned) = match scanned {
            Ok(scanned) => scanned,
            Err(err) => return failed(err),
        };
        self.detected(scanned.ran.as_ref());
        let result = scanned.result(&core.env);
        let dangerous = (scanned.report.status == ExternalStatus::Scanned
            && scanned.report.verdict == Verdict::Dangerous)
            .then(|| BackgroundScanDangerous {
                id: job.id.clone(),
                name,
                run_id: job.run_id.clone(),
                result: result.clone(),
            });
        let finished = BackgroundScanEvent {
            result: Some(result),
            ..BackgroundScanEvent::of(job, BackgroundScanState::Finished)
        };
        (finished, dangerous)
    }
}

pub(crate) struct Running<'a> {
    state: &'a ScannerState,
    pub(crate) flag: Arc<AtomicBool>,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.state
            .running()
            .retain(|(_, flag)| !Arc::ptr_eq(flag, &self.flag));
    }
}

/// Holds the Prepare slot and its cancel flag until dropped.
pub(crate) struct Preparing<'a> {
    state: &'a ScannerState,
    pub(crate) flag: Arc<AtomicBool>,
}

impl Drop for Preparing<'_> {
    fn drop(&mut self) {
        let mut running = self.state.running();
        running.retain(|(_, flag)| !Arc::ptr_eq(flag, &self.flag));
        self.state.preparing.store(false, Ordering::SeqCst);
    }
}

/// Holds the Prepare slot while the private uv is removed.
pub(crate) struct Removing<'a> {
    state: &'a ScannerState,
}

impl Drop for Removing<'_> {
    fn drop(&mut self) {
        let _running = self.state.running();
        self.state.preparing.store(false, Ordering::SeqCst);
        self.state.removing.store(false, Ordering::SeqCst);
    }
}

fn ipc(core: &Core, err: &CoreError) -> IpcError {
    scrubbed(&core.env, err, None)
}

fn u32_of(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

pub fn status(core: &Core) -> CmdResult<ExternalScannerStatus> {
    let status = skillspector::status(&core.env, core.fs.as_ref(), &core.home)
        .map_err(|err| ipc(core, &err))?;
    let (availability, runtime, version, uv_source) = match &status.availability {
        Availability::Ready(runtime) => (
            ScannerAvailability::Ready,
            Some(runtime.kind.into()),
            Some(runtime.version.clone()),
            runtime.uv.map(ScannerUvSource::from),
        ),
        Availability::NeedsPrepare { source, .. } => (
            ScannerAvailability::NeedsPrepare,
            Some(ScannerRuntime::Uvx),
            None,
            Some((*source).into()),
        ),
        Availability::NotAvailable => (ScannerAvailability::NotAvailable, None, None, None),
    };
    Ok(ExternalScannerStatus {
        scanner: skillspector::SCANNER.into(),
        tested_version: skillspector::VERSION.to_owned(),
        python: skillspector::PYTHON.to_owned(),
        availability,
        runtime,
        version_tested: version
            .as_deref()
            .is_none_or(|v| v == skillspector::VERSION),
        version,
        enabled: status.enabled,
        timeout_secs: u32_of(status.timeout.as_secs()),
        snyk_installed: status.snyk_installed,
        uv_source,
        private_uv: status.private_uv,
        private_uv_present: status.private_uv_present,
        setup_supported: status.setup_supported,
        install_choice: status.install.into(),
    })
}

/// Downloads the pinned SkillSpector into uv's cache; `progress` gets each
/// line uv prints (scrubbed). `canceled` once `cancel` is set. Does not
/// turn the scanner on.
pub fn prepare(
    core: &Core,
    progress: &mut dyn FnMut(&str),
    cancel: &AtomicBool,
) -> CmdResult<ExternalScannerStatus> {
    let env = &core.env;
    skillspector::prepare(
        env,
        &core.home,
        &mut |line| progress(&scrub(env, line, None)),
        Some(cancel),
    )
    .map_err(|err| ipc(core, &err))?;
    status(core)
}

/// Sets SkillSpector up: with no uv on `PATH`, downloads the pinned uv
/// through `download` into Surjection's data folder (`progress` gets the bytes
/// received of the total), then prepares with it (`progress` gets each
/// line uv prints, scrubbed); with uv on `PATH`, prepares only.
/// `canceled` once `cancel` is set. Does not turn the scanner on.
pub fn setup(
    core: &Core,
    download: &dyn Download,
    progress: &mut dyn FnMut(ScannerPrepareProgress),
    cancel: &AtomicBool,
) -> CmdResult<ExternalScannerStatus> {
    let env = &core.env;
    skillspector::setup(
        env,
        &core.home,
        download,
        &mut |step| {
            progress(match step {
                SetupStep::Download { received, total } => ScannerPrepareProgress {
                    line: String::new(),
                    received: Some(u32_of(received)),
                    total: Some(u32_of(total)),
                },
                SetupStep::Prepare { line } => ScannerPrepareProgress::line(scrub(env, line, None)),
            });
        },
        Some(cancel),
    )
    .map_err(|err| ipc(core, &err))?;
    status(core)
}

/// Deletes the uv Surjection installed in its data folder (with its cache,
/// SkillSpector's environment and Python); the switch is left as is.
pub fn remove_uv(core: &Core) -> CmdResult<ExternalScannerStatus> {
    skillspector::remove_private_uv(&core.home).map_err(|err| ipc(core, &err))?;
    status(core)
}

pub fn set_enabled(core: &Core, enabled: bool) -> CmdResult<ExternalScannerStatus> {
    skillspector::set_enabled(core.fs.as_ref(), &core.home, enabled)
        .map_err(|err| ipc(core, &err))?;
    status(core)
}

/// `scanner_unavailable` unless SkillSpector is turned on.
fn require_enabled(core: &Core) -> CmdResult<()> {
    let settings =
        skillspector::settings(core.fs.as_ref(), &core.home).map_err(|err| ipc(core, &err))?;
    if settings.enabled {
        Ok(())
    } else {
        Err(IpcError {
            code: ErrorCode::ScannerUnavailable,
            message: "SkillSpector is off on this machine; turn it on in Settings > Security"
                .to_owned(),
        })
    }
}

/// One run's controls.
pub struct Run<'a> {
    pub cancel: &'a AtomicBool,
    /// Bumped when the scanner is turned off: the run keeps its result
    /// (attached, remembered, cached) only while it still reads `since`.
    pub generation: &'a AtomicU64,
    pub since: u64,
    /// "Scan again": the result cache is not read (a fresh result is
    /// still written).
    pub rescan: bool,
    /// Gets each analyzer step of the run (none for a cache hit).
    pub progress: Option<&'a mut dyn FnMut(Step)>,
}

impl<'a> Run<'a> {
    /// A run that reads the cache and reports no steps.
    pub fn new(cancel: &'a AtomicBool, generation: &'a AtomicU64, since: u64) -> Self {
        Self {
            cancel,
            generation,
            since,
            rescan: false,
            progress: None,
        }
    }
}

/// What one run answered.
#[derive(Debug, Clone)]
pub struct Scanned {
    pub report: ExternalReport,
    /// When the remembered result was made (a cache hit, or a fresh
    /// `scanned` result just written).
    pub scanned_at: Option<String>,
    /// Read from the result cache: nothing ran.
    pub cached: bool,
    /// What detection found (none when it was not ready).
    pub ran: Option<Ran>,
}

impl Scanned {
    pub fn result(&self, env: &Env) -> ExternalScanResult {
        ExternalScanResult {
            cached: self.cached,
            scanned_at: self.scanned_at.clone(),
            ..ExternalScanResult::of(env, &self.report)
        }
    }
}

/// One run, while the scanner is on: the switch is checked before
/// detection, again just before the scanner starts, and once more after
/// it ends, so a run the user turned off meanwhile
/// (`set_scanner_enabled(false)` also cancels it) leaves no report behind.
/// On but not ready: the `not_scanned` report (`not_available` /
/// `not_prepared`), nothing runs. Ready: unless `run.rescan`, a result
/// remembered for exactly this content, runtime and version answers
/// without a run; a fresh `scanned` result is remembered (M62), and
/// forgotten again when the scanner was turned off as it was written.
fn scan(core: &Core, files: &SkillFiles, run: &mut Run<'_>) -> CmdResult<Scanned> {
    require_enabled(core)?;
    let runner = skillspector::prepare_run(&core.env, core.fs.as_ref(), &core.home);
    require_enabled(core)?;
    let fs = core.fs.as_ref();
    let hash = content_hash(files);
    let mut scanned = match runner {
        Ok(runner) => {
            let ran = Ran::of(runner.runtime());
            let hit = (!run.rescan)
                .then(|| results::get(fs, &core.home, &hash, &ran))
                .flatten();
            match hit {
                Some(hit) => Scanned {
                    report: hit.report,
                    scanned_at: Some(hit.scanned_at),
                    cached: true,
                    ran: Some(ran),
                },
                None => Scanned {
                    report: runner.scan_files_with(
                        &core.env,
                        &core.home,
                        files,
                        Some(run.cancel),
                        run.progress
                            .as_mut()
                            .map(|progress| &mut **progress as &mut dyn FnMut(Step)),
                    ),
                    scanned_at: None,
                    cached: false,
                    ran: Some(ran),
                },
            }
        }
        Err(mut report) => {
            report.content_hash = Some(hash.clone());
            Scanned {
                report,
                scanned_at: None,
                cached: false,
                ran: None,
            }
        }
    };
    require_enabled(core)?;
    let moved = || run.generation.load(Ordering::SeqCst) != run.since;
    if moved() {
        return Err(turned_off_meanwhile());
    }
    if !scanned.cached
        && let Some(ran) = &scanned.ran
    {
        scanned.scanned_at =
            results::put(fs, &core.home, ran, &scanned.report).map(|cached| cached.scanned_at);
        // Turned off between the check and the write: `turned_off` bumps
        // the generation first, so a write it raced is seen here.
        if moved() {
            results::remove(fs, &core.home, &hash, ran);
            return Err(turned_off_meanwhile());
        }
    }
    Ok(scanned)
}

/// `external_scan_required` when SkillSpector is on and ready but
/// `has_report` is false: the install or update would skip the external
/// scan the user turned on (the GUI runs it first; a canceled or
/// not-scanned run still counts as a report).
pub(crate) fn require_report(core: &Core, has_report: bool) -> CmdResult<()> {
    if has_report
        || !skillspector::required(&core.env, core.fs.as_ref(), &core.home)
            .map_err(|err| ipc(core, &err))?
    {
        return Ok(());
    }
    Err(external_scan_required())
}

fn external_scan_required() -> IpcError {
    IpcError {
        code: ErrorCode::ExternalScanRequired,
        message: "SkillSpector is on but has not scanned this content yet; run the scan, \
                  then try again"
            .to_owned(),
    }
}

/// [`require_report`] for a review without a report ("Install after both
/// scans"): SkillSpector on and ready, a result remembered for exactly
/// this content and the runtime that would run is attached (it gates the
/// install like a fresh one); none is `external_scan_required`.
pub(crate) fn attach_remembered_or_require(core: &Core, prepared: &mut Prepared) -> CmdResult<()> {
    if prepared.external().is_some() {
        return Ok(());
    }
    let Some(runtime) = skillspector::required_runtime(&core.env, core.fs.as_ref(), &core.home)
        .map_err(|err| ipc(core, &err))?
    else {
        return Ok(());
    };
    let hash = content_hash(prepared.files());
    let hit = results::get(core.fs.as_ref(), &core.home, &hash, &Ran::of(&runtime))
        .ok_or_else(external_scan_required)?;
    prepared.set_external(Some(hit.report));
    Ok(())
}

/// Whether SkillSpector is turned on and ready, so a background scan can
/// run (detection: up to three `--version` probes).
pub(crate) fn ready(core: &Core) -> CmdResult<bool> {
    skillspector::required(&core.env, core.fs.as_ref(), &core.home).map_err(|err| ipc(core, &err))
}

/// What a ready status runs (runtime kind and version).
fn ran_of(status: &ExternalScannerStatus) -> Option<Ran> {
    let kind = match status.runtime? {
        ScannerRuntime::Uvx => RuntimeKind::Uvx,
        ScannerRuntime::Path => RuntimeKind::Path,
    };
    Some(Ran {
        kind,
        version: status.version.clone()?,
    })
}

/// A background scan canceled while it waited: `not_scanned`
/// (`canceled`).
fn canceled_result(version: &str) -> ExternalScanResult {
    let report =
        ExternalReport::not_scanned(skillspector::SCANNER, version, NotScanned::Canceled, None);
    ExternalScanResult {
        scanner: report.scanner.into(),
        version: report.version,
        status: report.status.into(),
        reason: report.reason.map(ExternalNotScanned::from),
        verdict: report.verdict.into(),
        incomplete: false,
        findings: Vec::new(),
        detail: None,
        cached: false,
        scanned_at: None,
    }
}

/// Whether SkillSpector is turned on (a settings read, nothing runs).
pub(crate) fn enabled(core: &Core) -> CmdResult<bool> {
    Ok(skillspector::settings(core.fs.as_ref(), &core.home)
        .map_err(|err| ipc(core, &err))?
        .enabled)
}

/// Remembers the install review's choice on this machine (no store
/// commit).
pub fn set_install_choice(core: &Core, choice: ExternalScanMode) -> CmdResult<()> {
    skillspector::set_install_choice(core.fs.as_ref(), &core.home, choice.into())
        .map_err(|err| ipc(core, &err))
}

/// `scanner_unavailable`: the scanner was turned off while a run went on.
fn turned_off_meanwhile() -> IpcError {
    IpcError {
        code: ErrorCode::ScannerUnavailable,
        message: "SkillSpector was turned off during the scan; its report was dropped".to_owned(),
    }
}

/// Scans an install review's content (or takes the result remembered for
/// it) and attaches the report to it. An earlier report is dropped first;
/// the new one is attached only while `run.generation` still reads
/// `run.since` (the scanner was not turned off since the run began). The
/// caller holds the review's lock throughout.
pub fn scan_review(core: &Core, prepared: &mut Prepared, mut run: Run<'_>) -> CmdResult<Scanned> {
    prepared.set_external(None);
    let scanned = scan(core, prepared.files(), &mut run)?;
    attach(prepared, scanned, &run)
}

/// Attaches `scanned` to the review unless the scanner was turned off
/// since `run` began.
fn attach(prepared: &mut Prepared, scanned: Scanned, run: &Run<'_>) -> CmdResult<Scanned> {
    if run.generation.load(Ordering::SeqCst) != run.since {
        return Err(turned_off_meanwhile());
    }
    prepared.set_external(Some(scanned.report.clone()));
    // Turned off between the check and the attach: `turned_off` could not
    // take this review's lock, so drop the report here.
    if run.generation.load(Ordering::SeqCst) != run.since {
        prepared.set_external(None);
        return Err(turned_off_meanwhile());
    }
    Ok(scanned)
}

/// The result remembered for an install review's content, attached to the
/// review, when SkillSpector is on; starts nothing (`ran` is what the last
/// detection found). `None`: nothing remembered, nothing changed.
pub fn remembered_review(
    core: &Core,
    prepared: &mut Prepared,
    ran: &Ran,
    generation: &AtomicU64,
    since: u64,
) -> CmdResult<Option<Scanned>> {
    if !enabled(core)? {
        return Ok(None);
    }
    let hash = content_hash(prepared.files());
    let Some(hit) = results::get(core.fs.as_ref(), &core.home, &hash, ran) else {
        return Ok(None);
    };
    let cancel = AtomicBool::new(false);
    let run = Run::new(&cancel, generation, since);
    let scanned = Scanned {
        report: hit.report,
        scanned_at: Some(hit.scanned_at),
        cached: true,
        ran: Some(ran.clone()),
    };
    attach(prepared, scanned, &run).map(Some)
}

/// Scans the content the last update check of `id` fetched (the cache
/// clone, not fetched again); `update_skill` gates on the report. Update
/// reviews always run (`run.rescan` is set); the result is remembered.
pub fn scan_update(core: &Core, id: &str, mut run: Run<'_>) -> CmdResult<Scanned> {
    let store = core.open_store()?.ok_or_else(no_store)?;
    let files = install::cached_latest(&store, &super::skills::sx(core), id)
        .map_err(|err| ipc(core, &err))?
        .ok_or_else(|| IpcError {
            code: ErrorCode::EntryChanged,
            message: format!("skill {id:?} has no checked update; check for updates again"),
        })?;
    drop(store);
    run.rescan = true;
    scan(core, &files, &mut run)
}

fn no_store() -> IpcError {
    IpcError {
        code: ErrorCode::NotFound,
        message: "there is no skill in the store yet".to_owned(),
    }
}

/// Scans a library skill's store content (or takes the result remembered
/// for it); report only.
pub fn scan_library(core: &Core, id: &str, run: Run<'_>) -> CmdResult<Scanned> {
    scan_installed(core, id, run).map(|(_, scanned)| scanned)
}

/// Scans skill `id`'s store copy: its name (frontmatter `name`, else the
/// id) and the answer.
fn scan_installed(core: &Core, id: &str, mut run: Run<'_>) -> CmdResult<(String, Scanned)> {
    let store = core.open_store()?.ok_or_else(no_store)?;
    let files = skill_store::read_content(&store, id).map_err(|err| ipc(core, &err))?;
    let name = skill_store::read_meta(&store, id)
        .ok()
        .flatten()
        .and_then(|meta| meta.name)
        .unwrap_or_else(|| id.to_owned());
    drop(store);
    let scanned = scan(core, &files, &mut run)?;
    Ok((name, scanned))
}

/// Each skill's SkillSpector state for its card: queued or scanning in
/// the background, else scanned when a result is remembered for its
/// current store content (`ran`: what the last detection found), else
/// not scanned. Starts nothing.
pub(crate) fn statuses(
    core: &Core,
    state: &ScannerState,
    ids: &[String],
) -> CmdResult<Vec<SkillExternalScanStatus>> {
    let store = core.open_store()?;
    let ran = state.ran();
    Ok(ids
        .iter()
        .map(|id| {
            let result = store
                .as_ref()
                .and_then(|store| skill_store::read_content(store, id).ok())
                .and_then(|files| {
                    results::get(core.fs.as_ref(), &core.home, &content_hash(&files), &ran)
                })
                .map(|hit| {
                    Scanned {
                        report: hit.report,
                        scanned_at: Some(hit.scanned_at),
                        cached: true,
                        ran: Some(ran.clone()),
                    }
                    .result(&core.env)
                });
            let (scan_state, run_id) = match state.background_of(id) {
                Some((scan_state, run_id)) => (scan_state, Some(run_id)),
                None if result.is_some() => (ExternalScanState::Scanned, None),
                None => (ExternalScanState::NotScanned, None),
            };
            SkillExternalScanStatus {
                id: id.clone(),
                state: scan_state,
                run_id,
                result,
            }
        })
        .collect())
}

impl BackgroundScanEvent {
    fn of(job: &Job, state: BackgroundScanState) -> Self {
        Self {
            id: job.id.clone(),
            run_id: job.run_id.clone(),
            state,
            result: None,
            error: None,
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn scanner_status(state: tauri::State<'_, AppState>) -> CmdResult<ExternalScannerStatus> {
    let uv_files = state.scanner.uv_files();
    let status = blocking(&state, "scanner_status", move |core| {
        let _probe = uv_files.read().unwrap_or_else(PoisonError::into_inner);
        status(core)
    })
    .await?;
    state.scanner.detected(ran_of(&status).as_ref());
    Ok(status)
}

/// Downloads the pinned SkillSpector once (uv on `PATH`, or the uv Surjection
/// installed), emitting `ScannerPrepareProgress`;
/// `cancel_external_scan(null)` stops it (`canceled`). Does not turn the
/// scanner on. `locked` while a Prepare or Set up runs.
#[tauri::command]
#[specta::specta]
pub async fn prepare_scanner(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> CmdResult<ExternalScannerStatus> {
    logged("prepare_scanner", async move {
        let preparing = state.scanner.begin_prepare()?;
        let flag = Arc::clone(&preparing.flag);
        let result = run_blocking(&state, move |core| {
            prepare(
                core,
                &mut |line| {
                    let _ = ScannerPrepareProgress::line(line.to_owned()).emit(&app);
                },
                &flag,
            )
        })
        .await;
        drop(preparing);
        result
    })
    .await
}

/// Sets SkillSpector up: with no uv on `PATH`, downloads the pinned uv
/// from GitHub into Surjection's data folder (checked against the SHA-256
/// values built into Surjection), then prepares with it, emitting
/// `ScannerPrepareProgress` (`received`/`total` while uv downloads, then
/// uv's lines). Shares Prepare's slot: `locked` while a Prepare or Set up
/// runs; `cancel_external_scan(null)` stops it (`canceled`), also before it
/// starts. Does not turn the scanner on.
#[tauri::command]
#[specta::specta]
pub async fn setup_scanner(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> CmdResult<ExternalScannerStatus> {
    logged("setup_scanner", async move {
        let preparing = state.scanner.begin_prepare()?;
        let flag = Arc::clone(&preparing.flag);
        let result = run_blocking(&state, move |core| {
            let download = skillspector::uv_download(&core.env);
            setup(
                core,
                download.as_ref(),
                &mut |progress| {
                    let _ = progress.emit(&app);
                },
                &flag,
            )
        })
        .await;
        drop(preparing);
        result
    })
    .await
}

/// Deletes the uv Surjection installed in its data folder, with its cache,
/// SkillSpector's environment and Python. `locked` while a Prepare or Set
/// up runs. Leaves the switch as is.
#[tauri::command]
#[specta::specta]
pub async fn remove_private_uv(
    state: tauri::State<'_, AppState>,
) -> CmdResult<ExternalScannerStatus> {
    logged("remove_private_uv", async move {
        let removing = state.scanner.begin_remove()?;
        let uv_files = state.scanner.uv_files();
        let result = run_blocking(&state, move |core| {
            // A status probe running through the private uvx ends first.
            let _files = uv_files.write().unwrap_or_else(PoisonError::into_inner);
            remove_uv(core)
        })
        .await;
        drop(removing);
        result
    })
    .await
}

/// The scanner is off: runs are canceled (they then attach nothing), the
/// reports remembered for update reviews and attached to install reviews
/// are dropped (installs and updates are then gated on the built-in scan
/// only).
pub(crate) fn turned_off(state: &AppState) {
    state.scanner.turned_off();
    for (_, review) in &state.reviews().items {
        // A review being installed right now keeps its report.
        if let Ok(mut prepared) = review.try_lock() {
            prepared.set_external(None);
        }
    }
}

/// Turns the scanner on or off; off cancels every external scan (not a
/// Prepare) and drops the external reports of open reviews.
#[tauri::command]
#[specta::specta]
pub async fn set_scanner_enabled(
    state: tauri::State<'_, AppState>,
    enabled: bool,
) -> CmdResult<ExternalScannerStatus> {
    logged("set_scanner_enabled", async move {
        let uv_files = state.scanner.uv_files();
        let status = run_blocking(&state, move |core| {
            let _probe = uv_files.read().unwrap_or_else(PoisonError::into_inner);
            set_enabled(core, enabled)
        })
        .await?;
        if !enabled {
            turned_off(&state);
        }
        Ok(status)
    })
    .await
}

/// Emits each step of run `run_id` as `ExternalScanProgress`.
fn progress_to(events: &dyn ScanEvents, run_id: &str) -> impl FnMut(Step) {
    move |step| events.progress(ExternalScanProgress::of(run_id, step))
}

/// Runs the scanner on an install review's content and attaches the
/// report: `install_reviewed_skill` then needs `allowDangerous` for a
/// dangerous external verdict. Unless `rescan` ("Scan again"), a result
/// remembered for exactly this content answers without a run (`cached`).
/// `run_id` names the run for `cancel_external_scan` and its
/// `ExternalScanProgress` events.
#[tauri::command]
#[specta::specta]
pub async fn external_scan_review(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    token: String,
    run_id: String,
    rescan: bool,
) -> CmdResult<ExternalScanResult> {
    logged("external_scan_review", async move {
        let since = state.scanner.generation();
        let generation = state.scanner.generation_counter();
        let review = state.review(&token)?;
        let running = state.scanner.start(Some(run_id.clone()))?;
        let flag = Arc::clone(&running.flag);
        let scanned = run_blocking(&state, move |core| {
            let mut prepared = review.lock().unwrap_or_else(PoisonError::into_inner);
            let mut progress = progress_to(&app, &run_id);
            let run = Run {
                rescan,
                progress: Some(&mut progress),
                ..Run::new(&flag, &generation, since)
            };
            let scanned = scan_review(core, &mut prepared, run)?;
            Ok((scanned.result(&core.env), scanned.ran))
        })
        .await;
        drop(running);
        let (result, ran) = scanned?;
        state.scanner.detected(ran.as_ref());
        Ok(result)
    })
    .await
}

/// The result remembered for an install review's content, attached to the
/// review (so "Install after both scans" needs no run), when SkillSpector
/// is on: shown at once with its date and "Scan again". Starts nothing;
/// `null` when nothing is remembered.
#[tauri::command]
#[specta::specta]
pub async fn cached_external_scan_review(
    state: tauri::State<'_, AppState>,
    token: String,
) -> CmdResult<Option<ExternalScanResult>> {
    logged("cached_external_scan_review", async move {
        let since = state.scanner.generation();
        let generation = state.scanner.generation_counter();
        let ran = state.scanner.ran();
        let review = state.review(&token)?;
        run_blocking(&state, move |core| {
            let mut prepared = review.lock().unwrap_or_else(PoisonError::into_inner);
            Ok(
                remembered_review(core, &mut prepared, &ran, &generation, since)?
                    .map(|scanned| scanned.result(&core.env)),
            )
        })
        .await
    })
    .await
}

/// Runs the scanner on the content `check_skill_updates` fetched for `id`
/// and remembers the report for `update_skill(id, latest, ..)`. A report
/// remembered for `id` before is dropped first, so a failed run never
/// leaves an older one. `latest` is the checked commit; when the source
/// moved on since, `update_skill` answers `entry_changed`. Always runs.
#[tauri::command]
#[specta::specta]
pub async fn external_scan_update(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    latest: String,
    run_id: String,
) -> CmdResult<ExternalScanResult> {
    logged("external_scan_update", async move {
        let _ = latest;
        let since = state.scanner.generation();
        let generation = state.scanner.generation_counter();
        let _ = state.scanner.take_update(&id);
        let running = state.scanner.start(Some(run_id.clone()))?;
        let flag = Arc::clone(&running.flag);
        let key = id.clone();
        let scanned = run_blocking(&state, move |core| {
            let mut progress = progress_to(&app, &run_id);
            let run = Run {
                progress: Some(&mut progress),
                ..Run::new(&flag, &generation, since)
            };
            let scanned = scan_update(core, &id, run)?;
            Ok((scanned.result(&core.env), scanned))
        })
        .await;
        drop(running);
        let (result, scanned) = scanned?;
        state.scanner.detected(scanned.ran.as_ref());
        if !state
            .scanner
            .remember_update_since(&key, scanned.report, since)
        {
            return Err(turned_off_meanwhile());
        }
        Ok(result)
    })
    .await
}

/// Runs the scanner on a library skill's store content; report only.
/// Unless `rescan`, a result remembered for exactly this content answers
/// without a run (`cached`).
#[tauri::command]
#[specta::specta]
pub async fn external_scan_skill(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    run_id: String,
    rescan: bool,
) -> CmdResult<ExternalScanResult> {
    logged("external_scan_skill", async move {
        let since = state.scanner.generation();
        let generation = state.scanner.generation_counter();
        let running = state.scanner.start(Some(run_id.clone()))?;
        let flag = Arc::clone(&running.flag);
        let scanned = run_blocking(&state, move |core| {
            let mut progress = progress_to(&app, &run_id);
            let run = Run {
                rescan,
                progress: Some(&mut progress),
                ..Run::new(&flag, &generation, since)
            };
            let scanned = scan_library(core, &id, run)?;
            Ok((scanned.result(&core.env), scanned.ran))
        })
        .await;
        drop(running);
        let (result, ran) = scanned?;
        state.scanner.detected(ran.as_ref());
        Ok(result)
    })
    .await
}

/// Each skill's SkillSpector state for its card (same order as `ids`):
/// queued or scanning in the background, scanned (with the remembered
/// result of its current content), or not scanned. Starts nothing.
#[tauri::command]
#[specta::specta]
pub async fn external_scan_statuses(
    state: tauri::State<'_, AppState>,
    ids: Vec<String>,
) -> CmdResult<Vec<SkillExternalScanStatus>> {
    let scanner = Arc::clone(&state.scanner);
    blocking(&state, "external_scan_statuses", move |core| {
        statuses(core, &scanner, &ids)
    })
    .await
}

/// Queues a background scan of library skill `id`'s store copy (a card's
/// "Scan now"); its run id, also when it was already queued or running.
/// `scanner_unavailable` while SkillSpector is off.
#[tauri::command]
#[specta::specta]
pub async fn queue_external_scan(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    id: String,
    rescan: bool,
) -> CmdResult<String> {
    logged("queue_external_scan", async move {
        let known = id.clone();
        run_blocking(&state, move |core| require_queueable(core, &known)).await?;
        let core = state.core()?;
        Ok(state.scanner.enqueue(core, Arc::new(app), &id, rescan))
    })
    .await
}

/// `scanner_unavailable` while SkillSpector is off, `not_found` when the
/// store has no skill `id`.
pub(crate) fn require_queueable(core: &Core, id: &str) -> CmdResult<()> {
    require_enabled(core)?;
    let store = core.open_store()?.ok_or_else(no_store)?;
    skill_store::read_meta(&store, id)
        .map_err(|err| ipc(core, &err))?
        .map(|_| ())
        .ok_or_else(|| IpcError {
            code: ErrorCode::NotFound,
            message: format!("skill {id:?} is not in the store"),
        })
}

/// Remembers the install review's choice on this machine without
/// installing (`install_reviewed_skill` also remembers it).
#[tauri::command]
#[specta::specta]
pub async fn set_scanner_install_choice(
    state: tauri::State<'_, AppState>,
    choice: ExternalScanMode,
) -> CmdResult<()> {
    blocking(&state, "set_scanner_install_choice", move |core| {
        set_install_choice(core, choice)
    })
    .await
}

/// Cancels the external scan `run_id`; `null` cancels every running scan
/// and a running Prepare or Set up (the next one, when none runs yet).
#[tauri::command]
#[specta::specta]
pub async fn cancel_external_scan(
    state: tauri::State<'_, AppState>,
    run_id: Option<String>,
) -> CmdResult<()> {
    logged("cancel_external_scan", async move {
        state.scanner.cancel(run_id.as_deref());
        Ok(())
    })
    .await
}
