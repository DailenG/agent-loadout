//! Windows user variables for secret aliases (#58) against the in-memory
//! backend: set writes the value and broadcasts, never replaces a variable
//! Surjection did not set without asking, remove deletes only a value that
//! still matches, `to_keyring` moves the value back, the record never holds
//! the value, check reads the backend for recorded aliases, import can set
//! one, and eject lists them. Nothing here touches the real registry.

mod support;

use std::sync::Arc;

use support::{Fx, launcher};
use surjection_core::eject::{self, EjectOptions, UserVariable};
use surjection_core::secrets::SecretValue;
use surjection_core::secrets::catalog::{self, Catalog, RefSource};
use surjection_core::secrets::delivery::DeliveryEnv;
use surjection_core::secrets::extract::{ExtractionChoice, ExtractionTarget, stage_choices};
use surjection_core::secrets::providers::Resolver;
use surjection_core::secrets::providers::onepassword::OpCli;
use surjection_core::secrets::status::SecretStatus;
use surjection_core::secrets::user_env::{
    self, RECORD_FILE, Records, RemoveRequest, SetRequest, ValueSource, VarState,
};
use surjection_core::store::Operation;
use surjection_core::{CoreError, ErrorCode};
use surjection_testkit::{MemUserEnv, UserEnvEvent};

const VALUE: &str = "fake-user-env-value-0123456789";
const OTHER: &str = "someone-elses-value";

const SECRETS: &str = r#"schema = 1

[secrets.GITHUB_PAT]
ref = "keyring://surjection/GITHUB_PAT"
"#;

const SERVER: &str = "schema = 1\nid = \"github\"\ntransport = \"stdio\"\ncommand = \"npx\"\n\
                      [env]\nGITHUB_TOKEN = \"${secret:GITHUB_PAT}\"\n";

struct UserEnvFx {
    fx: Fx,
    vars: Arc<MemUserEnv>,
}

fn fixture() -> UserEnvFx {
    let mut fx = Fx::new();
    let vars = Arc::new(MemUserEnv::new());
    fx.delivery =
        DeliveryEnv::new(Some(launcher(&fx.th)), fx.keyring.clone()).with_user_env(vars.clone());
    fx.edit("secrets and a server", |tx| {
        tx.write("secrets.toml", SECRETS)?;
        tx.write("servers/github.toml", SERVER)
    });
    UserEnvFx { fx, vars }
}

fn given(alias: &str, name: Option<&str>, value: &str, overwrite: bool) -> SetRequest {
    SetRequest {
        alias: alias.to_owned(),
        name: name.map(str::to_owned),
        source: ValueSource::Given(SecretValue::new(value)),
        overwrite,
    }
}

fn remove_request(alias: &str, to_keyring: bool, force: bool) -> RemoveRequest {
    RemoveRequest {
        alias: alias.to_owned(),
        to_keyring,
        force,
    }
}

impl UserEnvFx {
    fn set(
        &self,
        request: &SetRequest,
    ) -> Result<user_env::SetOutcome, surjection_core::CoreError> {
        let store = self.fx.store();
        user_env::set(&store, &self.fx.ax(), request)
    }

    fn remove(
        &self,
        request: &RemoveRequest,
    ) -> Result<user_env::RemoveOutcome, surjection_core::CoreError> {
        let store = self.fx.store();
        user_env::remove(&store, &self.fx.ax(), request)
    }

    fn catalog(&self) -> Catalog {
        let store = self.fx.store();
        Catalog::load(&store, Some(&self.fx.machine_id())).unwrap()
    }

    fn records(&self) -> Records {
        Records::load(&self.fx.fs, &self.fx.home.state_dir()).unwrap()
    }

    fn record_text(&self) -> String {
        std::fs::read_to_string(self.fx.home.state_dir().join(RECORD_FILE)).unwrap()
    }
}

