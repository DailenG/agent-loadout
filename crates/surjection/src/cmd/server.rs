//! `surject server ls|show|add|edit|enable|disable|rm|update|checkout`
//! (SPEC 14). Every change is one store commit; `rm` with several ids is
//! one commit too. In instant mode (the default, SPEC 8.7) the change is
//! applied in that same commit. `enable` and `disable` with `--project`
//! edit the project's manifest instead (one commit that mirrors, trusts
//! and applies it, as the app's project pills do).
//!
//! `add --from` drafts servers from a git repository or a local folder
//! (#5): nothing runs while drafting; saving goes through the source trust
//! prompt (or `--trust-source`) and the built-in scan (`--allow-dangerous`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::builder::PossibleValuesParser;
use clap::{ArgGroup, Args, Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::io::IsTerminal as _;
use surjection_core::address_check::{self, AddressCheck, HostConsent, Outcome};
use surjection_core::apply::import::unrelease_clients;
use surjection_core::apply::render::{DesiredState, Detected};
use surjection_core::apply::{ApplyReport, Touched};
use surjection_core::catalog;
use surjection_core::layering::project_servers::{ServerEdit, edit_server};
use surjection_core::layering::projects::load_project;
use surjection_core::layering::{
    EntryBody, EntryLayer, LOCAL_FILE, ManifestFile, Project, SHARED_FILE, TrustStore,
    project_entries, trust_required,
};
use surjection_core::mcp_source::{self, Draft, Pick, ResolveRequest, Resolved};
use surjection_core::model::clients::{ClientSelection, KNOWN_CLIENTS, toggle_clients};
use surjection_core::model::ids::{self, IdKind};
use surjection_core::model::project::ProjectServer;
use surjection_core::model::server::{Enable, Meta, Server, ServerSource, Transport};
use surjection_core::remote::git::{IDLE_TIMEOUT, SystemRunner};
use surjection_core::scan::ScanReport;
use surjection_core::server_input::{self, suggest};
use surjection_core::skills::install::{Decisions, FileChange, Source, UpdateStatus};
use surjection_core::skills::{LinkKind, SkillsEnv};
use surjection_core::sources::SourceRef;
use surjection_core::store::{
    CommitId, Machine, Operation, ServerEntry, Store, StoreRead, server_path,
};
use surjection_core::{CoreError, ErrorCode};

use super::skills::{print_scan, scan_json};
use super::source::{Answer, Answers, TrustSourceArg, cancelled};
use super::{
    Context, EXIT_SCAN_BLOCKED, JSON_SCHEMA, apply_exit_code, error_json, instant_apply, path_json,
    print_json, print_report, report_json, report_warnings,
};

static RUNNER: SystemRunner = SystemRunner {
    idle_timeout: IDLE_TIMEOUT,
};

#[derive(Debug, Args)]
pub struct ServerArgs {
    #[command(subcommand)]
    command: ServerCommand,
}

#[derive(Debug, Subcommand)]
enum ServerCommand {
    /// List servers.
    Ls,
    /// Print a server definition.
    Show {
        /// Server id.
        id: String,
    },
    /// Add a server, or (--from) draft servers from a git repository or
    /// a local folder.
    Add(Box<AddArgs>),
    /// Change fields of a server: what is given replaces what the file
    /// has; everything else (comments and other keys too) stays.
    Edit(Box<EditArgs>),
    /// Enable a server for clients: at user scope, or with --project in
    /// the project's private manifest (--shared: its shared one).
    Enable(SwitchArgs),
    /// Disable a server for clients: at user scope, or with --project in
    /// the project's private manifest (--shared: its shared one).
    Disable(SwitchArgs),
    /// Remove servers; several ids make one commit.
    Rm {
        /// Server ids.
        #[arg(required = true)]
        ids: Vec<String>,
    },
    /// Check what a remote server asks for before it answers: OAuth
    /// sign-in, a token, or nothing. Sends one unauthenticated MCP request
    /// to its host (and, for OAuth, reads the public metadata the MCP
    /// authorization specification defines), only for a host you allowed.
    Check(CheckArgs),
    /// Update servers added with --from (all, or ID) to what their source
    /// gives now; --check only reports.
    Update {
        id: Option<String>,
        /// Report available updates; change nothing.
        #[arg(long)]
        check: bool,
        /// Answer the source trust prompt up front (see `server add`).
        #[arg(
            long,
            value_enum,
            value_name = "ONCE|REPO|OWNER|HOST",
            num_args = 0..=1,
            default_missing_value = "once",
            conflicts_with = "check"
        )]
        trust_source: Option<TrustSourceArg>,
        /// Update even when the built-in scan finds dangerous content.
        #[arg(long, conflicts_with = "check")]
        allow_dangerous: bool,
    },
    /// Re-create or bring up to date this machine's checkout of a server
    /// added with --from that runs from its repository
    /// (`SURJECTION_HOME/servers/<ID>`), at the commit its file names. The
    /// same gates as `add --from`: source trust, then the scan.
    Checkout {
        id: String,
        /// Answer the source trust prompt up front (see `server add`).
        #[arg(
            long,
            value_enum,
            value_name = "ONCE|REPO|OWNER|HOST",
            num_args = 0..=1,
            default_missing_value = "once"
        )]
        trust_source: Option<TrustSourceArg>,
        /// Check out even when the built-in scan finds dangerous content.
        #[arg(long)]
        allow_dangerous: bool,
    },
}

#[derive(Debug, Args)]
struct AddArgs {
    /// Server id: 1 to 64 characters from a-z, 0-9, '.', '_', '-'. Or the
    /// address of a remote server (https://...): its id is then made from
    /// the address, as without an id for --url or a command after `--`.
    /// With --from: the id of the one draft saved [default: from its name].
    #[arg(required_unless_present_any = ["from", "url", "command"], value_name = "ID|URL")]
    id: Option<String>,
    /// Endpoint of an http or sse server.
    #[arg(long)]
    url: Option<String>,
    /// Transport [default: stdio; for an address, sse when its path ends in
    /// /sse, else http].
    #[arg(long, value_enum)]
    transport: Option<TransportArg>,
    /// Environment variable of a stdio server; the value may be a reference
    /// such as ${secret:ALIAS} and is never a secret itself.
    #[arg(long = "env", value_name = "KEY=VALUE", value_parser = parse_pair)]
    env: Vec<(String, String)>,
    /// HTTP header of an http or sse server; the value may hold references.
    #[arg(long = "header", value_name = "NAME=VALUE", value_parser = parse_pair)]
    headers: Vec<(String, String)>,
    /// Working directory of a stdio server.
    #[arg(long)]
    cwd: Option<String>,
    #[arg(long)]
    display_name: Option<String>,
    #[arg(long)]
    description: Option<String>,
    /// Tag (repeatable).
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<String>,
    /// Enable at system scope for this client (repeatable) [default: the
    /// detected clients that can run the server's transport].
    #[arg(
        long = "client",
        value_name = "CLIENT",
        conflicts_with = "all_detected"
    )]
    clients: Vec<String>,
    /// Enable at system scope for every detected client.
    #[arg(long)]
    all_detected: bool,
    /// Enable for no client (the server is only defined).
    #[arg(long, conflicts_with_all = ["clients", "all_detected"])]
    no_clients: bool,
    /// Command and arguments of a stdio server, after `--`.
    #[arg(last = true, value_name = "COMMAND")]
    command: Vec<String>,
    /// Draft servers from a git repository (https, ssh, file://, a bare
    /// repository) or a local folder: server.json, an MCPB manifest.json,
    /// committed client configs, or the repository as a package. Or from
    /// a catalog entry: catalog:<SOURCE>/<ID> (`surject catalog search`).
    #[arg(
        long,
        value_name = "GIT-URL|PATH|catalog:SOURCE/ID",
        conflicts_with_all = ["url", "transport", "env", "headers", "cwd", "command"]
    )]
    from: Option<String>,
    /// Folder inside the git repository.
    #[arg(long, requires = "from")]
    path: Option<String>,
    /// Branch, tag or commit of the git repository; for a registry
    /// catalog entry, the version (pins it: updates do not follow).
    #[arg(long = "ref", value_name = "REF", requires = "from")]
    git_ref: Option<String>,
    /// The draft to save, by key or id (repeatable) [default: the only
    /// draft].
    #[arg(long = "pick", value_name = "KEY|ID", requires = "from")]
    picks: Vec<String>,
    /// Save every draft.
    #[arg(long, requires = "from", conflicts_with = "picks")]
    all: bool,
    /// List the drafts, their inputs and scan findings; save nothing (the
    /// clone is removed).
    #[arg(long, requires = "from")]
    dry_run: bool,
    /// Answer the source trust prompt up front: once (this save only), or
    /// always for the repo, its owner or its host. Only for a source you
    /// trust: a server drafted from it runs its commands. --yes never
    /// answers the trust prompt.
    #[arg(
        long,
        value_enum,
        value_name = "ONCE|REPO|OWNER|HOST",
        num_args = 0..=1,
        default_missing_value = "once",
        requires = "from"
    )]
    trust_source: Option<TrustSourceArg>,
    /// Save even when the built-in scan finds dangerous content (review
    /// the findings first, with --dry-run).
    #[arg(long, requires = "from")]
    allow_dangerous: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum TransportArg {
    Stdio,
    Http,
    Sse,
}

