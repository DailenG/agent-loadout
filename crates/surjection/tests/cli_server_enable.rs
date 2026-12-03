//! `surject server enable|disable` (user scope and project manifests),
//! `surject server edit` and `surject completions` (M54) against a temp
//! `SURJECTION_HOME` and a temp profile; no git binary, no network.

use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::{Value, json};
use surjection_testkit::TempHome;

struct Cli {
    th: TempHome,
    home: PathBuf,
}

impl Cli {
    fn new() -> Self {
        let th = TempHome::new();
        let home = th.root().join("lh");
        Self { th, home }
    }

    fn run(&self, args: &[&str]) -> Output {
        self.th
            .command(env!("CARGO_BIN_EXE_surject"))
            .arg("--home")
            .arg(&self.home)
            .args(args)
            .output()
            .expect("run surjection")
    }

    /// Runs with `--json` (before the args, so it never lands after `--`):
    /// the exit code and the document.
    fn json(&self, args: &[&str]) -> (i32, Value) {
        let output = self.run(&[&["--json"], args].concat());
        let doc = serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
            panic!(
                "{args:?}: stdout is not JSON ({err}):\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            )
        });
        (output.status.code().unwrap(), doc)
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (code, doc) = self.json(args);
        assert_eq!(code, 0, "{args:?}: {doc:#}");
        doc
    }

    fn fails(&self, args: &[&str], code: &str) -> Value {
        let (exit, doc) = self.json(args);
        assert_ne!(exit, 0, "{args:?}: {doc:#}");
        assert_eq!(doc["error"]["code"], code, "{args:?}: {doc:#}");
        doc
    }

    /// A usage error: exit 2, clap's message on stderr.
    fn usage(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn server_file(&self, id: &str) -> String {
        std::fs::read_to_string(
            self.home
                .join("store")
                .join("servers")
                .join(format!("{id}.toml")),
        )
        .unwrap()
    }

    fn server(&self, id: &str) -> Value {
        self.ok(&["server", "show", id])["server"].clone()
    }

    fn history(&self) -> Vec<Value> {
        self.ok(&["history"])["commits"].as_array().unwrap().clone()
    }

    fn claude(&self) -> Value {
        let text = std::fs::read_to_string(self.th.home().join(".claude.json"))
            .unwrap_or_else(|_| "{}".to_owned());
        serde_json::from_str(&text).unwrap()
    }

    /// Claude Code's user-scope entry `name`.
    fn claude_user(&self, name: &str) -> Option<Value> {
        self.claude()["mcpServers"].get(name).cloned()
    }

    /// Claude Code's private project entry `name`, for any project folder.
    fn claude_private(&self, name: &str) -> Option<Value> {
        self.claude()["projects"]
            .as_object()?
            .values()
            .find_map(|project| project["mcpServers"].get(name).cloned())
    }

    /// A project folder with a manifest (`project init`), and its id.
    fn project(&self, name: &str, shared: bool) -> (PathBuf, String) {
        let root = self.th.projects().join(name);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.to_str().unwrap();
        let args: &[&str] = if shared {
            &["project", "init", path, "--shared"]
        } else {
            &["project", "init", path]
        };
        let doc = self.ok(args);
        (root, doc["project"]["id"].as_str().unwrap().to_owned())
    }

    /// A stdio server without secrets and without clients.
    fn add_notes(&self) {
        self.ok(&["server", "add", "notes", "--", "notes-mcp", "--stdio"]);
    }
}

fn manifest(root: &Path, file: &str) -> String {
    std::fs::read_to_string(root.join(".surjection").join(file)).unwrap()
}

fn append(root: &Path, file: &str, text: &str) {
    let path = root.join(".surjection").join(file);
    let mut current = std::fs::read_to_string(&path).unwrap_or_default();
    current.push_str(text);
    std::fs::write(path, current).unwrap();
}

