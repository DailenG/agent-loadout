//! #45: a pasted snippet whose header, env, argument or URL holds a
//! literal secret becomes a draft with `${secret:<alias>}` in its place.
//! The values stay in the backend under a token and reach the keyring (or
//! a 1Password reference, an environment variable, or no value yet) only
//! through `save_pasted`; no value crosses IPC or reaches the store, and a
//! placeholder becomes an alias without a value.

use surjection_core::ErrorCode;

use super::import::ImportSecretTarget;
use super::secrets;
use super::servers::{
    self, ClientChoice, ConvertedServer, PastedSecretChoice, PastedSecrets, ServerDraft,
};
use super::tests::Fx;

/// A token planted in a pasted snippet; it may reach the keyring only.
const PLANTED: &str = "planted-n8n-value-7c3e1b";

fn n8n(authorization: &str) -> String {
    format!(
        r#"{{ "mcpServers": {{ "n8n-mcp": {{ "type": "http", "url": "https://n8n.example.test/mcp-server/http",
  "headers": {{ "Authorization": "Bearer {authorization}" }} }} }} }}"#
    )
}

fn convert_one(fx: &Fx, text: &str) -> ConvertedServer {
    let mut converted = servers::convert(&fx.core, text).unwrap();
    assert_eq!(converted.len(), 1);
    let json = serde_json::to_string(&converted).unwrap();
    assert!(
        !json.contains(PLANTED),
        "no pasted value crosses IPC: {json}"
    );
    converted.remove(0)
}

fn enabled(mut draft: ServerDraft) -> ServerDraft {
    draft.clients = ClientChoice {
        all_detected: false,
        clients: vec!["claude-code".to_owned()],
    };
    draft
}

fn choice(index: u32, alias: &str, target: Option<ImportSecretTarget>) -> PastedSecretChoice {
    PastedSecretChoice {
        index,
        alias: alias.to_owned(),
        target,
    }
}

fn pasted(token: String, server: u32, choices: Vec<PastedSecretChoice>) -> PastedSecrets {
    PastedSecrets {
        token,
        server,
        choices,
    }
}