#[test]
fn set_writes_the_variable_broadcasts_and_points_the_alias_on_this_machine() {
    let ufx = fixture();
    let outcome = ufx
        .set(&given("GITHUB_PAT", Some("GITHUB_TOKEN"), VALUE, false))
        .unwrap();
    assert_eq!(outcome.name, "GITHUB_TOKEN");
    assert!(!outcome.replaced);
    assert!(outcome.broadcast_error.is_none());
    assert!(outcome.commit.is_some());
    assert_eq!(ufx.vars.peek("GITHUB_TOKEN").as_deref(), Some(VALUE));
    // The write comes first, then one broadcast.
    assert_eq!(
        ufx.vars.events(),
        [
            UserEnvEvent::Set("GITHUB_TOKEN".to_owned()),
            UserEnvEvent::Broadcast
        ]
    );
    let catalog = ufx.catalog();
    let alias = catalog.get("GITHUB_PAT").unwrap();
    assert_eq!(alias.reference, "env:GITHUB_TOKEN");
    assert_eq!(alias.source, RefSource::Machine);
    assert_eq!(
        alias.store_reference.as_deref(),
        Some("keyring://surjection/GITHUB_PAT")
    );
}

#[test]
fn the_record_holds_a_keyed_hash_never_the_value() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", None, VALUE, false)).unwrap();
    let text = ufx.record_text();
    assert!(!text.contains(VALUE), "{text}");
    let records = ufx.records();
    let [record] = records.variables.as_slice() else {
        panic!("{records:#?}");
    };
    assert_eq!(record.name, "GITHUB_PAT");
    assert_eq!(record.alias, "GITHUB_PAT");
    assert!(record.hash.starts_with("hmac-sha256:"), "{}", record.hash);
    assert!(!record.set_at.is_empty());
    // Nor is it in the store.
    let store = ufx.fx.store();
    for file in [
        "secrets.toml",
        &format!("machines/{}.toml", ufx.fx.machine_id()),
    ] {
        let text = store.read_to_string(file).unwrap().unwrap_or_default();
        assert!(!text.contains(VALUE), "{file}: {text}");
    }
}

#[test]
fn a_variable_surjection_did_not_set_is_replaced_only_with_overwrite() {
    let ufx = fixture();
    ufx.vars.insert("GITHUB_TOKEN", OTHER);
    let err = ufx
        .set(&given("GITHUB_PAT", Some("GITHUB_TOKEN"), VALUE, false))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ConfirmationRequired, "{err}");
    assert!(!err.message().contains(OTHER) && !err.message().contains(VALUE));
    assert_eq!(ufx.vars.peek("GITHUB_TOKEN").as_deref(), Some(OTHER));
    assert!(ufx.vars.events().is_empty());
    assert!(ufx.records().variables.is_empty());
    assert_eq!(
        ufx.catalog().get("GITHUB_PAT").unwrap().reference,
        "keyring://surjection/GITHUB_PAT"
    );

    // Windows compares names without case.
    let err = ufx
        .set(&given("GITHUB_PAT", Some("github_token"), VALUE, false))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ConfirmationRequired);

    let outcome = ufx
        .set(&given("GITHUB_PAT", Some("GITHUB_TOKEN"), VALUE, true))
        .unwrap();
    assert!(outcome.replaced);
    assert_eq!(ufx.vars.peek("GITHUB_TOKEN").as_deref(), Some(VALUE));
}

#[test]
fn setting_again_replaces_surjection_s_own_unchanged_value() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", None, VALUE, false)).unwrap();
    let outcome = ufx
        .set(&given("GITHUB_PAT", None, "new-value", false))
        .unwrap();
    assert!(!outcome.replaced);
    assert_eq!(ufx.vars.peek("GITHUB_PAT").as_deref(), Some("new-value"));
    assert_eq!(ufx.records().variables.len(), 1);
}

#[test]
fn another_alias_s_variable_and_reserved_names_are_refused() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", Some("SHARED_TOKEN"), VALUE, false))
        .unwrap();
    let err = ufx
        .set(&given("OTHER_ALIAS", Some("SHARED_TOKEN"), VALUE, true))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::AlreadyExists, "{err}");
    let err = ufx
        .set(&given("GITHUB_PAT", Some("ANOTHER_NAME"), VALUE, true))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::AlreadyExists, "{err}");
    for name in ["PATH", "Path", "TEMP"] {
        let err = ufx
            .set(&given("OTHER_ALIAS", Some(name), VALUE, true))
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::InvalidValue, "{name}: {err}");
    }
    assert!(ufx.vars.peek("PATH").is_none());
}