impl From<TransportArg> for Transport {
    fn from(arg: TransportArg) -> Self {
        match arg {
            TransportArg::Stdio => Transport::Stdio,
            TransportArg::Http => Transport::Http,
            TransportArg::Sse => Transport::Sse,
        }
    }
}

#[derive(Debug, Args)]
#[command(
    group(ArgGroup::new("change").required(true).multiple(true)),
    override_usage = "surject server edit [OPTIONS] <ID> [-- <COMMAND>...]"
)]
struct EditArgs {
    /// Server id.
    id: String,
    /// Endpoint of an http or sse server.
    #[arg(long, group = "change")]
    url: Option<String>,
    /// Transport [default: as it is; http when --url is given to a stdio
    /// server, stdio when a command is given to an http or sse server].
    /// Switching drops the other transport's fields.
    #[arg(long, value_enum, group = "change")]
    transport: Option<TransportArg>,
    /// Set an environment variable of a stdio server (repeatable); the
    /// value may be a reference such as ${secret:ALIAS} and is never a
    /// secret itself.
    #[arg(long = "env", value_name = "KEY=VALUE", value_parser = parse_pair, group = "change")]
    env: Vec<(String, String)>,
    /// Set an HTTP header of an http or sse server (repeatable); the value
    /// may hold references.
    #[arg(
        long = "header",
        value_name = "NAME=VALUE",
        value_parser = parse_pair,
        group = "change"
    )]
    headers: Vec<(String, String)>,
    /// Working directory of a stdio server.
    #[arg(long, group = "change", conflicts_with = "clear_cwd")]
    cwd: Option<String>,
    /// Name shown instead of the id; empty removes it.
    #[arg(long, group = "change")]
    display_name: Option<String>,
    /// One-line description; empty removes it.
    #[arg(long, group = "change")]
    description: Option<String>,
    /// Tag (repeatable); replaces the server's tags.
    #[arg(long = "tag", value_name = "TAG", group = "change")]
    tags: Vec<String>,
    /// Remove an environment variable (repeatable).
    #[arg(long = "unset-env", value_name = "KEY", group = "change")]
    unset_env: Vec<String>,
    /// Remove an HTTP header (repeatable).
    #[arg(long = "unset-header", value_name = "NAME", group = "change")]
    unset_headers: Vec<String>,
    /// Remove the working directory.
    #[arg(long, group = "change")]
    clear_cwd: bool,
    /// New command and arguments of a stdio server, after `--`.
    #[arg(last = true, value_name = "COMMAND", group = "change")]
    command: Vec<String>,
}

#[derive(Debug, Args)]
struct SwitchArgs {
    /// Server id (with --project: the server's name in the manifests).
    id: String,
    /// Client id (repeatable).
    #[arg(
        long = "client",
        value_name = "CLIENT",
        required = true,
        value_parser = client_ids()
    )]
    clients: Vec<String>,
    /// A folder in a project: edit the project's manifest instead of the
    /// store server (the project must be trusted as it is).
    #[arg(long, value_name = "PATH")]
    project: Option<PathBuf>,
    /// With --project: write the shared `.surjection/project.toml` instead of
    /// the private `.surjection/project.local.toml`.
    #[arg(long, requires = "project")]
    shared: bool,
}

#[derive(Debug, Args)]
struct CheckArgs {
    /// A server id (its address is checked) or an address (https://...).
    #[arg(value_name = "ID|URL")]
    target: String,
    /// Allow the address's host for address checks on this machine
    /// without asking (for scripts); the answer is remembered.
    #[arg(long)]
    allow_host: bool,
}

/// `--client` values: the known client ids.
fn client_ids() -> PossibleValuesParser {
    PossibleValuesParser::new(KNOWN_CLIENTS.iter().map(|client| client.id))
}

fn parse_pair(text: &str) -> Result<(String, String), String> {
    match text.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_owned(), value.to_owned())),
        _ => Err(format!("expected KEY=VALUE, got {text:?}")),
    }
}

/// `add`, `edit`, `enable`, `disable` and `rm` exit like `surject apply`
/// when their instant apply left entries blocked (5), unresolved (4) or a
/// file failed (1); the store edit itself is committed either way.
pub fn run(ctx: &Context, args: &ServerArgs) -> Result<u8, CoreError> {
    // Temporary clones a crash or an interrupted prompt left behind.
    mcp_source::sweep_temp_clones(&sx(ctx), std::time::Duration::from_secs(60 * 60));
    match &args.command {
        ServerCommand::Ls => list(ctx).map(|()| 0),
        ServerCommand::Show { id } => show(ctx, id).map(|()| 0),
        ServerCommand::Add(args) if args.from.is_some() => add_from(ctx, args),
        ServerCommand::Add(args) => add(ctx, args),
        ServerCommand::Edit(args) => edit(ctx, args),
        ServerCommand::Enable(args) => switch(ctx, args, true),
        ServerCommand::Disable(args) => switch(ctx, args, false),
        ServerCommand::Rm { ids } => remove(ctx, ids),
        ServerCommand::Check(args) => check(ctx, args),
        ServerCommand::Update {
            id,
            check,
            trust_source,
            allow_dangerous,
        } => update(ctx, id.as_deref(), *check, *trust_source, *allow_dangerous),
        ServerCommand::Checkout {
            id,
            trust_source,
            allow_dangerous,
        } => checkout(ctx, id, *trust_source, *allow_dangerous),
    }
}

fn sx(ctx: &Context) -> SkillsEnv<'_> {
    SkillsEnv {
        env: &ctx.env,
        fs: ctx.fs(),
        home: &ctx.home,
        registry: ctx.apply_env().registry,
        runner: &RUNNER,
        link_kind: LinkKind::Junction,
    }
}

fn list(ctx: &Context) -> Result<(), CoreError> {
    let store = ctx.open_store()?;
    let entries = match &store {
        Some(store) => store.servers()?,
        None => Vec::new(),
    };
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "servers": entries.iter().map(entry_json).collect::<Vec<_>>(),
        }));
        return Ok(());
    }
    if entries.is_empty() {
        println!("No servers.");
        if store.is_none() {
            println!("{}", super::NO_STORE_HINT);
        }
        return Ok(());
    }
    let rows: Vec<[String; 4]> = entries.iter().map(entry_row).collect();
    let header = [
        "ID".to_owned(),
        "TRANSPORT".to_owned(),
        "TARGET".to_owned(),
        "CLIENTS".to_owned(),
    ];
    let widths: Vec<usize> = (0..3)
        .map(|column| {
            rows.iter()
                .chain([&header])
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    for row in [&header].into_iter().chain(&rows) {
        println!(
            "{:<w0$}  {:<w1$}  {:<w2$}  {}",
            row[0],
            row[1],
            row[2],
            row[3],
            w0 = widths[0],
            w1 = widths[1],
            w2 = widths[2],
        );
    }
    Ok(())
}

fn entry_row(entry: &ServerEntry) -> [String; 4] {
    match &entry.document {
        Ok(doc) => {
            let server = doc.value();
            let body = &server.body;
            let target = match (&body.url, &body.command) {
                (Some(url), _) => url.clone(),
                (None, Some(command)) => std::iter::once(command)
                    .chain(body.args.iter().flatten())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" "),
                (None, None) => String::new(),
            };
            let clients = match server.enable.as_ref().and_then(|e| e.clients.as_ref()) {
                Some(ClientSelection::AllDetected) => "all-detected".to_owned(),
                Some(ClientSelection::List(ids)) => ids.join(", "),
                None => String::new(),
            };
            [
                entry.id.clone(),
                body.transport.map_or("", Transport::as_str).to_owned(),
                target,
                clients,
            ]
        }
        Err(err) => [
            entry.id.clone(),
            "invalid".to_owned(),
            format!("error[{}]: {}", err.code(), err.message()),
            String::new(),
        ],
    }
}

fn entry_json(entry: &ServerEntry) -> Value {
    match &entry.document {
        Ok(doc) => {
            let server = doc.value();
            let body = &server.body;
            let clients = match server.enable.as_ref().and_then(|e| e.clients.as_ref()) {
                Some(selection) => serde_json::to_value(selection).unwrap_or(Value::Null),
                None => Value::Null,
            };
            json!({
                "id": entry.id,
                "valid": true,
                "display_name": body.display_name,
                "transport": body.transport.map(Transport::as_str),
                "command": body.command,
                "args": body.args,
                "url": body.url,
                "clients": clients,
            })
        }
        Err(err) => json!({
            "id": entry.id,
            "valid": false,
            "error": error_json(err),
        }),
    }
}

