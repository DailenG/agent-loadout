//! Settings > Stop managing (M57, `surject eject`): hand every client file
//! and skill folder Surjection manages back to the clients. The preview is a
//! dry run; the run writes, and can be undone ([`rollback`]) or ended by
//! starting to manage again ([`resume`]). Paths cross IPC under their
//! placeholder roots only; no secret value exists in these views (variable
//! names, aliases and references only).

use serde::{Deserialize, Serialize};
use specta::Type;
use surjection_core::CoreError;
use surjection_core::adapters::{ADAPTERS, adapter};
use surjection_core::apply::placeholder_path;
use surjection_core::eject::{
    self, EjectOptions, EjectReport, EntryAction, SkillAction, StillReason, TargetOutcome,
};

use super::skills::sx;
use super::{AppState, CmdResult, Core, ReadOnly, blocking, scrubbed};

/// What to hand back.
#[derive(Debug, Clone, Default, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectArgs {
    /// Only these clients; every client when `None`.
    pub clients: Option<Vec<String>>,
    /// Keep the Surjection agent skill in client folders (as a copy).
    pub keep_agent_skill: bool,
}

/// An entry that depends on Surjection but cannot be rewritten: left as is.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectLeftEntry {
    pub name: String,
    pub problem: String,
}

/// One client's owned entries, by what happens to them (entry names).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectClientView {
    pub id: String,
    pub name: String,
    /// No Surjection reference: kept byte for byte.
    pub kept: Vec<String>,
    /// Rewritten into the client's own form.
    pub rewritten: Vec<String>,
    /// Rewritten entries that read environment variables.
    pub needs_env: Vec<String>,
    /// Rewritten entries with values to paste by hand.
    pub needs_manual: Vec<String>,
    /// Left as is: they cannot be rewritten safely.
    pub left: Vec<EjectLeftEntry>,
    /// No longer in their file.
    pub gone: Vec<String>,
    /// Entries holding a path into Surjection's data folder: they break when
    /// it is deleted.
    pub uses_data_folder: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EjectFileOutcome {
    Planned,
    Unchanged,
    Written,
    Blocked,
    Failed,
}

impl From<TargetOutcome> for EjectFileOutcome {
    fn from(outcome: TargetOutcome) -> Self {
        match outcome {
            TargetOutcome::Planned => Self::Planned,
            TargetOutcome::Unchanged => Self::Unchanged,
            TargetOutcome::Written => Self::Written,
            TargetOutcome::Blocked => Self::Blocked,
            TargetOutcome::Failed => Self::Failed,
        }
    }
}

/// One client file with owned entries.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectFileView {
    pub file: String,
    pub clients: Vec<String>,
    /// The project id of its project entries; `None` for user files.
    pub project: Option<String>,
    pub outcome: EjectFileOutcome,
    pub read_only: Option<ReadOnly>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EjectSkillAction {
    /// A link into the store becomes a real folder.
    Copy,
    /// An owned copy stays.
    Keep,
    /// The Surjection agent skill: removed.
    Remove,
    /// Edited since: left as it is.
    Changed,
    Gone,
}

impl From<SkillAction> for EjectSkillAction {
    fn from(action: SkillAction) -> Self {
        match action {
            SkillAction::Copy => Self::Copy,
            SkillAction::Keep => Self::Keep,
            SkillAction::Remove => Self::Remove,
            SkillAction::Changed => Self::Changed,
            SkillAction::Gone => Self::Gone,
        }
    }
}

/// One owned skill entry.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectSkillView {
    pub client: String,
    pub client_name: String,
    pub skill_id: String,
    pub path: String,
    pub action: EjectSkillAction,
    pub done: bool,
    pub read_only: Option<ReadOnly>,
    pub error: Option<String>,
}

/// A variable to set where the clients start, and the entries reading it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectEnvView {
    pub name: String,
    /// The catalog alias it stands for.
    pub secret: Option<String>,
    /// `Client name: entry` labels (the CLI's JSON keeps client ids).
    pub entries: Vec<String>,
}

/// A value to paste by hand: where, never the value.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectManualView {
    pub client: String,
    pub client_name: String,
    pub entry: String,
    pub file: String,
    /// `env` or `headers`.
    pub field: String,
    pub key: String,
    /// The alias, or the reference when no alias names it.
    pub secret: String,
    /// The variable name was taken by this other secret, so the value is
    /// pasted here instead.
    pub conflicts_with: Option<String>,
}

