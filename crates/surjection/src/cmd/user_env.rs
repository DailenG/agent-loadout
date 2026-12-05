//! `surject secrets user-env set|remove|ls` (#58, SPEC 11.6): an alias as a
//! Windows user environment variable, on request only.
//!
//! The value comes from piped stdin (a terminal is refused, so it is never
//! typed on screen or put in arguments) or from the alias's keyring entry
//! (`--from-keyring`); it never appears in output. Windows only: elsewhere
//! every subcommand is `not_supported_on_os`, pointing to the commands in
//! docs/how-to/secrets.md.

use clap::{Args, Subcommand};
use serde_json::json;
use surjection_core::CoreError;
use surjection_core::brand;
use surjection_core::secrets::user_env::{self, LIMITS, RemoveRequest, SetRequest, ValueSource};

use super::secrets::read_value;
use super::{
    Context, JSON_SCHEMA, apply_exit_code, error_json, print_json, print_report, report_json,
};

/// The exposure note every `set` prints.
const EXPOSURE: &str =
    "Any program you start can read a user variable; for local servers the keyring is safer.";

#[derive(Debug, Subcommand)]
pub enum UserEnvCommand {
    /// Write the alias's value to your user environment (HKCU\Environment,
    /// REG_SZ) and point the alias at env:NAME on this machine. The value is
    /// read from piped stdin, or from the alias's keyring entry with
    /// --from-keyring.
    Set(SetArgs),
    /// Delete the alias's user variable, if it still holds the value
    /// Surjection wrote (or with --force).
    Remove(RemoveArgs),
    /// List the user variables Surjection set, and whether each is still
    /// there unchanged.
    Ls,
}

#[derive(Debug, Args)]
pub struct SetArgs {
    /// Secret alias.
    alias: String,
    /// Variable name [default: the alias].
    #[arg(long, value_name = "NAME")]
    name: Option<String>,
    /// Take the value from the alias's keyring entry instead of stdin.
    #[arg(long)]
    from_keyring: bool,
    /// Replace a variable of that name Surjection did not set.
    #[arg(long)]
    overwrite: bool,
}

#[derive(Debug, Args)]
pub struct RemoveArgs {
    /// Secret alias.
    alias: String,
    /// Write the value to the keyring (keyring://surjection/<ALIAS>) and
    /// point the alias there before deleting the variable.
    #[arg(long)]
    to_keyring: bool,
    /// Delete the variable even if its value changed since Surjection set it.
    #[arg(long)]
    force: bool,
}

pub fn run(ctx: &Context, command: &UserEnvCommand) -> Result<u8, CoreError> {
    if !cfg!(windows) {
        return Err(user_env::not_supported());
    }
    match command {
        UserEnvCommand::Set(args) => set(ctx, args),
        UserEnvCommand::Remove(args) => remove(ctx, args),
        UserEnvCommand::Ls => list(ctx).map(|()| 0),
    }
}

fn set(ctx: &Context, args: &SetArgs) -> Result<u8, CoreError> {
    surjection_core::model::ids::check(
        surjection_core::model::ids::IdKind::SecretAlias,
        &args.alias,
    )?;
    if let Some(name) = &args.name {
        user_env::check_name(name)?;
    }
    let source = if args.from_keyring {
        ValueSource::Keyring
    } else {
        ValueSource::Given(read_value()?)
    };
    let store = ctx.open_store_for_change()?;
    let outcome = user_env::set(
        &store,
        &ctx.apply_env(),
        &SetRequest {
            alias: args.alias.clone(),
            name: args.name.clone(),
            source,
            overwrite: args.overwrite,
        },
    )?;
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "alias": outcome.alias,
            "name": outcome.name,
            "ref": format!("env:{}", outcome.name),
            "replaced": outcome.replaced,
            "broadcast_error": outcome.broadcast_error.as_ref().map(error_json),
            "commit": outcome.commit.as_ref().map(ToString::to_string),
            "apply": outcome.report.as_ref().map(|r| report_json(r, outcome.commit.as_ref())),
        }));
    } else {
        let replaced = if outcome.replaced {
            " (replacing the value that was there)"
        } else {
            ""
        };
        println!(
            "Set the user variable {} for {}{replaced}; {} now reads env:{} on this machine \
             (commit {}).",
            outcome.name,
            outcome.alias,
            outcome.alias,
            outcome.name,
            outcome.commit.as_ref().map_or("none", |c| c.short())
        );
        println!("{LIMITS}");
        println!("{EXPOSURE}");
        if let Some(err) = &outcome.broadcast_error {
            eprintln!("warning[{}]: {}", err.code(), err.message());
        }
        if let Some(report) = &outcome.report {
            print_report(report, outcome.commit.as_ref());
        }
    }
    Ok(outcome.report.as_ref().map_or(0, apply_exit_code))
}