fn show(ctx: &Context, id: &str) -> Result<(), CoreError> {
    ids::check(IdKind::Server, id)?;
    let store = ctx.open_store()?.ok_or_else(|| not_found(id))?;
    if ctx.json {
        let doc = store.server(id)?.ok_or_else(|| not_found(id))?;
        let server = serde_json::to_value(doc.value()).map_err(|err| {
            CoreError::new(
                ErrorCode::InvalidValue,
                format!("cannot render JSON: {err}"),
            )
        })?;
        print_json(&json!({ "schema": JSON_SCHEMA, "server": server }));
    } else {
        let relative = surjection_core::store::server_path(id)?;
        let text = store
            .read_to_string(&relative)?
            .ok_or_else(|| not_found(id))?;
        print!("{text}");
    }
    Ok(())
}

fn add(ctx: &Context, args: &AddArgs) -> Result<u8, CoreError> {
    let (given_id, url) = id_and_url(args)?;
    // An address's path names its transport (`/sse`), as in the app.
    let transport = match (args.transport, &url) {
        (Some(transport), _) => Transport::from(transport),
        (None, Some(url)) => server_input::transport_from_url(url),
        (None, None) => Transport::Stdio,
    };
    let ax = ctx.apply_env();
    let (id, selection) = {
        let store = ctx.open_store()?;
        let id = match given_id {
            Some(id) => id,
            None => inferred_id(store.as_ref(), url.as_deref(), &args.command)?,
        };
        let selection = match clients(args) {
            ClientsArg::Given(selection) => selection,
            ClientsArg::Default => {
                let ids = server_input::default_clients(store.as_ref(), &ax, transport)?;
                (!ids.is_empty()).then_some(ClientSelection::List(ids))
            }
        };
        (id, selection)
    };
    let server = build_server(&id, url.as_deref(), transport, args, selection.clone());
    // Checked before the store is opened, so a bad definition creates nothing.
    let diagnostics = server.validate(Some(&id));
    if let Some(err) = diagnostics.first_error(None) {
        return Err(err);
    }
    report_warnings(diagnostics.warnings());

    let store = ctx.open_store_for_change()?;
    let operation =
        Operation::new("server.add", format!("server: add {id}")).entity(format!("server/{id}"));
    let committed = store.transaction(operation, |tx| {
        tx.add_server(server)?;
        instant_apply(tx, &ax, &Touched::Servers(vec![id.clone()]))
    })?;
    let report = committed.value;
    let commit = committed.commit.as_ref().map(|commit| commit.to_string());
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "server": id,
            "clients": selection_json(selection.as_ref()),
            "commit": commit,
            "apply": report.as_ref().map(|r| report_json(r, committed.commit.as_ref())),
        }));
    } else {
        println!(
            "Added server {id} (commit {}).",
            committed.commit.as_ref().map_or("none", |c| c.short())
        );
        match &selection {
            Some(ClientSelection::List(ids)) => println!("Enabled for: {}.", ids.join(", ")),
            Some(ClientSelection::AllDetected) => println!("Enabled for every detected client."),
            None => println!(
                "Not enabled for any client yet; run `{} server enable {id} --client <CLIENT>`.",
                surjection_core::brand::BIN_NAME
            ),
        }
        if let Some(report) = &report {
            print_report(report, committed.commit.as_ref());
        }
    }
    Ok(report.as_ref().map_or(0, apply_exit_code))
}

fn build_server(
    id: &str,
    url: Option<&str>,
    transport: Transport,
    args: &AddArgs,
    clients: Option<ClientSelection>,
) -> Server {
    let map = |pairs: &[(String, String)]| {
        (!pairs.is_empty()).then(|| pairs.iter().cloned().collect::<BTreeMap<_, _>>())
    };
    let mut server = Server::new(id.to_owned());
    let body = &mut server.body;
    body.transport = Some(transport);
    body.command = args.command.first().cloned();
    body.args = (args.command.len() > 1).then(|| args.command[1..].to_vec());
    body.url = url.map(str::to_owned);
    body.cwd = args.cwd.clone();
    body.env = map(&args.env);
    body.headers = map(&args.headers);
    body.display_name = args.display_name.clone();
    body.description = args.description.clone();
    body.tags = (!args.tags.is_empty()).then(|| args.tags.clone());
    body.meta = Some(Meta {
        origin: Some("manual".to_owned()),
        ..Meta::default()
    });
    server.enable = clients.map(|clients| Enable {
        clients: Some(clients),
        ..Enable::default()
    });
    server
}

/// Which clients `add` enables the server for.
enum ClientsArg {
    /// `--client`, `--all-detected` or `--no-clients` (`None`).
    Given(Option<ClientSelection>),
    /// Nothing given: the detected clients that can run the transport.
    Default,
}

/// The `--client`/`--all-detected`/`--no-clients` choice.
fn clients(args: &AddArgs) -> ClientsArg {
    if args.no_clients {
        ClientsArg::Given(None)
    } else if args.all_detected {
        ClientsArg::Given(Some(ClientSelection::AllDetected))
    } else if !args.clients.is_empty() {
        ClientsArg::Given(Some(ClientSelection::List(args.clients.clone())))
    } else {
        ClientsArg::Default
    }
}

/// Whether `text` is an `http(s)://` address (a positional address).
fn is_address(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// The id and the address `add` was given: a positional address is the
/// URL (its id is inferred), else the positional is the id.
fn id_and_url(args: &AddArgs) -> Result<(Option<String>, Option<String>), CoreError> {
    match (&args.id, &args.url) {
        (Some(text), _) if server_input::repository_url(text).is_some() => Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!("{text} looks like a repository; use --from {text}"),
        )),
        (None, Some(url)) if server_input::repository_url(url).is_some() => Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!("{url} looks like a repository; use --from {url}"),
        )),
        (Some(text), None) if is_address(text) => Ok((None, Some(text.clone()))),
        (Some(text), Some(_)) if is_address(text) => Err(CoreError::new(
            ErrorCode::InvalidValue,
            "the address is given twice (as the first argument and as --url); give it once",
        )),
        (id, url) => Ok((id.clone(), url.clone())),
    }
}

/// The id an address or command suggests, made unique among the store's
/// servers (`-2`, `-3`, ...), as the app's Add dialog does.
fn inferred_id(
    store: Option<&Store<'_>>,
    url: Option<&str>,
    command: &[String],
) -> Result<String, CoreError> {
    let base = match url {
        Some(url) => suggest::from_url(url),
        None => suggest::from_command(command),
    }
    .ok_or_else(|| {
        CoreError::new(
            ErrorCode::InvalidValue,
            "no server id given, and none can be made from the address or command; give one",
        )
    })?;
    let taken: Vec<String> = match store {
        Some(store) => store.servers()?.into_iter().map(|entry| entry.id).collect(),
        None => Vec::new(),
    };
    Ok(suggest::unique(&base, |id| taken.iter().any(|t| t == id)))
}

fn remove(ctx: &Context, ids: &[String]) -> Result<u8, CoreError> {
    let mut unique: Vec<String> = Vec::new();
    for id in ids {
        ids::check(IdKind::Server, id)?;
        if !unique.contains(id) {
            unique.push(id.clone());
        }
    }
    let store = ctx.open_store()?.ok_or_else(|| not_found(&unique[0]))?;
    let summary = match unique.as_slice() {
        [one] => format!("server: remove {one}"),
        many => format!(
            "server: remove {} servers ({})",
            many.len(),
            many.join(", ")
        ),
    };
    let operation = unique
        .iter()
        .fold(Operation::new("server.remove", summary), |operation, id| {
            operation.entity(format!("server/{id}"))
        });
    let ax = ctx.apply_env();
    let sx = sx(ctx);
    // Machine-local checkouts of servers added with --from go with them:
    // moved aside under the store lock, deleted once the removal commits.
    let mut removal = None;
    let result = store.transaction(operation, |tx| {
        unique.iter().try_for_each(|id| tx.remove_server(id))?;
        removal = Some(mcp_source::CheckoutRemoval::begin(&sx, &unique)?);
        instant_apply(tx, &ax, &Touched::Servers(unique.clone()))
    });
    if let Some(removal) = removal {
        removal.finish(sx.fs, result.is_ok());
    }
    let committed = result?;
    let report = committed.value;
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "servers": unique,
            "commit": committed.commit.as_ref().map(|commit| commit.to_string()),
            "apply": report.as_ref().map(|r| report_json(r, committed.commit.as_ref())),
        }));
    } else {
        println!(
            "Removed server {} (commit {}).",
            unique.join(", "),
            committed.commit.as_ref().map_or("none", |c| c.short())
        );
        if let Some(report) = &report {
            print_report(report, committed.commit.as_ref());
        }
    }
    Ok(report.as_ref().map_or(0, apply_exit_code))
}

