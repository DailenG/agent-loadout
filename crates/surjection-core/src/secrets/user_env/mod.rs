//! Windows user environment variables for secret aliases (#58, SPEC
//! 11.6): opt-in, one variable per alias, set and removed on request only.
//!
//! - [`UserEnvBackend`] is the seam: `HKCU\Environment` as `REG_SZ` through
//!   the registry API plus the `WM_SETTINGCHANGE` broadcast on Windows
//!   ([`os_backend`]); every call is `not_supported_on_os` elsewhere. Tests
//!   use the in-memory backend of the testkit and never touch the registry.
//! - [`set`] writes the variable, broadcasts, points the alias at
//!   `env:NAME` in this machine's overlay and keeps a [`Record`] in
//!   `state/user-env.json`: name, alias, a keyed hash of the value (the
//!   ledger key, `state/ledger.key`) and the time. Never the value.
//! - [`remove`] deletes the variable only while its value still hashes to
//!   the record (or when forced), optionally moving the value back to the
//!   keyring first.
//! - [`list`] reports each recorded variable as unchanged, changed or gone.
//!
//! Nothing here runs on apply, pull or restore, and nothing of it is
//! shared through the store: the record is machine-local state.

#[cfg(windows)]
mod windows;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::apply::ledger::LedgerKey;
use crate::apply::{ApplyEnv, ApplyReport, Touched, instant_apply, write_atomic};
use crate::brand;
use crate::error::{CoreError, ErrorCode};
use crate::fs::Fs;
use crate::model::ids::{self, IdKind};
use crate::secrets::SecretValue;
use crate::secrets::catalog::{self, AliasUpdate, Catalog, SetScope};
use crate::secrets::grammar::SecretRef;
use crate::secrets::providers::Resolver;
use crate::secrets::providers::onepassword::OpCli;
use crate::store::{CommitId, Machine, Operation, Store, Transaction, utc_datetime};

/// The registry key under `HKEY_CURRENT_USER` that holds user variables.
pub const ENVIRONMENT_KEY: &str = "Environment";
/// How long the broadcast waits for each window (`SMTO_ABORTIFHUNG`).
pub const BROADCAST_TIMEOUT_MS: u32 = 5000;
/// The record file in `state/`.
pub const RECORD_FILE: &str = "user-env.json";
const RECORD_SCHEMA: u32 = 1;
/// The longest value Windows keeps in an environment block, in UTF-16
/// units (32,767 with the terminator).
const MAX_VALUE_UNITS: usize = 32_766;
/// Variables Windows and every program rely on: never written. A user
/// variable of one of these names would shadow (or, for `PATH`, be joined
/// to) the system's.
const RESERVED: &[&str] = &[
    "PATH",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "SYSTEMDRIVE",
    "PSMODULEPATH",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "COMMONPROGRAMFILES",
    "COMMONPROGRAMFILES(X86)",
    "COMMONPROGRAMW6432",
    "PROGRAMDATA",
    "ALLUSERSPROFILE",
    "PUBLIC",
    "HOMEDRIVE",
    "HOMEPATH",
    "HOMESHARE",
    "USERNAME",
    "USERDOMAIN",
    "USERDOMAIN_ROAMINGPROFILE",
    "COMPUTERNAME",
    "LOGONSERVER",
    "OS",
    "PROCESSOR_ARCHITECTURE",
    "NUMBER_OF_PROCESSORS",
    "DRIVERDATA",
    "ONEDRIVE",
];
/// The page that gives the commands for the OSes Surjection writes nothing
/// on.
pub const DOCS_PAGE: &str = "docs/how-to/secrets.md";
/// What the app and the CLI say after a variable is set.
pub const LIMITS: &str = "Set for programs started from now on. Running programs keep their \
                          environment until restarted; sign out to be sure. Crash dumps and \
                          backups taken while it is set keep the value.";
/// How the CLI says a variable Surjection did not set can be replaced.
pub const CLI_REPLACE_HINT: &str = "replace it with --overwrite, or choose another name";
/// How the app says it, where the caller is Import or paste.
pub const APP_REPLACE_HINT: &str = "choose another name, or replace it from Settings > Secrets";

/// The user environment of this machine.
pub trait UserEnvBackend: Send + Sync {
    /// Where the variables live ("HKCU\Environment").
    fn name(&self) -> &str;

    /// The variable's value, or `None` when it is not set.
    fn get(&self, name: &str) -> Result<Option<SecretValue>, CoreError>;