#[test]
fn enable_and_disable_at_user_scope() {
    let cli = Cli::new();
    cli.add_notes();

    let doc = cli.ok(&[
        "server",
        "enable",
        "notes",
        "--client",
        "claude-code",
        "--client",
        "codex",
    ]);
    assert_eq!(doc["server"], "notes");
    assert_eq!(doc["clients"], json!(["claude-code", "codex"]));
    assert!(doc["project"].is_null());
    assert!(doc["commit"].is_string(), "{doc:#}");
    assert_eq!(doc["apply"]["outcome"], "ok", "{doc:#}");
    assert_eq!(
        cli.server("notes")["enable"]["clients"],
        json!(["claude-code", "codex"])
    );
    assert_eq!(cli.claude_user("notes").unwrap()["command"], "notes-mcp");
    let last = &cli.history()[0];
    assert_eq!(last["op"], "server.enable");
    assert_eq!(
        last["summary"],
        "server: enable notes for claude-code, codex"
    );
    assert_eq!(last["entities"], json!(["server/notes"]));

    // Enabling again changes nothing and makes no commit.
    let commits = cli.history().len();
    let doc = cli.ok(&["server", "enable", "notes", "--client", "codex"]);
    assert!(doc["commit"].is_null(), "{doc:#}");
    assert_eq!(cli.history().len(), commits);
    let output = cli.run(&["server", "enable", "notes", "--client", "codex"]);
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("already enabled"),
        "{output:?}"
    );

    let doc = cli.ok(&["server", "disable", "notes", "--client", "claude-code"]);
    assert_eq!(doc["clients"], json!(["codex"]));
    assert_eq!(cli.claude_user("notes"), None);
    assert_eq!(cli.history()[0]["op"], "server.disable");

    // The last client gone: no `[enable] clients` at all.
    let doc = cli.ok(&["server", "disable", "notes", "--client", "codex"]);
    assert!(doc["clients"].is_null(), "{doc:#}");
    assert!(
        !cli.server_file("notes").contains("clients"),
        "{}",
        cli.server_file("notes")
    );

    let output = cli.run(&["server", "enable", "notes", "--client", "claude-code"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Enabled server notes for claude-code"),
        "{output:?}"
    );

    cli.fails(
        &["server", "enable", "nope", "--client", "codex"],
        "not_found",
    );
}

#[test]
fn disabling_one_client_of_all_detected_keeps_the_others_detected_here() {
    let cli = Cli::new();
    // Claude Code is detected through its user file.
    std::fs::write(cli.th.home().join(".claude.json"), "{}").unwrap();
    cli.ok(&[
        "server",
        "add",
        "notes",
        "--all-detected",
        "--",
        "notes-mcp",
    ]);
    assert_eq!(cli.server("notes")["enable"]["clients"], "all-detected");
    assert!(cli.claude_user("notes").is_some());

    // Already selected here: nothing to do.
    let doc = cli.ok(&["server", "enable", "notes", "--client", "claude-code"]);
    assert!(doc["commit"].is_null(), "{doc:#}");
    assert_eq!(doc["clients"], "all-detected");

    // Disabling the only client selected here leaves none.
    cli.ok(&[
        "server",
        "add",
        "other",
        "--all-detected",
        "--",
        "other-mcp",
    ]);
    let doc = cli.ok(&["server", "disable", "other", "--client", "claude-code"]);
    assert!(doc["clients"].is_null(), "{doc:#}");
    assert_eq!(cli.claude_user("other"), None);

    // A client all-detected does not select here is added to the list.
    let doc = cli.ok(&["server", "enable", "notes", "--client", "omp"]);
    assert_eq!(doc["clients"], json!(["claude-code", "omp"]), "{doc:#}");
    assert_eq!(
        cli.server("notes")["enable"]["clients"],
        json!(["claude-code", "omp"])
    );
}

#[test]
fn client_ids_are_checked() {
    let cli = Cli::new();
    cli.add_notes();
    let stderr = cli.usage(&["server", "enable", "notes", "--client", "not-a-client"]);
    assert!(stderr.contains("not-a-client"), "{stderr}");
    for id in ["claude-code", "codex", "omp", "cursor"] {
        assert!(stderr.contains(id), "lists the valid ids: {stderr}");
    }
    cli.usage(&["server", "disable", "notes"]);
    cli.usage(&["server", "enable", "notes", "--client", "codex", "--shared"]);
    assert!(cli.server("notes").get("enable").is_none());
}

