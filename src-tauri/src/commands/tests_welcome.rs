//! The first-run welcome's state and answer (M58) against temp homes.

use agent_loadout_core::local_settings::LOCAL_SETTINGS_FILE;

use super::remotes::{self, FolderModeDto};
use super::secrets::{self, SecretScope};
use super::tests::{Fx, draft};
use super::{projects, servers, welcome};

fn shows(fx: &Fx) -> bool {
    welcome::state(&fx.core).unwrap().show_welcome
}

#[test]
fn a_brand_new_data_folder_shows_the_welcome_once_skip_is_recorded() {
    let fx = Fx::new();
    let first = welcome::state(&fx.core).unwrap();
    assert!(first.show_welcome, "no store yet: the welcome is shown");
    assert!(!first.skilldock_found);
    assert!(
        fx.core.open_store().unwrap().is_none(),
        "reading the state creates no store"
    );

    welcome::dismiss(&fx.core, false).unwrap();
    assert!(!shows(&fx), "never again");
    assert!(
        fx.core.open_store().unwrap().is_none(),
        "skip creates no store"
    );
    let settings = fx.read(&fx.core.home.state_dir().join(LOCAL_SETTINGS_FILE));
    assert!(settings.contains("welcome = \"skipped\""), "{settings}");
}

#[test]
fn finish_is_recorded_and_hides_it_even_with_an_empty_store() {
    let fx = Fx::new();
    drop(fx.store());
    assert!(shows(&fx), "a store only created is still brand-new");
    welcome::dismiss(&fx.core, true).unwrap();
    assert!(!shows(&fx));
    let settings = fx.read(&fx.core.home.state_dir().join(LOCAL_SETTINGS_FILE));
    assert!(settings.contains("welcome = \"finished\""), "{settings}");
}

#[test]
fn a_store_with_a_server_is_not_brand_new() {
    let fx = Fx::new();
    servers::save(&fx.core, &draft("fake", &["claude-code"]), true).unwrap();
    assert!(
        !shows(&fx),
        "an existing user (or a restored store) never sees the welcome"
    );
}

#[test]
fn a_known_project_is_not_brand_new() {
    let fx = Fx::new();
    drop(fx.store());
    let root = fx.th.projects().join("fresh");
    std::fs::create_dir_all(&root).unwrap();
    projects::init(&fx.core, &root, false, None).unwrap();
    assert!(!shows(&fx));
}

#[test]
fn a_secret_alias_is_not_brand_new() {
    let fx = Fx::new();
    secrets::set_reference(
        &fx.core,
        "FAKE_ENV",
        "env:FAKE_ENV_VAR",
        SecretScope::Store,
        None,
    )
    .unwrap();
    assert!(!shows(&fx));
}

#[test]
fn a_remote_is_not_brand_new_even_without_a_store() {
    let fx = Fx::new();
    let folder = fx.th.root().join("usb");
    std::fs::create_dir_all(&folder).unwrap();
    remotes::add_folder(
        &fx.core,
        "usb",
        &folder,
        FolderModeDto::RepoPerMachine,
        false,
    )
    .unwrap();
    assert!(!shows(&fx));
}

#[test]
fn a_machine_that_answered_the_old_backup_prompt_never_sees_it() {
    let fx = Fx::new();
    let state_dir = fx.core.home.state_dir();
    std::fs::create_dir_all(&state_dir).unwrap();
    // Written by 0.9: the backup prompt answered, no welcome key, no store.
    std::fs::write(
        state_dir.join(LOCAL_SETTINGS_FILE),
        "schema = 1\nbackup_remote_offer = \"not-now\"\n",
    )
    .unwrap();
    assert!(!shows(&fx), "a 0.9 user is not a new user");
}

#[test]
fn skilldock_data_is_offered_and_other_keys_are_kept() {
    let fx = Fx::new();
    std::fs::create_dir_all(fx.th.home().join(".skilldock")).unwrap();
    let state = welcome::state(&fx.core).unwrap();
    assert!(state.show_welcome);
    assert!(state.skilldock_found);

    let state_dir = fx.core.home.state_dir();
    std::fs::create_dir_all(&state_dir).unwrap();
    std::fs::write(
        state_dir.join(LOCAL_SETTINGS_FILE),
        "schema = 1\ncheck_for_updates = false\n",
    )
    .unwrap();
    welcome::dismiss(&fx.core, false).unwrap();
    let settings = fx.read(&state_dir.join(LOCAL_SETTINGS_FILE));
    assert!(
        settings.contains("check_for_updates = false"),
        "other keys are kept: {settings}"
    );
}