    /// Writes the variable as a plain string (`REG_SZ` on Windows, never
    /// `REG_EXPAND_SZ`), replacing any value it has.
    fn set(&self, name: &str, value: &SecretValue) -> Result<(), CoreError>;

    /// Deletes the variable; `false` when it was not set.
    fn remove(&self, name: &str) -> Result<bool, CoreError>;

    /// Tells running programs the environment changed (`WM_SETTINGCHANGE`
    /// with "Environment", `SMTO_ABORTIFHUNG`, [`BROADCAST_TIMEOUT_MS`]).
    fn broadcast(&self) -> Result<(), CoreError>;
}

/// `not_supported_on_os`, pointing to the commands in the docs.
pub fn not_supported() -> CoreError {
    CoreError::new(
        ErrorCode::NotSupportedOnOs,
        format!(
            "{} sets user environment variables on Windows only; on macOS and Linux, set the \
             variable yourself as {DOCS_PAGE} shows",
            brand::PRODUCT_NAME
        ),
    )
}

/// Every call is `not_supported_on_os`: macOS and Linux, and the default of
/// a [`crate::secrets::delivery::DeliveryEnv`] nobody gave a backend.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unsupported;

impl UserEnvBackend for Unsupported {
    fn name(&self) -> &str {
        "unsupported"
    }

    fn get(&self, _: &str) -> Result<Option<SecretValue>, CoreError> {
        Err(not_supported())
    }

    fn set(&self, _: &str, _: &SecretValue) -> Result<(), CoreError> {
        Err(not_supported())
    }

    fn remove(&self, _: &str) -> Result<bool, CoreError> {
        Err(not_supported())
    }

    fn broadcast(&self) -> Result<(), CoreError> {
        Err(not_supported())
    }
}

/// This OS's user environment: `HKCU\Environment` on Windows,
/// [`Unsupported`] elsewhere.
pub fn os_backend() -> Arc<dyn UserEnvBackend> {
    #[cfg(windows)]
    {
        Arc::new(windows::WindowsUserEnv)
    }
    #[cfg(not(windows))]
    {
        Arc::new(Unsupported)
    }
}

/// One variable Surjection set. Holds no value: `hash` is the keyed hash
/// of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub name: String,
    pub alias: String,
    /// `hmac-sha256:<hex>` with the ledger key.
    pub hash: String,
    /// UTC, RFC 3339.
    pub set_at: String,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// `state/user-env.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Records {
    pub schema: u32,
    #[serde(default)]
    pub variables: Vec<Record>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Records {
    fn default() -> Self {
        Self {
            schema: RECORD_SCHEMA,
            variables: Vec::new(),
            extra: serde_json::Map::new(),
        }
    }
}

impl Records {
    /// Reads the record in `state_dir`; an absent file is an empty one. A
    /// file that does not parse is an error: losing it would turn
    /// Surjection's variables into foreign ones.
    pub fn load(fs: &dyn Fs, state_dir: &Path) -> Result<Self, CoreError> {
        let path = state_dir.join(RECORD_FILE);
        if !fs.exists(&path) {
            return Ok(Self::default());
        }
        let text = fs.read_to_string(&path).map_err(|err| {
            CoreError::new(
                ErrorCode::IoError,
                format!("cannot read the user variable record: {err}"),
            )
            .with_path(&path)
        })?;
        let records: Self = serde_json::from_str(&text).map_err(|err| {
            CoreError::new(
                ErrorCode::ParseError,
                format!("the user variable record does not parse: {err}"),
            )
            .with_path(&path)
        })?;
        if records.schema != RECORD_SCHEMA {
            return Err(CoreError::new(
                ErrorCode::UnsupportedSchema,
                format!(
                    "user variable record schema {} is not supported; this build reads schema \
                     {RECORD_SCHEMA}",
                    records.schema
                ),
            )
            .with_path(&path));
        }
        Ok(records)
    }

    /// [`Records::load`] for views that only read (Settings > Secrets, Check
    /// all, eject): a record that cannot be read is logged and counts as
    /// empty, so the view still opens. Set and remove load strictly.
    pub fn load_or_warn(fs: &dyn Fs, state_dir: &Path) -> Self {
        Self::load(fs, state_dir).unwrap_or_else(|err| {
            crate::diagnostics::log::event(
                "user_env_record_unreadable",
                &[("code", &err.code()), ("message", &err.message())],
            );
            Self::default()
        })
    }