#[test]
fn set_from_the_keyring_reads_the_alias_s_entry() {
    let ufx = fixture();
    ufx.fx.keyring.insert("surjection", "GITHUB_PAT", VALUE);
    ufx.set(&SetRequest {
        alias: "GITHUB_PAT".to_owned(),
        name: None,
        source: ValueSource::Keyring,
        overwrite: false,
    })
    .unwrap();
    assert_eq!(ufx.vars.peek("GITHUB_PAT").as_deref(), Some(VALUE));

    // An alias that does not point at the keyring has no entry to read.
    let err = ufx
        .set(&SetRequest {
            alias: "GITHUB_PAT".to_owned(),
            name: None,
            source: ValueSource::Keyring,
            overwrite: false,
        })
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidValue, "{err}");
}

#[test]
fn remove_deletes_only_a_value_that_still_matches() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", None, VALUE, false)).unwrap();
    ufx.vars.insert("GITHUB_PAT", OTHER);
    let err = ufx
        .remove(&remove_request("GITHUB_PAT", false, false))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ConfirmationRequired, "{err}");
    assert_eq!(ufx.vars.peek("GITHUB_PAT").as_deref(), Some(OTHER));
    assert_eq!(ufx.records().variables.len(), 1);

    let outcome = ufx
        .remove(&remove_request("GITHUB_PAT", false, true))
        .unwrap();
    assert!(outcome.deleted);
    assert!(ufx.vars.peek("GITHUB_PAT").is_none());
    assert!(ufx.records().variables.is_empty());
}

#[test]
fn remove_deletes_a_matching_value_broadcasts_and_counts_the_servers() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", Some("GITHUB_TOKEN"), VALUE, false))
        .unwrap();
    let outcome = ufx
        .remove(&remove_request("GITHUB_PAT", false, false))
        .unwrap();
    assert!(outcome.deleted);
    assert!(!outcome.moved_to_keyring);
    assert_eq!(outcome.servers, ["github"]);
    assert!(outcome.broadcast_error.is_none());
    assert!(ufx.vars.peek("GITHUB_TOKEN").is_none());
    assert_eq!(
        ufx.vars.events()[2..],
        [
            UserEnvEvent::Remove("GITHUB_TOKEN".to_owned()),
            UserEnvEvent::Broadcast
        ]
    );
    assert!(ufx.records().variables.is_empty());
    // The alias keeps pointing at the variable: set it again, or move it.
    assert_eq!(
        ufx.catalog().get("GITHUB_PAT").unwrap().reference,
        "env:GITHUB_TOKEN"
    );
    // Not set by Surjection any more.
    let err = ufx
        .remove(&remove_request("GITHUB_PAT", false, false))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::NotFound);
}

#[test]
fn remove_to_keyring_moves_the_value_back_first() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", Some("GITHUB_TOKEN"), VALUE, false))
        .unwrap();
    let outcome = ufx
        .remove(&remove_request("GITHUB_PAT", true, false))
        .unwrap();
    assert!(outcome.moved_to_keyring && outcome.deleted);
    assert!(outcome.commit.is_some());
    assert_eq!(
        ufx.fx.keyring.peek("surjection", "GITHUB_PAT").as_deref(),
        Some(VALUE)
    );
    let catalog = ufx.catalog();
    let alias = catalog.get("GITHUB_PAT").unwrap();
    assert_eq!(alias.reference, "keyring://surjection/GITHUB_PAT");
    assert_eq!(alias.source, RefSource::Machine);
    assert!(ufx.vars.peek("GITHUB_TOKEN").is_none());
}

#[test]
fn remove_to_keyring_needs_the_variable() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", None, VALUE, false)).unwrap();
    ufx.vars.remove_externally("GITHUB_PAT");
    let err = ufx
        .remove(&remove_request("GITHUB_PAT", true, false))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::MissingSecret, "{err}");
    // Without moving, the record of a variable that is gone is dropped.
    let outcome = ufx
        .remove(&remove_request("GITHUB_PAT", false, false))
        .unwrap();
    assert!(!outcome.deleted);
    assert!(ufx.records().variables.is_empty());
}

