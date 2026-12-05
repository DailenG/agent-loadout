//! Tools page commands (SPEC 13.7): every client with an MCP config, its
//! detection, user and project files, and a capability summary; opening a
//! client's folder or homepage takes a client id, never a path or URL from
//! the frontend (SPEC 17).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde::Serialize;
use specta::Type;
use surjection_core::adapters::detect::detect;
use surjection_core::adapters::location::Location;
use surjection_core::adapters::spec::Tier;
use surjection_core::adapters::{ADAPTERS, AdapterSpec, adapter};
use surjection_core::apply::placeholder_path;
use surjection_core::apply::render::DesiredState;
use surjection_core::model::applied::Scope as TargetScope;
use surjection_core::model::clients::ClientPrefs;
use surjection_core::store::Machine;
use surjection_core::{CoreError, ErrorCode};

use super::{AppState, CmdResult, Core, IpcError, NO_REGISTRY, ReadOnly, blocking, read_only_of};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TierKind {
    A,
    B,
    C,
    D,
}

impl From<Tier> for TierKind {
    fn from(tier: Tier) -> Self {
        match tier {
            Tier::A => Self::A,
            Tier::B => Self::B,
            Tier::C => Self::C,
            Tier::D => Self::D,
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolFile {
    pub path: String,
    pub exists: bool,
    /// This account cannot write the file, or create it in its folder
    /// (SPEC 8.2). Not [`ToolInfo::read_only`], which is about the client.
    pub read_only: Option<ReadOnly>,
}

#[derive(Debug, Clone, Copy, Serialize, Type)]
pub struct Transports {
    pub stdio: bool,
    pub http: bool,
    pub sse: bool,
}

/// One client on the Tools page.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub id: String,
    pub name: String,
    pub tier: TierKind,
    pub detected: bool,
    /// Has an MCP config on this operating system.
    pub supported: bool,
    /// Surjection only reads this client (`vscode-legacy`).
    pub read_only: bool,
    /// User-scope MCP files (the first existing one is used).
    pub user_files: Vec<ToolFile>,
    /// Project files, relative to the project folder (`<P>/...`) or absolute
    /// for a user file keyed by project.
    pub project_files: Vec<String>,
    /// The client has a private project target next to the shared project
    /// file (`project_local` in the adapter table: Claude Code's
    /// `~/.claude.json` per project, Devin's `.devin/mcp_config.local.json`),
    /// so a private manifest entry goes there instead of over the shared
    /// entry (#22).
    pub private_project_target: bool,
    pub transports: Transports,
    /// The client expands environment references (`${env:NAME}`) itself.
    pub env_refs: bool,
    /// The client reads its file only at launch.
    pub restart_required: bool,
    pub warnings: Vec<IpcError>,
    /// Where to get the client, from [`HOMEPAGES`]; opened by
    /// `open_tool_homepage` with the client id.
    pub homepage: Option<String>,
}

/// Client homepages the app links to ("Get omp" on the Tools page). A fixed
/// table: `open_tool_homepage` opens only these URLs.
const HOMEPAGES: &[(&str, &str)] = &[("omp", "https://github.com/can1357/oh-my-pi")];

/// The homepage of `client`, if the table has one.
fn homepage(client: &str) -> Option<&'static str> {
    HOMEPAGES
        .iter()
        .find(|(id, _)| *id == client)
        .map(|(_, url)| *url)
}

/// The URL `open_tool_homepage` opens for `client`; an error for a client
/// without one, so no other URL can be opened.
pub fn homepage_of(client: &str) -> Result<&'static str, CoreError> {
    homepage(client).ok_or_else(|| {
        CoreError::new(
            ErrorCode::UnknownClient,
            format!("no homepage for client {client:?}"),
        )
    })
}

fn project_file(location: &Location, core: &Core) -> Option<String> {
    match location {
        Location::Project(rel) => Some(format!("<P>/{rel}")),
        other => other
            .resolve(&core.env, None)
            .map(|path| placeholder_path(&core.env, &path, None)),
    }
}