    fn save(&self, fs: &dyn Fs, state_dir: &Path) -> Result<(), CoreError> {
        let mut text = serde_json::to_string_pretty(self).map_err(|err| {
            CoreError::new(
                ErrorCode::InvalidValue,
                format!("cannot serialize the user variable record: {err}"),
            )
        })?;
        text.push('\n');
        write_atomic(fs, &state_dir.join(RECORD_FILE), text.as_bytes())
    }

    pub fn by_alias(&self, alias: &str) -> Option<&Record> {
        self.variables.iter().find(|record| record.alias == alias)
    }

    /// Variable names are case-insensitive on Windows.
    pub fn by_name(&self, name: &str) -> Option<&Record> {
        self.variables
            .iter()
            .find(|record| record.name.eq_ignore_ascii_case(name))
    }

    /// The recorded names, for [`Resolver::with_user_env`].
    pub fn names(&self) -> BTreeSet<String> {
        self.variables
            .iter()
            .map(|record| record.name.clone())
            .collect()
    }
}

/// The keyed hash a record keeps of `value`.
fn value_hash(key: &LedgerKey, name: &str, value: &SecretValue) -> String {
    key.hash_parts(&[
        b"surjection-user-env\0",
        name.to_ascii_uppercase().as_bytes(),
        b"\0",
        value.expose().as_bytes(),
    ])
}

/// A variable name Surjection may write: an environment variable name, not
/// one Windows relies on.
pub fn check_name(name: &str) -> Result<(), CoreError> {
    ids::check(IdKind::EnvVar, name)?;
    if RESERVED
        .iter()
        .any(|reserved| reserved.eq_ignore_ascii_case(name))
    {
        return Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!("{name} is a variable Windows relies on; choose another name"),
        ));
    }
    Ok(())
}

fn check_value(name: &str, value: &SecretValue) -> Result<(), CoreError> {
    let text = value.expose();
    if text.is_empty() {
        return Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!("the value for {name} is empty"),
        ));
    }
    if text.contains('\0') {
        return Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!("the value for {name} holds a NUL character"),
        ));
    }
    if text.encode_utf16().count() > MAX_VALUE_UNITS {
        return Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!("the value for {name} is longer than Windows allows (32,766 characters)"),
        ));
    }
    Ok(())
}