#[test]
fn list_reports_unchanged_changed_and_gone() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", Some("A_TOKEN"), VALUE, false))
        .unwrap();
    ufx.set(&given("SECOND", Some("B_TOKEN"), VALUE, false))
        .unwrap();
    ufx.set(&given("THIRD", Some("C_TOKEN"), VALUE, false))
        .unwrap();
    ufx.vars.insert("B_TOKEN", OTHER);
    ufx.vars.remove_externally("C_TOKEN");
    let states: Vec<(String, VarState)> = user_env::list(&ufx.fx.ax())
        .unwrap()
        .into_iter()
        .map(|status| (status.name, status.state))
        .collect();
    assert_eq!(
        states,
        [
            ("A_TOKEN".to_owned(), VarState::Unchanged),
            ("B_TOKEN".to_owned(), VarState::Changed),
            ("C_TOKEN".to_owned(), VarState::Gone),
        ]
    );
}

#[test]
fn check_reads_the_backend_for_recorded_aliases() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", Some("GITHUB_TOKEN"), VALUE, false))
        .unwrap();
    let store = ufx.fx.store();
    let machine = ufx.fx.machine_id();
    let catalog = Catalog::load(&store, Some(&machine)).unwrap();
    let usage = catalog::usage(&store, Some(&machine)).unwrap();
    let check = |resolver: &Resolver<'_>| {
        catalog::check(&catalog, &usage, resolver, &["GITHUB_PAT".to_owned()])
            .remove(0)
            .resolution
    };
    // This process's environment predates the variable.
    let plain = Resolver::new(
        &ufx.fx.env,
        ufx.fx.keyring.as_ref(),
        &OpCli::NotFound,
        store.secret_memory().clone(),
    );
    assert_eq!(check(&plain).status, SecretStatus::Missing);
    let names = ufx.records().names();
    let with_user_env = Resolver::new(
        &ufx.fx.env,
        ufx.fx.keyring.as_ref(),
        &OpCli::NotFound,
        store.secret_memory().clone(),
    )
    .with_user_env(ufx.vars.as_ref(), names.clone());
    let resolution = check(&with_user_env);
    assert_eq!(resolution.status, SecretStatus::Resolved, "{resolution}");
    let message = resolution.message.unwrap_or_default();
    assert!(message.contains("started from now on"), "{message}");
    assert!(!message.contains(VALUE));

    ufx.vars.remove_externally("GITHUB_TOKEN");
    let gone = Resolver::new(
        &ufx.fx.env,
        ufx.fx.keyring.as_ref(),
        &OpCli::NotFound,
        store.secret_memory().clone(),
    )
    .with_user_env(ufx.vars.as_ref(), names);
    assert_eq!(check(&gone).status, SecretStatus::Missing);
}

#[test]
fn import_can_also_set_the_variable_but_never_over_a_foreign_one() {
    let ufx = fixture();
    let ax = ufx.fx.ax();
    let choice = |alias: &str, name: &str| ExtractionChoice {
        alias: alias.to_owned(),
        target: ExtractionTarget::UserEnv {
            name: name.to_owned(),
            value: SecretValue::new(VALUE),
        },
    };
    ufx.fx
        .store()
        .transaction(Operation::new("test.edit", "import"), |tx| {
            stage_choices(tx, &ax, &[choice("DOCS_TOKEN", "DOCS_TOKEN")])
        })
        .unwrap();
    assert_eq!(ufx.vars.peek("DOCS_TOKEN").as_deref(), Some(VALUE));
    assert_eq!(ufx.vars.broadcasts(), 1);
    assert_eq!(
        ufx.catalog().get("DOCS_TOKEN").unwrap().reference,
        "env:DOCS_TOKEN"
    );
    assert_eq!(
        ufx.records().by_name("DOCS_TOKEN").unwrap().alias,
        "DOCS_TOKEN"
    );

    ufx.vars.insert("FOREIGN_TOKEN", OTHER);
    let err = ufx
        .fx
        .store()
        .transaction(Operation::new("test.edit", "import"), |tx| {
            stage_choices(tx, &ax, &[choice("FOREIGN", "FOREIGN_TOKEN")])
        })
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ConfirmationRequired, "{err}");
    assert_eq!(ufx.vars.peek("FOREIGN_TOKEN").as_deref(), Some(OTHER));
    assert!(ufx.catalog().get("FOREIGN").is_none());
}

