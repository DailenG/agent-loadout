//! The log file and the diagnostic report (SPEC 4.5, M55). Both stay on
//! this computer and are redacted: no secret or environment values, no
//! file contents, folders only as `~` or `<SURJECTION_HOME>`.

pub mod log;
pub mod redact;
pub mod report;