/// The client's Tools card, and the real path of each user file (in
/// `user_files` order) for [`list`]'s write probes.
fn tool(
    core: &Core,
    spec: &AdapterSpec,
    desired: Option<&DesiredState>,
) -> Option<(ToolInfo, Vec<PathBuf>)> {
    let mcp = spec.mcp.as_ref()?;
    let detection = detect(spec, &core.env, core.fs.as_ref(), &NO_REGISTRY);
    let prefs = prefs_of(desired, spec.id);
    let mut warnings: Vec<IpcError> = detection.warnings.iter().map(IpcError::from).collect();
    let mut paths = Vec::new();
    let user_files =
        match spec.mcp_targets(&core.env, core.fs.as_ref(), TargetScope::User, None, &prefs) {
            Ok(targets) => targets
                .iter()
                .map(|target| {
                    paths.push(target.file.clone());
                    ToolFile {
                        // Opening goes through `reveal_tool_folder` by client id.
                        path: placeholder_path(&core.env, &target.file, None),
                        exists: core.fs.exists(&target.file),
                        read_only: None,
                    }
                })
                .collect(),
            Err(err) => {
                if err.code() != ErrorCode::NotSupportedOnOs {
                    warnings.push(err.into());
                }
                Vec::new()
            }
        };
    Some((
        ToolInfo {
            id: spec.id.to_owned(),
            name: spec.display_name.to_owned(),
            tier: spec.tier.into(),
            detected: detection.detected(),
            supported: mcp.oses.contains(&core.os()),
            read_only: mcp.read_only,
            user_files,
            project_files: mcp
                .project
                .iter()
                .chain(mcp.project_local)
                .filter_map(|location| project_file(location, core))
                .collect(),
            private_project_target: !mcp.project_local.is_empty(),
            transports: Transports {
                stdio: mcp.caps.transports.stdio,
                http: mcp.caps.transports.http,
                sse: mcp.caps.transports.sse,
            },
            env_refs: mcp.caps.env_ref.is_some(),
            restart_required: mcp.caps.restart_required,
            warnings,
            homepage: homepage(spec.id).map(str::to_owned),
        },
        paths,
    ))
}

/// The store's desired state, for `clients.toml` preferences (omp profiles);
/// none without a store.
fn desired_state(core: &Core) -> Result<Option<DesiredState>, CoreError> {
    let Some(store) = core.open_store()? else {
        return Ok(None);
    };
    let machine = Machine::load(core.fs.as_ref(), &core.home.state_dir())?;
    DesiredState::load(&store, machine.as_ref().map(|m| m.id.as_str())).map(Some)
}

fn prefs_of(desired: Option<&DesiredState>, client: &str) -> ClientPrefs {
    desired.map_or_else(ClientPrefs::default, |desired| desired.prefs(client))
}

/// Every client with an MCP config, in table order, with whether this
/// account can write each user file (SPEC 8.2), probed together.
pub fn list(core: &Core) -> CmdResult<Vec<ToolInfo>> {
    let desired = desired_state(core)?;
    let tools: Vec<(ToolInfo, Vec<PathBuf>)> = ADAPTERS
        .iter()
        .filter_map(|spec| tool(core, spec, desired.as_ref()))
        .collect();
    let all: Vec<PathBuf> = tools.iter().flat_map(|(_, paths)| paths.clone()).collect();
    let found = read_only_of(core, &all);
    Ok(tools
        .into_iter()
        .map(|(mut info, paths)| {
            for (file, path) in info.user_files.iter_mut().zip(&paths) {
                file.read_only = ReadOnly::of(found.get(path).copied().flatten());
            }
            info
        })
        .collect())
}

/// The folder a client's user file lives in (the file's parent), opened in
/// the OS file manager. The path comes from the adapter table and the same
/// preferences as [`list`], not the caller.
pub fn folder_of(core: &Core, client: &str) -> Result<std::path::PathBuf, CoreError> {
    let spec = adapter(client).ok_or_else(|| {
        CoreError::new(
            ErrorCode::UnknownClient,
            format!("unknown client {client:?}"),
        )
    })?;
    let prefs = prefs_of(desired_state(core)?.as_ref(), spec.id);
    let targets = spec.mcp_targets(&core.env, core.fs.as_ref(), TargetScope::User, None, &prefs)?;
    let file = targets
        .first()
        .map(|target| target.file.clone())
        .ok_or_else(|| {
            CoreError::new(
                ErrorCode::ScopeNotSupported,
                format!("{} has no user MCP file", spec.display_name),
            )
        })?;
    let mut folder = file.parent().map(Path::to_path_buf).unwrap_or(file);
    while !core.fs.exists(&folder) {
        match folder.parent() {
            Some(parent) => folder = parent.to_path_buf(),
            None => break,
        }
    }
    Ok(folder)
}

