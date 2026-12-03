//! The Add dialog's backend (#47): what a pasted or typed server is, the
//! id and clients a new server gets, "Check this address" with its host
//! consent, and each client's sign-in for a remote server. The id rule,
//! the detection and the default clients are core's, shared with
//! `surject server add`.

use std::path::PathBuf;

use serde::Serialize;
use specta::Type;
use surjection_core::adapters::adapter;
use surjection_core::adapters::sign_in::{self, SignIn, SignInKind as CoreSignInKind};
use surjection_core::address_check::{self, Outcome};
use surjection_core::apply::placeholder_path;
use surjection_core::apply::render::{Detected, native_name};
use surjection_core::model::applied::Scope;
use surjection_core::model::server::{Server, Transport};
use surjection_core::server_input::{self, InputKind, Launch, suggest};
use surjection_core::store::Store;
use surjection_core::{CoreError, ErrorCode};

use super::diagnostics::logged;
use super::servers::{ClientChoice, ConvertedServer, ServerDraft, TransportKind, convert};
use super::{AppState, CmdResult, Core, blocking, run_blocking};

/// What the pasted or typed text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AnalyzedKind {
    Url,
    Snippet,
    Command,
    Repository,
    Folder,
    Unknown,
}

impl From<InputKind> for AnalyzedKind {
    fn from(kind: InputKind) -> Self {
        match kind {
            InputKind::Url => Self::Url,
            InputKind::Snippet => Self::Snippet,
            InputKind::Command => Self::Command,
            InputKind::Repository => Self::Repository,
            InputKind::Folder => Self::Folder,
            InputKind::Unknown => Self::Unknown,
        }
    }
}

/// A repository to hand to Install > MCP > Git (`review_mcp_git_source`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryInput {
    pub url: String,
}

/// A folder to hand to `review_mcp_local_source`: the token it is kept
/// under (the path never crosses IPC) and its placeholder form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FolderInput {
    pub token: String,
    pub placeholder: String,
}

/// A client entry, not managed by Surjection, that runs the same server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExistingEntry {
    pub client: String,
    pub client_name: String,
    /// The entry's name in the client file.
    pub entry_name: String,
    /// `user`, `project` or `project-local`.
    pub scope: String,
}

/// The Add dialog's detection result.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzedInput {
    pub kind: AnalyzedKind,
    /// `url` and `command`: the Form, with a suggested id free in the store
    /// and the default clients selected.
    pub draft: Option<ServerDraft>,
    /// `snippet`: the converted servers, as `convert_snippet` gives them
    /// (pasted secrets kept under their token).
    pub snippet: Option<Vec<ConvertedServer>>,
    pub repository: Option<RepositoryInput>,
    pub folder: Option<FolderInput>,
    /// `url` and `command`: client entries that already run it (offer
    /// Import instead).
    pub existing: Vec<ExistingEntry>,
    /// The detection result in English.
    pub message: String,
}

/// What "Check this address" found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AddressOutcome {
    Oauth,
    Token,
    Open,
    Unreachable,
    Unexpected,
    HostWaiting,
}

impl From<Outcome> for AddressOutcome {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::OAuth => Self::Oauth,
            Outcome::Token => Self::Token,
            Outcome::Open => Self::Open,
            Outcome::Unreachable => Self::Unreachable,
            Outcome::Unexpected => Self::Unexpected,
            Outcome::HostWaiting => Self::HostWaiting,
        }
    }
}

/// The OAuth side of an `oauth` outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AddressOAuth {
    pub authorization_server: String,
    /// Clients can register themselves (either way below).
    pub registration_supported: bool,
    /// Dynamic client registration (RFC 7591).
    pub dynamic_registration: bool,
    /// Client ID Metadata Documents.
    pub client_id_metadata_document: bool,
    /// The authorization server's metadata was read; otherwise the three
    /// flags above are `false` for "not known".
    pub registration_known: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AddressCheck {
    pub outcome: AddressOutcome,
    /// The host the check contacts (for `answer_address_check_host`).
    pub host: String,
    pub status: Option<u16>,
    pub oauth: Option<AddressOAuth>,
    pub detail: String,
}

/// A host answered for address checks (Settings).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AddressCheckHost {
    pub host: String,
    pub allowed: bool,
}

/// How a client signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SignInKind {
    Command,
    InClient,
    Connector,
    Unsupported,
}