fn remove(ctx: &Context, args: &RemoveArgs) -> Result<u8, CoreError> {
    let store = ctx.open_store_for_change()?;
    let outcome = user_env::remove(
        &store,
        &ctx.apply_env(),
        &RemoveRequest {
            alias: args.alias.clone(),
            to_keyring: args.to_keyring,
            force: args.force,
        },
    )?;
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "alias": outcome.alias,
            "name": outcome.name,
            "deleted": outcome.deleted,
            "moved_to_keyring": outcome.moved_to_keyring,
            "servers": outcome.servers,
            "broadcast_error": outcome.broadcast_error.as_ref().map(error_json),
            "commit": outcome.commit.as_ref().map(ToString::to_string),
            "apply": outcome.report.as_ref().map(|r| report_json(r, outcome.commit.as_ref())),
        }));
    } else {
        let alias = &outcome.alias;
        let name = &outcome.name;
        if outcome.moved_to_keyring {
            println!(
                "Stored the value of {alias} in the {} and pointed {alias} there on this machine.",
                ctx.keyring().name()
            );
        }
        if outcome.deleted {
            println!("Deleted the user variable {name} of {alias}.");
            println!(
                "Running programs keep it until restarted; sign out to be sure it is gone \
                 everywhere."
            );
        } else {
            println!("The user variable {name} of {alias} was already gone.");
        }
        if !outcome.moved_to_keyring && !outcome.servers.is_empty() {
            eprintln!(
                "warning: {} server(s) use {alias} ({}); they fail to start until {name} is set \
                 again (or move {alias} with `{} secrets set {alias} ...`).",
                outcome.servers.len(),
                outcome.servers.join(", "),
                brand::BIN_NAME
            );
        }
        if let Some(err) = &outcome.broadcast_error {
            eprintln!("warning[{}]: {}", err.code(), err.message());
        }
        if let Some(report) = &outcome.report {
            print_report(report, outcome.commit.as_ref());
        }
    }
    Ok(outcome.report.as_ref().map_or(0, apply_exit_code))
}

fn list(ctx: &Context) -> Result<(), CoreError> {
    let variables = user_env::list(&ctx.apply_env())?;
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "variables": variables
                .iter()
                .map(|status| json!({
                    "name": status.name,
                    "alias": status.alias,
                    "set_at": status.set_at,
                    "state": status.state.as_str(),
                    "detail": status.detail,
                }))
                .collect::<Vec<_>>(),
        }));
        return Ok(());
    }
    if variables.is_empty() {
        println!("No user variables set by {}.", brand::PRODUCT_NAME);
        return Ok(());
    }
    for status in &variables {
        let detail = status
            .detail
            .as_deref()
            .map(|detail| format!("  {detail}"))
            .unwrap_or_default();
        println!(
            "{:<24} {:<24} {:<10} set {}{detail}",
            status.name,
            status.alias,
            status.state.as_str(),
            status.set_at
        );
    }
    Ok(())
}