/// `surject server edit`: the fields given replace the file's, everything
/// else stays (the file is edited in place, as the app's Form save does).
fn edit(ctx: &Context, args: &EditArgs) -> Result<u8, CoreError> {
    let id = args.id.as_str();
    ids::check(IdKind::Server, id)?;
    let store = ctx.open_store()?.ok_or_else(|| not_found(id))?;
    let mut doc = store.server(id)?.ok_or_else(|| not_found(id))?;
    apply_edit(doc.value_mut(), args)?;
    let diagnostics = doc.value().validate(Some(id));
    if let Some(err) = diagnostics.first_error(None) {
        return Err(err);
    }
    report_warnings(diagnostics.warnings());
    let text = doc.to_text()?;
    drop(store);

    let store = ctx.open_store_for_change()?;
    let operation = Operation::new("server.update", format!("server: update {id}"))
        .entity(format!("server/{id}"));
    let ax = ctx.apply_env();
    let committed = store.transaction(operation, |tx| {
        tx.write(&server_path(id)?, text)?;
        instant_apply(tx, &ax, &Touched::Servers(vec![id.to_owned()]))
    })?;
    Ok(print_change(
        ctx,
        &format!("Updated server {id}"),
        json!({"schema": JSON_SCHEMA, "server": id}),
        committed.commit.as_ref(),
        committed.value.as_ref(),
    ))
}

/// Writes `args` into `server`. A transport switch first drops the other
/// transport's fields (`command`, `args`, `cwd`, `env` for http and sse;
/// `url`, `headers` for stdio), as the app's Form does.
fn apply_edit(server: &mut Server, args: &EditArgs) -> Result<(), CoreError> {
    let both = |set: &[(String, String)], unset: &[String], what: &str| match unset
        .iter()
        .find(|key| set.iter().any(|(name, _)| name == *key))
    {
        Some(key) => Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!("{what} {key:?} is both set and unset"),
        )),
        None => Ok(()),
    };
    both(&args.env, &args.unset_env, "environment variable")?;
    both(&args.headers, &args.unset_headers, "header")?;

    let id = server.id.clone();
    let body = &mut server.body;
    let remote =
        |transport: Option<Transport>| matches!(transport, Some(Transport::Http | Transport::Sse));
    let before = body.transport;
    let transport = match args.transport {
        Some(arg) => Some(arg.into()),
        None if args.url.is_some() && !remote(before) => Some(Transport::Http),
        None if !args.command.is_empty() && remote(before) => Some(Transport::Stdio),
        None => before,
    };
    if transport != before {
        if remote(transport) {
            body.command = None;
            body.args = None;
            body.cwd = None;
            body.env = None;
        } else {
            body.url = None;
            body.headers = None;
        }
    }
    body.transport = transport;
    if let Some((command, rest)) = args.command.split_first() {
        body.command = Some(command.clone());
        body.args = (!rest.is_empty()).then(|| rest.to_vec());
    }
    if let Some(url) = &args.url {
        body.url = Some(url.clone());
    }
    if let Some(cwd) = &args.cwd {
        body.cwd = Some(cwd.clone());
    } else if args.clear_cwd {
        body.cwd = None;
    }
    edit_map(&mut body.env, &args.env, &args.unset_env, |key| {
        format!("server {id:?} has no environment variable {key:?}")
    })?;
    edit_map(
        &mut body.headers,
        &args.headers,
        &args.unset_headers,
        |key| format!("server {id:?} has no header {key:?}"),
    )?;
    // Trimmed, and empty text removes the key, as the app's Form does.
    let text = |value: &str| Some(value.trim().to_owned()).filter(|value| !value.is_empty());
    if let Some(name) = &args.display_name {
        body.display_name = text(name);
    }
    if let Some(description) = &args.description {
        body.description = text(description);
    }
    if !args.tags.is_empty() {
        body.tags = Some(args.tags.clone());
    }
    Ok(())
}

/// Sets the keys of `set` and removes those of `unset` (each must be
/// there: `missing` says why not); an empty map is removed.
fn edit_map(
    map: &mut Option<BTreeMap<String, String>>,
    set: &[(String, String)],
    unset: &[String],
    missing: impl Fn(&str) -> String,
) -> Result<(), CoreError> {
    if set.is_empty() && unset.is_empty() {
        return Ok(());
    }
    let mut values = map.take().unwrap_or_default();
    values.extend(set.iter().cloned());
    for key in unset {
        if values.remove(key).is_none() {
            return Err(CoreError::new(ErrorCode::NotFound, missing(key)));
        }
    }
    *map = (!values.is_empty()).then_some(values);
    Ok(())
}

/// `surject server enable|disable`: a client turned on or off as the app's
/// pills do it, at user scope or in a project's manifest.
fn switch(ctx: &Context, args: &SwitchArgs, enabled: bool) -> Result<u8, CoreError> {
    ids::check(IdKind::Server, &args.id)?;
    match &args.project {
        Some(path) => switch_in_project(ctx, args, path, enabled),
        None => switch_user(ctx, args, enabled),
    }
}

/// `("enable", "enabled")` or `("disable", "disabled")`.
fn verbs(enabled: bool) -> (&'static str, &'static str) {
    if enabled {
        ("enable", "enabled")
    } else {
        ("disable", "disabled")
    }
}

fn selection_json(selection: Option<&ClientSelection>) -> Value {
    selection.map_or(Value::Null, |selection| {
        serde_json::to_value(selection).unwrap_or(Value::Null)
    })
}

/// The store's desired state on this machine (its overlay applied).
fn desired_state(ctx: &Context, store: &Store<'_>) -> Result<DesiredState, CoreError> {
    let machine = Machine::load(ctx.fs(), &ctx.home.state_dir())?;
    DesiredState::load(store, machine.as_ref().map(|machine| machine.id.as_str()))
}

/// The store server's `[enable] clients`. `all-detected` becomes the
/// clients it selects here (the app's selected pills); enabling a client
/// this machine released takes the release back.
fn switch_user(ctx: &Context, args: &SwitchArgs, enabled: bool) -> Result<u8, CoreError> {
    let id = args.id.as_str();
    let store = ctx.open_store()?.ok_or_else(|| not_found(id))?;
    let mut doc = store.server(id)?.ok_or_else(|| not_found(id))?;
    let desired = desired_state(ctx, &store)?;
    let current = doc
        .value()
        .enable
        .as_ref()
        .and_then(|enable| enable.clients.clone());
    let here = match &current {
        Some(ClientSelection::AllDetected) => {
            let ax = ctx.apply_env();
            let cx = ax.render_cx(store.secret_memory().clone());
            let server = desired.servers.get(id).unwrap_or(doc.value());
            Detected::default().system_clients(&cx, &desired, server)
        }
        _ => Vec::new(),
    };
    let next = toggle_clients(current.as_ref(), || here, &args.clients, enabled);
    let released: Vec<String> = args
        .clients
        .iter()
        .filter(|client| enabled && desired.released(id, client))
        .cloned()
        .collect();
    let (verb, done) = verbs(enabled);
    let targets = args.clients.join(", ");
    let mut out = json!({"schema": JSON_SCHEMA, "server": id, "project": null});
    if next.is_none() && released.is_empty() {
        out["clients"] = selection_json(current.as_ref());
        return Ok(unchanged(
            ctx,
            &format!("Server {id} is already {done} for {targets}; nothing changed."),
            out,
        ));
    }
    let selection = match next {
        Some(list) => (!list.is_empty()).then_some(ClientSelection::List(list)),
        None => current,
    };
    out["clients"] = selection_json(selection.as_ref());
    doc.value_mut().set_clients(selection);
    if let Some(err) = doc.value().validate(Some(id)).first_error(None) {
        return Err(err);
    }
    let text = doc.to_text()?;
    drop(store);

    let store = ctx.open_store_for_change()?;
    let operation = Operation::new(
        format!("server.{verb}"),
        format!("server: {verb} {id} for {targets}"),
    )
    .entity(format!("server/{id}"));
    let ax = ctx.apply_env();
    let committed = store.transaction(operation, |tx| {
        tx.write(&server_path(id)?, text)?;
        if !released.is_empty() {
            unrelease_clients(tx, id, &released)?;
        }
        instant_apply(tx, &ax, &Touched::Servers(vec![id.to_owned()]))
    })?;
    let message = format!("{} server {id} for {targets}", capitalized(done));
    Ok(print_change(
        ctx,
        &message,
        out,
        committed.commit.as_ref(),
        committed.value.as_ref(),
    ))
}