impl From<CoreSignInKind> for SignInKind {
    fn from(kind: CoreSignInKind) -> Self {
        match kind {
            CoreSignInKind::Command => Self::Command,
            CoreSignInKind::InClient => Self::InClient,
            CoreSignInKind::Connector => Self::Connector,
            CoreSignInKind::Unsupported => Self::Unsupported,
        }
    }
}

/// One client's sign-in for a remote server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ClientSignIn {
    pub client: String,
    pub client_name: String,
    pub kind: SignInKind,
    /// The login command as typed in a terminal (`codex mcp login n8n`).
    pub command: Option<String>,
    pub steps: String,
    pub docs_url: Option<String>,
    /// The command and steps come from the client's documentation.
    pub verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunSignIn {
    pub started: bool,
    pub detail: String,
}

fn transport_kind(transport: Transport) -> TransportKind {
    TransportKind::from(transport)
}

fn scope_str(scope: Scope) -> &'static str {
    match scope {
        Scope::User => "user",
        Scope::Project => "project",
        Scope::ProjectLocal => "project-local",
    }
}

fn client_name(id: &str) -> String {
    adapter(id).map_or_else(|| id.to_owned(), |spec| spec.display_name.to_owned())
}

/// The store's server ids.
fn taken_ids(store: Option<&Store<'_>>) -> Result<Vec<String>, CoreError> {
    Ok(match store {
        Some(store) => store.servers()?.into_iter().map(|entry| entry.id).collect(),
        None => Vec::new(),
    })
}

fn unique_in(ids: &[String], base: &str) -> String {
    suggest::unique(base, |id| ids.iter().any(|taken| taken == id))
}

fn empty_draft(id: String, transport: Transport, clients: Vec<String>) -> ServerDraft {
    ServerDraft {
        id,
        display_name: None,
        description: None,
        transport: transport_kind(transport),
        command: None,
        args: Vec::new(),
        url: None,
        cwd: None,
        env: Vec::new(),
        headers: Vec::new(),
        clients: ClientChoice {
            all_detected: false,
            clients,
        },
        delivery: None,
        tools_allow: Vec::new(),
        tools_deny: Vec::new(),
    }
}

/// [`analyze_server_input`] without the folder token: the folder found
/// (its token is made by the command, which holds the app state).
pub fn analyze(core: &Core, text: &str) -> CmdResult<(AnalyzedInput, Option<PathBuf>)> {
    let analysis = server_input::analyze(text, &core.env, core.fs.as_ref());
    let mut out = AnalyzedInput {
        kind: analysis.kind.into(),
        draft: None,
        snippet: None,
        repository: None,
        folder: None,
        existing: Vec::new(),
        message: analysis.message.clone(),
    };
    match analysis.kind {
        InputKind::Url | InputKind::Command => {
            let store = core.open_store()?;
            let transport = analysis.transport.unwrap_or(Transport::Stdio);
            let ids = taken_ids(store.as_ref())?;
            let base = analysis
                .suggested_id
                .clone()
                .unwrap_or_else(|| suggest::FALLBACK_ID.to_owned());
            let ax = core.apply_env();
            let clients = server_input::default_clients(store.as_ref(), &ax, transport)?;
            let mut draft = empty_draft(unique_in(&ids, &base), transport, clients);
            draft.url.clone_from(&analysis.url);
            draft.command.clone_from(&analysis.command);
            draft.args.clone_from(&analysis.args);
            let launch = match (&analysis.url, &analysis.command) {
                (Some(url), _) => Launch::Url(url),
                (None, Some(command)) => Launch::Command(command, &analysis.args),
                (None, None) => unreachable!("an address or command has one"),
            };
            out.existing = server_input::existing_entries(store.as_ref(), &ax, launch)?
                .into_iter()
                .map(|entry| ExistingEntry {
                    client: entry.client.to_owned(),
                    client_name: client_name(entry.client),
                    entry_name: entry.name,
                    scope: scope_str(entry.scope).to_owned(),
                })
                .collect();
            out.draft = Some(draft);
        }
        InputKind::Snippet => out.snippet = Some(convert(core, text)?),
        InputKind::Repository => {
            out.repository = analysis
                .repository
                .clone()
                .map(|url| RepositoryInput { url });
        }
        InputKind::Folder => {
            out.folder = analysis.folder.as_ref().map(|path| FolderInput {
                token: String::new(),
                placeholder: placeholder_path(&core.env, path, None),
            });
        }
        InputKind::Unknown => {}
    }
    Ok((out, analysis.folder))
}