#[test]
fn enable_and_disable_in_a_private_project() {
    let cli = Cli::new();
    cli.add_notes();
    let (root, id) = cli.project("app", false);
    let path = root.to_str().unwrap();

    let doc = cli.ok(&[
        "server",
        "enable",
        "notes",
        "--client",
        "claude-code",
        "--project",
        path,
    ]);
    assert_eq!(doc["clients"], json!(["claude-code"]));
    assert_eq!(doc["project"]["id"], id.as_str());
    assert_eq!(doc["project"]["layer"], "local");
    assert!(doc["commit"].is_string(), "{doc:#}");
    let local = manifest(&root, "project.local.toml");
    assert!(local.contains("[servers.notes]"), "{local}");
    assert!(local.contains("from = \"notes\""), "{local}");
    assert!(local.contains("clients = [\"claude-code\"]"), "{local}");
    assert_eq!(cli.claude_private("notes").unwrap()["command"], "notes-mcp");
    // The store server is untouched; the edit is trusted (Surjection wrote it).
    assert!(cli.server("notes").get("enable").is_none());
    let projects = cli.ok(&["project", "ls"]);
    assert_eq!(projects["projects"][0]["trust"], "trusted", "{projects:#}");
    assert_eq!(cli.history()[0]["op"], "project.server.add");

    let doc = cli.ok(&[
        "server",
        "enable",
        "notes",
        "--client",
        "codex",
        "--project",
        path,
    ]);
    assert_eq!(doc["clients"], json!(["claude-code", "codex"]));
    assert_eq!(cli.history()[0]["op"], "project.server.clients");

    let doc = cli.ok(&[
        "server",
        "disable",
        "notes",
        "--client",
        "claude-code",
        "--client",
        "codex",
        "--project",
        path,
    ]);
    // An empty list: no client, never the project's defaults.
    assert_eq!(doc["clients"], json!([]));
    let local = manifest(&root, "project.local.toml");
    assert!(local.contains("clients = []"), "{local}");
    assert_eq!(cli.claude_private("notes"), None);

    // No shared file to write.
    cli.fails(
        &[
            "server",
            "enable",
            "notes",
            "--client",
            "codex",
            "--project",
            path,
            "--shared",
        ],
        "invalid_value",
    );
    // A name neither the manifests nor the store have.
    cli.fails(
        &[
            "server",
            "enable",
            "nope",
            "--client",
            "codex",
            "--project",
            path,
        ],
        "not_found",
    );
    // Disabling what the manifests do not name is not found.
    cli.ok(&["server", "add", "other", "--", "other-mcp"]);
    let doc = cli.fails(
        &[
            "server",
            "disable",
            "other",
            "--client",
            "codex",
            "--project",
            path,
        ],
        "not_found",
    );
    assert!(
        doc["error"]["message"]
            .as_str()
            .unwrap()
            .contains("nothing to disable"),
        "{doc:#}"
    );
    assert!(!manifest(&root, "project.local.toml").contains("other"));
}