/// `[servers.<ID>] clients` in the project's private manifest (`--shared`:
/// its shared one), through the same core edit as the app's project pills.
/// The project must be trusted as it is (checked first, so an untrusted or
/// changed project always exits 7).
///
/// The start: in `project.local.toml`, that file's `clients` for the name,
/// else the merged entry's (the shared file's, else the project's
/// defaults). In `project.toml`, only what that file alone gives (its
/// table's `clients`, else its own `[defaults] clients`, else
/// `all-detected`): private choices never reach the team's file.
/// `all-detected` starts from the clients it selects here. A file without
/// the table gets one: only `clients` over the other file's entry, else an
/// override of the store server (`from`). Hide entries (`enabled = false`)
/// are refused: their `clients` say where the server is hidden.
fn switch_in_project(
    ctx: &Context,
    args: &SwitchArgs,
    path: &Path,
    enabled: bool,
) -> Result<u8, CoreError> {
    let id = args.id.as_str();
    let root = super::project::project_root(ctx, path)?;
    let fs = ctx.fs();
    let project = load_project(fs, &root)?;
    let trust = TrustStore::load(fs, &ctx.home.state_dir())?;
    if let Some(err) = trust_required(&project, &root, trust.state(&project)) {
        return Err(err);
    }
    super::require_store(ctx, "no project is known")?;
    let store = ctx.open_store_for_change()?;
    let desired = desired_state(ctx, &store)?;
    let (layer, file, file_name, layer_name) = if args.shared {
        (
            EntryLayer::Shared,
            project.shared.as_ref(),
            SHARED_FILE,
            "shared",
        )
    } else {
        (
            EntryLayer::Local,
            project.local.as_ref(),
            LOCAL_FILE,
            "local",
        )
    };
    let table = table_in(file, id);
    // The entry as the edited file sees it: `project.toml` alone (as
    // `ProjectEntry::shared` is built), or both files merged.
    let shared_only;
    let view = if args.shared {
        shared_only = Project {
            local: None,
            ..project.clone()
        };
        &shared_only
    } else {
        &project
    };
    let entries = project_entries(view, &desired.servers, &ctx.env, desired.overlay.as_ref());
    let entry = entries.iter().find(|entry| entry.name == id);
    let hidden = table.is_some_and(ProjectServer::is_suppression)
        || entry.is_some_and(|entry| matches!(entry.body, EntryBody::Suppression));
    if hidden {
        return Err(CoreError::new(
            ErrorCode::InvalidValue,
            format!(
                "server {id:?} is hidden in project {:?} (`enabled = false`); `server enable` and \
                 `server disable` do not edit hide entries: remove its `[servers.{id}]` table \
                 (or change which clients it is hidden for) in the manifest, or on the MCP page \
                 at project scope",
                project.id
            ),
        ));
    }
    let in_store = desired.servers.contains_key(id);
    if entry.is_none() {
        if args.shared && table_in(project.local.as_ref(), id).is_some() && !in_store {
            return Err(CoreError::new(
                ErrorCode::InvalidValue,
                format!(
                    "{SHARED_FILE} has no server {id:?}: only {LOCAL_FILE} defines it (move it \
                     with `surject project share {} --server {id}`)",
                    project.id
                ),
            ));
        }
        if !in_store {
            return Err(CoreError::new(
                ErrorCode::NotFound,
                format!(
                    "project {:?} has no server {id:?}, and the store has none either",
                    project.id
                ),
            ));
        }
        if !enabled {
            let place = if args.shared {
                SHARED_FILE
            } else {
                "its manifests"
            };
            return Err(CoreError::new(
                ErrorCode::NotFound,
                format!(
                    "project {:?} has no server {id:?} in {place}: there is nothing to disable",
                    project.id
                ),
            ));
        }
    }
    let current = match (layer, table) {
        (EntryLayer::Local, Some(table)) => table
            .clients
            .clone()
            .or_else(|| entry.map(|entry| entry.clients.clone())),
        _ => entry.map(|entry| entry.clients.clone()),
    };
    let here = match (&current, entry) {
        (Some(ClientSelection::AllDetected), Some(entry)) => {
            let ax = ctx.apply_env();
            let cx = ax.render_cx(store.secret_memory().clone());
            let mut probe = entry.clone();
            probe.clients = ClientSelection::AllDetected;
            Detected::default().project_clients(&cx, &desired, &probe)
        }
        _ => Vec::new(),
    };
    let next = toggle_clients(current.as_ref(), || here, &args.clients, enabled);
    let (_, done) = verbs(enabled);
    let targets = args.clients.join(", ");
    let place = format!("in project {} ({file_name})", project.id);
    let mut out = json!({
        "schema": JSON_SCHEMA,
        "server": id,
        "project": {"id": project.id, "path": path_json(&root), "layer": layer_name},
    });
    let Some(next) = next else {
        out["clients"] = selection_json(current.as_ref());
        return Ok(unchanged(
            ctx,
            &format!("Server {id} is already {done} for {targets} {place}; nothing changed."),
            out,
        ));
    };
    let selection = ClientSelection::List(next);
    out["clients"] = selection_json(Some(&selection));
    let change = if table.is_some() {
        ServerEdit::Clients(Some(selection))
    } else {
        let server = if layer == EntryLayer::Local && entry.is_some() {
            // A private table over the shared entry: only its clients.
            ProjectServer {
                clients: Some(selection),
                ..ProjectServer::default()
            }
        } else {
            ProjectServer {
                from: Some(id.to_owned()),
                clients: Some(selection),
                ..ProjectServer::default()
            }
        };
        ServerEdit::Set {
            server: Box::new(server),
            create: true,
        }
    };
    let (report, commit) = edit_server(
        &store,
        &ctx.apply_env(),
        &root,
        &project.hash(),
        layer,
        id,
        change,
    )?;
    let message = format!("{} server {id} for {targets} {place}", capitalized(done));
    Ok(print_change(
        ctx,
        &message,
        out,
        commit.as_ref(),
        report.as_ref(),
    ))
}

/// `[servers.<id>]` of a manifest file.
fn table_in<'a>(file: Option<&'a ManifestFile>, id: &str) -> Option<&'a ProjectServer> {
    file.and_then(|file| file.manifest.servers.as_ref())
        .and_then(|servers| servers.get(id))
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Prints a committed change (`--json`: `out` with the commit and its
/// apply; text: `<message> (commit <short>).` and the apply report) and
/// returns its exit code, like `surject apply` for that apply.
fn print_change(
    ctx: &Context,
    message: &str,
    mut out: Value,
    commit: Option<&CommitId>,
    report: Option<&ApplyReport>,
) -> u8 {
    if ctx.json {
        out["commit"] = json!(commit.map(CommitId::to_string));
        out["apply"] = json!(report.map(|report| report_json(report, commit)));
        print_json(&out);
    } else {
        println!(
            "{message} (commit {}).",
            commit.map_or("none", CommitId::short)
        );
        if let Some(report) = report {
            print_report(report, commit);
        }
    }
    report.map_or(0, apply_exit_code)
}

/// A change that would change nothing: no commit, exit 0.
fn unchanged(ctx: &Context, message: &str, mut out: Value) -> u8 {
    if ctx.json {
        out["commit"] = Value::Null;
        out["apply"] = Value::Null;
        print_json(&out);
    } else {
        println!("{message}");
    }
    0
}

/// `surject server check <ID|URL>`: the address check (#47) for a remote
/// server's address, after the host consent: recorded, `--allow-host`,
/// or asked on a terminal. Without consent and without a terminal it
/// refuses (`host_waiting`) and contacts nothing. Exits 0 for `oauth`,
/// `token` and `open`, 1 when the server could not be checked.
fn check(ctx: &Context, args: &CheckArgs) -> Result<u8, CoreError> {
    let url = if is_address(&args.target) {
        args.target.clone()
    } else {
        ids::check(IdKind::Server, &args.target)?;
        let store = ctx.open_store()?.ok_or_else(|| not_found(&args.target))?;
        let doc = store
            .server(&args.target)?
            .ok_or_else(|| not_found(&args.target))?;
        doc.value().body.url.clone().ok_or_else(|| {
            CoreError::new(
                ErrorCode::InvalidValue,
                format!(
                    "server {:?} has no address (it is a local command server)",
                    args.target
                ),
            )
        })?
    };
    let parsed = address_check::checked_url(&url)?;
    let host = address_check::host_key(&parsed);
    let state = ctx.home.state_dir();
    if address_check::consent(ctx.fs(), &state, &host)? != HostConsent::Allowed {
        let allow = if args.allow_host {
            true
        } else if !ctx.json && std::io::stdin().is_terminal() && std::io::stderr().is_terminal() {
            let stdin = std::io::stdin();
            host_prompt(&host, &mut stdin.lock(), &mut std::io::stderr())?
        } else {
            return Err(CoreError::new(
                ErrorCode::HostWaiting,
                format!(
                    "the check would contact {host}, which is not allowed on this machine; run it \
                     in a terminal to answer, or pass --allow-host"
                ),
            ));
        };
        address_check::answer_host(ctx.fs(), &state, &host, allow)?;
        if !allow {
            return Err(CoreError::new(
                ErrorCode::HostWaiting,
                format!("not checked: {host} is not allowed"),
            ));
        }
    }
    let result = address_check::check(&ctx.env, ctx.fs(), &state, &url)?;
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "check": check_json(&url, &result),
        }));
    } else {
        print_address_check(&url, &result);
    }
    Ok(match result.outcome {
        Outcome::OAuth | Outcome::Token | Outcome::Open => 0,
        Outcome::Unreachable | Outcome::Unexpected | Outcome::HostWaiting => 1,
    })
}