/// Every store file the tests look at, joined.
fn store_text(fx: &Fx, id: &str) -> String {
    [format!("servers/{id}.toml"), "secrets.toml".to_owned()]
        .iter()
        .map(|file| fx.store_file(file))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_pasted_header_token_goes_to_the_keyring_without_crossing_ipc() {
    let fx = Fx::new();
    let converted = convert_one(&fx, &n8n(PLANTED));
    assert!(converted.problem.is_none());
    let draft = converted.draft.clone().unwrap();
    assert_eq!(draft.id, "n8n-mcp");
    assert_eq!(draft.headers[0].key, "Authorization");
    assert_eq!(
        draft.headers[0].value,
        "Bearer ${secret:N8N_MCP_AUTHORIZATION}"
    );
    let secret = &converted.secrets[0];
    assert_eq!(secret.field, "headers.Authorization");
    assert_eq!(secret.alias, "N8N_MCP_AUTHORIZATION");
    assert_eq!(secret.reason, "sensitive_key");
    assert!(!secret.placeholder);
    let token = converted.token.clone().expect("the value is kept");

    let saved = servers::save_pasted(
        &fx.core,
        &enabled(draft),
        true,
        pasted(
            token.clone(),
            0,
            vec![choice(
                0,
                "N8N_MCP_AUTHORIZATION",
                Some(ImportSecretTarget::Keyring),
            )],
        ),
    )
    .unwrap();
    let json = serde_json::to_string(&saved).unwrap();
    assert!(!json.contains(PLANTED), "{json}");
    fx.assert_no_root(&json);
    assert_eq!(
        fx.keyring
            .peek("surjection", "N8N_MCP_AUTHORIZATION")
            .as_deref(),
        Some(PLANTED)
    );
    let stored = store_text(&fx, "n8n-mcp");
    assert!(!stored.contains(PLANTED), "{stored}");
    assert!(
        stored.contains("Bearer ${secret:N8N_MCP_AUTHORIZATION}"),
        "{stored}"
    );
    assert!(
        stored.contains("keyring://surjection/N8N_MCP_AUTHORIZATION"),
        "{stored}"
    );

    // The token is spent.
    let err = servers::save_pasted(
        &fx.core,
        &enabled(converted.draft.unwrap()),
        true,
        pasted(token, 0, Vec::new()),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn a_placeholder_becomes_an_alias_without_a_value() {
    let fx = Fx::new();
    let converted = convert_one(&fx, &n8n("<YOUR_ACCESS_TOKEN_HERE>"));
    let draft = converted.draft.unwrap();
    assert_eq!(
        draft.headers[0].value,
        "Bearer ${secret:N8N_MCP_AUTHORIZATION}"
    );
    assert!(converted.secrets[0].placeholder);
    assert!(converted.token.is_none(), "a placeholder keeps no value");
    let json = serde_json::to_string(&converted.secrets).unwrap();
    assert!(!json.contains("YOUR_ACCESS_TOKEN"), "{json}");

    servers::save(&fx.core, &enabled(draft), true).unwrap();
    let stored = fx.store_file("servers/n8n-mcp.toml");
    assert!(
        stored.contains("Bearer ${secret:N8N_MCP_AUTHORIZATION}"),
        "{stored}"
    );
    assert!(
        !fx.store_file("secrets.toml")
            .contains("N8N_MCP_AUTHORIZATION")
    );
    assert!(
        fx.keyring
            .peek("surjection", "N8N_MCP_AUTHORIZATION")
            .is_none()
    );
    let overview = secrets::overview(&fx.core).unwrap();
    assert_eq!(overview.undefined, ["N8N_MCP_AUTHORIZATION"]);
}

#[test]
fn pasted_secrets_can_point_at_an_env_var_or_1password_or_stay_empty() {
    let fx = Fx::new();
    let snippet = format!(
        r#"{{ "mcpServers": {{ "chatty": {{ "command": "chatty",
  "env": {{ "CHATTY_API_TOKEN": "{PLANTED}-a", "CHATTY_PASSWORD": "{PLANTED}-b", "CHATTY_SECRET": "{PLANTED}-c", "LOG_LEVEL": "info" }} }} }} }}"#
    );
    let converted = convert_one(&fx, &snippet);
    let fields: Vec<(&str, &str)> = converted
        .secrets
        .iter()
        .map(|secret| (secret.field.as_str(), secret.alias.as_str()))
        .collect();
    assert_eq!(
        fields,
        [
            ("env.CHATTY_API_TOKEN", "CHATTY_CHATTY_API_TOKEN"),
            ("env.CHATTY_PASSWORD", "CHATTY_CHATTY_PASSWORD"),
            ("env.CHATTY_SECRET", "CHATTY_CHATTY_SECRET"),
        ]
    );
    // The user renames one alias; the draft follows.
    let mut draft = enabled(converted.draft.unwrap());
    for row in &mut draft.env {
        row.value = row
            .value
            .replace("CHATTY_CHATTY_PASSWORD", "CHATTY_DB_PASSWORD");
    }

    servers::save_pasted(
        &fx.core,
        &draft,
        true,
        PastedSecrets {
            token: converted.token.unwrap(),
            server: 0,
            choices: vec![
                choice(
                    0,
                    "CHATTY_CHATTY_API_TOKEN",
                    Some(ImportSecretTarget::Env {
                        name: "CHATTY_TOKEN".to_owned(),
                        user_variable: false,
                    }),
                ),
                choice(
                    1,
                    "CHATTY_DB_PASSWORD",
                    Some(ImportSecretTarget::Onepassword {
                        reference: "op://Private/Chatty/password".to_owned(),
                    }),
                ),
                choice(2, "CHATTY_CHATTY_SECRET", None),
            ],
        },
    )
    .unwrap();
    let catalog = fx.store_file("secrets.toml");
    assert!(
        catalog.contains("[secrets.CHATTY_CHATTY_API_TOKEN]"),
        "{catalog}"
    );
    assert!(catalog.contains("env:CHATTY_TOKEN"), "{catalog}");
    assert!(
        catalog.contains("[secrets.CHATTY_DB_PASSWORD]"),
        "{catalog}"
    );
    assert!(
        catalog.contains("op://Private/Chatty/password"),
        "{catalog}"
    );
    assert!(!catalog.contains("CHATTY_CHATTY_SECRET"), "{catalog}");
    let stored = store_text(&fx, "chatty");
    assert!(!stored.contains(PLANTED), "{stored}");
    assert!(
        stored.contains("CHATTY_PASSWORD = \"${secret:CHATTY_DB_PASSWORD}\""),
        "{stored}"
    );
    for alias in [
        "CHATTY_CHATTY_API_TOKEN",
        "CHATTY_DB_PASSWORD",
        "CHATTY_CHATTY_SECRET",
    ] {
        assert!(fx.keyring.peek("surjection", alias).is_none(), "{alias}");
    }
    let overview = secrets::overview(&fx.core).unwrap();
    assert_eq!(overview.undefined, ["CHATTY_CHATTY_SECRET"]);
}

