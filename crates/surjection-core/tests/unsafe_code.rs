//! `unsafe` lives in one module (#58): the workspace lint is
//! `unsafe_code = "deny"` (the app keeps `forbid`), and only
//! `crates/surjection-core/src/secrets/user_env/windows.rs` may allow it,
//! for the registry calls and the `WM_SETTINGCHANGE` broadcast. This test
//! fails on `unsafe` or `allow(unsafe_code)` in any other Rust file of the
//! repository (tests included), on an `unsafe` block there without a
//! `// SAFETY:` comment just above it, and on a manifest that loosens the
//! lint further.

use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

/// The one file allowed `unsafe`, from the repository root.
const ALLOWED: &str = "crates/surjection-core/src/secrets/user_env/windows.rs";

/// Folders scanned, from the repository root.
const ROOTS: &[&str] = &["crates", "src-tauri"];

/// Folders never scanned (build output, generated code, dependencies).
const SKIPPED: &[&str] = &["target", "gen", "node_modules"];

/// How many lines above an `unsafe` block its `// SAFETY:` comment may start.
const SAFETY_WINDOW: usize = 6;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root")
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("source folder") {
        let path = entry.expect("entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if !SKIPPED.contains(&name.as_str()) {
                rust_files(&path, out);
            }
        } else if name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// The code of `text`, line by line, with comments and the contents of
/// string and char literals blanked (raw strings included), so a word in a
/// message or a doc comment does not count.
fn code_lines(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if chars[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            continue;
        }
        // Raw strings: r"..", r#".."#, br#".."#.
        if c == 'r'
            && !chars[..i]
                .last()
                .is_some_and(|p| p.is_alphanumeric() || *p == '_')
        {
            let mut j = i + 1;
            let mut hashes = 0;
            while chars.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if chars.get(j) == Some(&'"') {
                out.push('"');
                j += 1;
                while j < chars.len() {
                    if chars[j] == '"' && (0..hashes).all(|k| chars.get(j + 1 + k) == Some(&'#')) {
                        j += 1 + hashes;
                        break;
                    }
                    if chars[j] == '\n' {
                        out.push('\n');
                    }
                    j += 1;
                }
                out.push('"');
                i = j;
                continue;
            }
        }
        if c == '"' {
            out.push('"');
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                }
                if chars.get(i) == Some(&'\n') {
                    out.push('\n');
                }
                i += 1;
            }
            out.push('"');
            i += 1;
            continue;
        }
        if c == '\'' {
            // A char literal ('x', '\n', '\u{7d}'); a lifetime stays code.
            let end = if next == Some('\\') {
                (i + 2..chars.len().min(i + 12)).find(|&j| chars[j] == '\'')
            } else if chars.get(i + 2) == Some(&'\'') {
                Some(i + 2)
            } else {
                None
            };
            if let Some(end) = end {
                out.push_str("' '");
                i = end + 1;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out.lines().map(str::to_owned).collect()
}

struct Patterns {
    unsafe_word: Regex,
    allow: Regex,
    block: Regex,
}

impl Patterns {
    fn new() -> Self {
        Self {
            unsafe_word: Regex::new(r"\bunsafe\b").unwrap(),
            allow: Regex::new(r"allow\s*\(([^)]*\b)?unsafe_code\b").unwrap(),
            block: Regex::new(r"\bunsafe\s*\{").unwrap(),
        }
    }
}

/// What is wrong in one file, as `file:line: text`.
fn check(rel: &str, text: &str, patterns: &Patterns) -> Vec<String> {
    let code = code_lines(text);
    let raw: Vec<&str> = text.lines().collect();
    let mut problems = Vec::new();
    for (index, line) in code.iter().enumerate() {
        let shown = raw.get(index).copied().unwrap_or_default().trim();
        if rel != ALLOWED {
            if patterns.unsafe_word.is_match(line) || patterns.allow.is_match(line) {
                problems.push(format!("{rel}:{}: {shown}", index + 1));
            }
            continue;
        }
        if patterns.block.is_match(line) {
            let from = index.saturating_sub(SAFETY_WINDOW);
            if !raw[from..index]
                .iter()
                .any(|above| above.trim_start().starts_with("// SAFETY:"))
            {
                problems.push(format!(
                    "{rel}:{}: unsafe block without a `// SAFETY:` comment above it",
                    index + 1
                ));
            }
        }
    }
    problems
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn unsafe_code_lives_only_in_the_user_env_backend() {
    let root = repo_root();
    let patterns = Patterns::new();
    let mut files = Vec::new();
    for dir in ROOTS {
        rust_files(&root.join(dir), &mut files);
    }
    assert!(files.len() > 100, "found only {} Rust files", files.len());
    assert!(
        files.iter().any(|path| relative(&root, path) == ALLOWED),
        "{ALLOWED} is gone; update this test"
    );
    let problems: Vec<String> = files
        .iter()
        .flat_map(|path| {
            let text = fs::read_to_string(path).expect("source file");
            check(&relative(&root, path), &text, &patterns)
        })
        .collect();
    assert!(
        problems.is_empty(),
        "`unsafe` is allowed only in {ALLOWED} (with a SAFETY comment on each block):\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_lint_stays_deny_in_the_workspace_and_forbid_in_the_app() {
    let root = repo_root();
    let lint = Regex::new(r#"(?m)^unsafe_code\s*=\s*"(\w+)""#).unwrap();
    let level = |manifest: &str| -> Vec<String> {
        let text = fs::read_to_string(root.join(manifest)).expect("manifest");
        lint.captures_iter(&text)
            .map(|caps| caps[1].to_owned())
            .collect()
    };
    assert_eq!(level("Cargo.toml"), ["deny"]);
    assert_eq!(level("src-tauri/Cargo.toml"), ["forbid"]);
    // Every other manifest inherits the workspace lints.
    let inherits = Regex::new(r"\[lints\]\r?\nworkspace = true").unwrap();
    for entry in fs::read_dir(root.join("crates")).unwrap() {
        let manifest = entry.unwrap().path().join("Cargo.toml");
        if !manifest.is_file() {
            continue;
        }
        let text = fs::read_to_string(&manifest).unwrap();
        assert!(
            !lint.is_match(&text) && inherits.is_match(&text),
            "{} must inherit the workspace lints",
            manifest.display()
        );
    }
}

#[test]
fn the_checker_flags_what_it_should() {
    let patterns = Patterns::new();
    let flagged = |text: &str| !check("crates/x/src/lib.rs", text, &patterns).is_empty();
    assert!(flagged("fn f() { unsafe { g() } }"));
    assert!(flagged("unsafe fn f() {}"));
    assert!(flagged("#![allow(unsafe_code)]"));
    assert!(flagged("#[allow(dead_code, unsafe_code)]"));
    assert!(!flagged("// unsafe is not used here"));
    assert!(!flagged("let s = \"unsafe { }\";"));
    assert!(!flagged("let s = r#\"an \"unsafe\" word\"#;"));
    assert!(!flagged("/* unsafe */ fn f() {}"));
    assert!(!flagged("let c = '\"'; let unsafe_ish = 1;"));

    let in_allowed = |text: &str| check(ALLOWED, text, &patterns);
    assert!(in_allowed("// SAFETY: fine\nlet x = unsafe { f() };").is_empty());
    assert_eq!(in_allowed("let x = unsafe { f() };").len(), 1);
}
