//! The Add dialog's commands (#47) against a temp home: detection, ids,
//! default clients, existing client entries, the address check's host
//! consent (no network: nothing is sent without it) and client sign-in.

use surjection_core::ErrorCode;

use super::server_add::{
    AddressOutcome, AnalyzedKind, SignInKind, address_hosts, analyze, check_address,
    default_clients, run_sign_in, sign_ins, suggest_id,
};
use super::servers::{self, ServerDraft, TransportKind};
use super::tests::{Fx, draft};

fn remote(id: &str, url: &str, clients: &[&str]) -> ServerDraft {
    let mut draft = draft(id, clients);
    draft.transport = TransportKind::Http;
    draft.command = None;
    draft.args = Vec::new();
    draft.env = Vec::new();
    draft.url = Some(url.to_owned());
    draft
}

/// Codex detected (its folder exists).
fn fx_with_codex() -> Fx {
    let fx = Fx::new();
    std::fs::create_dir_all(fx.th.home().join(".codex")).unwrap();
    fx
}

#[test]
fn an_address_gets_a_free_id_default_clients_and_existing_entries() {
    let fx = fx_with_codex();
    servers::save(&fx.core, &draft("sentry", &[]), true).unwrap();
    // Claude Code already has this server (and is detected by its file).
    std::fs::write(
        fx.claude(),
        r#"{"mcpServers": {"sentry-remote": {"type": "http", "url": "https://mcp.sentry.dev/mcp/"}}}"#,
    )
    .unwrap();

    let (analyzed, folder) = analyze(&fx.core, " https://mcp.sentry.dev/mcp ").unwrap();
    assert!(folder.is_none());
    assert_eq!(analyzed.kind, AnalyzedKind::Url);
    assert_eq!(analyzed.message, "Remote server (Streamable HTTP)");
    let draft = analyzed.draft.unwrap();
    assert_eq!(draft.id, "sentry-2");
    assert_eq!(draft.transport, TransportKind::Http);
    assert_eq!(draft.url.as_deref(), Some("https://mcp.sentry.dev/mcp"));
    assert_eq!(draft.clients.clients, ["claude-code", "codex"]);
    assert!(!draft.clients.all_detected);
    assert_eq!(analyzed.existing.len(), 1, "{:?}", analyzed.existing);
    let existing = &analyzed.existing[0];
    assert_eq!(existing.client, "claude-code");
    assert_eq!(existing.client_name, "Claude Code");
    assert_eq!(existing.entry_name, "sentry-remote");
    assert_eq!(existing.scope, "user");
}

#[test]
fn a_command_snippet_repository_and_folder_are_told_apart() {
    let fx = fx_with_codex();
    let (command, _) = analyze(&fx.core, "npx -y @modelcontextprotocol/server-github").unwrap();
    assert_eq!(command.kind, AnalyzedKind::Command);
    let draft = command.draft.unwrap();
    assert_eq!(draft.id, "github");
    assert_eq!(draft.transport, TransportKind::Stdio);
    assert_eq!(draft.command.as_deref(), Some("npx"));
    assert_eq!(draft.args, ["-y", "@modelcontextprotocol/server-github"]);
    assert_eq!(draft.clients.clients, ["codex"]);
    assert!(command.existing.is_empty());

    let (snippet, _) = analyze(
        &fx.core,
        r#"{"mcpServers": {"n8n": {"url": "https://n8n.example.test/mcp", "headers": {"Authorization": "Bearer abcdef0123456789abcdef0123456789"}}}}"#,
    )
    .unwrap();
    assert_eq!(snippet.kind, AnalyzedKind::Snippet);
    let converted = snippet.snippet.unwrap();
    assert_eq!(converted.len(), 1);
    assert!(
        converted[0].token.is_some(),
        "the pasted value stays backend-side"
    );
    let text = serde_json::to_string(&converted).unwrap();
    assert!(!text.contains("abcdef0123456789"), "{text}");

    let (repo, _) = analyze(&fx.core, "https://github.com/acme/weather-mcp").unwrap();
    assert_eq!(repo.kind, AnalyzedKind::Repository);
    assert_eq!(
        repo.repository.unwrap().url,
        "https://github.com/acme/weather-mcp"
    );

    let dir = fx.th.home().join("code").join("weather");
    std::fs::create_dir_all(&dir).unwrap();
    let (folder, path) = analyze(&fx.core, &dir.to_string_lossy()).unwrap();
    assert_eq!(folder.kind, AnalyzedKind::Folder);
    assert_eq!(path.as_deref(), Some(dir.as_path()));
    let placeholder = folder.folder.unwrap().placeholder;
    assert!(placeholder.starts_with('~'), "{placeholder}");

    let (unknown, _) = analyze(&fx.core, "hello").unwrap();
    assert_eq!(unknown.kind, AnalyzedKind::Unknown);
    assert!(unknown.draft.is_none());
}

