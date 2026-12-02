//! #41: the app is a GUI process, so on Windows every console program it
//! starts opens a console window unless the spawn sets `CREATE_NO_WINDOW`.
//! Every `Command::new` in the non-test sources of core and the app must
//! go through `agent_loadout_core::process::hide_window`: in the same
//! expression (`hide_window(&mut Command::new(..))`), or bound by
//! `let mut <name> = Command::new(..)` and passed as `hide_window(&mut
//! <name>)` within the next lines. A file of [`ALLOWED`] says why it needs
//! no helper. Aliases (`Command as ..`) and `CommandWrap::with_new` would
//! hide a spawn from this check and are refused.
//!
//! Hiding is opt-in per process: only the app's `main` turns it on. The
//! CLI (`crates/agent-loadout`) is a console program and never does, so its
//! git and `op` keep the user's terminal (ssh prompts, Ctrl+C).

use std::fs;
use std::path::{Path, PathBuf};

use agent_loadout_core::process;
use regex::Regex;

/// How many lines after `let mut <name> = Command::new(..)` may hold
/// `hide_window(&mut <name>)`.
const WINDOW: usize = 3;

/// The source folders checked, from the repository root.
const ROOTS: &[&str] = &["crates/agent-loadout-core/src", "src-tauri/src"];

/// Files whose commands start through a spawn that sets the flag itself.
const ALLOWED: &[(&str, &str)] = &[(
    "crates/agent-loadout-core/src/scan/external/skillspector/mod.rs",
    "its commands start only through scan::external::process::execute, whose job-object spawn \
     passes CreationFlags(CREATE_NO_WINDOW) (process-wrap's JobObject replaces creation flags set \
     on the Command, so hide_window would be lost there)",
)];

/// The scanner's spawn, which must keep passing the flag to process-wrap.
const SCANNER_SPAWN: &str = "crates/agent-loadout-core/src/scan/external/process.rs";

/// The app's entry point, which turns hiding on.
const APP_MAIN: &str = "src-tauri/src/main.rs";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root")
}

/// Every `.rs` file under `dir` that is not a test file.
fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("source folder") {
        let path = entry.expect("entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "tests" {
                sources(&path, out);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.starts_with("tests_") {
            out.push(path);
        }
    }
}

/// `line` without the contents of string and char literals (so their
/// braces don't count); `in_string` carries an open `"..."` across lines.
fn code_only(line: &str, in_string: &mut bool) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if *in_string {
            match c {
                '\\' => i += 1,
                '"' => {
                    *in_string = false;
                    out.push('"');
                }
                _ => {}
            }
        } else if c == '"' {
            *in_string = true;
            out.push('"');
        } else if c == '\'' && chars.get(i + 1) == Some(&'\\') {
            // An escaped char literal: '\'' or '\n' or '\u{7d}'.
            let end = (i + 3..chars.len()).find(|&j| chars[j] == '\'');
            out.push_str("' '");
            i = end.unwrap_or(chars.len());
        } else if c == '\'' && chars.get(i + 2) == Some(&'\'') {
            out.push_str("' '");
            i += 2;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

/// The file's code lines (number, text without literals' contents and
/// comments) outside `#[cfg(test)]` items.
fn non_test_lines(text: &str) -> Vec<(usize, String)> {
    let mut in_string = false;
    let lines: Vec<String> = text
        .lines()
        .map(|line| code_only(line, &mut in_string))
        .collect();
    let mut kept = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() == "#[cfg(test)]" {
            // Skip further attributes, then the item: one line, or a block.
            i += 1;
            while i < lines.len() && lines[i].trim().starts_with("#[") {
                i += 1;
            }
            let mut depth = 0i64;
            while i < lines.len() {
                let line = &lines[i];
                depth += line.matches('{').count() as i64;
                depth -= line.matches('}').count() as i64;
                i += 1;
                if depth <= 0 && (line.contains('}') || line.trim_end().ends_with(';')) {
                    break;
                }
            }
            continue;
        }
        if !lines[i].trim().is_empty() {
            kept.push((i + 1, lines[i].clone()));
        }
        i += 1;
    }
    kept
}