/// Writes `value` as the user variable `name` for `alias` and records it,
/// inside `tx`: should `tx` not commit, the variable and the record go back
/// to what they were; once it commits, one broadcast follows (a failed one
/// is a [`crate::store::Committed::warnings`] entry). A variable Surjection
/// did not set, one changed since, or a name set for programs some other
/// way (system-wide or inherited) is replaced only with `overwrite`
/// (`confirmation_required` otherwise, with `hint` saying how); a variable
/// of another alias never is. Returns whether a user variable that was not
/// Surjection's was replaced.
pub(crate) fn write_variable<'a>(
    tx: &mut Transaction<'a>,
    ax: &ApplyEnv<'_>,
    alias: &str,
    name: &str,
    value: &SecretValue,
    overwrite: bool,
    hint: &str,
) -> Result<bool, CoreError> {
    check_name(name)?;
    check_value(name, value)?;
    let backend = ax.delivery.user_env_shared();
    let (fs, state) = tx.outside();
    let mut records = Records::load(fs, &state)?;
    let bin = brand::BIN_NAME;
    if let Some(other) = records
        .by_alias(alias)
        .filter(|record| !record.name.eq_ignore_ascii_case(name))
    {
        return Err(CoreError::new(
            ErrorCode::AlreadyExists,
            format!(
                "{alias} is already set as the user variable {}; remove it first (`{bin} secrets \
                 user-env remove {alias}`)",
                other.name
            ),
        ));
    }
    if let Some(other) = records.by_name(name).filter(|record| record.alias != alias) {
        return Err(CoreError::new(
            ErrorCode::AlreadyExists,
            format!(
                "{name} is the user variable of {}; remove it first (`{bin} secrets user-env \
                 remove {}`)",
                other.alias, other.alias
            ),
        ));
    }
    let key = LedgerKey::load_or_create(fs, &state)?;
    let current = match backend.get(name) {
        Ok(current) => current,
        Err(err) if overwrite && err.code() != ErrorCode::NotSupportedOnOs => None,
        Err(err) => return Err(err),
    };
    let previous_record = records.by_name(name).cloned();
    let ours = |current: &SecretValue| {
        previous_record
            .as_ref()
            .is_some_and(|record| record.hash == value_hash(&key, name, current))
    };
    let replaced = current.as_ref().is_some_and(|current| !ours(current));
    let product = brand::PRODUCT_NAME;
    if replaced && !overwrite {
        return Err(CoreError::new(
            ErrorCode::ConfirmationRequired,
            format!(
                "{name} already exists in your user environment and {product} did not set it (or \
                 it changed since); {hint}"
            ),
        ));
    }
    // Set for programs some other way (a system variable, or inherited):
    // a user variable would change what they see.
    if current.is_none() && previous_record.is_none() && ax.env.var(name).is_some() && !overwrite {
        return Err(CoreError::new(
            ErrorCode::ConfirmationRequired,
            format!(
                "{name} is already set for your programs (as a system variable, or inherited), \
                 and a user variable would change what they see; {hint}"
            ),
        ));
    }
    backend.set(name, value)?;
    {
        let backend = backend.clone();
        let (name, alias, value) = (name.to_owned(), alias.to_owned(), value.clone());
        let (previous_value, previous_record) = (current, previous_record);
        let state = state.clone();
        tx.on_abort(move || {
            let undo = || -> Result<(), CoreError> {
                if backend.get(&name)?.as_ref() == Some(&value) {
                    match &previous_value {
                        Some(old) => backend.set(&name, old)?,
                        None => {
                            backend.remove(&name)?;
                        }
                    }
                }
                let mut records = Records::load(fs, &state)?;
                records
                    .variables
                    .retain(|known| !known.name.eq_ignore_ascii_case(&name));
                records.variables.extend(previous_record);
                records.save(fs, &state)?;
                // Best effort: the variable is back as it was either way.
                let _ = backend.broadcast();
                Ok(())
            };
            undo().map_err(|err| {
                CoreError::new(
                    err.code(),
                    format!(
                        "the user variable {name} was set but could not be undone ({}); remove it \
                         with `{bin} secrets user-env remove {alias}`, or under \"Edit environment \
                         variables for your account\"",
                        err.message()
                    ),
                )
            })
        });
    }
    let record = Record {
        name: name.to_owned(),
        alias: alias.to_owned(),
        hash: value_hash(&key, name, value),
        set_at: utc_datetime(ax.env.now()).to_string(),
        extra: serde_json::Map::new(),
    };
    records
        .variables
        .retain(|known| !known.name.eq_ignore_ascii_case(name));
    records.variables.push(record);
    records.save(fs, &state)?;
    tx.after_commit("user-env-broadcast", move || backend.broadcast());
    Ok(replaced)
}

/// Where [`set`] takes the value.
#[derive(Debug, Clone)]
pub enum ValueSource {
    /// Typed once, piped on stdin, or pasted.
    Given(SecretValue),
    /// The alias's keyring entry (the alias must point at the keyring).
    Keyring,
}

/// What [`set`] does.
#[derive(Debug, Clone)]
pub struct SetRequest {
    pub alias: String,
    /// The variable name; the alias when `None`.
    pub name: Option<String>,
    pub source: ValueSource,
    /// Replace a variable Surjection did not set.
    pub overwrite: bool,
}

/// What [`set`] did.
#[derive(Debug, Clone)]
pub struct SetOutcome {
    pub alias: String,
    pub name: String,
    /// A variable Surjection had not set was replaced (`overwrite`).
    pub replaced: bool,
    /// Why the broadcast failed: the variable is set, but programs started
    /// from Explorer may not see it until the next sign-in.
    pub broadcast_error: Option<CoreError>,
    pub commit: Option<CommitId>,
    pub report: Option<ApplyReport>,
}

/// What [`remove`] does.
#[derive(Debug, Clone)]
pub struct RemoveRequest {
    pub alias: String,
    /// Write the value to `keyring://surjection/<ALIAS>` first and point the
    /// alias there (this machine's overlay).
    pub to_keyring: bool,
    /// Delete the variable even when its value changed since it was set.
    pub force: bool,
}

/// What [`remove`] did.
#[derive(Debug, Clone)]
pub struct RemoveOutcome {
    pub alias: String,
    pub name: String,
    /// The variable was there and is deleted.
    pub deleted: bool,
    pub moved_to_keyring: bool,
    /// Servers using the alias: without the variable (and without
    /// `to_keyring`) they fail to start until it is set again.
    pub servers: Vec<String>,
    pub broadcast_error: Option<CoreError>,
    pub commit: Option<CommitId>,
    pub report: Option<ApplyReport>,
}