/// An alias the catalog already has is refused for a new value; the
/// values stay under the token, so the user can pick another alias.
#[test]
fn a_taken_alias_is_refused_and_the_paste_kept() {
    let fx = Fx::new();
    fx.stage(&[(
        "secrets.toml",
        "schema = 1\n\n[secrets.N8N_TOKEN]\nref = \"env:N8N_TOKEN\"\n",
    )]);
    let converted = convert_one(&fx, &n8n(PLANTED));
    let token = converted.token.unwrap();
    let mut draft = enabled(converted.draft.unwrap());
    draft.headers[0].value = "Bearer ${secret:N8N_TOKEN}".to_owned();
    let with_alias = |alias: &str| {
        pasted(
            token.clone(),
            0,
            vec![choice(0, alias, Some(ImportSecretTarget::Keyring))],
        )
    };

    let err = servers::save_pasted(&fx.core, &draft, true, with_alias("N8N_TOKEN")).unwrap_err();
    assert_eq!(err.code, ErrorCode::AlreadyExists);
    assert!(!err.message.contains(PLANTED));
    assert!(fx.keyring.peek("surjection", "N8N_TOKEN").is_none());

    draft.headers[0].value = "Bearer ${secret:N8N_NEW_TOKEN}".to_owned();
    servers::save_pasted(&fx.core, &draft, true, with_alias("N8N_NEW_TOKEN")).unwrap();
    assert_eq!(
        fx.keyring.peek("surjection", "N8N_NEW_TOKEN").as_deref(),
        Some(PLANTED)
    );
}

/// An alias another server references without a value (a placeholder
/// saved earlier) is not suggested again, and a value for it is refused,
/// naming that server: it would reach that server's host too.
#[test]
fn an_alias_another_server_uses_is_not_given_a_value() {
    let fx = Fx::new();
    let first = convert_one(&fx, &n8n("<YOUR_ACCESS_TOKEN_HERE>"));
    servers::save(&fx.core, &enabled(first.draft.unwrap()), true).unwrap();

    let second = convert_one(&fx, &n8n(PLANTED));
    assert_eq!(second.secrets[0].alias, "N8N_MCP_AUTHORIZATION_2");
    let mut draft = enabled(second.draft.unwrap());
    draft.id = "n8n-second".to_owned();
    draft.headers[0].value = "Bearer ${secret:N8N_MCP_AUTHORIZATION}".to_owned();
    let err = servers::save_pasted(
        &fx.core,
        &draft,
        true,
        pasted(
            second.token.unwrap(),
            0,
            vec![choice(
                0,
                "N8N_MCP_AUTHORIZATION",
                Some(ImportSecretTarget::Keyring),
            )],
        ),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::AlreadyExists);
    assert!(err.message.contains("n8n-mcp"), "{}", err.message);
    assert!(
        fx.keyring
            .peek("surjection", "N8N_MCP_AUTHORIZATION")
            .is_none()
    );
}

/// All servers of one snippet share one random token (one cache slot),
/// addressed by position: a snippet of nine servers with secrets can be
/// saved from its last server. A discarded paste is gone.
#[test]
fn one_paste_keeps_every_server_under_one_token_until_discarded() {
    let fx = Fx::new();
    let entries: Vec<String> = (1..=9)
        .map(|n| {
            format!(
                r#""srv{n}": {{ "command": "srv", "env": {{ "SRV_TOKEN": "{PLANTED}-{n}" }} }}"#
            )
        })
        .collect();
    let converted = servers::convert(
        &fx.core,
        &format!(r#"{{ "mcpServers": {{ {} }} }}"#, entries.join(", ")),
    )
    .unwrap();
    assert!(!serde_json::to_string(&converted).unwrap().contains(PLANTED));
    assert_eq!(converted.len(), 9);
    let token = converted[0].token.clone().unwrap();
    assert!(
        token.len() == 32 && token.chars().all(|c| c.is_ascii_hexdigit()),
        "{token}"
    );
    assert!(
        converted
            .iter()
            .all(|server| server.token.as_deref() == Some(token.as_str()))
    );
    let other = convert_one(&fx, &n8n(PLANTED));
    let other_token = other.token.clone().unwrap();
    assert_ne!(other_token, token);

    let last = converted.last().unwrap();
    servers::save_pasted(
        &fx.core,
        &enabled(last.draft.clone().unwrap()),
        true,
        pasted(
            token,
            8,
            vec![choice(
                0,
                &last.secrets[0].alias,
                Some(ImportSecretTarget::Keyring),
            )],
        ),
    )
    .unwrap();
    assert_eq!(
        fx.keyring
            .peek("surjection", &last.secrets[0].alias)
            .as_deref(),
        Some(format!("{PLANTED}-9").as_str())
    );

    servers::discard(&other_token);
    let err = servers::save_pasted(
        &fx.core,
        &enabled(other.draft.unwrap()),
        true,
        pasted(other_token, 0, Vec::new()),
    )
    .unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}
