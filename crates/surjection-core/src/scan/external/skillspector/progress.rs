//! A scan's progress from SkillSpector's own log (M62): with
//! `SKILLSPECTOR_LOG_LEVEL=INFO` ([`super::PROGRESS_VARS`]), 2.13.7 logs
//! each analyzer's end on stderr as `INFO [skillspector.nodes.analyzers.
//! <id>] <id>: <n> findings` (`logging_config.py`'s format; also `N
//! findings in total`, `skipped (use_llm=False)`, `..., skipping`).
//! Analyzers run concurrently, so they finish in no fixed order; nothing
//! is logged during the first ~25 s (imports), and a cold run prints uv's
//! download lines first. A line counts only when its logger is one of
//! [`ANALYZERS`] and it says the analyzer finished (YARA's `compiled ...`
//! line does not); everything else (uv, OSV.dev lookups naming packages,
//! warnings, tracebacks, other loggers) is ignored, and no line ever
//! leaves this module: a [`Step`] carries an allowlisted key and two
//! numbers. Checked against a real 2.13.7 capture
//! (`fixtures/skillspector/stderr/info-2.13.7.txt`).

/// The analyzers of SkillSpector 2.13.7 that log at INFO level in a
/// `--no-llm` scan, by `ANALYZER_ID` (the module name below
/// `skillspector.nodes.analyzers`). The others of the graph
/// (`artifact_integrity`, `bundled_execution_surface`,
/// `structured_skill_roles`, the two LLM-only `semantic_*`) log nothing.
pub const ANALYZERS: &[&str] = &[
    "behavioral_ast",
    "behavioral_taint_tracking",
    "mcp_least_privilege",
    "mcp_rug_pull",
    "mcp_tool_poisoning",
    "semantic_security_discovery",
    "static_yara",
    "static_patterns_agent_snooping",
    "static_patterns_anti_refusal",
    "static_patterns_data_exfiltration",
    "static_patterns_deserialization",
    "static_patterns_excessive_agency",
    "static_patterns_harmful_content",
    "static_patterns_memory_poisoning",
    "static_patterns_output_handling",
    "static_patterns_privilege_escalation",
    "static_patterns_prompt_injection",
    "static_patterns_rogue_agent",
    "static_patterns_ssrf",
    "static_patterns_supply_chain",
    "static_patterns_system_prompt_leakage",
    "static_patterns_tool_misuse",
];

/// The logger prefix of an analyzer's lines.
const LOGGER: &str = "[skillspector.nodes.analyzers.";

/// One more analyzer finished: `done` distinct analyzers of `total` so
/// far, `analyzer` the one that just did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub done: u32,
    pub total: u32,
    /// One of [`ANALYZERS`].
    pub analyzer: &'static str,
}

/// Reads one scan's stderr lines; each allowlisted analyzer counts once,
/// when it finishes.
#[derive(Debug, Default)]
pub struct Progress {
    done: Vec<&'static str>,
}

impl Progress {
    /// The step `line` completes, when it is the first finish line of an
    /// allowlisted analyzer.
    pub fn line(&mut self, line: &str) -> Option<Step> {
        let analyzer = finished(line)?;
        if self.done.contains(&analyzer) {
            return None;
        }
        self.done.push(analyzer);
        Some(Step {
            done: count(self.done.len()),
            total: count(ANALYZERS.len()),
            analyzer,
        })
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The allowlisted analyzer whose logger wrote `line`
/// (`... [skillspector.nodes.analyzers.<id>] ...`).
pub fn analyzer_of(line: &str) -> Option<&'static str> {
    let start = line.find(LOGGER)? + LOGGER.len();
    let rest = &line[start..];
    let id = &rest[..rest.find(']')?];
    ANALYZERS.iter().copied().find(|known| *known == id)
}

/// The allowlisted analyzer `line` says finished: its logger's line
/// `<id>: <n> findings[...]`, `<id>: skipped ...` or `<id>: ..., skipping`.
pub fn finished(line: &str) -> Option<&'static str> {
    let analyzer = analyzer_of(line)?;
    let message = line.split_once("] ")?.1.trim_end();
    let what = message.strip_prefix(analyzer)?.strip_prefix(": ")?;
    let done =
        what.contains(" findings") || what.starts_with("skipped") || what.ends_with("skipping");
    done.then_some(analyzer)
}