/// The state of one recorded variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarState {
    /// Set, with the value Surjection wrote.
    Unchanged,
    /// Set, with another value.
    Changed,
    /// No longer set.
    Gone,
    /// It could not be read; see [`VarStatus::detail`].
    Unreadable,
}

impl VarState {
    pub const fn as_str(self) -> &'static str {
        match self {
            VarState::Unchanged => "unchanged",
            VarState::Changed => "changed",
            VarState::Gone => "gone",
            VarState::Unreadable => "unreadable",
        }
    }
}

/// One recorded variable with its state.
#[derive(Debug, Clone)]
pub struct VarStatus {
    pub name: String,
    pub alias: String,
    pub set_at: String,
    pub state: VarState,
    pub detail: Option<String>,
}

fn machine_id(ax: &ApplyEnv<'_>) -> Result<Option<String>, CoreError> {
    Ok(Machine::load(ax.fs, &ax.home.state_dir())?.map(|machine| machine.id))
}

/// Points `alias` at `reference` in this machine's overlay: one commit,
/// applied at once in instant mode.
fn commit_reference(
    store: &Store<'_>,
    ax: &ApplyEnv<'_>,
    alias: &str,
    reference: SecretRef,
    summary: String,
) -> Result<(Option<CommitId>, Option<ApplyReport>), CoreError> {
    let update = AliasUpdate {
        reference,
        description: None,
        env_name: None,
    };
    let committed = store.transaction(Operation::new("secrets.set", summary), |tx| {
        stage_reference(tx, ax, alias, &update)
    })?;
    Ok((committed.commit, committed.value))
}

fn stage_reference(
    tx: &mut Transaction<'_>,
    ax: &ApplyEnv<'_>,
    alias: &str,
    update: &AliasUpdate,
) -> Result<Option<ApplyReport>, CoreError> {
    tx.add_entity(format!("machine/{}", tx.machine().id));
    catalog::stage_set(tx, alias, update, SetScope::Machine)?;
    instant_apply(tx, ax, &Touched::All)
}

/// Sets the alias as a user variable (see the module docs). Checked before
/// anything is written: the names, the value, and a variable that is not
/// Surjection's (refused unless `overwrite`).
pub fn set(
    store: &Store<'_>,
    ax: &ApplyEnv<'_>,
    request: &SetRequest,
) -> Result<SetOutcome, CoreError> {
    let alias = request.alias.as_str();
    ids::check(IdKind::SecretAlias, alias)?;
    let name = request
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(alias)
        .to_owned();
    check_name(&name)?;
    let memory = store.secret_memory().clone();
    let value = match &request.source {
        ValueSource::Given(value) => value.clone(),
        ValueSource::Keyring => {
            let catalog = Catalog::load(store, machine_id(ax)?.as_deref())?;
            let entry = catalog.get(alias).ok_or_else(|| {
                CoreError::new(
                    ErrorCode::NotFound,
                    format!("secret alias {alias:?} is not defined"),
                )
            })?;
            let reference = entry.parsed()?;
            catalog::keyring_parts(&reference)?;
            Resolver::new(
                ax.env,
                ax.delivery.keyring(),
                &OpCli::NotFound,
                memory.clone(),
            )
            .resolve(&reference)
            .map_err(|resolution| resolution.into_error(&format!("cannot read {alias}")))?
        }
    };
    // A store file holding the value is refused.
    memory.record(value.expose());
    let update = AliasUpdate {
        reference: SecretRef::Env { name: name.clone() },
        description: None,
        env_name: None,
    };
    // The variable is written inside the commit's transaction, so a commit
    // that fails takes it back out.
    let committed = store.transaction(
        Operation::new(
            "secrets.set",
            format!("secrets: set {alias} as user variable {name} on this machine"),
        ),
        |tx| {
            let replaced = write_variable(
                tx,
                ax,
                alias,
                &name,
                &value,
                request.overwrite,
                CLI_REPLACE_HINT,
            )?;
            Ok((replaced, stage_reference(tx, ax, alias, &update)?))
        },
    )?;
    let (replaced, report) = committed.value;
    let commit = committed.commit;
    let broadcast_error = committed.warnings.into_iter().next();
    Ok(SetOutcome {
        alias: alias.to_owned(),
        name,
        replaced,
        broadcast_error,
        commit,
        report,
    })
}