/// Asks whether `host` may be contacted; anything but yes is no.
fn host_prompt(
    host: &str,
    input: &mut dyn std::io::BufRead,
    out: &mut dyn std::io::Write,
) -> Result<bool, CoreError> {
    let io = |err: std::io::Error| {
        CoreError::new(
            ErrorCode::IoError,
            format!("cannot write the prompt: {err}"),
        )
    };
    writeln!(
        out,
        "Checking sends one MCP request to {host} without credentials and, if it uses OAuth, \
         reads public metadata from its sign-in server, which may be another host."
    )
    .map_err(io)?;
    write!(
        out,
        "Allow {host} for address checks on this machine? [y/N] "
    )
    .map_err(io)?;
    out.flush().map_err(io)?;
    let mut line = String::new();
    input
        .read_line(&mut line)
        .map_err(|err| CoreError::new(ErrorCode::IoError, format!("cannot read stdin: {err}")))?;
    Ok(matches!(
        line.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn check_json(url: &str, check: &AddressCheck) -> Value {
    json!({
        "url": url,
        "host": check.host,
        "outcome": check.outcome.as_str(),
        "status": check.status,
        "oauth": check.oauth.as_ref().map(|oauth| json!({
            "authorization_server": oauth.authorization_server,
            "registration_supported": oauth.registration_supported(),
            "dynamic_registration": oauth.dynamic_registration,
            "client_id_metadata_document": oauth.client_id_metadata_document,
            "registration_known": oauth.registration_known,
        })),
        "detail": check.detail,
    })
}

fn print_address_check(url: &str, check: &AddressCheck) {
    let what = match check.outcome {
        Outcome::OAuth => "signs in with OAuth",
        Outcome::Token => "needs a token",
        Outcome::Open => "answered without credentials",
        Outcome::Unreachable => "could not be reached",
        Outcome::Unexpected => "unexpected answer",
        Outcome::HostWaiting => "not checked",
    };
    println!("{url}: {what}");
    if let Some(status) = check.status {
        println!("  HTTP status: {status}");
    }
    if let Some(oauth) = &check.oauth {
        println!("  Authorization server: {}", oauth.authorization_server);
        let registers = if !oauth.registration_known {
            "not known"
        } else if oauth.registration_supported() {
            "yes"
        } else {
            "no"
        };
        println!("  Clients register themselves: {registers}");
    }
    println!("  {}", check.detail);
}

fn not_found(id: &str) -> CoreError {
    CoreError::new(ErrorCode::NotFound, format!("server {id:?} does not exist"))
}

/// The trust answer for `source`, or the error a cancelled prompt ends
/// with.
fn trust_answer(
    ctx: &Context,
    answers: &mut Answers,
    store: &Store<'_>,
    source: &SourceRef,
    flag: Option<TrustSourceArg>,
) -> Result<Answer, CoreError> {
    let answer = answers.decide(ctx, Some(store), source, flag)?;
    if answer == Answer::Cancelled {
        return Err(cancelled(source));
    }
    Ok(answer)
}

fn decisions(answer: Answer, moved: Option<Answer>, allow_dangerous: bool) -> Decisions {
    let (trust, via) = answer.grant();
    Decisions {
        allow_dangerous,
        trust,
        moved_trust: moved.and_then(|moved| moved.grant().0),
        via,
        external: None,
    }
}

fn source_json(source: &ServerSource) -> Value {
    json!({
        "kind": source.kind.as_str(),
        "url": source.url,
        "folder": source.folder,
        "path": source.path,
        "ref": source.git_ref,
        "commit": source.commit,
        "catalog": source.catalog,
        "version": source.version,
    })
}

fn launch(server: &Server) -> String {
    let body = &server.body;
    match (&body.url, &body.command) {
        (Some(url), _) => url.clone(),
        (None, Some(command)) => std::iter::once(command)
            .chain(body.args.iter().flatten())
            .cloned()
            .collect::<Vec<_>>()
            .join(" "),
        (None, None) => String::new(),
    }
}

fn lines_json(server: &Server) -> Value {
    json!(
        mcp_source::launch_lines(server)
            .iter()
            .map(|line| json!({"os": line.os, "line": line.line}))
            .collect::<Vec<_>>()
    )
}

fn draft_json(draft: &Draft) -> Value {
    let source = draft.provenance();
    json!({
        "key": draft.key,
        "kind": draft.kind.as_str(),
        "id": draft.server.id,
        "file": source.file,
        "converter": source.converter,
        "entry": source.entry,
        "launch": launch(&draft.server),
        "launch_lines": lines_json(&draft.server),
        "runs_repo_code": draft.runs_repo_code,
        "checkout": draft.checkout,
        "pinned": draft.pinned,
        "setup": draft.setup,
        "also_in": draft.also_in,
        "inputs": draft.inputs.iter().map(|input| json!({
            "field": input.field,
            "description": input.description,
            "secret": input.secret,
            "required": input.required,
            "alias": input.alias,
            "value_dropped": input.value_dropped,
        })).collect::<Vec<_>>(),
        "scan": scan_json(&draft.scan),
    })
}

/// A setup step as a person types it: the store's `${home}` and
/// `${surjection_home}` written out (they are not shell variables).
fn setup_line(ctx: &Context, step: &str) -> String {
    mcp_source::setup_text(
        step,
        &ctx.env.home().to_string_lossy(),
        &ctx.home.path.to_string_lossy(),
    )
}

fn print_drafts(ctx: &Context, resolved: &Resolved) {
    let source = resolved.source();
    let place = source
        .url
        .as_deref()
        .or(source.folder.as_deref())
        .unwrap_or_default();
    match (&source.commit, &source.version) {
        (Some(commit), _) => println!("Source: {place} at {}", &commit[..commit.len().min(12)]),
        (None, Some(version)) => println!("Source: {place}, version {version}"),
        (None, None) => println!("Source: {place}"),
    }
    if let Some(entry) = &source.catalog {
        println!(
            "Catalog entry: {}{}",
            catalog::REF_PREFIX,
            super::catalog::plain(entry, 200)
        );
    }
    if !resolved.skipped_folders().is_empty() {
        println!(
            "Not read or scanned (dependencies and builds): {}",
            resolved.skipped_folders().join(", ")
        );
    }
    for draft in resolved.drafts() {
        println!();
        println!(
            "{}  ({}, {})",
            draft.key,
            draft.server.id,
            draft.kind.as_str()
        );
        if let Some(own) = &draft.trust_source {
            println!(
                "  Runs from {} (asked about before it is saved).",
                own.key()
            );
        }
        for line in mcp_source::launch_lines(&draft.server) {
            match &line.os {
                None => println!("  {}", line.line),
                Some(os) => println!("  on {os}: {}", line.line),
            }
        }
        if !draft.pinned {
            println!(
                "  Not pinned: the package has no version, so each start can run different code."
            );
        }
        if draft.runs_repo_code {
            println!("  Runs code from this source every time a client starts it.");
        }
        if draft.checkout {
            println!(
                "  Runs from a clone kept in {}/{}.",
                mcp_source::CHECKOUTS_DIR,
                draft.server.id
            );
        }
        for step in &draft.setup {
            println!("  Before it works, run: {}", setup_line(ctx, step));
        }
        for other in &draft.also_in {
            println!("  Also in {other}.");
        }
        for input in &draft.inputs {
            match (&input.alias, input.secret) {
                (Some(alias), true) if input.value_dropped => println!(
                    "  {}: the file held a value; it was not kept. Set secret {alias}.",
                    input.field
                ),
                (Some(alias), true) => println!("  {}: set secret {alias}.", input.field),
                (None, true) => println!(
                    "  {}: the file held a value that looks secret; it was left out.",
                    input.field
                ),
                _ => println!(
                    "  {}: read from the environment{}.",
                    input.field,
                    input
                        .description
                        .as_deref()
                        .map(|d| format!(" ({d})"))
                        .unwrap_or_default()
                ),
            }
        }
        print_scan(&draft.scan, "  ");
    }
    for skipped in resolved.skipped() {
        let entry = skipped
            .entry
            .as_deref()
            .map(|entry| format!(" {entry}"))
            .unwrap_or_default();
        eprintln!(
            "skipped {}{entry}: [{}] {}",
            skipped.file,
            skipped.error.code(),
            skipped.error.message()
        );
    }
}

fn resolved_json(resolved: &Resolved) -> Value {
    json!({
        "source": source_json(resolved.source()),
        "skipped_folders": resolved.skipped_folders(),
        "drafts": resolved.drafts().iter().map(draft_json).collect::<Vec<_>>(),
        "skipped": resolved.skipped().iter().map(|skipped| json!({
            "file": skipped.file,
            "entry": skipped.entry,
            "error": error_json(&skipped.error),
        })).collect::<Vec<_>>(),
    })
}

/// The drafts `args` picks: `--pick` by key or id, `--all`, or the only
/// draft.
fn chosen<'a>(resolved: &'a Resolved, args: &AddArgs) -> Result<Vec<&'a Draft>, CoreError> {
    let drafts = resolved.drafts();
    if drafts.is_empty() {
        return Err(CoreError::new(
            ErrorCode::NotFound,
            "the source holds no MCP server Surjection can draft",
        ));
    }
    if args.all {
        return Ok(drafts.iter().collect());
    }
    if args.picks.is_empty() {
        return match drafts {
            [one] => Ok(vec![one]),
            many => Err(CoreError::new(
                ErrorCode::InvalidValue,
                format!(
                    "the source holds {} drafts; choose with --pick <KEY|ID> or --all: {}",
                    many.len(),
                    many.iter()
                        .map(|draft| draft.key.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )),
        };
    }
    args.picks
        .iter()
        .map(|wanted| {
            drafts
                .iter()
                .find(|draft| draft.key == *wanted || draft.server.id == *wanted)
                .ok_or_else(|| CoreError::new(ErrorCode::NotFound, format!("no draft {wanted:?}")))
        })
        .collect()
}

/// What `--from` drafts from: a git repository or folder, or a catalog
/// entry (`catalog:<source>/<id>`, #26).
enum Drafting {
    Plain(ResolveRequest),
    Catalog(Box<catalog::McpHandoff>),
}

impl Drafting {
    /// The source asked about before anything is fetched; `None` for a
    /// registry entry (each draft is asked about what it runs).
    fn asked(&self) -> Result<Option<SourceRef>, CoreError> {
        match self {
            Drafting::Plain(request) => match &request.source {
                Source::Git { url, .. } => SourceRef::from_git_url(url).map(Some),
                Source::Local(folder) => SourceRef::from_local_path(folder).map(Some),
            },
            Drafting::Catalog(handoff) => handoff.trust_source(),
        }
    }

    fn resolve(
        &self,
        store: Option<&Store<'_>>,
        sx: &SkillsEnv<'_>,
    ) -> Result<Resolved, CoreError> {
        match self {
            Drafting::Plain(request) => mcp_source::resolve(store, sx, request),
            Drafting::Catalog(handoff) => handoff.resolve(store, sx),
        }
    }
}

/// The catalog entry `text` names, read for the review (needs online
/// catalogs); its notes (deprecated, a look-alike name) go to stderr.
fn catalog_drafting(
    ctx: &Context,
    sx: &SkillsEnv<'_>,
    text: &str,
    args: &AddArgs,
) -> Result<Drafting, CoreError> {
    if args.path.is_some() {
        return Err(super::catalog::not_here("--path"));
    }
    let store = ctx.open_store()?;
    let http = super::catalog::http(ctx);
    let cx = catalog::CatalogEnv { sx, http: &http };
    let read = store.as_ref().map(|s| s as &dyn StoreRead);
    let handoff = catalog::mcp_handoff(&cx, read, text, args.git_ref.as_deref())?;
    let entry = &handoff.entry;
    if !ctx.json {
        let plain = |text: &str| super::catalog::plain(text, 300);
        eprintln!(
            "note: {} from the catalog {}; its text is the publisher's, not Surjection's.",
            plain(&entry.reference()),
            plain(&entry.catalog)
        );
        if entry.deprecated {
            eprintln!(
                "warning: this entry is deprecated{}",
                entry
                    .status_message
                    .as_deref()
                    .map(|m| format!(": {}", plain(m)))
                    .unwrap_or_default()
            );
        }
        if let Some(warning) = &entry.warning {
            eprintln!("warning: {}", plain(warning));
        }
    }
    Ok(Drafting::Catalog(Box::new(handoff)))
}

/// `surject server add --from`: drafts, the trust prompt, the save.
fn add_from(ctx: &Context, args: &AddArgs) -> Result<u8, CoreError> {
    let text = args.from.as_deref().unwrap_or_default();
    let sx = sx(ctx);
    let drafting = if text.trim_start().starts_with(catalog::REF_PREFIX) {
        catalog_drafting(ctx, &sx, text.trim(), args)?
    } else {
        let mut source = Source::parse(text, sx.fs);
        if let Source::Local(local) = &source {
            let absolute = std::path::absolute(local).map_err(|err| {
                CoreError::new(
                    ErrorCode::InvalidPath,
                    format!("cannot resolve path: {err}"),
                )
                .with_path(local)
            })?;
            source = Source::parse(&absolute.to_string_lossy(), sx.fs);
        }
        let mut request = ResolveRequest::new(source);
        request.path.clone_from(&args.path);
        request.git_ref.clone_from(&args.git_ref);
        Drafting::Plain(request)
    };
    let asked = drafting.asked()?;

    if args.dry_run {
        let store = ctx.open_store()?;
        let resolved = drafting.resolve(store.as_ref(), &sx)?;
        if ctx.json {
            let mut doc = resolved_json(&resolved);
            doc["schema"] = json!(JSON_SCHEMA);
            doc["saved"] = Value::Null;
            print_json(&doc);
        } else {
            print_drafts(ctx, &resolved);
        }
        return Ok(0);
    }

    let store = ctx.open_store_for_change()?;
    // Asked before anything is fetched, like `skills add`.
    let mut answers = Answers::default();
    let answer = match &asked {
        Some(asked) => Some(trust_answer(
            ctx,
            &mut answers,
            &store,
            asked,
            args.trust_source,
        )?),
        None => None,
    };
    let mut resolved = drafting.resolve(Some(&store), &sx)?;
    // The host redirected a moved repository: where the content really
    // comes from is asked about too.
    let moved = match resolved.moved_source() {
        Some(real) => {
            if !ctx.json {
                let from = asked.as_ref().map_or("", SourceRef::key);
                eprintln!("note: {from} moved to {}", real.key());
            }
            Some(trust_answer(
                ctx,
                &mut answers,
                &store,
                real,
                args.trust_source,
            )?)
        }
        None => None,
    };
    let drafts = match chosen(&resolved, args) {
        Ok(drafts) => drafts,
        Err(err) => {
            if !ctx.json {
                print_drafts(ctx, &resolved);
            }
            return Err(err);
        }
    };
    if args.id.is_some() && drafts.len() > 1 {
        return Err(CoreError::new(
            ErrorCode::InvalidValue,
            "an id names one draft; pick one with --pick",
        ));
    }
    // Per draft: what was given, else the detected clients that can run
    // its transport.
    let ax = ctx.apply_env();
    let selections: Vec<Option<ClientSelection>> = match clients(args) {
        ClientsArg::Given(selection) => vec![selection; drafts.len()],
        ClientsArg::Default => drafts
            .iter()
            .map(|draft| {
                let transport = draft.server.body.transport.unwrap_or(Transport::Stdio);
                server_input::default_clients(Some(&store), &ax, transport)
                    .map(|ids| (!ids.is_empty()).then_some(ClientSelection::List(ids)))
            })
            .collect::<Result<_, _>>()?,
    };
    // A registry entry's drafts run from their own sources (a package, a
    // remote host): each picked one is asked about.
    let mut own_answer = None;
    let mut grants = Vec::with_capacity(drafts.len());
    for draft in &drafts {
        grants.push(match &draft.trust_source {
            Some(own) => {
                let answer = trust_answer(ctx, &mut answers, &store, own, args.trust_source)?;
                own_answer = own_answer.or(Some(answer));
                answer.grant().0
            }
            None => None,
        });
    }
    let picks: Vec<Pick> = drafts
        .iter()
        .zip(grants)
        .zip(selections)
        .map(|((draft, trust), selection)| {
            let mut server = draft.server.clone();
            if let Some(id) = &args.id {
                server.id.clone_from(id);
            }
            let body = &mut server.body;
            if args.display_name.is_some() {
                body.display_name.clone_from(&args.display_name);
            }
            if args.description.is_some() {
                body.description.clone_from(&args.description);
            }
            if !args.tags.is_empty() {
                body.tags = Some(args.tags.clone());
            }
            server.enable = selection.map(|clients| Enable {
                clients: Some(clients),
                ..Enable::default()
            });
            Pick {
                key: draft.key.clone(),
                server,
                trust,
            }
        })
        .collect();
    let answer = answer.or(own_answer).unwrap_or(Answer::NotNeeded);
    let decisions = decisions(answer, moved, args.allow_dangerous);
    let saved = match mcp_source::save(
        &store,
        &sx,
        &ctx.apply_env(),
        &mut resolved,
        &picks,
        &decisions,
    ) {
        Ok(saved) => saved,
        Err(err) if err.code() == ErrorCode::ScanBlocked => {
            blocked(ctx, &err, &resolved, &picks);
            return Ok(EXIT_SCAN_BLOCKED);
        }
        Err(err) => return Err(err),
    };
    if ctx.json {
        let mut doc = resolved_json(&resolved);
        doc["schema"] = json!(JSON_SCHEMA);
        doc["saved"] = json!(saved.ids);
        doc["commit"] = json!(saved.commit.as_ref().map(ToString::to_string));
        doc["apply"] = json!(
            saved
                .apply
                .as_ref()
                .map(|report| report_json(report, saved.commit.as_ref()))
        );
        print_json(&doc);
    } else {
        print_drafts(ctx, &resolved);
        println!();
        println!(
            "Added server {} (commit {}).",
            saved.ids.join(", "),
            saved.commit.as_ref().map_or("none", |c| c.short())
        );
        if let Some(report) = &saved.apply {
            print_report(report, saved.commit.as_ref());
        }
    }
    Ok(saved.apply.as_ref().map_or(0, apply_exit_code))
}

/// A save the scan blocked: the findings, then the error.
fn blocked(ctx: &Context, err: &CoreError, resolved: &Resolved, picks: &[Pick]) {
    let scans: Vec<&ScanReport> = resolved
        .drafts()
        .iter()
        .filter(|draft| picks.iter().any(|pick| pick.key == draft.key))
        .map(|draft| &draft.scan)
        .collect();
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "error": error_json(err),
            "scans": scans.iter().map(|scan| scan_json(scan)).collect::<Vec<_>>(),
        }));
    } else {
        for scan in scans {
            print_scan(scan, "");
        }
        eprintln!("error[{}]: {err}", err.code());
        eprintln!(
            "Nothing was saved. Review the findings; to save anyway, run again with --allow-dangerous."
        );
    }
}

