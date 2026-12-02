//! `loadout rollback <APPLY-ID|EJECT-ID|last>` (SPEC 8.7, 14): restore the
//! desired state from before an apply run in a new commit and apply it.
//! Rolling back an older run over later changes to the same files needs
//! `--yes` (exit code 4 without it). An eject id, or `last` when the newest
//! run is an eject (M57), rolls back that eject instead: the client files
//! it rewrote and the ownership it dropped come back.

use agent_loadout_core::CoreError;
use agent_loadout_core::apply::placeholder_path;
use agent_loadout_core::apply::rollback::{self, ApplySelector};
use agent_loadout_core::eject::{self, EjectFile};
use agent_loadout_core::store::Machine;
use clap::Args;
use serde_json::json;

use super::{Context, JSON_SCHEMA, apply_exit_code, print_json, print_report, report_json};

#[derive(Debug, Args)]
pub struct RollbackArgs {
    /// Apply id (from `loadout history`), an eject id, or `last` for this
    /// machine's latest apply or eject run.
    #[arg(value_name = "APPLY-ID|last")]
    apply: String,
}

pub fn run(ctx: &Context, args: &RollbackArgs) -> Result<u8, CoreError> {
    if let Some(id) = eject_run(ctx, &args.apply)? {
        return rollback_eject(ctx, &id);
    }
    let store = ctx.open_store()?.ok_or_else(|| {
        CoreError::new(
            agent_loadout_core::ErrorCode::NotFound,
            "there is no store yet, so no apply run to roll back",
        )
    })?;
    if let Some(root) = &ctx.home.sync_root {
        eprintln!(
            "warning[sync_root_detected]: {}",
            super::sync_root_warning(root)
        );
    }
    let report = rollback::rollback(
        &store,
        &ctx.apply_env(),
        &ApplySelector::parse(&args.apply),
        ctx.yes,
    )?;
    let unavailable: Vec<String> = report
        .unavailable_originals
        .iter()
        .map(|file| placeholder_path(&ctx.env, file, None))
        .collect();
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "rolled_back": report.plan.apply_id,
            "restored_from": report.plan.restore_from.as_str(),
            "files": report.plan.files,
            "tag": report.tag,
            "apply": report_json(&report.apply, report.commit.as_ref()),
            "unavailable_originals": unavailable,
        }));
    } else {
        println!(
            "Rolled back apply {} (restored {} from {}; tag {}).",
            report.plan.apply_id,
            if report.plan.files.is_empty() {
                "nothing".to_owned()
            } else {
                report.plan.files.join(", ")
            },
            report.plan.restore_from.short(),
            report.tag
        );
        print_report(&report.apply, report.commit.as_ref());
        for file in &unavailable {
            println!(
                "note: the content {file} had before apply {} is no longer kept: its backup \
                 held old secret values and was removed, so it cannot be restored.",
                report.plan.apply_id
            );
        }
    }
    Ok(apply_exit_code(&report.apply))
}

/// The eject run `selector` names: an eject id, or for `last` the newest
/// eject run when no apply run came after it.
fn eject_run(ctx: &Context, selector: &str) -> Result<Option<String>, CoreError> {
    let fs = ctx.fs();
    let state = ctx.home.state_dir();
    if selector != "last" {
        let record = EjectFile::load(fs, &state)?;
        return Ok(record
            .runs
            .iter()
            .find(|run| !run.rolled_back && run.id.eq_ignore_ascii_case(selector))
            .map(|run| run.id.clone()));
    }
    let Some(run) = eject::last_run(fs, &ctx.home)? else {
        return Ok(None);
    };
    // Apply and eject ids are both ULIDs: they sort by time.
    if let (Some(store), Some(machine)) = (ctx.open_store()?, Machine::load(fs, &state)?) {
        let newest_apply = rollback::apply_commits(&store, &machine.id)?
            .first()
            .and_then(|entry| entry.trailers.apply.as_ref())
            .map(|apply| apply.id.clone());
        if newest_apply.is_some_and(|apply| apply > run.id) {
            return Ok(None);
        }
    }
    Ok(Some(run.id))
}

fn rollback_eject(ctx: &Context, id: &str) -> Result<u8, CoreError> {
    let store = ctx.open_store()?;
    let sx = super::skills::skills_env(ctx);
    let report = eject::rollback(store.as_ref(), &sx, Some(id))?;
    let paths = |files: &[std::path::PathBuf]| -> Vec<String> {
        files
            .iter()
            .map(|file| placeholder_path(&ctx.env, file, None))
            .collect()
    };
    let skills = report
        .skills
        .as_ref()
        .map_or(0, |sync| sync.notable().count());
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "rolled_back_eject": report.eject_id,
            "restored": paths(&report.restored),
            "changed_since": paths(&report.changed_since),
            "errors": report.errors.iter().map(|(file, err)| json!({
                "file": placeholder_path(&ctx.env, file, None),
                "error": super::error_json(err),
            })).collect::<Vec<_>>(),
            "skills_changed": skills,
        }));
    } else {
        if report.errors.is_empty() {
            println!(
                "Rolled back eject {}: {} file(s) restored, {skills} skill entr{} relinked; \
                 Loadout manages these again.",
                report.eject_id,
                report.restored.len(),
                if skills == 1 { "y" } else { "ies" }
            );
        } else {
            println!(
                "Rolled back eject {} in part: {} file(s) restored, {} not; it stays active, run \
                 the rollback again once they are fixed.",
                report.eject_id,
                report.restored.len(),
                report.errors.len()
            );
        }
        for (file, err) in &report.errors {
            println!(
                "error[{}]: {}: {}",
                err.code(),
                file.display(),
                err.message()
            );
        }
        for file in &report.changed_since {
            println!(
                "note: {} changed since the eject and was left as it is; `{} restore --files {} \
                 --file <PATH>` still has its earlier content.",
                file.display(),
                agent_loadout_core::brand::BIN_NAME,
                report.eject_id
            );
        }
    }
    Ok(if report.errors.is_empty() { 0 } else { 1 })
}
