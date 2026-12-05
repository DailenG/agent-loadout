//! #58: Settings > Secrets "Set as user variable…" / "Remove user variable"
//! and the paste's "Also set it as a Windows user variable", against the
//! in-memory user environment. The value goes one way: it never comes back
//! in a result, an overview, a check or an error.

use surjection_core::ErrorCode;

use super::import::ImportSecretTarget;
use super::secrets;
use super::servers::{self, ClientChoice, PastedSecretChoice, PastedSecrets};
use super::tests::Fx;

const VALUE: &str = "planted-user-env-value-41d9";

fn with_alias() -> Fx {
    let fx = Fx::new();
    fx.keyring.insert("surjection", "GITHUB_PAT", VALUE);
    secrets::set_reference(
        &fx.core,
        "GITHUB_PAT",
        "keyring://surjection/GITHUB_PAT",
        secrets::SecretScope::Store,
        None,
    )
    .unwrap();
    fx
}

fn no_value(json: &str) {
    assert!(!json.contains(VALUE), "the value crossed IPC: {json}");
}

#[test]
fn set_and_remove_a_user_variable_from_settings() {
    let fx = with_alias();
    let set = secrets::set_user_variable(
        &fx.core,
        "GITHUB_PAT",
        Some("GITHUB_TOKEN"),
        None,
        true,
        false,
    )
    .unwrap();
    no_value(&serde_json::to_string(&set).unwrap());
    assert_eq!(set.name, "GITHUB_TOKEN");
    assert!(!set.replaced && !set.broadcast_failed);
    assert_eq!(fx.user_env.peek("GITHUB_TOKEN").as_deref(), Some(VALUE));

    let overview = secrets::overview(&fx.core).unwrap();
    no_value(&serde_json::to_string(&overview).unwrap());
    let row = &overview.aliases[0];
    assert_eq!(row.user_variable.as_deref(), Some("GITHUB_TOKEN"));
    assert_eq!(row.reference, "env:GITHUB_TOKEN");
    assert_eq!(overview.user_env_supported, cfg!(windows));

    // Check all reads the user environment for it, not the app's own.
    let checks = secrets::check(&fx.core, &["GITHUB_PAT".to_owned()]).unwrap();
    no_value(&serde_json::to_string(&checks).unwrap());
    assert_eq!(checks[0].status, secrets::SecretStatusKind::Resolved);

    let removed = secrets::remove_user_variable(&fx.core, "GITHUB_PAT", true, false).unwrap();
    no_value(&serde_json::to_string(&removed).unwrap());
    assert!(removed.deleted && removed.moved_to_keyring);
    assert!(removed.change.is_some());
    assert!(fx.user_env.peek("GITHUB_TOKEN").is_none());
    let overview = secrets::overview(&fx.core).unwrap();
    assert_eq!(overview.aliases[0].user_variable, None);
    assert_eq!(
        overview.aliases[0].reference,
        "keyring://surjection/GITHUB_PAT"
    );
}

#[test]
fn a_foreign_variable_asks_first_and_the_error_holds_no_value() {
    let fx = with_alias();
    fx.user_env.insert("GITHUB_PAT", "someone-elses");
    let err = secrets::set_user_variable(&fx.core, "GITHUB_PAT", None, Some(VALUE), false, false)
        .unwrap_err();
    assert_eq!(err.code, ErrorCode::ConfirmationRequired);
    no_value(&serde_json::to_string(&err).unwrap());
    assert_eq!(
        fx.user_env.peek("GITHUB_PAT").as_deref(),
        Some("someone-elses")
    );
    let set =
        secrets::set_user_variable(&fx.core, "GITHUB_PAT", None, Some(VALUE), false, true).unwrap();
    assert!(set.replaced);
    assert_eq!(fx.user_env.peek("GITHUB_PAT").as_deref(), Some(VALUE));
}

#[test]
fn a_pasted_value_can_also_be_set_as_a_user_variable() {
    let fx = Fx::new();
    let snippet = format!(
        r#"{{ "mcpServers": {{ "remote": {{ "type": "http", "url": "https://mcp.example.test/mcp",
  "headers": {{ "Authorization": "Bearer {VALUE}" }} }} }} }}"#
    );
    let mut converted = servers::convert(&fx.core, &snippet).unwrap();
    let converted = converted.remove(0);
    no_value(&serde_json::to_string(&converted).unwrap());
    let mut draft = converted.draft.unwrap();
    draft.clients = ClientChoice {
        all_detected: false,
        clients: vec!["claude-code".to_owned()],
    };
    let alias = converted.secrets[0].alias.clone();
    let saved = servers::save_pasted(
        &fx.core,
        &draft,
        true,
        PastedSecrets {
            token: converted.token.unwrap(),
            server: 0,
            choices: vec![PastedSecretChoice {
                index: 0,
                alias: alias.clone(),
                target: Some(ImportSecretTarget::Env {
                    name: "REMOTE_TOKEN".to_owned(),
                    user_variable: true,
                }),
            }],
        },
    )
    .unwrap();
    no_value(&serde_json::to_string(&saved).unwrap());
    assert_eq!(fx.user_env.peek("REMOTE_TOKEN").as_deref(), Some(VALUE));
    assert_eq!(fx.user_env.broadcasts(), 1);
    let catalog = fx.store_file("secrets.toml");
    assert!(catalog.contains("env:REMOTE_TOKEN"), "{catalog}");
    no_value(&catalog);
    assert!(fx.keyring.peek("surjection", &alias).is_none());
    let overview = secrets::overview(&fx.core).unwrap();
    let row = overview
        .aliases
        .iter()
        .find(|row| row.alias == alias)
        .unwrap();
    assert_eq!(row.user_variable.as_deref(), Some("REMOTE_TOKEN"));
}