struct Patterns {
    spawn: Regex,
    inline: Regex,
    bound: Regex,
    evasion: Regex,
}

impl Patterns {
    fn new() -> Self {
        Self {
            spawn: Regex::new(r"\bCommand::new\(").unwrap(),
            inline: Regex::new(r"hide_window\(&mut (?:std::process::)?Command::new\(").unwrap(),
            bound: Regex::new(
                r"let mut (\w+)(?:\s*:\s*[\w:]+)? = (?:std::process::)?Command::new\(",
            )
            .unwrap(),
            evasion: Regex::new(r"\bCommand\s+as\b|\bCommandWrap::with_new\(").unwrap(),
        }
    }
}

/// What is wrong in one file's source, as `file:line: text`; `allowed`
/// files may spawn without the helper but must start nothing themselves.
/// Also the number of `Command::new` found.
fn check(rel: &str, text: &str, allowed: bool, patterns: &Patterns) -> (Vec<String>, usize) {
    let lines = non_test_lines(text);
    let mut problems = Vec::new();
    let mut spawns = 0;
    for (index, (number, line)) in lines.iter().enumerate() {
        let report = |why: &str| format!("{rel}:{number}: {why}: {}", line.trim());
        if patterns.evasion.is_match(line) {
            problems.push(report(
                "an alias or CommandWrap::with_new escapes this check",
            ));
        }
        if allowed {
            for start in [".spawn()", ".output()", ".status()"] {
                if line.contains(start) {
                    problems.push(report("starts a program in an allowlisted file"));
                }
            }
        }
        if !patterns.spawn.is_match(line) {
            continue;
        }
        spawns += 1;
        if allowed || patterns.inline.is_match(line) {
            continue;
        }
        let hidden = patterns.bound.captures(line).is_some_and(|bound| {
            let call = format!("hide_window(&mut {})", &bound[1]);
            lines[index + 1..lines.len().min(index + 1 + WINDOW)]
                .iter()
                .any(|(_, next)| next.contains(&call))
        });
        if !hidden {
            problems.push(report("no hide_window"));
        }
    }
    (problems, spawns)
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn every_spawn_hides_its_console_window() {
    let root = repo_root();
    let patterns = Patterns::new();
    let mut files = Vec::new();
    for dir in ROOTS {
        sources(&root.join(dir), &mut files);
    }
    files.sort();

    let mut checked = 0;
    let mut allowed_used = Vec::new();
    let mut problems = Vec::new();
    for path in &files {
        let rel = relative(&root, path);
        let text = fs::read_to_string(path).expect("source file");
        let allowed = ALLOWED.iter().any(|(file, _)| *file == rel);
        let (found, spawns) = check(&rel, &text, allowed, &patterns);
        problems.extend(found);
        checked += spawns;
        if allowed && spawns > 0 {
            allowed_used.push(rel);
        }
    }

    assert!(
        problems.is_empty(),
        "these spawns open a console window from the app on Windows; call \
         agent_loadout_core::process::hide_window on the command (or allowlist the file with a \
         reason in this test):\n{}",
        problems.join("\n")
    );
    // The scan found the known spawns (git, git config, taskkill, op, the
    // opener, the clipboard, SkillSpector's three): a broken scan must not
    // pass.
    assert!(checked >= 9, "only {checked} spawns found");
    for (file, reason) in ALLOWED {
        assert!(
            allowed_used.iter().any(|used| used == file),
            "{file} is allowlisted ({reason}) but starts nothing; remove it"
        );
    }

    let scanner = fs::read_to_string(root.join(SCANNER_SPAWN)).expect("scanner spawn");
    assert!(
        scanner.contains("use crate::process::CREATE_NO_WINDOW;")
            && scanner.contains("CreationFlags(CREATE_NO_WINDOW)"),
        "{SCANNER_SPAWN} must pass CREATE_NO_WINDOW to process-wrap"
    );
}

/// Only the app turns hiding on, at the start of `main`; core and the CLI
/// never do.
#[test]
fn only_the_app_hides_console_windows() {
    let root = repo_root();
    let main = fs::read_to_string(root.join(APP_MAIN)).expect("app main");
    let main_fn = main.split("fn main() {").nth(1).expect("fn main");
    let first = main_fn
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("//"))
        .unwrap_or_default();
    assert_eq!(
        first, "agent_loadout_core::process::hide_console_windows();",
        "the app must turn hiding on first thing in main"
    );

    let mut files = Vec::new();
    sources(&root.join("crates/agent-loadout-core/src"), &mut files);
    sources(&root.join("crates/agent-loadout/src"), &mut files);
    for path in files {
        let rel = relative(&root, &path);
        let text = fs::read_to_string(&path).expect("source file");
        for (number, line) in non_test_lines(&text) {
            assert!(
                !line.contains("hide_console_windows()") || line.contains("pub fn"),
                "{rel}:{number} turns console hiding on outside the app"
            );
        }
    }
}