fn file_json(change: &FileChange) -> Value {
    json!({"path": change.path, "kind": change.kind.as_str(), "script": change.script})
}

/// Ids of the servers added with --from.
fn source_servers(store: &Store<'_>) -> Result<Vec<String>, CoreError> {
    Ok(store
        .servers()?
        .into_iter()
        .filter_map(|ServerEntry { id, document }| {
            let has_source = document.ok()?.value().body.meta.as_ref()?.source.is_some();
            has_source.then_some(id)
        })
        .collect())
}

/// `surject server update [ID] [--check]`.
fn update(
    ctx: &Context,
    id: Option<&str>,
    check_only: bool,
    trust_source: Option<TrustSourceArg>,
    allow_dangerous: bool,
) -> Result<u8, CoreError> {
    let store = super::require_store(ctx, "server")?;
    let ids = match id {
        Some(id) => {
            ids::check(IdKind::Server, id)?;
            vec![id.to_owned()]
        }
        None => source_servers(&store)?,
    };
    let sx = sx(ctx);
    let ax = ctx.apply_env();
    let mut answers = Answers::default();
    let mut code = 0u8;
    let mut rows = Vec::new();
    for id in &ids {
        // One server's failure is its row; the others are still checked.
        let check = match mcp_source::check_update(&store, &sx, id) {
            Ok(check) => check,
            Err(err) => {
                if !ctx.json {
                    println!("{id}: failed\n  [{}] {}", err.code(), err.message());
                }
                rows.push(json!({ "id": id, "status": "failed", "error": error_json(&err) }));
                code = 1;
                continue;
            }
        };
        let mut row = json!({
            "id": id,
            "status": check.status.as_str(),
            "current": check.current,
            "latest": check.latest,
            "version": check.version,
            "changes": check.changes.iter().map(|c| json!({"field": c.field, "old": c.old, "new": c.new})).collect::<Vec<_>>(),
            "files": check.files.iter().map(file_json).collect::<Vec<_>>(),
            "launch_lines": check.server.as_ref().map(lines_json),
            "runs_repo_code": check.runs_repo_code,
            "setup": check.setup,
            "setup_again": check.setup_again,
            "checkout_out_of_date": check.checkout_out_of_date,
            "scan": check.scan.as_ref().map(scan_json),
            "error": check.error.as_ref().map(error_json),
            "commit": Value::Null,
        });
        if !ctx.json {
            print_check(ctx, &check);
        }
        if matches!(
            check.status,
            UpdateStatus::Unreachable | UpdateStatus::Blocked
        ) {
            code = 1;
        }
        if check_only || check.status != UpdateStatus::Available {
            rows.push(row);
            continue;
        }
        let answer = match &check.trust {
            Some(trust) => trust_answer(ctx, &mut answers, &store, &trust.source, trust_source)?,
            None => Answer::NotNeeded,
        };
        let moved = match &check.moved_trust {
            Some(trust) => Some(trust_answer(
                ctx,
                &mut answers,
                &store,
                &trust.source,
                trust_source,
            )?),
            None => None,
        };
        match mcp_source::update(
            &store,
            &sx,
            &ax,
            id,
            check.latest.as_deref(),
            &decisions(answer, moved, allow_dangerous),
        ) {
            Ok(updated) => {
                row["status"] = json!("updated");
                row["commit"] = json!(updated.commit.as_ref().map(ToString::to_string));
                if let Some(report) = &updated.apply {
                    code = code.max(apply_exit_code(report));
                    if !ctx.json {
                        print_report(report, updated.commit.as_ref());
                    }
                }
                if !ctx.json {
                    println!("Updated server {id}.");
                }
            }
            Err(err) if err.code() == ErrorCode::ScanBlocked => {
                row["status"] = json!("blocked");
                row["error"] = error_json(&err);
                if !ctx.json {
                    eprintln!("error[{}]: {err}", err.code());
                }
                if code == 0 {
                    code = EXIT_SCAN_BLOCKED;
                }
            }
            Err(err) => {
                row["status"] = json!("failed");
                row["error"] = error_json(&err);
                if !ctx.json {
                    eprintln!("error[{}]: {err}", err.code());
                }
                code = 1;
            }
        }
        rows.push(row);
    }
    if ctx.json {
        print_json(&json!({ "schema": JSON_SCHEMA, "servers": rows }));
    } else if ids.is_empty() {
        println!("No server was added from a git repository or folder.");
    }
    Ok(code)
}

