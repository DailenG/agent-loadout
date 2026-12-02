//! Installing the pinned scanner (#27): a download from the GitHub release
//! into `<LOADOUT_HOME>/tools/snyk-agent-scan/<version>/` (machine-local,
//! never synced, never on `PATH`), verified against the compiled size and
//! SHA-256 before it is renamed into place; `installed.json` is written
//! last, so a scanner counts as installed only after verification. The
//! download itself is [`crate::scan::external::download`]'s.
//!
//! These are real files on purpose (`std::fs`, not [`crate::fs::Fs`]): a
//! process runs them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use super::SCANNER;
use super::pin::{self, Asset, MAX_DOWNLOAD};
use crate::error::{CoreError, ErrorCode};
use crate::paths::LoadoutHome;
use crate::scan::external::TOOLS_DIR;
use crate::scan::external::download::{
    Download, Hashing, canceled, finish_file, hash_file, io, make_executable,
};

/// Written after verification; its absence means "not installed".
const MARKER: &str = "installed.json";

/// What `installed.json` records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Marker {
    version: String,
    asset: String,
    sha256: String,
    size: u64,
}

/// The scanner's place on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    root: PathBuf,
    version: String,
    asset: Asset,
}

impl Tool {
    /// The pinned release for this platform; `not_supported_on_os` when Snyk
    /// publishes no build for it.
    pub fn pinned(home: &LoadoutHome) -> Result<Self, CoreError> {
        let asset = pin::pinned_asset().ok_or_else(|| {
            CoreError::new(
                ErrorCode::NotSupportedOnOs,
                format!(
                    "Snyk Agent Scan has no build for {} on {}",
                    std::env::consts::OS,
                    std::env::consts::ARCH
                ),
            )
        })?;
        Ok(Self::new(home, pin::VERSION, asset))
    }