/// An INFO or DEBUG line of SkillSpector's own log (`INFO [skillspector...]`),
/// never an error.
pub fn is_log_line(line: &str) -> bool {
    ["INFO [skillspector", "DEBUG [skillspector"]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/skillspector/stderr/info-2.13.7.txt");
        std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
    }

    /// The real capture: 22 analyzers finish, each counted once, in the
    /// order they finished.
    #[test]
    fn the_capture_counts_every_analyzer_once() {
        let mut progress = Progress::default();
        let steps: Vec<Step> = fixture()
            .lines()
            .filter_map(|line| progress.line(line))
            .collect();
        assert_eq!(steps.len(), ANALYZERS.len(), "{steps:?}");
        for (index, step) in steps.iter().enumerate() {
            assert_eq!(step.done as usize, index + 1);
            assert_eq!(step.total, 22);
        }
        let mut names: Vec<&str> = steps.iter().map(|step| step.analyzer).collect();
        assert_eq!(names[0], "behavioral_ast");
        let yara = names
            .iter()
            .position(|name| *name == "static_yara")
            .unwrap();
        assert_eq!(names[yara - 1], "static_patterns_deserialization");
        names.sort_unstable();
        let mut allowlist = ANALYZERS.to_vec();
        allowlist.sort_unstable();
        assert_eq!(names, allowlist);
    }

    #[test]
    fn only_finish_lines_of_allowlisted_loggers_count() {
        let mut progress = Progress::default();
        for line in [
            "Downloading cpython-3.13.9-windows-x86_64-none (download) (20.3MiB)",
            "Downloading botocore (16.7MiB)",
            " Downloaded botocore",
            "INFO [skillspector.nodes.analyzers.osv_client] OSV.dev: no vulnerabilities found for requests==2.31.0 (passed)",
            "INFO [skillspector.nodes.meta_analyzer] Deterministic fallback (--no-llm): 2 findings preserved",
            "INFO [skillspector.nodes.deduplicate] Deduplication: 4 -> 2 findings (2 exact duplicates aggregated)",
            "WARNING [skillspector.inspection_ledger] Analyzer static_yara raised ValueError",
            "INFO [skillspector.nodes.analyzers.static_yara_evil] static_yara: 1 findings",
            "INFO [skillspector.nodes.analyzers.static_yara] static_yara: compiled 12 YARA rule file(s) (0 skipped)",
            "INFO [skillspector.nodes.analyzers.static_yara] static_yara: no YARA rule files found",
            "INFO [skillspector.nodes.analyzers.mcp_tool_poisoning] mcp_tool_poisoning: TP4 selected batch capacity=8",
            "INFO [skillspector.nodes.analyzers.static_yara",
            "Traceback (most recent call last):",
            "static_patterns_ssrf: 3 findings",
            "",
        ] {
            assert_eq!(progress.line(line), None, "{line}");
        }
        let finishes = [
            (
                "INFO [skillspector.nodes.analyzers.static_yara] static_yara: 0 findings",
                "static_yara",
            ),
            (
                "INFO [skillspector.nodes.analyzers.mcp_rug_pull] mcp_rug_pull: 6 findings in total",
                "mcp_rug_pull",
            ),
            (
                "INFO [skillspector.nodes.analyzers.semantic_security_discovery] semantic_security_discovery: skipped (use_llm=False)",
                "semantic_security_discovery",
            ),
            (
                "INFO [skillspector.nodes.analyzers.mcp_least_privilege] mcp_least_privilege: no executable files, skipping",
                "mcp_least_privilege",
            ),
        ];
        for (done, (line, analyzer)) in finishes.iter().enumerate() {
            let step = progress.line(line).unwrap();
            assert_eq!((step.done as usize, step.analyzer), (done + 1, *analyzer));
        }
        assert_eq!(
            progress
                .line("INFO [skillspector.nodes.analyzers.static_yara] static_yara: 0 findings"),
            None,
            "an analyzer counts once"
        );
    }
}