#[test]
fn enable_and_disable_in_a_shared_project() {
    let cli = Cli::new();
    cli.add_notes();
    let (root, _) = cli.project("team", true);
    let path = root.to_str().unwrap();

    let doc = cli.ok(&[
        "server",
        "enable",
        "notes",
        "--client",
        "claude-code",
        "--project",
        path,
        "--shared",
    ]);
    assert_eq!(doc["project"]["layer"], "shared");
    let shared = manifest(&root, "project.toml");
    assert!(shared.contains("[servers.notes]"), "{shared}");
    assert!(shared.contains("clients = [\"claude-code\"]"), "{shared}");
    assert!(!root.join(".surjection").join("project.local.toml").exists());
    let mcp: Value =
        serde_json::from_str(&std::fs::read_to_string(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(
        mcp["mcpServers"]["notes"]["command"], "notes-mcp",
        "{mcp:#}"
    );

    // Without --shared the private file gets a table over the shared entry:
    // only its clients.
    let doc = cli.ok(&[
        "server",
        "disable",
        "notes",
        "--client",
        "claude-code",
        "--project",
        path,
    ]);
    assert_eq!(doc["clients"], json!([]));
    let local = manifest(&root, "project.local.toml");
    assert!(local.contains("[servers.notes]"), "{local}");
    assert!(local.contains("clients = []"), "{local}");
    assert!(!local.contains("from"), "{local}");
    assert_eq!(
        manifest(&root, "project.toml"),
        shared,
        "the shared file stays"
    );

    let doc = cli.ok(&[
        "server",
        "disable",
        "notes",
        "--client",
        "claude-code",
        "--project",
        path,
        "--shared",
    ]);
    assert_eq!(doc["clients"], json!([]));
    assert!(manifest(&root, "project.toml").contains("clients = []"));
}

#[test]
fn edit_replaces_and_unsets_fields() {
    let cli = Cli::new();
    cli.ok(&[
        "server",
        "add",
        "notes",
        "--env",
        "MODE=fast",
        "--env",
        "TOKEN=${secret:NOTES_TOKEN}",
        "--cwd",
        "/srv/notes",
        "--client",
        "future-client",
        "--",
        "notes-mcp",
        "--stdio",
    ]);
    // A comment and an unknown key survive the edit.
    let file = cli.home.join("store").join("servers").join("notes.toml");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("# keep me\n{text}")).unwrap();
    cli.ok(&["backup"]);

    let doc = cli.ok(&[
        "server",
        "edit",
        "notes",
        "--env",
        "MODE=slow",
        "--env",
        "LEVEL=3",
        "--unset-env",
        "TOKEN",
        "--clear-cwd",
        "--display-name",
        "Notes",
        "--",
        "notes-mcp-2",
        "serve",
    ]);
    assert_eq!(doc["server"], "notes");
    assert!(doc["commit"].is_string(), "{doc:#}");
    let server = cli.server("notes");
    assert_eq!(server["command"], "notes-mcp-2");
    assert_eq!(server["args"], json!(["serve"]));
    assert_eq!(server["env"], json!({"LEVEL": "3", "MODE": "slow"}));
    assert!(server.get("cwd").is_none(), "{server:#}");
    assert_eq!(server["display_name"], "Notes");
    assert_eq!(server["enable"]["clients"], json!(["future-client"]));
    assert!(cli.server_file("notes").starts_with("# keep me\n"));
    let last = &cli.history()[0];
    assert_eq!(last["op"], "server.update");
    assert_eq!(last["summary"], "server: update notes");

    // A URL on a stdio server makes it http and drops the stdio fields.
    cli.ok(&[
        "server",
        "edit",
        "notes",
        "--url",
        "https://mcp.example.test/notes",
        "--header",
        "Authorization=Bearer ${secret:NOTES_TOKEN}",
    ]);
    let server = cli.server("notes");
    assert_eq!(server["transport"], "http");
    assert_eq!(server["url"], "https://mcp.example.test/notes");
    for gone in ["command", "args", "env"] {
        assert!(server.get(gone).is_none(), "{gone}: {server:#}");
    }
    cli.ok(&["server", "edit", "notes", "--unset-header", "Authorization"]);
    assert!(cli.server("notes").get("headers").is_none());

    // Empty text removes the display name and the description.
    cli.ok(&["server", "edit", "notes", "--description", "Team notes"]);
    assert_eq!(cli.server("notes")["description"], "Team notes");
    cli.ok(&[
        "server",
        "edit",
        "notes",
        "--display-name",
        "",
        "--description",
        " ",
    ]);
    let server = cli.server("notes");
    assert!(server.get("display_name").is_none(), "{server:#}");
    assert!(server.get("description").is_none(), "{server:#}");
    assert!(!cli.server_file("notes").contains("display_name"));

    cli.fails(
        &["server", "edit", "notes", "--unset-header", "X-Missing"],
        "not_found",
    );
    cli.fails(
        &[
            "server",
            "edit",
            "notes",
            "--env",
            "A=1",
            "--unset-env",
            "A",
        ],
        "invalid_value",
    );
    cli.fails(
        &["server", "edit", "nope", "--url", "https://x.test"],
        "not_found",
    );
    cli.usage(&["server", "edit", "notes"]);
    cli.usage(&["server", "edit", "notes", "--cwd", "/x", "--clear-cwd"]);
}

/// `--shared` starts from what `project.toml` alone says: never the private
/// file's list or `[defaults]`, which must not reach the team's file.
#[test]
fn shared_edits_never_take_private_choices() {
    let cli = Cli::new();
    cli.add_notes();
    let (root, _) = cli.project("team", true);
    let path = root.to_str().unwrap();
    append(
        &root,
        "project.toml",
        "\n[defaults]\nclients = [\"omp\"]\n\n[servers.notes]\nfrom = \"notes\"\n",
    );
    cli.ok(&["project", "trust", path]);
    // A private list over the shared entry, and private defaults.
    cli.ok(&[
        "server",
        "enable",
        "notes",
        "--client",
        "codex",
        "--project",
        path,
    ]);
    append(
        &root,
        "project.local.toml",
        "\n[defaults]\nclients = [\"cursor\"]\n",
    );
    cli.ok(&["project", "trust", path]);
    assert!(manifest(&root, "project.local.toml").contains("codex"));

    let doc = cli.ok(&[
        "server",
        "enable",
        "notes",
        "--client",
        "claude-code",
        "--project",
        path,
        "--shared",
    ]);
    assert_eq!(doc["clients"], json!(["omp", "claude-code"]), "{doc:#}");
    let shared = manifest(&root, "project.toml");
    assert!(
        shared.contains("clients = [\"omp\", \"claude-code\"]"),
        "{shared}"
    );
    assert!(!shared.contains("codex"), "{shared}");
    assert!(!shared.contains("cursor"), "{shared}");
}

/// Hide entries (`enabled = false`) are not enable lists: refused, whether
/// the edited file holds the hide entry or the other one does.
#[test]
fn hide_entries_are_refused() {
    let cli = Cli::new();
    cli.add_notes();
    let (root, _) = cli.project("hidden", true);
    let path = root.to_str().unwrap();
    append(
        &root,
        "project.toml",
        "\n[servers.notes]\nenabled = false\n",
    );
    cli.ok(&["project", "trust", path]);
    let shared_before = manifest(&root, "project.toml");
    for verb in ["enable", "disable"] {
        // The private file would layer over the shared hide entry.
        let doc = cli.fails(
            &[
                "server",
                verb,
                "notes",
                "--client",
                "codex",
                "--project",
                path,
            ],
            "invalid_value",
        );
        let message = doc["error"]["message"].as_str().unwrap();
        assert!(message.contains("hidden"), "{message}");
        assert!(message.contains("enabled = false"), "{message}");
        // The shared file holds it.
        cli.fails(
            &[
                "server",
                verb,
                "notes",
                "--client",
                "codex",
                "--project",
                path,
                "--shared",
            ],
            "invalid_value",
        );
    }
    assert_eq!(manifest(&root, "project.toml"), shared_before);
    assert!(!root.join(".surjection").join("project.local.toml").exists());

    // A private hide entry with the clients it hides the server for.
    let (private, _) = cli.project("private", false);
    let private_path = private.to_str().unwrap();
    append(
        &private,
        "project.local.toml",
        "\n[servers.notes]\nenabled = false\nclients = [\"codex\"]\n",
    );
    cli.ok(&["project", "trust", private_path]);
    let before = manifest(&private, "project.local.toml");
    cli.fails(
        &[
            "server",
            "enable",
            "notes",
            "--client",
            "claude-code",
            "--project",
            private_path,
        ],
        "invalid_value",
    );
    assert_eq!(manifest(&private, "project.local.toml"), before);
}

/// An untrusted or changed project exits 7 before anything else is
/// decided, also when the change would be a no-op or not found.
#[test]
fn a_changed_project_exits_7() {
    let cli = Cli::new();
    cli.add_notes();
    let (root, _) = cli.project("app", false);
    let path = root.to_str().unwrap();
    append(&root, "project.local.toml", "\n# edited by hand\n");
    let before = manifest(&root, "project.local.toml");
    for args in [
        &[
            "server",
            "enable",
            "notes",
            "--client",
            "codex",
            "--project",
            path,
        ][..],
        &[
            "server",
            "disable",
            "notes",
            "--client",
            "codex",
            "--project",
            path,
        ],
        &[
            "server",
            "disable",
            "nope",
            "--client",
            "codex",
            "--project",
            path,
        ],
    ] {
        let (code, doc) = cli.json(args);
        assert_eq!(code, 7, "{args:?}: {doc:#}");
        assert_eq!(doc["error"]["code"], "trust_required", "{doc:#}");
    }
    assert_eq!(manifest(&root, "project.local.toml"), before);
}

#[test]
fn edit_refuses_a_secret_value() {
    let cli = Cli::new();
    cli.add_notes();
    let before = cli.server_file("notes");
    let commits = cli.history().len();
    // Assembled at runtime so the repository holds no token-shaped string.
    let token = ["gh", "p_", "FAKEfake0123456789FAKEfake0123456789"].concat();
    let doc = cli.fails(
        &[
            "server",
            "edit",
            "notes",
            "--env",
            &format!("UPSTREAM={token}"),
        ],
        "leak_detected",
    );
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(!message.contains(&token), "{message}");
    assert_eq!(cli.server_file("notes"), before);
    assert_eq!(cli.history().len(), commits);
}

#[test]
fn completions_for_every_shell() {
    let cli = Cli::new();
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let output = cli.run(&["completions", shell]);
        assert_eq!(output.status.code(), Some(0), "{shell}: {output:?}");
        let script = String::from_utf8_lossy(&output.stdout);
        assert!(!script.trim().is_empty(), "{shell}");
        assert!(script.contains("server"), "{shell}: {script}");
        assert!(script.contains("surject"), "{shell}");
    }
    cli.usage(&["completions", "tcsh"]);
    assert!(!cli.home.exists(), "completions need no store");
}