/// Off by default (the CLI's case), on once the process asks (the app's).
/// The only test in this binary that turns it on.
#[test]
fn hiding_is_off_until_the_process_turns_it_on() {
    assert!(!process::hiding_console_windows());
    let mut command = std::process::Command::new("git");
    let returned: *const std::process::Command = process::hide_window(&mut command);
    assert!(std::ptr::eq(returned, &raw const command));
    process::hide_console_windows();
    assert!(process::hiding_console_windows());
    process::hide_console_windows();
    assert!(process::hiding_console_windows());
}

#[test]
fn test_code_and_literals_are_skipped_but_code_after_them_is_not() {
    let text = "fn a() {}\n#[cfg(test)]\nmod tests;\nfn b() {}\n#[cfg(test)]\n#[allow(dead_code)]\n\
                mod inline {\n    let s = \"}}\";\n    let c = '}';\n    let m = \"{\n    }\";\n    \
                fn c() {\n    }\n}\nfn d() {}\n// Command::new(x)\nlet e = '\\'';\n";
    let kept: Vec<usize> = non_test_lines(text).iter().map(|(n, _)| *n).collect();
    assert_eq!(kept, vec![1, 4, 15, 17]);
    let mut open = false;
    assert_eq!(
        code_only(r#"f("a{\"}", 'x', '\u{7d}') // Command::new("#, &mut open),
        r#"f("", ' ', ' ') "#
    );
    assert!(!open);
}

#[test]
fn the_checker_flags_what_it_should() {
    let patterns = Patterns::new();
    let problems = |source: &str| check("f.rs", source, false, &patterns).0;
    // Accepted forms.
    assert!(problems("let o = hide_window(&mut Command::new(git)).output();").is_empty());
    assert!(problems("hide_window(&mut std::process::Command::new(p))\n    .spawn();").is_empty());
    assert!(problems("let mut command = Command::new(p);\nhide_window(&mut command)\n").is_empty());
    assert!(
        problems("let mut c = Command::new(p);\nc.arg(x);\nc.arg(y);\nhide_window(&mut c);")
            .is_empty()
    );
    // A bare spawn, the helper on another command, too far away, unbound.
    for source in [
        "Command::new(p).spawn();",
        "let mut c = Command::new(p);\nhide_window(&mut other);",
        "let mut c = Command::new(p);\n1;\n2;\n3;\nhide_window(&mut c);",
        "let c = Command::new(p);\nhide_window(&mut c);",
        "hide_window(&mut x);\nlet mut c = Command::new(p);",
    ] {
        assert_eq!(problems(source).len(), 1, "{source}");
    }
    // Ways around the check.
    for source in [
        "use std::process::Command as Cmd;",
        "use tokio::process::Command as Tokio;",
        "use std::process::{Command as C, Stdio};",
        "let wrap = CommandWrap::with_new(\"git\", |c| {});",
    ] {
        assert_eq!(problems(source).len(), 1, "{source}");
    }
    assert!(problems("use std::os::windows::process::CommandExt as _;").is_empty());
    // A spawn in a string or a comment is no spawn.
    assert!(problems("let s = \"Command::new(x)\"; // Command::new(y)").is_empty());
    // An allowlisted file may build commands but start none itself.
    let allowed = |source: &str| check("f.rs", source, true, &patterns).0;
    assert!(allowed("let mut c = Command::new(p);\nexecute(c);").is_empty());
    assert_eq!(allowed("let mut c = Command::new(p);\nc.spawn();").len(), 1);
}
