//! The log file and the diagnostic report in the app (SPEC 4.5, M55): the
//! report Copy diagnostic report puts on the clipboard, and the `ipc.end`
//! lines of every command. Nothing here sends anything.
//!
//! Each command logs exactly one `ipc.end` with its own name: a command that
//! is only a [`super::blocking`] call passes its name to it; any other
//! command wraps its whole body in [`logged`] (async) or [`logged_sync`].

use std::io::Write as _;
use std::process::{Command, Stdio};
use std::time::Instant;

use agent_loadout_core::diagnostics::log;
use agent_loadout_core::diagnostics::report::{self, ReportOptions};
use agent_loadout_core::{Os, brand};
use serde::Serialize;
use specta::Type;

use super::{AppState, CmdResult, Core, IpcError, blocking};

/// The report, and whether it reached the clipboard. When it did not, the
/// window shows it for the user to copy by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCopy {
    pub copied: bool,
    /// Markdown, redacted by the core (no secret values, file contents,
    /// remote URLs or full paths).
    pub report: String,
}

/// The report text.
pub fn report(core: &Core, channel: Option<&str>) -> String {
    let program = format!("{}/{}", brand::APP_CLIENT_NAME, env!("CARGO_PKG_VERSION"));
    report::build(
        &core.env,
        core.fs.as_ref(),
        &core.home,
        &ReportOptions {
            program: &program,
            channel,
            log_lines: report::DEFAULT_LOG_LINES,
        },
    )
}

/// Builds the report and hands it to `write` (the clipboard).
pub fn copy_report(
    core: &Core,
    channel: Option<&str>,
    write: impl FnOnce(&str) -> Result<(), String>,
) -> DiagnosticCopy {
    let report = report(core, channel);
    let copied = write(&report).is_ok();
    DiagnosticCopy { copied, report }
}

/// How this build was installed: the Tauri bundle type (`nsis`,
/// `appimage`, `deb`, ...), or a development build.
fn channel() -> String {
    tauri::utils::platform::bundle_type().map_or_else(
        || "development build".to_owned(),
        |bundle| bundle.to_string(),
    )
}

/// Copies the diagnostic report to the clipboard from the backend (a web
/// view may refuse `navigator.clipboard` once the report has arrived) and
/// returns it, so the window can show it when copying failed.
#[tauri::command]
#[specta::specta]
pub async fn copy_diagnostic_report(
    state: tauri::State<'_, AppState>,
) -> CmdResult<DiagnosticCopy> {
    let channel = channel();
    blocking(&state, "copy_diagnostic_report", move |core| {
        Ok(copy_report(core, Some(&channel), |text| {
            write_clipboard(core.os(), |name| core.env.var(name).is_some(), text)
        }))
    })
    .await
}

/// The programs that put stdin on the clipboard, in the order tried:
/// `clip.exe` (Windows), `pbcopy` (macOS), and on Linux `wl-copy` under
/// Wayland, then `xclip` and `xsel`.
pub fn clipboard_programs(
    os: Os,
    has_var: impl Fn(&str) -> bool,
) -> Vec<(&'static str, &'static [&'static str])> {
    const WL_COPY: (&str, &[&str]) = ("wl-copy", &[]);
    const XCLIP: (&str, &[&str]) = ("xclip", &["-selection", "clipboard"]);
    const XSEL: (&str, &[&str]) = ("xsel", &["--clipboard", "--input"]);
    match os {
        Os::Windows => vec![("clip.exe", &[])],
        Os::MacOs => vec![("pbcopy", &[])],
        Os::Linux if has_var("WAYLAND_DISPLAY") => vec![WL_COPY, XCLIP, XSEL],
        Os::Linux => vec![XCLIP, XSEL, WL_COPY],
    }
}

/// The bytes a clipboard program reads: UTF-16LE with a byte order mark
/// for `clip.exe` (which reads the console code page otherwise), else
/// UTF-8.
pub fn clipboard_bytes(os: Os, text: &str) -> Vec<u8> {
    match os {
        Os::Windows => [0xFF, 0xFE]
            .into_iter()
            .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
            .collect(),
        Os::Linux | Os::MacOs => text.as_bytes().to_vec(),
    }
}

/// Puts `text` on the clipboard with the first program that succeeds.
fn write_clipboard(os: Os, has_var: impl Fn(&str) -> bool, text: &str) -> Result<(), String> {
    let bytes = clipboard_bytes(os, text);
    let mut last = "no clipboard program".to_owned();
    for (program, args) in clipboard_programs(os, has_var) {
        match run_clipboard(program, args, &bytes) {
            Ok(()) => return Ok(()),
            Err(err) => last = format!("{program}: {err}"),
        }
    }
    Err(last)
}

fn run_clipboard(program: &str, args: &[&str], bytes: &[u8]) -> Result<(), String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // CREATE_NO_WINDOW: no console window flashes behind the app.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|err| err.to_string())?;
    let written = child
        .stdin
        .take()
        .ok_or_else(|| "no stdin".to_owned())
        .and_then(|mut stdin| stdin.write_all(bytes).map_err(|err| err.to_string()));
    let status = child.wait().map_err(|err| err.to_string())?;
    written?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("exited with {status}"))
    }
}

