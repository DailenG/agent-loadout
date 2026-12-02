//! The first-run welcome (M58): whether the app shows it, and its answer.
//! The welcome itself runs on the existing import and adopt commands; this
//! module only knows "brand-new data folder, welcome not answered on this
//! machine" and records Skip or Finish in `state/local-settings.toml`.

use std::path::Path;

use agent_loadout_core::local_settings::{LocalSettings, WelcomeAnswer};
use agent_loadout_core::remote::config::RemotesFile;
use agent_loadout_core::skills::store::{META_DIR, SKILLS_DIR};
use agent_loadout_core::store::IDENTITY_FILE;
use agent_loadout_core::{CoreError, ErrorCode, Fs, agent, migrate};
use serde::Serialize;
use specta::Type;

use super::{AppState, CmdResult, Core, blocking};

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FirstRunState {
    /// Show the welcome: it was not answered on this machine, this machine
    /// never answered the backup-remote question of 0.9 and earlier, no
    /// remote is configured, and the store is brand-new (none yet, or only
    /// what creating it and the bundled Loadout skill write).
    pub show_welcome: bool,
    /// SkillDock data is on this machine: the welcome offers the migration.
    pub skilldock_found: bool,
}

fn entries(fs: &dyn Fs, dir: &Path) -> Result<Vec<String>, CoreError> {
    let paths = fs.read_dir(dir).map_err(|err| {
        CoreError::new(ErrorCode::IoError, format!("cannot list directory: {err}")).with_path(dir)
    })?;
    Ok(paths
        .iter()
        .filter_map(|path| path.file_name().and_then(|name| name.to_str()))
        .map(str::to_owned)
        .collect())
}

/// The store holds nothing a user put there. One cheap rule, no parsing:
/// the working tree has only what creating the store writes
/// (`loadout.toml`, `.gitattributes`) and the bundled agent skill
/// (`skills/loadout/`, `skill-meta/loadout.toml`), which the app may
/// install on its own. Any other file means a past change: a server, a
/// skill, a project (its mirror or this machine's overlay), a secret
/// alias, a catalog, a setting, a migration.
fn store_is_brand_new(fs: &dyn Fs, root: &Path) -> Result<bool, CoreError> {
    if !fs.is_dir(root) {
        return Ok(true);
    }
    let agent_meta = format!("{}.toml", agent::SKILL_ID);
    for name in entries(fs, root)? {
        let fine = match name.as_str() {
            ".git" | ".gitattributes" => true,
            IDENTITY_FILE => true,
            SKILLS_DIR => entries(fs, &root.join(SKILLS_DIR))?
                .iter()
                .all(|skill| skill == agent::SKILL_ID),
            META_DIR => entries(fs, &root.join(META_DIR))?
                .iter()
                .all(|meta| *meta == agent_meta),
            _ => false,
        };
        if !fine {
            return Ok(false);
        }
    }
    Ok(true)
}

/// What the app shows at start. Reads only; creates nothing.
pub fn state(core: &Core) -> CmdResult<FirstRunState> {
    let fs = core.fs.as_ref();
    let state_dir = core.home.state_dir();
    let settings = LocalSettings::load(fs, &state_dir)?;
    // 0.9 and earlier asked about a backup remote at first start: an answer
    // means this machine has used Loadout before.
    let show_welcome = settings.welcome.is_none()
        && settings.backup_remote_offer.is_none()
        && RemotesFile::load(fs, &state_dir)?.remotes.is_empty()
        && store_is_brand_new(fs, &core.home.store_dir())?;
    Ok(FirstRunState {
        show_welcome,
        skilldock_found: migrate::source_exists(&core.apply_env()),
    })
}

/// Skip or Finish: the welcome is not shown again on this machine. Writes
/// `local-settings.toml` only (no store).
pub fn dismiss(core: &Core, finished: bool) -> CmdResult<()> {
    let state_dir = core.home.state_dir();
    let mut settings = LocalSettings::load(core.fs.as_ref(), &state_dir)?;
    settings.welcome = Some(if finished {
        WelcomeAnswer::Finished
    } else {
        WelcomeAnswer::Skipped
    });
    Ok(settings.save(core.fs.as_ref(), &state_dir)?)
}

#[tauri::command]
#[specta::specta]
pub async fn first_run_state(state: tauri::State<'_, AppState>) -> CmdResult<FirstRunState> {
    blocking(&state, "first_run_state", self::state).await
}

#[tauri::command]
#[specta::specta]
pub async fn dismiss_welcome(state: tauri::State<'_, AppState>, finished: bool) -> CmdResult<()> {
    blocking(&state, "dismiss_welcome", move |core| {
        dismiss(core, finished)
    })
    .await
}