/// One variable name standing for different secrets.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectConflictView {
    pub name: String,
    pub secrets: Vec<String>,
    /// `Client name: entry` labels (the CLI's JSON keeps client ids).
    pub entries: Vec<String>,
}

/// A Windows user variable Surjection set (#58): left in place by the eject.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectUserVariableView {
    pub name: String,
    pub alias: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EjectStillReason {
    /// Cannot be rewritten: still starts `surject`.
    Manual,
    /// Holds a path into the data folder.
    UsesDataFolder,
    /// A read-only file still holding Surjection entries.
    Blocked,
    /// A file or skill that failed to be handed back.
    Failed,
    /// A skill folder still linked into the store.
    SkillLink,
}

impl From<StillReason> for EjectStillReason {
    fn from(reason: StillReason) -> Self {
        match reason {
            StillReason::Manual => Self::Manual,
            StillReason::UsesDataFolder => Self::UsesDataFolder,
            StillReason::Blocked => Self::Blocked,
            StillReason::Failed => Self::Failed,
            StillReason::SkillLink => Self::SkillLink,
        }
    }
}

/// Something that still needs Surjection (or its data folder) after the eject.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectStillNeededView {
    pub client: String,
    pub client_name: String,
    /// The entry; `None` for a whole file or skill folder.
    pub entry: Option<String>,
    pub file: String,
    pub reason: EjectStillReason,
    pub detail: Option<String>,
}

/// The plan of an eject (preview) or its result (run).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectPlanView {
    /// The run id; `None` for a preview.
    pub eject_id: Option<String>,
    pub executed: bool,
    /// A file or skill entry failed (read-only ones are blocked, not failed).
    pub failed: bool,
    /// Covers everything: the machine is not managed afterward.
    pub all: bool,
    /// In adapter display order.
    pub clients: Vec<EjectClientView>,
    pub files: Vec<EjectFileView>,
    pub skills: Vec<EjectSkillView>,
    pub env: Vec<EjectEnvView>,
    pub manual: Vec<EjectManualView>,
    /// Variable names standing for different secrets.
    pub conflicts: Vec<EjectConflictView>,
    /// What still needs Surjection afterward; empty when deleting the data
    /// folder breaks nothing.
    pub still_need_surjection: Vec<EjectStillNeededView>,
    /// Windows user variables Surjection set (#58); the eject leaves them.
    pub user_variables: Vec<EjectUserVariableView>,
    /// Surjection's data folder, under its placeholder root.
    pub data_folder: String,
}

/// Surjection is not managing (part of) this machine.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectStatusView {
    /// The time of the oldest active run (RFC 3339).
    pub since: String,
    /// The whole machine was handed back.
    pub all: bool,
    /// The clients handed back (ids); `None` when every client was.
    pub clients: Option<Vec<String>>,
    /// Their display names, in the same order.
    pub client_names: Option<Vec<String>>,
    /// Owned entries and skill links still held by handed-back clients
    /// (blocked or failed): "Finish handing back".
    pub left_over: u32,
}

/// What an undo did.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectRollbackView {
    pub eject_id: String,
    pub restored: u32,
    /// Files changed since the eject: left as they are.
    pub changed_since: Vec<String>,
    /// Files that could not be restored; the eject stays active.
    pub errors: Vec<EjectFileError>,
}

/// A file an undo could not restore.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EjectFileError {
    pub file: String,
    pub message: String,
}

fn client_name(id: &str) -> String {
    adapter(id).map_or(id, |spec| spec.display_name).to_owned()
}

/// Core's `client: entry` label with the client's display name (client
/// ids are adapter ids, which hold no `:`).
fn entry_label(label: &str) -> String {
    match label.split_once(": ") {
        Some((client, entry)) => format!("{}: {entry}", client_name(client)),
        None => label.to_owned(),
    }
}

fn order(id: &str) -> usize {
    ADAPTERS
        .iter()
        .position(|spec| spec.id == id)
        .unwrap_or(usize::MAX)
}

/// The index of client `id`'s view, added when missing.
fn slot(clients: &mut Vec<EjectClientView>, id: &str) -> usize {
    if let Some(index) = clients.iter().position(|view| view.id == id) {
        return index;
    }
    clients.push(EjectClientView {
        id: id.to_owned(),
        name: client_name(id),
        kept: Vec::new(),
        rewritten: Vec::new(),
        needs_env: Vec::new(),
        needs_manual: Vec::new(),
        left: Vec::new(),
        gone: Vec::new(),
        uses_data_folder: Vec::new(),
    });
    clients.len() - 1
}

