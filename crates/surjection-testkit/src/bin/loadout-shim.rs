//! The `loadout` legacy shim (`crates/surjection/src/bin/loadout.rs`),
//! built from the same source for the CLI tests: the shim itself is built
//! only with the `legacy-shim` feature, which `cargo test --workspace`
//! does not turn on.

use std::process::ExitCode;

#[allow(dead_code)]
#[path = "../../../surjection/src/bin/loadout.rs"]
mod shim;

fn main() -> ExitCode {
    shim::run()
}