pub(super) fn open_folder(folder: &Path) -> Result<(), CoreError> {
    os_open(folder.as_os_str()).map_err(|err| err.with_path(folder))
}

/// Hands `target` (a folder or a URL) to the OS opener.
pub(super) fn os_open(target: &OsStr) -> Result<(), CoreError> {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    surjection_core::process::hide_window(&mut std::process::Command::new(program))
        .arg(target)
        .spawn()
        .map(drop)
        .map_err(|err| {
            CoreError::new(
                ErrorCode::ToolNotFound,
                format!("cannot start {program}: {err}"),
            )
        })
}

#[tauri::command]
#[specta::specta]
pub async fn list_tools(state: tauri::State<'_, AppState>) -> CmdResult<Vec<ToolInfo>> {
    blocking(&state, "list_tools", list).await
}

/// Opens the folder of `client`'s user MCP file.
#[tauri::command]
#[specta::specta]
pub async fn reveal_tool_folder(
    state: tauri::State<'_, AppState>,
    client: String,
) -> CmdResult<()> {
    blocking(&state, "reveal_tool_folder", move |core| {
        let folder = folder_of(core, &client)?;
        open_folder(&folder).map_err(IpcError::from)
    })
    .await
}

/// Opens `client`'s homepage in the browser. The URL comes from a fixed
/// table, never from the caller.
#[tauri::command]
#[specta::specta]
pub async fn open_tool_homepage(
    state: tauri::State<'_, AppState>,
    client: String,
) -> CmdResult<()> {
    blocking(&state, "open_tool_homepage", move |_core| {
        let url = homepage_of(&client)?;
        os_open(OsStr::new(url)).map_err(IpcError::from)
    })
    .await
}

/// Troubleshooting entries the app links to, by topic. A fixed table:
/// `open_help` opens only these URLs.
const HELP_PAGES: &[(&str, &str)] = &[
    (
        "git_missing",
        "https://github.com/DailenG/surjection/blob/main/docs/troubleshooting.md#git-isnt-installed-so-git-catalogs-cant-be-searched",
    ),
    // SkillSpector (#30): the project at the tested tag, and uv's
    // installation page (Prepare needs uv), linked from Settings > Security.
    (
        "skillspector",
        "https://github.com/NVIDIA/SkillSpector/tree/v2.13.7",
    ),
    (
        "uv_install",
        "https://docs.astral.sh/uv/getting-started/installation/",
    ),
    // The How-to for a 1Password service account, linked from Settings >
    // Secrets (personal accounts need their items outside Personal/Private).
    (
        "op_service_account",
        "https://surject.dev/docs/how-to/op-service-account",
    ),
    // Why a client is blocked for a server's secret and what to do, linked
    // from the MCP card next to the blocked clients.
    (
        "secret_delivery",
        "https://surject.dev/docs/troubleshooting#a-client-is-blocked-cant-get-this-servers-secret-without-surjection-writing-the-value-into-its-config",
    ),
];

/// The URL `open_help` opens for `topic`; an error for any other topic, so
/// no other URL can be opened.
pub fn help_page(topic: &str) -> Result<&'static str, CoreError> {
    HELP_PAGES
        .iter()
        .find(|(id, _)| *id == topic)
        .map(|(_, url)| *url)
        .ok_or_else(|| {
            CoreError::new(
                ErrorCode::InvalidValue,
                format!("no help page for {topic:?}"),
            )
        })
}

/// Opens a troubleshooting entry in the browser (Install > Browse links
/// the missing-Git entry, #29). The URL comes from a fixed table.
#[tauri::command]
#[specta::specta]
pub async fn open_help(state: tauri::State<'_, AppState>, topic: String) -> CmdResult<()> {
    blocking(&state, "open_help", move |_core| {
        let url = help_page(&topic)?;
        os_open(OsStr::new(url)).map_err(IpcError::from)
    })
    .await
}