/// Removes the alias's user variable (see the module docs).
pub fn remove(
    store: &Store<'_>,
    ax: &ApplyEnv<'_>,
    request: &RemoveRequest,
) -> Result<RemoveOutcome, CoreError> {
    let alias = request.alias.as_str();
    let backend = ax.delivery.user_env();
    let state = ax.home.state_dir();
    let mut records = Records::load(ax.fs, &state)?;
    let record = records.by_alias(alias).cloned().ok_or_else(|| {
        CoreError::new(
            ErrorCode::NotFound,
            format!(
                "{alias} was not set as a user variable by {}",
                brand::PRODUCT_NAME
            ),
        )
    })?;
    let name = record.name.clone();
    let current = match backend.get(&name) {
        Ok(current) => current,
        Err(err) if request.force && err.code() != ErrorCode::NotSupportedOnOs => None,
        Err(err) => return Err(err),
    };
    let key = LedgerKey::load(ax.fs, &state)?;
    let unchanged = |value: &SecretValue| {
        key.as_ref()
            .is_some_and(|key| value_hash(key, &name, value) == record.hash)
    };
    if let Some(value) = &current
        && !unchanged(value)
        && !request.force
    {
        return Err(CoreError::new(
            ErrorCode::ConfirmationRequired,
            format!(
                "{name} changed since {} set it; delete it anyway with --force",
                brand::PRODUCT_NAME
            ),
        ));
    }
    let machine = machine_id(ax)?;
    let servers: Vec<String> = catalog::usage(store, machine.as_deref())?
        .remove(alias)
        .map(|ids| ids.into_iter().collect())
        .unwrap_or_default();
    let (mut commit, mut report) = (None, None);
    if request.to_keyring {
        let value = current.as_ref().ok_or_else(|| {
            CoreError::new(
                ErrorCode::MissingSecret,
                format!("{name} is no longer set, so there is no value to move to the keyring"),
            )
        })?;
        let resolver = Resolver::new(
            ax.env,
            ax.delivery.keyring(),
            &OpCli::NotFound,
            store.secret_memory().clone(),
        );
        resolver
            .set_keyring(brand::KEYRING_SERVICE, alias, value)
            .map_err(|resolution| resolution.into_error(&format!("cannot store {alias}")))?;
        (commit, report) = commit_reference(
            store,
            ax,
            alias,
            SecretRef::Keyring {
                service: brand::KEYRING_SERVICE.to_owned(),
                account: alias.to_owned(),
            },
            format!(
                "secrets: move {alias} from user variable {name} to the keyring on this machine"
            ),
        )?;
    }
    let deleted = if current.is_some() || request.force {
        backend.remove(&name)?
    } else {
        false
    };
    let broadcast_error = if deleted {
        backend.broadcast().err()
    } else {
        None
    };
    records.variables.retain(|known| known.alias != alias);
    records.save(ax.fs, &state)?;
    Ok(RemoveOutcome {
        alias: alias.to_owned(),
        name,
        deleted,
        moved_to_keyring: request.to_keyring,
        servers,
        broadcast_error,
        commit,
        report,
    })
}

/// The recorded variables with their state. Reads the backend once per
/// variable; values are compared by keyed hash and dropped.
pub fn list(ax: &ApplyEnv<'_>) -> Result<Vec<VarStatus>, CoreError> {
    let state = ax.home.state_dir();
    let records = Records::load(ax.fs, &state)?;
    if records.variables.is_empty() {
        return Ok(Vec::new());
    }
    let key = LedgerKey::load(ax.fs, &state)?;
    let backend = ax.delivery.user_env();
    Ok(records
        .variables
        .iter()
        .map(|record| {
            let (state, detail) = match backend.get(&record.name) {
                Ok(None) => (VarState::Gone, None),
                Ok(Some(value)) => {
                    let same = key
                        .as_ref()
                        .is_some_and(|key| value_hash(key, &record.name, &value) == record.hash);
                    let state = if same {
                        VarState::Unchanged
                    } else {
                        VarState::Changed
                    };
                    (state, None)
                }
                Err(err) => (VarState::Unreadable, Some(err.message().to_owned())),
            };
            VarStatus {
                name: record.name.clone(),
                alias: record.alias.clone(),
                set_at: record.set_at.clone(),
                state,
                detail,
            }
        })
        .collect())
}