    /// Another version or asset (tests install a stub with its own hash).
    pub fn new(home: &LoadoutHome, version: &str, asset: Asset) -> Self {
        Self {
            root: tool_root(home),
            version: version.to_owned(),
            asset,
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn asset(&self) -> &Asset {
        &self.asset
    }

    /// `tools/snyk-agent-scan/<version>`.
    pub fn dir(&self) -> PathBuf {
        self.root.join(&self.version)
    }

    /// The executable inside [`Tool::dir`].
    pub fn binary(&self) -> PathBuf {
        self.dir()
            .join(format!("agent-scan{}", std::env::consts::EXE_SUFFIX))
    }

    /// Verified and in place: `installed.json` names this version and asset,
    /// and the binary has the pinned size.
    pub fn installed(&self) -> bool {
        let Ok(text) = std::fs::read_to_string(self.dir().join(MARKER)) else {
            return false;
        };
        let Ok(marker) = serde_json::from_str::<Marker>(&text) else {
            return false;
        };
        marker == self.marker()
            && std::fs::metadata(self.binary())
                .is_ok_and(|meta| meta.is_file() && meta.len() == self.asset.size)
    }

    fn marker(&self) -> Marker {
        Marker {
            version: self.version.clone(),
            asset: self.asset.name.clone(),
            sha256: self.asset.sha256.clone(),
            size: self.asset.size,
        }
    }

    /// Hashes the installed binary (25-33 MB, well under a second) against
    /// the pin. On a mismatch, or a binary that cannot be read, deletes
    /// `installed.json` (so [`Tool::install`] repairs it) and says why.
    /// Between this check and the run the file could still change; that
    /// needs the same user, who could also change Loadout itself.
    pub fn verify(&self) -> Result<(), String> {
        let hashed = hash_file(&self.binary());
        let why = match hashed {
            Ok((size, digest)) if size == self.asset.size && digest == self.asset.sha256 => {
                return Ok(());
            }
            Ok(_) => "the installed scanner is not the pinned build (its SHA-256 differs); \
                      reinstall it (`loadout scanner install`, or Settings > Security)"
                .to_owned(),
            Err(err) => format!(
                "the installed scanner cannot be read to check its SHA-256 ({}); reinstall it",
                err.kind()
            ),
        };
        let _ = std::fs::remove_file(self.dir().join(MARKER));
        Err(why)
    }

    /// Deletes partial downloads (`.agent-scan*.loadout-*.tmp`) a killed
    /// install left in [`Tool::dir`].
    fn remove_partial_downloads(&self) {
        let Ok(entries) = std::fs::read_dir(self.dir()) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".agent-scan")
                && name.contains(".loadout-")
                && name.ends_with(".tmp")
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Downloads the asset into a temporary file next to the binary,
    /// checks its size and SHA-256 against the pin, then renames it into
    /// place and writes `installed.json`. A mismatch deletes the download
    /// (`scanner_verification_failed`); nothing else is touched. Other
    /// versions in `tools/snyk-agent-scan` are removed afterwards. Already
    /// installed and its SHA-256 still matches: nothing is downloaded.
    pub fn install(
        &self,
        download: &dyn Download,
        progress: &mut dyn FnMut(u64, u64),
        cancel: Option<&AtomicBool>,
    ) -> Result<(), CoreError> {
        if self.installed() && self.verify().is_ok() {
            return Ok(());
        }
        let dir = self.dir();
        std::fs::create_dir_all(&dir).map_err(|err| io("cannot create folder", &dir, &err))?;
        self.remove_partial_downloads();
        let binary = self.binary();
        let temp = crate::apply::temp_path(&binary)?;
        let mut result = self.download_verified(download, &temp, progress, cancel);
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            result = Err(canceled());
        }
        if let Err(err) = result {
            let _ = std::fs::remove_file(&temp);
            return Err(err);
        }
        make_executable(&temp)?;
        let _ = std::fs::remove_file(dir.join(MARKER));
        std::fs::rename(&temp, &binary).map_err(|err| {
            let _ = std::fs::remove_file(&temp);
            io("cannot move the download into place", &binary, &err)
        })?;
        let marker = serde_json::to_vec_pretty(&self.marker()).map_err(|err| {
            CoreError::new(ErrorCode::IoError, format!("cannot write {MARKER}: {err}"))
        })?;
        crate::apply::write_atomic(&crate::fs::RealFs, &dir.join(MARKER), &marker)?;
        self.remove_other_versions();
        Ok(())
    }

    fn download_verified(
        &self,
        download: &dyn Download,
        temp: &Path,
        progress: &mut dyn FnMut(u64, u64),
        cancel: Option<&AtomicBool>,
    ) -> Result<(), CoreError> {
        let file =
            std::fs::File::create(temp).map_err(|err| io("cannot create file", temp, &err))?;
        let mut sink = Hashing::new(std::io::BufWriter::new(file));
        let url = pin::download_url(&self.version, &self.asset.name);
        let size = self.asset.size;
        download.fetch(
            &url,
            &mut sink,
            MAX_DOWNLOAD.max(size),
            &mut |received, total| {
                progress(received, if total == 0 { size } else { total });
            },
            cancel,
        )?;
        let (written, digest) = finish_file(sink, temp)?;
        if written != self.asset.size || digest != self.asset.sha256 {
            return Err(CoreError::new(
                ErrorCode::ScannerVerificationFailed,
                format!(
                    "the download of {} is not the pinned build (expected {} bytes with SHA-256 {}, \
                     got {} bytes with SHA-256 {digest}); nothing was installed",
                    self.asset.name, self.asset.size, self.asset.sha256, written
                ),
            ));
        }
        Ok(())
    }

    /// Deletes `tools/snyk-agent-scan` (every version); `false` when there
    /// was nothing. Settings are kept.
    pub fn remove(&self) -> Result<bool, CoreError> {
        if !self.root.exists() {
            return Ok(false);
        }
        std::fs::remove_dir_all(&self.root)
            .map_err(|err| io("cannot remove folder", &self.root, &err))?;
        Ok(true)
    }

    /// Older pins left from an earlier Loadout: removed after an install.
    fn remove_other_versions(&self) {
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy() != self.version {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// `<LOADOUT_HOME>/tools/snyk-agent-scan`.
pub(super) fn tool_root(home: &LoadoutHome) -> PathBuf {
    home.path.join(TOOLS_DIR).join(SCANNER.as_str())
}
