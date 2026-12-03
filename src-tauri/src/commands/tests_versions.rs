//! A data folder written by a newer Surjection (M56): the app keeps what it
//! found for the blocking screen, and every command fails with
//! `unsupported_schema`.

use std::collections::HashMap;
use std::sync::Mutex;

use surjection_core::ErrorCode;

use super::tests::Fx;
use super::{AppState, Core, NewerSchema, Reviews, data_folder_check_in, prepare_core};

fn state(core: Core) -> AppState {
    let (core, newer) = prepare_core(core);
    AppState {
        core,
        picked: Mutex::new(HashMap::new()),
        reviews: Mutex::new(Reviews::default()),
        scanner: Default::default(),
        newer,
        legacy_notice: Mutex::new(None),
    }
}

#[test]
fn a_current_data_folder_opens() {
    let fx = Fx::new();
    fx.core.open_store_for_change().unwrap();
    let Fx { th: _th, core, .. } = fx;
    let state = state(core);
    assert_eq!(data_folder_check_in(&state).unwrap(), None);
    assert!(state.core().is_ok());
}

#[test]
fn a_newer_data_folder_blocks_every_command() {
    let fx = Fx::new();
    let store = fx.core.open_store_for_change().unwrap();
    let identity = store.root().join("loadout.toml");
    drop(store);
    let text = std::fs::read_to_string(&identity).unwrap();
    std::fs::write(&identity, text.replacen("schema = 1", "schema = 2", 1)).unwrap();
    let before = std::fs::read(&identity).unwrap();

    let Fx { th: _th, core, .. } = fx;
    let state = state(core);
    assert_eq!(
        data_folder_check_in(&state).unwrap(),
        Some(NewerSchema {
            file: "store/loadout.toml".to_owned(),
            found: 2,
            supported: 1,
        })
    );
    let err = state.core().err().expect("the core is refused");
    assert_eq!(err.code, ErrorCode::UnsupportedSchema);
    // No absolute path crosses IPC.
    assert!(!err.message.contains("loadout.toml"), "{}", err.message);
    assert_eq!(std::fs::read(&identity).unwrap(), before);
}
