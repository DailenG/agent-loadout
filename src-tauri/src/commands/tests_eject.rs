//! M57: Settings > Stop managing against a temp home: the preview writes
//! nothing and shows placeholder paths only, a run hands the entry back
//! (status ejected), starting to manage again clears it, and undo restores
//! the file.

use super::eject::{EjectArgs, EjectFileOutcome, preview, resume, rollback, run, status};
use super::import::{self, ImportChoices, ImportPick};
use super::servers::{self, KeyValue};
use super::tests::{Fx, draft};

/// A Claude Code entry started through the `surject` launcher with a
/// keyring secret: an eject rewrites it to read `API_TOKEN`.
fn managed(fx: &Fx) {
    fx.keyring
        .insert("surjection", "FAKE_TOKEN", "fake-value-0001");
    fx.stage(&[(
        "secrets.toml",
        "schema = 1\n\n[secrets.FAKE_TOKEN]\nref = \"keyring://surjection/FAKE_TOKEN\"\n",
    )]);
    let mut draft = draft("fake", &["claude-code"]);
    draft.env.push(KeyValue {
        key: "API_TOKEN".to_owned(),
        value: "${secret:FAKE_TOKEN}".to_owned(),
    });
    let saved = servers::save(&fx.core, &draft, true).unwrap();
    assert!(saved.apply.is_some(), "instant mode applies");
    assert!(fx.read(&fx.claude()).contains("\"fake\""));
}

fn assert_placeholders(fx: &Fx, json: &str) {
    fx.assert_no_root(json);
    assert!(!json.contains(":\\\\"), "no drive path: {json}");
    assert!(!json.contains(":/"), "no drive path: {json}");
    assert!(!json.contains("fake-value-0001"), "no secret value: {json}");
}

#[test]
fn the_preview_writes_nothing_and_shows_placeholder_paths_only() {
    let fx = Fx::new();
    managed(&fx);
    let before = fx.read(&fx.claude());
    let plan = preview(&fx.core, EjectArgs::default()).unwrap();
    assert!(!plan.executed);
    assert!(plan.eject_id.is_none());
    assert!(plan.all);
    let claude = plan
        .clients
        .iter()
        .find(|client| client.id == "claude-code")
        .unwrap();
    assert_eq!(claude.name, "Claude Code");
    assert_eq!(claude.rewritten, ["fake"]);
    assert_eq!(claude.needs_env, ["fake"]);
    assert_eq!(plan.env.len(), 1, "{:?}", plan.env);
    // Display names in the app; the CLI's JSON keeps ids.
    assert_eq!(plan.env[0].entries, ["Claude Code: fake"]);
    assert!(
        plan.files
            .iter()
            .all(|file| file.outcome == EjectFileOutcome::Planned)
    );
    assert!(plan.files.iter().any(|file| file.file == "~/.claude.json"));
    let json = serde_json::to_string(&plan).unwrap();
    assert_placeholders(&fx, &json);
    assert!(json.contains("\"dataFolder\""), "{json}");
    assert_eq!(fx.read(&fx.claude()), before, "a preview writes nothing");
    assert!(status(&fx.core).unwrap().is_none());
}

#[test]
fn a_run_hands_back_and_starting_again_clears_the_status() {
    let fx = Fx::new();
    managed(&fx);
    let done = run(&fx.core, EjectArgs::default()).unwrap();
    assert!(done.executed);
    assert!(done.eject_id.is_some());
    assert!(!done.failed);
    assert!(
        done.still_need_surjection.is_empty(),
        "{:?}",
        done.still_need_surjection
    );
    assert!(done.conflicts.is_empty());
    assert_placeholders(&fx, &serde_json::to_string(&done).unwrap());
    let written = fx.read(&fx.claude());
    assert!(written.contains("API_TOKEN"), "{written}");
    assert!(!written.contains("fake-value-0001"), "{written}");

    let shown = status(&fx.core).unwrap().expect("ejected");
    assert!(shown.all);
    assert!(shown.clients.is_none());
    assert!(!shown.since.is_empty());
    assert_eq!(shown.left_over, 0, "everything was handed back");

    assert_eq!(resume(&fx.core).unwrap(), 1);
    assert!(status(&fx.core).unwrap().is_none());
    assert_eq!(resume(&fx.core).unwrap(), 0);
}

#[test]
fn undo_after_a_run_restores_the_file() {
    let fx = Fx::new();
    managed(&fx);
    let before = fx.read(&fx.claude());
    let done = run(&fx.core, EjectArgs::default()).unwrap();
    assert_ne!(fx.read(&fx.claude()), before);

    let undone = rollback(&fx.core).unwrap();
    assert_eq!(Some(undone.eject_id.clone()), done.eject_id);
    assert_eq!(undone.restored, 1);
    assert!(undone.changed_since.is_empty());
    assert!(undone.errors.is_empty());
    assert_eq!(fx.read(&fx.claude()), before);
    assert!(status(&fx.core).unwrap().is_none());
}

/// A failed import does not end the eject: the runs it resumed are active
/// again (M57 review, finding 7).
#[test]
fn a_failed_import_leaves_the_machine_handed_back() {
    let fx = Fx::new();
    managed(&fx);
    run(&fx.core, EjectArgs::default()).unwrap();
    // A broken store identity file makes the import fail after `resume`.
    std::fs::write(fx.core.home.store_dir().join("loadout.toml"), "not = [toml").unwrap();
    let err = import::apply_choices(
        &fx.core,
        ImportChoices {
            picks: vec![ImportPick {
                name: "other".to_owned(),
                source: "claude-code:user".to_owned(),
                id: "other".to_owned(),
            }],
            secrets: Vec::new(),
            only: false,
        },
    )
    .unwrap_err();
    assert!(!err.message.is_empty());
    let shown = status(&fx.core).unwrap().expect("still ejected");
    assert!(shown.all);
}

/// An import that takes nothing back (every pick skipped) leaves the
/// machine handed back.
#[test]
fn an_import_of_nothing_leaves_the_machine_handed_back() {
    let fx = Fx::new();
    managed(&fx);
    run(&fx.core, EjectArgs::default()).unwrap();
    let applied = import::apply_choices(
        &fx.core,
        ImportChoices {
            picks: vec![ImportPick {
                name: "missing".to_owned(),
                source: "claude-code:user".to_owned(),
                id: "missing".to_owned(),
            }],
            secrets: Vec::new(),
            only: false,
        },
    );
    if let Ok(applied) = &applied {
        assert!(applied.imported.is_empty());
    }
    let shown = status(&fx.core).unwrap().expect("still ejected");
    assert!(shown.all);
}

#[test]
fn a_client_filter_is_a_partial_eject() {
    let fx = Fx::new();
    managed(&fx);
    run(
        &fx.core,
        EjectArgs {
            clients: Some(vec!["claude-code".to_owned()]),
            keep_agent_skill: true,
        },
    )
    .unwrap();
    let shown = status(&fx.core).unwrap().expect("ejected");
    assert!(!shown.all);
    assert_eq!(shown.clients, Some(vec!["claude-code".to_owned()]));
    assert_eq!(shown.client_names, Some(vec!["Claude Code".to_owned()]));
}