#[test]
fn eject_lists_the_variables_surjection_set() {
    let ufx = fixture();
    ufx.set(&given("GITHUB_PAT", Some("GITHUB_TOKEN"), VALUE, false))
        .unwrap();
    let store = ufx.fx.store();
    let report = eject::eject(Some(&store), &ufx.fx.ax(), &EjectOptions::default()).unwrap();
    assert_eq!(
        report.user_variables,
        [UserVariable {
            name: "GITHUB_TOKEN".to_owned(),
            alias: "GITHUB_PAT".to_owned(),
        }]
    );
    // Eject leaves the variable in place.
    assert_eq!(ufx.vars.peek("GITHUB_TOKEN").as_deref(), Some(VALUE));
}

#[test]
fn without_a_backend_every_call_is_not_supported_on_os() {
    let fx = Fx::new();
    fx.edit("secrets", |tx| tx.write("secrets.toml", SECRETS));
    let store = fx.store();
    let err =
        user_env::set(&store, &fx.ax(), &given("GITHUB_PAT", None, VALUE, false)).unwrap_err();
    assert_eq!(err.code(), ErrorCode::NotSupportedOnOs, "{err}");
    assert!(err.message().contains("docs/how-to/secrets.md"), "{err}");
}

#[test]
fn names_windows_relies_on_are_refused() {
    let ufx = fixture();
    for name in [
        "SYSTEMROOT",
        "Os",
        "COMSPEC",
        "HOMEPATH",
        "PSModulePath",
        "USERNAME",
        "WINDIR",
    ] {
        let err = ufx
            .set(&given("GITHUB_PAT", Some(name), VALUE, true))
            .unwrap_err();
        assert_eq!(err.code(), ErrorCode::InvalidValue, "{name}: {err}");
    }
    assert!(ufx.vars.events().is_empty());
}

#[test]
fn a_name_set_another_way_needs_overwrite() {
    let mut ufx = fixture();
    // A system variable (or one inherited): this process sees it, the user
    // environment has no such value, and Surjection never set it.
    ufx.fx.env = ufx.fx.env.with_var("MACHINE_TOKEN", "system-wide");
    let err = ufx
        .set(&given("GITHUB_PAT", Some("MACHINE_TOKEN"), VALUE, false))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ConfirmationRequired, "{err}");
    assert!(err.message().contains("--overwrite"), "{err}");
    assert!(ufx.vars.peek("MACHINE_TOKEN").is_none());
    ufx.set(&given("GITHUB_PAT", Some("MACHINE_TOKEN"), VALUE, true))
        .unwrap();
    assert_eq!(ufx.vars.peek("MACHINE_TOKEN").as_deref(), Some(VALUE));
    // Setting it again is Surjection's own variable now.
    ufx.set(&given("GITHUB_PAT", Some("MACHINE_TOKEN"), "next", false))
        .unwrap();
}

fn user_env_choice(alias: &str, name: &str) -> ExtractionChoice {
    ExtractionChoice {
        alias: alias.to_owned(),
        target: ExtractionTarget::UserEnv {
            name: name.to_owned(),
            value: SecretValue::new(VALUE),
        },
    }
}

#[test]
fn a_transaction_that_does_not_commit_takes_the_variable_back_out() {
    let ufx = fixture();
    let ax = ufx.fx.ax();
    let err = ufx
        .fx
        .store()
        .transaction(Operation::new("test.edit", "paste"), |tx| {
            stage_choices(tx, &ax, &[user_env_choice("DOCS_TOKEN", "DOCS_TOKEN")])?;
            Err::<(), _>(CoreError::new(
                ErrorCode::InvalidValue,
                "a later step failed",
            ))
        })
        .unwrap_err();
    assert_eq!(err.message(), "a later step failed");
    assert!(ufx.vars.peek("DOCS_TOKEN").is_none());
    assert!(ufx.records().variables.is_empty());
    assert_eq!(
        ufx.vars.events(),
        [
            UserEnvEvent::Set("DOCS_TOKEN".to_owned()),
            UserEnvEvent::Remove("DOCS_TOKEN".to_owned()),
            UserEnvEvent::Broadcast
        ]
    );
    assert!(ufx.catalog().get("DOCS_TOKEN").is_none());
}