fn view_of(core: &Core, report: &EjectReport) -> EjectPlanView {
    let env = &core.env;
    let mut clients: Vec<EjectClientView> = Vec::new();
    let mut files = Vec::new();
    for target in &report.targets {
        let project = target.project.as_deref();
        for entry in &target.entries {
            let index = slot(&mut clients, &entry.client);
            let view = &mut clients[index];
            let name = entry.name.clone();
            if !entry.needs_env.is_empty() {
                view.needs_env.push(name.clone());
            }
            if !entry.needs_manual_secret.is_empty() {
                view.needs_manual.push(name.clone());
            }
            if entry.uses_data_folder {
                view.uses_data_folder.push(name.clone());
            }
            match entry.action {
                EntryAction::Keep => view.kept.push(name),
                EntryAction::Rewrite => view.rewritten.push(name),
                EntryAction::Manual => view.left.push(EjectLeftEntry {
                    name,
                    problem: entry
                        .problem
                        .as_ref()
                        .map(|err| scrubbed(env, err, project).message)
                        .unwrap_or_default(),
                }),
                EntryAction::Gone => view.gone.push(name),
            }
        }
        files.push(EjectFileView {
            file: placeholder_path(env, &target.file, project),
            clients: target.clients.clone(),
            project: target
                .entries
                .iter()
                .find_map(|entry| entry.project_id.clone()),
            outcome: target.outcome.into(),
            read_only: ReadOnly::of(target.read_only),
            error: target
                .error
                .as_ref()
                .map(|err| scrubbed(env, err, project).message),
        });
    }
    let skills: Vec<EjectSkillView> = report
        .skills
        .iter()
        .map(|skill| {
            slot(&mut clients, &skill.client);
            EjectSkillView {
                client: skill.client.clone(),
                client_name: client_name(&skill.client),
                skill_id: skill.skill_id.clone(),
                path: placeholder_path(env, &skill.path, None),
                action: skill.action.into(),
                done: skill.done,
                read_only: ReadOnly::of(skill.read_only),
                error: skill
                    .error
                    .as_ref()
                    .map(|err| scrubbed(env, err, None).message),
            }
        })
        .collect();
    clients.sort_by_key(|view| order(&view.id));
    EjectPlanView {
        eject_id: report.eject_id.clone(),
        executed: report.executed,
        failed: report.failed(),
        all: report.all,
        clients,
        files,
        skills,
        env: report
            .env()
            .into_iter()
            .map(|summary| EjectEnvView {
                name: summary.name,
                secret: summary.secret,
                entries: summary.entries.iter().map(|e| entry_label(e)).collect(),
            })
            .collect(),
        manual: report
            .manual()
            .into_iter()
            .map(|summary| EjectManualView {
                client_name: client_name(&summary.client),
                client: summary.client,
                entry: summary.entry,
                file: placeholder_path(env, &summary.file, summary.project.as_deref()),
                field: summary.secret.field.to_owned(),
                key: summary.secret.key,
                secret: summary.secret.secret,
                conflicts_with: summary.secret.conflicts_with,
            })
            .collect(),
        conflicts: report
            .conflicts()
            .into_iter()
            .map(|conflict| EjectConflictView {
                name: conflict.name,
                secrets: conflict.secrets,
                entries: conflict.entries.iter().map(|e| entry_label(e)).collect(),
            })
            .collect(),
        still_need_surjection: report
            .still_needs_surjection()
            .into_iter()
            .map(|still| EjectStillNeededView {
                client_name: client_name(&still.client),
                client: still.client,
                entry: still.entry,
                file: placeholder_path(env, &still.file, still.project.as_deref()),
                reason: still.reason.into(),
                detail: still
                    .detail
                    .map(|detail| super::scrub(env, &detail, still.project.as_deref())),
            })
            .collect(),
        data_folder: placeholder_path(env, &core.home.path, None),
        user_variables: report
            .user_variables
            .iter()
            .map(|variable| EjectUserVariableView {
                name: variable.name.clone(),
                alias: variable.alias.clone(),
            })
            .collect(),
    }
}