#[test]
fn ids_and_default_clients_follow_the_store_and_the_transport() {
    let fx = fx_with_codex();
    assert_eq!(
        suggest_id(&fx.core, "n8n MCP for PES").unwrap(),
        "n8n-mcp-for-pes"
    );
    servers::save(&fx.core, &draft("weather", &[]), true).unwrap();
    assert_eq!(
        suggest_id(&fx.core, "npx -y @acme/server-weather").unwrap(),
        "weather-2"
    );
    assert_eq!(
        default_clients(&fx.core, TransportKind::Http).unwrap(),
        ["codex"]
    );
    // Codex runs no SSE servers.
    assert!(
        default_clients(&fx.core, TransportKind::Sse)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn the_check_waits_for_the_host_and_settings_list_the_answers() {
    let fx = Fx::new();
    let check = check_address(&fx.core, "https://mcp.example.test/mcp").unwrap();
    assert_eq!(check.outcome, AddressOutcome::HostWaiting);
    assert_eq!(check.host, "mcp.example.test");
    assert_eq!(check.status, None);
    assert!(address_hosts(&fx.core).unwrap().is_empty());

    let state = fx.core.home.state_dir();
    surjection_core::address_check::answer_host(
        fx.core.fs.as_ref(),
        &state,
        "mcp.example.test",
        false,
    )
    .unwrap();
    let hosts = address_hosts(&fx.core).unwrap();
    assert_eq!(hosts.len(), 1);
    assert!(!hosts[0].allowed);
    let denied = check_address(&fx.core, "https://mcp.example.test/mcp").unwrap();
    assert_eq!(denied.outcome, AddressOutcome::HostWaiting);

    let err = check_address(&fx.core, "http://mcp.example.test/mcp").unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidValue);
}

#[test]
fn sign_in_lists_each_enabled_client_of_a_remote_server() {
    let fx = Fx::new();
    servers::save(
        &fx.core,
        &remote(
            "n8n",
            "https://n8n.example.test/mcp",
            &["codex", "gemini", "cursor"],
        ),
        true,
    )
    .unwrap();
    let list = sign_ins(&fx.core, "n8n").unwrap();
    let by = |client: &str| list.iter().find(|s| s.client == client).unwrap();
    let codex = by("codex");
    assert_eq!(codex.kind, SignInKind::Command);
    assert_eq!(codex.command.as_deref(), Some("codex mcp login n8n"));
    assert!(codex.verified && codex.docs_url.is_some());
    let gemini = by("gemini");
    assert_eq!(gemini.kind, SignInKind::InClient);
    assert!(gemini.command.is_none());
    assert!(gemini.steps.contains("/mcp auth n8n"), "{}", gemini.steps);
    let cursor = by("cursor");
    assert!(!cursor.verified);
    assert!(cursor.steps.contains("Grok Build"), "{}", cursor.steps);

    // A local server has nothing to sign in to.
    servers::save(&fx.core, &draft("local", &["codex"]), true).unwrap();
    assert!(sign_ins(&fx.core, "local").unwrap().is_empty());

    // Running: only for an enabled client; a program not on PATH is not
    // started (and says why).
    let missing = run_sign_in(&fx.core, "n8n", "codex").unwrap();
    assert!(!missing.started);
    assert!(missing.detail.contains("codex"), "{}", missing.detail);
    let none = run_sign_in(&fx.core, "n8n", "gemini").unwrap();
    assert!(!none.started);
    let err = run_sign_in(&fx.core, "n8n", "claude-code").unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    let err = sign_ins(&fx.core, "nope").unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
}

#[test]
fn typed_folders_reuse_their_token_and_stay_bounded() {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::{AppState, Reviews, TYPED_FOLDERS, prepare_core};

    let fx = Fx::new();
    let root = fx.th.root().to_path_buf();
    let Fx { th: _th, core, .. } = fx;
    let (core, newer) = prepare_core(core);
    let state = AppState {
        core,
        picked: Mutex::new(HashMap::new()),
        reviews: Mutex::new(Reviews::default()),
        scanner: Default::default(),
        newer,
        legacy_notice: Mutex::new(None),
    };
    let picked = state.remember_folder(root.join("picked"));
    let first = state.remember_typed_folder(root.join("typed-0"));
    assert_eq!(state.remember_typed_folder(root.join("typed-0")), first);
    for n in 1..TYPED_FOLDERS + 3 {
        state.remember_typed_folder(root.join(format!("typed-{n}")));
    }
    let typed = state
        .picked
        .lock()
        .unwrap()
        .keys()
        .filter(|key| key.starts_with("typed-folder-"))
        .count();
    assert_eq!(typed, TYPED_FOLDERS);
    // The oldest typed folder is forgotten; a picked folder never is, and
    // a new pick does not reuse its token.
    assert!(state.picked_folder(&first).is_err());
    assert_eq!(state.picked_folder(&picked).unwrap(), root.join("picked"));
    let second = state.remember_folder(root.join("picked-2"));
    assert_ne!(second, picked);
    assert_eq!(state.picked_folder(&picked).unwrap(), root.join("picked"));
}