fn print_check(ctx: &Context, check: &mcp_source::UpdateCheck) {
    let status = check.status.as_str();
    println!("{}: {status}", check.id);
    for change in &check.changes {
        println!(
            "  {}: {} -> {}",
            change.field,
            change.old.as_deref().unwrap_or("(none)"),
            change.new.as_deref().unwrap_or("(none)")
        );
    }
    for file in &check.files {
        let script = if file.script { "  (runs code)" } else { "" };
        println!("  {} {}{script}", file.kind.as_str(), file.path);
    }
    if check.setup_again {
        println!("  The update replaces the checkout: run the setup steps again afterwards:");
        for step in &check.setup {
            println!("    {}", setup_line(ctx, step));
        }
    }
    if check.checkout_out_of_date {
        println!(
            "  This machine's checkout is missing or out of date; run `surject server checkout {}`.",
            check.id
        );
    }
    if let Some(scan) = &check.scan {
        print_scan(scan, "  ");
    }
    if let Some(err) = &check.error {
        println!("  [{}] {}", err.code(), err.message());
    }
}

/// `surject server checkout <ID>`: fetches the repository at the commit
/// the server file names, then the trust prompt (the requested source and
/// a redirect target) and the scan gate, like `add --from`.
fn checkout(
    ctx: &Context,
    id: &str,
    trust_source: Option<TrustSourceArg>,
    allow_dangerous: bool,
) -> Result<u8, CoreError> {
    let store = super::require_store(ctx, "server")?;
    ids::check(IdKind::Server, id)?;
    let sx = sx(ctx);
    let dir: PathBuf = mcp_source::checkout_dir(&sx, id);
    let Some(prepared) = mcp_source::prepare_checkout(&store, &sx, id)? else {
        if ctx.json {
            print_json(
                &json!({ "schema": JSON_SCHEMA, "server": id, "checkout": super::path_json(&dir), "changed": false }),
            );
        } else {
            println!("The checkout of {id} is up to date.");
        }
        return Ok(0);
    };
    if !ctx.json {
        print_scan(prepared.scan(), "");
    }
    let mut answers = Answers::default();
    let answer = match prepared.trust_source() {
        Some(source) => trust_answer(ctx, &mut answers, &store, source, trust_source)?,
        None => Answer::NotNeeded,
    };
    let moved = match prepared.moved_source() {
        Some(source) => Some(trust_answer(
            ctx,
            &mut answers,
            &store,
            source,
            trust_source,
        )?),
        None => None,
    };
    let scan = prepared.scan().clone();
    let report = match mcp_source::restore_checkout(
        &store,
        &sx,
        &ctx.apply_env(),
        prepared,
        &decisions(answer, moved, allow_dangerous),
    ) {
        Ok(report) => report,
        Err(err) if err.code() == ErrorCode::ScanBlocked => {
            if ctx.json {
                print_json(&json!({
                    "schema": JSON_SCHEMA,
                    "error": error_json(&err),
                    "scans": [scan_json(&scan)],
                }));
            } else {
                eprintln!("error[{}]: {err}", err.code());
                eprintln!(
                    "Nothing was checked out. Review the findings; to go ahead anyway, run again with --allow-dangerous."
                );
            }
            return Ok(EXIT_SCAN_BLOCKED);
        }
        Err(err) => return Err(err),
    };
    if ctx.json {
        print_json(&json!({
            "schema": JSON_SCHEMA,
            "server": id,
            "checkout": super::path_json(&dir),
            "changed": true,
            "scan": scan_json(&scan),
            "apply": report.as_ref().map(|r| report_json(r, None)),
        }));
    } else {
        println!("Checkout of {id} is in {}.", dir.display());
        if let Some(report) = &report {
            print_report(report, None);
        }
    }
    Ok(report.as_ref().map_or(0, apply_exit_code))
}
