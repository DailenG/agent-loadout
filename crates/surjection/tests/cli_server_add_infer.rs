//! `surject server add <URL>` and `server add -- <COMMAND...>` with the id
//! and the clients inferred (#47), and `surject server check` with its
//! host consent, against a temp home and a local stub server.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Output;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use surjection_testkit::TempHome;

struct Cli {
    th: TempHome,
    home: PathBuf,
}

impl Cli {
    /// Codex and Claude Code detected (their folders exist).
    fn new() -> Self {
        let th = TempHome::new();
        std::fs::create_dir_all(th.home().join(".codex")).unwrap();
        std::fs::create_dir_all(th.home().join(".claude")).unwrap();
        let home = th.root().join("lh");
        Self { th, home }
    }

    fn run(&self, args: &[&str]) -> Output {
        let mut command = self.th.command(env!("CARGO_BIN_EXE_surject"));
        // Windows sockets need `SystemRoot`, which the cleared test
        // environment drops (every real environment has it).
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        command
            .arg("--home")
            .arg(&self.home)
            .args(args)
            .output()
            .expect("run surjection")
    }

    fn json(&self, args: &[&str]) -> Value {
        let output = self.run(&[&["--json"], args].concat());
        stdout_json(&output)
    }

    fn server(&self, id: &str) -> Value {
        self.json(&["server", "show", id])["server"].clone()
    }
}

fn stdout_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "stdout is not JSON ({err}):\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[test]
fn a_positional_address_infers_the_id_transport_and_clients() {
    let cli = Cli::new();
    let added = cli.json(&["server", "add", "https://mcp.sentry.dev/mcp"]);
    assert_eq!(added["server"], "sentry", "{added}");
    assert_eq!(added["clients"], json!(["claude-code", "codex"]));
    let server = cli.server("sentry");
    assert_eq!(server["transport"], "http");
    assert_eq!(server["url"], "https://mcp.sentry.dev/mcp");

    // The same address again: the id is numbered.
    let again = cli.json(&[
        "server",
        "add",
        "https://mcp.sentry.dev/mcp",
        "--no-clients",
    ]);
    assert_eq!(again["server"], "sentry-2");
    assert_eq!(again["clients"], Value::Null);
    assert!(cli.server("sentry-2").get("enable").is_none());

    // An SSE address: Codex cannot run SSE, so only Claude Code.
    let sse = cli.json(&["server", "add", "https://mcp.atlassian.com/v1/sse"]);
    assert_eq!(sse["server"], "atlassian");
    assert_eq!(sse["clients"], json!(["claude-code"]));
    assert_eq!(cli.server("atlassian")["transport"], "sse");

    // `--client` still wins; `<id> --url` still works.
    let named = cli.json(&[
        "server",
        "add",
        "notes",
        "--url",
        "https://notes.example.test/mcp",
        "--client",
        "codex",
    ]);
    assert_eq!(named["server"], "notes");
    assert_eq!(named["clients"], json!(["codex"]));

    // A repository is not a remote server: `--from` is suggested.
    let repo = cli.run(&[
        "--json",
        "server",
        "add",
        "https://github.com/acme/weather-mcp",
    ]);
    assert_eq!(repo.status.code(), Some(1));
    let error = &stdout_json(&repo)["error"];
    assert_eq!(error["code"], "invalid_value");
    assert!(
        error["message"].as_str().unwrap().contains("--from"),
        "{error}"
    );

    // The address given twice is refused.
    let twice = cli.run(&[
        "--json",
        "server",
        "add",
        "https://a.example.test/mcp",
        "--url",
        "https://b.example.test/mcp",
    ]);
    assert_eq!(twice.status.code(), Some(1));
    assert_eq!(stdout_json(&twice)["error"]["code"], "invalid_value");
}

#[test]
fn a_command_infers_the_id_from_its_package() {
    let cli = Cli::new();
    let added = cli.json(&[
        "server",
        "add",
        "--",
        "npx",
        "-y",
        "@modelcontextprotocol/server-everything",
    ]);
    assert_eq!(added["server"], "everything", "{added}");
    assert_eq!(added["clients"], json!(["claude-code", "codex"]));
    let server = cli.server("everything");
    assert_eq!(server["transport"], "stdio");
    assert_eq!(server["command"], "npx");

    let output = cli.run(&[
        "server",
        "add",
        "--no-clients",
        "--",
        "uvx",
        "mcp-server-fetch",
    ]);
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Added server fetch"), "{text}");
    assert!(text.contains("Not enabled for any client yet"), "{text}");
}

/// A stub MCP server answering every request with a JSON-RPC result;
/// requests are counted.
fn open_stub() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            counter.fetch_add(1, Ordering::SeqCst);
            read_request(&mut stream);
            let body = r#"{"jsonrpc":"2.0","id":1,"result":{"serverInfo":{"name":"stub"}}}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.flush();
        }
    });
    (url, hits)
}

/// Reads the head and its `Content-Length` body, so closing the
/// connection does not reset it before the client reads the answer.
fn read_request(stream: &mut std::net::TcpStream) {
    let mut data = Vec::new();
    let mut buf = [0u8; 4096];
    let end = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    };
    let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
    let length: usize = head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0);
    while data.len() < end + length {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    }
}

#[test]
fn check_needs_the_host_allowed_and_reports_the_outcome() {
    let cli = Cli::new();
    let (url, hits) = open_stub();

    // Not a terminal and no answer recorded: refused, nothing sent.
    let refused = cli.run(&["--json", "server", "check", &url]);
    assert_eq!(refused.status.code(), Some(4), "{refused:?}");
    assert_eq!(stdout_json(&refused)["error"]["code"], "host_waiting");
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // --allow-host answers for scripts, and is remembered.
    let checked = cli.json(&["server", "check", &url, "--allow-host"]);
    let check = &checked["check"];
    assert_eq!(check["outcome"], "open", "{checked}");
    assert_eq!(check["status"], 200);
    assert!(check["detail"].as_str().unwrap().contains("stub"));
    let again = cli.json(&["server", "check", &url]);
    assert_eq!(again["check"]["outcome"], "open");
    let settings =
        std::fs::read_to_string(cli.home.join("state").join("local-settings.toml")).unwrap();
    assert!(settings.contains("[address_check_hosts]"), "{settings}");

    // A server id checks its address; a local server has none.
    cli.json(&[
        "server",
        "add",
        "local",
        "--no-clients",
        "--",
        "npx",
        "-y",
        "pkg",
    ]);
    let local = cli.run(&["--json", "server", "check", "local"]);
    assert_eq!(local.status.code(), Some(1));
    assert_eq!(stdout_json(&local)["error"]["code"], "invalid_value");
    cli.json(&["server", "add", "remote", "--url", &url, "--no-clients"]);
    let remote = cli.json(&["server", "check", "remote"]);
    assert_eq!(remote["check"]["outcome"], "open", "{remote}");

    // Plain http to another host is refused before anything is asked.
    let insecure = cli.run(&["--json", "server", "check", "http://mcp.example.test/mcp"]);
    assert_eq!(insecure.status.code(), Some(1));
    assert_eq!(stdout_json(&insecure)["error"]["code"], "invalid_value");
}