/// An id for `text` (a name, an address or a command), free in the store.
pub fn suggest_id(core: &Core, text: &str) -> CmdResult<String> {
    let store = core.open_store()?;
    Ok(unique_in(
        &taken_ids(store.as_ref())?,
        &suggest::suggest(text),
    ))
}

/// The clients a new server with `transport` is enabled for by default.
pub fn default_clients(core: &Core, transport: TransportKind) -> CmdResult<Vec<String>> {
    let store = core.open_store()?;
    Ok(server_input::default_clients(
        store.as_ref(),
        &core.apply_env(),
        transport.into(),
    )?)
}

/// "Check this address", after the host consent ([`AddressOutcome::HostWaiting`]
/// without it; nothing is sent then).
pub fn check_address(core: &Core, url: &str) -> CmdResult<AddressCheck> {
    let check = address_check::check(&core.env, core.fs.as_ref(), &core.home.state_dir(), url)?;
    Ok(AddressCheck {
        outcome: check.outcome.into(),
        host: check.host,
        status: check.status,
        oauth: check.oauth.map(|oauth| AddressOAuth {
            registration_supported: oauth.registration_supported(),
            authorization_server: oauth.authorization_server,
            dynamic_registration: oauth.dynamic_registration,
            client_id_metadata_document: oauth.client_id_metadata_document,
            registration_known: oauth.registration_known,
        }),
        detail: check.detail,
    })
}

pub fn address_hosts(core: &Core) -> CmdResult<Vec<AddressCheckHost>> {
    Ok(
        address_check::hosts(core.fs.as_ref(), &core.home.state_dir())?
            .into_iter()
            .map(|(host, allowed)| AddressCheckHost { host, allowed })
            .collect(),
    )
}

/// A remote server in the store and the clients it is written for here.
fn remote_server(core: &Core, id: &str) -> CmdResult<Option<(Server, Vec<String>)>> {
    let store = core.open_store()?;
    let doc = store
        .as_ref()
        .map(|store| store.server(id))
        .transpose()?
        .flatten()
        .ok_or_else(|| {
            CoreError::new(ErrorCode::NotFound, format!("server {id:?} does not exist"))
        })?;
    let server = doc.value().clone();
    let remote = matches!(
        server.body.transport,
        Some(Transport::Http | Transport::Sse)
    ) || (server.body.transport.is_none() && server.body.url.is_some());
    if !remote {
        return Ok(None);
    }
    let cached = core.plan()?;
    let cx = core.apply_env().render_cx(cached.memory());
    let clients = Detected::default().system_clients(&cx, cached.desired(), &server);
    Ok(Some((server, clients)))
}

/// Each client's sign-in for remote server `id` (the clients it is
/// written for on this machine); empty for a local (stdio) server.
pub fn sign_ins(core: &Core, id: &str) -> CmdResult<Vec<ClientSignIn>> {
    let Some((server, clients)) = remote_server(core, id)? else {
        return Ok(Vec::new());
    };
    Ok(clients
        .iter()
        .filter_map(|client| adapter(client))
        .map(|spec| {
            let name = native_name(&server, spec.id);
            let how = SignIn::for_entry(spec, &name);
            let os = core.os();
            ClientSignIn {
                client: spec.id.to_owned(),
                client_name: spec.display_name.to_owned(),
                kind: how.kind.into(),
                // Shown to copy even when the name keeps it from running here.
                command: how.command_text(&name, os),
                steps: how.steps_for(spec.display_name, &name, os),
                docs_url: how.docs_url.map(str::to_owned),
                verified: how.verified,
            }
        })
        .collect())
}

/// Starts `client`'s login command for remote server `id` (see
/// [`sign_in::start`]); `started: false` with the reason when the client
/// has none here or its program is not on `PATH`.
pub fn run_sign_in(core: &Core, id: &str, client: &str) -> CmdResult<RunSignIn> {
    let Some((server, clients)) = remote_server(core, id)? else {
        return Ok(RunSignIn {
            started: false,
            detail: format!("{id} is a local server: there is nothing to sign in to"),
        });
    };
    let spec = adapter(client)
        .filter(|spec| clients.iter().any(|c| c == spec.id))
        .ok_or_else(|| {
            CoreError::new(
                ErrorCode::NotFound,
                format!("{id} is not enabled for {client} on this machine"),
            )
        })?;
    let name = native_name(&server, spec.id);
    match sign_in::start(
        &core.env,
        core.fs.as_ref(),
        spec,
        &name,
        sign_in::SIGN_IN_TIMEOUT,
    ) {
        Ok(started) => Ok(RunSignIn {
            started: true,
            detail: format!(
                "Started `{}`. Finish signing in in your browser.",
                started.command_line
            ),
        }),
        Err(err) if err.code() == ErrorCode::NotFound => Ok(RunSignIn {
            started: false,
            detail: err.message().to_owned(),
        }),
        Err(err) => Err(err.into()),
    }
}

