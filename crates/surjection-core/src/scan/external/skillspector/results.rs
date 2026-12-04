//! SkillSpector's results by content (M62):
//! `<SURJECTION_HOME>/cache/<RESULTS_DIR>/<key>.json`, machine-local and
//! re-creatable, never in the store. The key covers the content hash of
//! exactly the files scanned ([`crate::skills::content_hash`]), what ran
//! ([`Ran`]: the runtime kind and the SkillSpector version) and
//! [`fingerprint`] (this Surjection build, the cache schema, the uv pins
//! and the arguments), so another version, another runtime, another
//! `--exclude-newer` or another build's mapping scans again. Only a
//! finished scan ([`ExternalStatus::Scanned`]) is kept: a run that did not
//! happen or was not understood is never remembered. Best effort: a cache
//! that cannot be read or written only costs a scan.

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{EXCLUDE_NEWER, PYTHON, Runtime, RuntimeKind, SCAN_ARGS, SCANNER, VERSION};
use crate::fs::Fs;
use crate::paths::SurjectionHome;
use crate::scan::external::process::hex;
use crate::scan::external::{ExternalReport, ExternalStatus};
use crate::store::utc_datetime;

/// Folder below `<SURJECTION_HOME>/cache`.
pub const RESULTS_DIR: &str = "skillspector";
/// Entries kept: past this, the folder is emptied before the next write.
const MAX_ENTRIES: usize = 512;
/// Bumped when the mapped report changes shape or meaning.
const SCHEMA: u32 = 1;
/// The build whose adapter mapped the reports.
const BUILD: &str = concat!("surjection/", env!("CARGO_PKG_VERSION"));

/// What made a result: the runtime kind and the version it reported.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Ran {
    pub kind: RuntimeKind,
    pub version: String,
}

impl Ran {
    pub fn of(runtime: &Runtime) -> Self {
        Self {
            kind: runtime.kind,
            version: runtime.version.clone(),
        }
    }

    /// The pinned uvx form: what runs until a detection says otherwise.
    pub fn pinned() -> Self {
        Self {
            kind: RuntimeKind::Uvx,
            version: VERSION.to_owned(),
        }
    }
}

/// One remembered result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cached {
    pub report: ExternalReport,
    /// When the run that made it ended, RFC 3339 UTC.
    pub scanned_at: String,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    schema: u32,
    key: String,
    scanned_at: String,
    report: ExternalReport,
}

/// What a result depends on besides content and [`Ran`].
pub fn fingerprint() -> String {
    let mut parts = vec![
        format!("schema={SCHEMA}"),
        format!("build={BUILD}"),
        format!("python={PYTHON}"),
        format!("exclude-newer={EXCLUDE_NEWER}"),
    ];
    parts.extend(SCAN_ARGS.iter().map(|arg| (*arg).to_owned()));
    parts.join("\u{1f}")
}

/// The file name (without `.json`) of `content_hash` scanned by `ran`.
pub fn key(content_hash: &str, ran: &Ran) -> String {
    let mut hasher = Sha256::new();
    for part in [
        SCANNER.as_str(),
        ran.kind.as_str(),
        &ran.version,
        &fingerprint(),
        content_hash,
    ] {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    hex(&hasher.finalize())
}

fn dir(home: &SurjectionHome) -> PathBuf {
    home.cache_dir().join(RESULTS_DIR)
}

fn path(home: &SurjectionHome, key: &str) -> PathBuf {
    dir(home).join(format!("{key}.json"))
}

/// The result of `content_hash` scanned by `ran`, if remembered.
pub fn get(fs: &dyn Fs, home: &SurjectionHome, content_hash: &str, ran: &Ran) -> Option<Cached> {
    let key = key(content_hash, ran);
    let text = fs.read_to_string(&path(home, &key)).ok()?;
    let entry: Entry = serde_json::from_str(&text).ok()?;
    let fits = entry.schema == SCHEMA
        && entry.key == key
        && entry.report.status == ExternalStatus::Scanned
        && entry.report.content_hash.as_deref() == Some(content_hash);
    fits.then_some(Cached {
        report: entry.report,
        scanned_at: entry.scanned_at,
    })
}

/// Remembers `report` (made by `ran`) when it is a finished scan of known
/// content; the remembered result, stamped now.
pub fn put(
    fs: &dyn Fs,
    home: &SurjectionHome,
    ran: &Ran,
    report: &ExternalReport,
) -> Option<Cached> {
    put_at(fs, home, ran, report, SystemTime::now())
}

/// [`put`] at `time`.
pub fn put_at(
    fs: &dyn Fs,
    home: &SurjectionHome,
    ran: &Ran,
    report: &ExternalReport,
    time: SystemTime,
) -> Option<Cached> {
    if report.status != ExternalStatus::Scanned {
        return None;
    }
    let hash = report.content_hash.as_deref()?;
    let key = key(hash, ran);
    let cached = Cached {
        report: report.clone(),
        scanned_at: utc_datetime(time).to_string(),
    };
    let entry = Entry {
        schema: SCHEMA,
        key: key.clone(),
        scanned_at: cached.scanned_at.clone(),
        report: cached.report.clone(),
    };
    let text = serde_json::to_vec(&entry).ok()?;
    let dir = dir(home);
    if fs
        .read_dir(&dir)
        .is_ok_and(|entries| entries.len() >= MAX_ENTRIES)
    {
        let _ = fs.remove_dir_all(&dir);
    }
    fs.create_dir_all(&dir).ok()?;
    crate::apply::write_atomic(fs, &path(home, &key), &text).ok()?;
    Some(cached)
}

/// Forgets the result of `content_hash` scanned by `ran` (a run whose
/// result must not stay: the scanner was turned off as it was written).
pub fn remove(fs: &dyn Fs, home: &SurjectionHome, content_hash: &str, ran: &Ran) {
    let _ = fs.remove_file(&path(home, &key(content_hash, ran)));
}