/// Runs a command's whole body and writes its `ipc.end`.
pub(crate) async fn logged<T>(
    name: &'static str,
    body: impl Future<Output = CmdResult<T>>,
) -> CmdResult<T> {
    let started = Instant::now();
    let result = body.await;
    finished(name, &result, started);
    result
}

/// [`logged`] for a synchronous command.
pub(crate) fn logged_sync<T>(
    name: &'static str,
    body: impl FnOnce() -> CmdResult<T>,
) -> CmdResult<T> {
    let started = Instant::now();
    let result = body();
    finished(name, &result, started);
    result
}

/// Writes `ipc.end` for the command `name` that started at `started`.
pub(crate) fn finished<T>(name: &str, result: &Result<T, IpcError>, started: Instant) {
    log::finished(
        "ipc.end",
        name,
        result.as_ref().err().map(|err| err.code),
        started,
    );
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Mutex;

    use agent_loadout_core::diagnostics::log::Logger;

    use super::*;
    use crate::commands::tests::Fx;
    use crate::commands::{Reviews, prepare_core, run_blocking};

    /// Tests that install the process-wide logger run one at a time.
    static LOGGER: Mutex<()> = Mutex::new(());

    fn state(core: Core) -> AppState {
        let (core, newer) = prepare_core(core);
        AppState {
            core,
            picked: Mutex::new(HashMap::new()),
            reviews: Mutex::new(Reviews::default()),
            scanner: Default::default(),
            newer,
        }
    }

    /// The `ipc.end` lines naming `name` in the log of `home`.
    fn ends(log: &Path, name: &str) -> usize {
        std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains(&format!(" ipc.end name={name} ")))
            .count()
    }

    fn count_servers(core: &Core) -> CmdResult<usize> {
        Ok(core.open_store()?.map_or(0, |_| 1))
    }

    #[test]
    fn every_invoke_logs_one_ipc_end_with_the_name_it_was_given() {
        let _serial = LOGGER.lock().unwrap_or_else(|err| err.into_inner());
        let fx = Fx::new();
        fx.core.open_store_for_change().unwrap();
        let logger = Logger::for_home(&fx.core.env, &fx.core.home, "app").unwrap();
        let log_file = logger.path();
        log::install(logger);
        let Fx { th: _th, core, .. } = fx;
        let state = state(core);

        tauri::async_runtime::block_on(async {
            // A function passed directly logs the command's name, not the
            // function's.
            blocking(&state, "m55_direct_probe", count_servers)
                .await
                .unwrap();
            // A command calling the core twice logs one end, after both.
            logged("m55_twice_probe", async {
                run_blocking(&state, count_servers).await?;
                run_blocking(&state, count_servers).await
            })
            .await
            .unwrap();
            // An early error is logged too.
            let failed: CmdResult<()> = logged("m55_failed_probe", async {
                Err(IpcError {
                    code: agent_loadout_core::ErrorCode::NotFound,
                    message: "gone".to_owned(),
                })
            })
            .await;
            assert!(failed.is_err());
        });
        let _ = logged_sync("m55_sync_probe", || Ok(()));
        log::uninstall();

        assert_eq!(ends(&log_file, "m55_direct_probe"), 1);
        assert_eq!(ends(&log_file, "count_servers"), 0);
        assert_eq!(ends(&log_file, "m55_twice_probe"), 1);
        assert_eq!(ends(&log_file, "m55_sync_probe"), 1);
        let text = std::fs::read_to_string(&log_file).unwrap();
        assert!(
            text.contains(" ipc.end name=m55_failed_probe outcome=error code=not_found "),
            "{text}"
        );
    }

    /// Every command in `src/commands` logs one `ipc.end` with its own name:
    /// its body is one `blocking(.., "<name>", ..)` call, or starts with
    /// `logged("<name>"` / `logged_sync("<name>"` (and calls only
    /// `run_blocking`), or (`app_info`) calls `finished` with its name.
    #[test]
    fn every_command_names_itself_once() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("commands");
        let mut checked = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let file = path.file_name().unwrap().to_string_lossy().into_owned();
            if file.starts_with("tests") || !file.ends_with(".rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path)
                .unwrap()
                .replace("\r\n", "\n");
            for (name, body) in command_bodies(&text) {
                checked += 1;
                // Without whitespace, so rustfmt's line breaks do not matter.
                let code: String = body.split_whitespace().collect();
                let quoted = format!("\"{name}\"");
                let named = code.matches(&quoted).count();
                let starts_logged = [
                    "logged(",
                    "diagnostics::logged(",
                    "diagnostics::logged_sync(",
                ]
                .iter()
                .any(|call| code.starts_with(&format!("{call}{quoted},")));
                let plain_blocking = code.matches("blocking(").count()
                    - code.matches("run_blocking(").count()
                    - code.matches("spawn_blocking(").count();
                let ok = if starts_logged {
                    named == 1 && plain_blocking == 0
                } else if plain_blocking == 1 {
                    named == 1
                        && code.contains(&format!("blocking(&state,{quoted},"))
                        && !code.contains("run_blocking(")
                } else {
                    name == "app_info" && code.contains(&format!("finished::<()>({quoted},"))
                };
                assert!(ok, "{file}: `{name}` does not log one ipc.end:\n{body}");
            }
        }
        assert!(checked > 100, "only {checked} commands found");
    }

    /// `(name, body)` of every `#[tauri::command]` function in `text` (the
    /// attribute alone on its line, so mentions in strings do not count).
    fn command_bodies(text: &str) -> Vec<(String, String)> {
        const ATTRIBUTE: &str = "\n#[tauri::command]\n";
        let mut out = Vec::new();
        let mut rest = text;
        while let Some(at) = rest.find(ATTRIBUTE) {
            rest = &rest[at + ATTRIBUTE.len()..];
            let fn_at = rest.find("fn ").unwrap();
            let name: String = rest[fn_at + 3..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            // The body starts at the first `{` after the parameter list.
            let params = fn_at + rest[fn_at..].find('(').unwrap();
            let mut depth = 0;
            let mut close = params;
            for (i, c) in rest[params..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close = params + i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let open = close + rest[close..].find('{').unwrap();
            let mut depth = 0;
            let mut end = open;
            for (i, c) in rest[open..].char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = open + i;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            out.push((name, rest[open + 1..end].to_owned()));
            rest = &rest[end..];
        }
        out
    }

    #[test]
    fn the_report_reaches_the_clipboard_or_comes_back_to_show() {
        let fx = Fx::new();
        fx.core.open_store_for_change().unwrap();
        let mut copied = String::new();
        let done = copy_report(&fx.core, Some("nsis"), |text| {
            copied = text.to_owned();
            Ok(())
        });
        assert!(done.copied);
        assert_eq!(copied, done.report);
        let text = &done.report;
        assert!(text.starts_with("# Loadout diagnostic report"), "{text}");
        assert!(
            text.contains(&format!(
                "Program: loadout-app/{}",
                env!("CARGO_PKG_VERSION")
            )),
            "{text}"
        );
        assert!(text.contains("Install channel: nsis"), "{text}");
        assert!(text.contains("Store commits: 1"), "{text}");
        let root = fx.th.root().to_string_lossy().into_owned();
        for form in [
            root.clone(),
            root.replace('\\', "/"),
            root.replace('\\', "\\\\"),
        ] {
            assert!(!text.contains(&form), "{form:?} in the report:\n{text}");
        }

        let failed = copy_report(&fx.core, None, |_| Err("no clipboard".to_owned()));
        assert!(!failed.copied);
        assert!(failed.report.starts_with("# Loadout diagnostic report"));
    }

    #[test]
    fn clipboard_programs_per_platform() {
        let none = |_: &str| false;
        assert_eq!(clipboard_programs(Os::Windows, none)[0].0, "clip.exe");
        assert_eq!(clipboard_programs(Os::MacOs, none)[0].0, "pbcopy");
        assert_eq!(clipboard_programs(Os::Linux, none)[0].0, "xclip");
        let wayland = |name: &str| name == "WAYLAND_DISPLAY";
        assert_eq!(clipboard_programs(Os::Linux, wayland)[0].0, "wl-copy");
        assert_eq!(
            clipboard_bytes(Os::Windows, "a~"),
            vec![0xFF, 0xFE, b'a', 0, b'~', 0]
        );
        assert_eq!(clipboard_bytes(Os::Linux, "a~"), b"a~".to_vec());
    }
}
