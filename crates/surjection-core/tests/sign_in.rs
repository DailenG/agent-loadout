//! Client sign-in (#47): the adapter metadata and the login command runner
//! against a stub program installed as `codex` on a temp `PATH`.

use std::time::{Duration, Instant};

use surjection_core::ErrorCode;
use surjection_core::Os;
use surjection_core::adapters::sign_in::{self, SignIn, SignInKind};
use surjection_core::adapters::{ADAPTERS, adapter};
use surjection_core::fs::RealFs;
use surjection_testkit::TempHome;
use surjection_testkit::gh_stub::{self, LOG_FILE};

fn host_os() -> Os {
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Linux
    }
}

#[test]
fn only_documented_commands_are_verified_and_runnable() {
    for spec in ADAPTERS {
        let how = SignIn::for_spec(spec);
        if how.kind == SignInKind::Command {
            assert!(how.verified, "{}: a command must be verified", spec.id);
            assert!(
                how.docs_url.is_some(),
                "{}: a command needs its source",
                spec.id
            );
            let line = how.command_line("weather").unwrap();
            assert_eq!(
                line.last().map(String::as_str),
                Some("weather"),
                "{}",
                spec.id
            );
        }
        if how.verified {
            assert!(how.docs_url.is_some(), "{}", spec.id);
        }
    }
    let codex = SignIn::for_spec(adapter("codex").unwrap());
    assert_eq!(
        codex.command_line("n8n").unwrap(),
        ["codex", "mcp", "login", "n8n"]
    );
    let claude = SignIn::for_spec(adapter("claude-code").unwrap());
    assert_eq!(
        claude.command_line("n8n").unwrap(),
        ["claude", "mcp", "login", "n8n"]
    );
    // Claude Desktop takes remote servers as connectors.
    let desktop = SignIn::for_spec(adapter("claude-desktop").unwrap());
    assert_eq!(desktop.kind, SignInKind::Connector);
    assert!(desktop.command.is_none());
    let gemini = SignIn::for_spec(adapter("gemini").unwrap());
    assert_eq!(gemini.kind, SignInKind::InClient);
    assert!(
        gemini
            .steps_for("Gemini CLI", "n8n", Os::Linux)
            .contains("/mcp auth n8n")
    );
    // A name with shell characters is quoted for the platform, and its
    // command is not run from the app (shown as a step instead).
    let codex_spec = adapter("codex").unwrap();
    assert_eq!(
        codex.command_text("github & tools", Os::Windows).unwrap(),
        "codex mcp login \"github & tools\""
    );
    assert_eq!(
        codex.command_text("it's", Os::Linux).unwrap(),
        "codex mcp login 'it'\\''s'"
    );
    assert_eq!(
        SignIn::for_entry(codex_spec, "github & tools").kind,
        SignInKind::InClient
    );
    assert_eq!(
        SignIn::for_entry(codex_spec, "github").kind,
        SignInKind::Command
    );
}

#[test]
fn the_login_command_starts_hidden_with_only_the_entry_name() {
    let th = TempHome::new();
    let bin = th.root().join("stub-bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::copy(
        gh_stub::binary(),
        bin.join(format!("codex{}", std::env::consts::EXE_SUFFIX)),
    )
    .unwrap();
    let env = th
        .env_builder(host_os())
        .var("PATH", bin.as_os_str())
        .var("PATHEXT", ".EXE")
        .build();
    let spec = adapter("codex").unwrap();
    let started = sign_in::start(&env, &RealFs, spec, "n8n-pes", Duration::from_secs(30)).unwrap();
    assert_eq!(started.command_line, "codex mcp login n8n-pes");
    assert!(started.program.starts_with(&bin));
    // The stub logs its arguments; the start did not wait for it.
    let log = bin.join(LOG_FILE);
    let begun = Instant::now();
    while !log.exists() && begun.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let calls = std::fs::read_to_string(&log).unwrap();
    assert_eq!(calls.trim(), "mcp login n8n-pes");

    // A client without a verified command, a name that is not a plain
    // entry name, and a program not on PATH are refused.
    let gemini = adapter("gemini").unwrap();
    let err = sign_in::start(&env, &RealFs, gemini, "n8n", Duration::from_secs(1)).unwrap_err();
    assert_eq!(err.code(), ErrorCode::NotFound);
    let err = sign_in::start(&env, &RealFs, spec, "a b;c", Duration::from_secs(1)).unwrap_err();
    assert_eq!(err.code(), ErrorCode::InvalidValue);
    let claude = adapter("claude-code").unwrap();
    let err = sign_in::start(&env, &RealFs, claude, "n8n", Duration::from_secs(1)).unwrap_err();
    assert_eq!(err.code(), ErrorCode::NotFound);
    assert!(err.message().contains("claude"), "{err}");
}