#[test]
fn a_later_refusal_in_the_same_import_undoes_the_earlier_variable() {
    let ufx = fixture();
    ufx.vars.insert("FOREIGN_TOKEN", OTHER);
    let ax = ufx.fx.ax();
    let err = ufx
        .fx
        .store()
        .transaction(Operation::new("test.edit", "import"), |tx| {
            stage_choices(
                tx,
                &ax,
                &[
                    user_env_choice("DOCS_TOKEN", "DOCS_TOKEN"),
                    user_env_choice("FOREIGN", "FOREIGN_TOKEN"),
                ],
            )
        })
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ConfirmationRequired);
    // The app's wording, not the CLI flag.
    assert!(err.message().contains("Settings > Secrets"), "{err}");
    assert!(!err.message().contains("--overwrite"), "{err}");
    assert!(ufx.vars.peek("DOCS_TOKEN").is_none());
    assert_eq!(ufx.vars.peek("FOREIGN_TOKEN").as_deref(), Some(OTHER));
    assert!(ufx.records().variables.is_empty());
}

#[test]
fn an_undo_that_fails_says_what_is_left_and_how_to_remove_it() {
    let ufx = fixture();
    let ax = ufx.fx.ax();
    ufx.vars.fail_remove(true);
    let err = ufx
        .fx
        .store()
        .transaction(Operation::new("test.edit", "paste"), |tx| {
            stage_choices(tx, &ax, &[user_env_choice("DOCS_TOKEN", "DOCS_TOKEN")])?;
            Err::<(), _>(CoreError::new(
                ErrorCode::InvalidValue,
                "a later step failed",
            ))
        })
        .unwrap_err();
    let message = err.message();
    assert!(message.starts_with("a later step failed"), "{message}");
    assert!(
        message.contains("the user variable DOCS_TOKEN was set but could not be undone"),
        "{message}"
    );
    assert!(
        message.contains("secrets user-env remove DOCS_TOKEN"),
        "{message}"
    );
    assert!(!message.contains(VALUE));
    // The record stays, so `user-env remove` can still find it.
    assert_eq!(ufx.records().variables.len(), 1);
}

#[test]
fn a_failed_broadcast_is_a_warning_not_an_error() {
    let ufx = fixture();
    ufx.vars.fail_broadcast(true);
    let outcome = ufx
        .set(&given("GITHUB_PAT", Some("GITHUB_TOKEN"), VALUE, false))
        .unwrap();
    assert!(outcome.broadcast_error.is_some());
    assert_eq!(ufx.vars.peek("GITHUB_TOKEN").as_deref(), Some(VALUE));

    let ax = ufx.fx.ax();
    let committed = ufx
        .fx
        .store()
        .transaction(Operation::new("test.edit", "paste"), |tx| {
            stage_choices(tx, &ax, &[user_env_choice("DOCS_TOKEN", "DOCS_TOKEN")])
        })
        .unwrap();
    assert_eq!(committed.warnings.len(), 1);
    assert_eq!(ufx.vars.peek("DOCS_TOKEN").as_deref(), Some(VALUE));
}

#[test]
fn read_only_views_open_with_an_unreadable_record() {
    let ufx = fixture();
    std::fs::create_dir_all(ufx.fx.home.state_dir()).unwrap();
    std::fs::write(ufx.fx.home.state_dir().join(RECORD_FILE), "{ not json").unwrap();
    assert!(
        Records::load_or_warn(&ufx.fx.fs, &ufx.fx.home.state_dir())
            .variables
            .is_empty()
    );
    let store = ufx.fx.store();
    let report = eject::eject(Some(&store), &ufx.fx.ax(), &EjectOptions::default()).unwrap();
    assert!(report.user_variables.is_empty());
    // Set and remove stay strict: losing the record would make Surjection's
    // variables look foreign.
    let err = ufx
        .set(&given("GITHUB_PAT", None, VALUE, false))
        .unwrap_err();
    assert_eq!(err.code(), ErrorCode::ParseError);
}