/// What the Add dialog's text is (#47): a remote address (with a draft),
/// a snippet (converted, as `convert_snippet`), a command (with a draft),
/// a repository or a folder (to hand off), or nothing recognized.
#[tauri::command]
#[specta::specta]
pub async fn analyze_server_input(
    state: tauri::State<'_, AppState>,
    text: String,
) -> CmdResult<AnalyzedInput> {
    logged("analyze_server_input", async {
        let (mut analyzed, folder) = run_blocking(&state, move |core| analyze(core, &text)).await?;
        if let (Some(path), Some(input)) = (folder, analyzed.folder.as_mut()) {
            input.token = state.remember_typed_folder(path);
        }
        Ok(analyzed)
    })
    .await
}

/// A server id for a name, an address or a command, free in the store
/// (the same rule as `surject server add`).
#[tauri::command]
#[specta::specta]
pub async fn suggest_server_id(
    state: tauri::State<'_, AppState>,
    name_or_url_or_command: String,
) -> CmdResult<String> {
    blocking(&state, "suggest_server_id", move |core| {
        suggest_id(core, &name_or_url_or_command)
    })
    .await
}

/// The detected clients that can run `transport` (a new server's default).
#[tauri::command]
#[specta::specta]
pub async fn default_clients_for(
    state: tauri::State<'_, AppState>,
    transport: TransportKind,
) -> CmdResult<Vec<String>> {
    blocking(&state, "default_clients_for", move |core| {
        default_clients(core, transport)
    })
    .await
}

/// "Check this address" (#47).
#[tauri::command]
#[specta::specta]
pub async fn check_server_address(
    state: tauri::State<'_, AppState>,
    url: String,
) -> CmdResult<AddressCheck> {
    blocking(&state, "check_server_address", move |core| {
        check_address(core, &url)
    })
    .await
}

/// Records the answer for `host` (machine-local).
#[tauri::command]
#[specta::specta]
pub async fn answer_address_check_host(
    state: tauri::State<'_, AppState>,
    host: String,
    allow: bool,
) -> CmdResult<()> {
    blocking(&state, "answer_address_check_host", move |core| {
        Ok(address_check::answer_host(
            core.fs.as_ref(),
            &core.home.state_dir(),
            &host,
            allow,
        )?)
    })
    .await
}

/// The answered hosts (Settings).
#[tauri::command]
#[specta::specta]
pub async fn address_check_hosts(
    state: tauri::State<'_, AppState>,
) -> CmdResult<Vec<AddressCheckHost>> {
    blocking(&state, "address_check_hosts", address_hosts).await
}

/// Forgets the answer for `host`: the next check asks again.
#[tauri::command]
#[specta::specta]
pub async fn clear_address_check_host(
    state: tauri::State<'_, AppState>,
    host: String,
) -> CmdResult<()> {
    blocking(&state, "clear_address_check_host", move |core| {
        Ok(address_check::clear_host(
            core.fs.as_ref(),
            &core.home.state_dir(),
            &host,
        )?)
    })
    .await
}

/// Each client's sign-in for a remote server (its details).
#[tauri::command]
#[specta::specta]
pub async fn client_sign_in(
    state: tauri::State<'_, AppState>,
    server_id: String,
) -> CmdResult<Vec<ClientSignIn>> {
    blocking(&state, "client_sign_in", move |core| {
        sign_ins(core, &server_id)
    })
    .await
}

/// Runs a client's login command for a remote server, without waiting.
#[tauri::command]
#[specta::specta]
pub async fn run_client_sign_in(
    state: tauri::State<'_, AppState>,
    server_id: String,
    client: String,
) -> CmdResult<RunSignIn> {
    blocking(&state, "run_client_sign_in", move |core| {
        run_sign_in(core, &server_id, &client)
    })
    .await
}