fn plan(core: &Core, args: EjectArgs, execute: bool) -> CmdResult<EjectPlanView> {
    let store = core.open_store()?;
    let options = EjectOptions {
        clients: args.clients,
        project: None,
        keep_agent_skill: args.keep_agent_skill,
        execute,
        ..EjectOptions::default()
    };
    let result = eject::eject(store.as_ref(), &core.apply_env(), &options);
    if execute {
        core.plan_cache.invalidate();
    }
    let report = result.map_err(|err| scrubbed(&core.env, &err, None))?;
    Ok(view_of(core, &report))
}

/// The dry run: what an eject would do. Writes nothing.
pub fn preview(core: &Core, args: EjectArgs) -> CmdResult<EjectPlanView> {
    plan(core, args, false)
}

/// Hands everything back.
pub fn run(core: &Core, args: EjectArgs) -> CmdResult<EjectPlanView> {
    plan(core, args, true)
}

/// Whether Surjection is not managing (part of) this machine.
pub fn status(core: &Core) -> CmdResult<Option<EjectStatusView>> {
    let fail = |err: CoreError| scrubbed(&core.env, &err, None);
    let fs = core.fs.as_ref();
    let Some(ejected) = eject::status(fs, &core.home).map_err(fail)? else {
        return Ok(None);
    };
    let left_over = eject::left_over(fs, &core.home).map_err(fail)?;
    let clients = if ejected.runs.iter().any(|run| run.clients.is_none()) {
        None
    } else {
        let mut ids: Vec<String> = ejected
            .runs
            .iter()
            .flat_map(|run| run.clients.iter().flatten().cloned())
            .collect();
        ids.sort_by_key(|id| order(id));
        ids.dedup();
        Some(ids)
    };
    Ok(Some(EjectStatusView {
        since: ejected
            .runs
            .iter()
            .map(|run| run.time.clone())
            .min()
            .unwrap_or_default(),
        all: ejected.all(),
        client_names: clients
            .as_ref()
            .map(|ids| ids.iter().map(|id| client_name(id)).collect()),
        clients,
        left_over: u32::try_from(left_over).unwrap_or(u32::MAX),
    }))
}

/// Starts managing again; how many runs were active.
pub fn resume(core: &Core) -> CmdResult<u32> {
    let result = eject::resume(core.fs.as_ref(), &core.home);
    core.plan_cache.invalidate();
    let resumed = result.map_err(|err| scrubbed(&core.env, &err, None))?;
    Ok(u32::try_from(resumed.len()).unwrap_or(u32::MAX))
}

/// Undoes the newest eject run.
pub fn rollback(core: &Core) -> CmdResult<EjectRollbackView> {
    let env = &core.env;
    let store = core.open_store()?;
    let result = eject::rollback(store.as_ref(), &sx(core), None);
    core.plan_cache.invalidate();
    let done = result.map_err(|err| scrubbed(env, &err, None))?;
    Ok(EjectRollbackView {
        eject_id: done.eject_id,
        restored: u32::try_from(done.restored.len()).unwrap_or(u32::MAX),
        changed_since: done
            .changed_since
            .iter()
            .map(|file| placeholder_path(env, file, None))
            .collect(),
        errors: done
            .errors
            .iter()
            .map(|(file, err)| EjectFileError {
                file: placeholder_path(env, file, None),
                message: scrubbed(env, err, None).message,
            })
            .collect(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn eject_preview(
    state: tauri::State<'_, AppState>,
    args: EjectArgs,
) -> CmdResult<EjectPlanView> {
    blocking(&state, "eject_preview", move |core| preview(core, args)).await
}

#[tauri::command]
#[specta::specta]
pub async fn eject_run(
    state: tauri::State<'_, AppState>,
    args: EjectArgs,
) -> CmdResult<EjectPlanView> {
    blocking(&state, "eject_run", move |core| run(core, args)).await
}

#[tauri::command]
#[specta::specta]
pub async fn eject_status(state: tauri::State<'_, AppState>) -> CmdResult<Option<EjectStatusView>> {
    blocking(&state, "eject_status", status).await
}

#[tauri::command]
#[specta::specta]
pub async fn eject_resume(state: tauri::State<'_, AppState>) -> CmdResult<u32> {
    blocking(&state, "eject_resume", resume).await
}

#[tauri::command]
#[specta::specta]
pub async fn eject_rollback(state: tauri::State<'_, AppState>) -> CmdResult<EjectRollbackView> {
    blocking(&state, "eject_rollback", rollback).await
}
