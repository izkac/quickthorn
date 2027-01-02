//! Integration tests for `quickthorn-cli keymap list|set|unset|reset|preset`
//! (tasks 8.1-8.3): the production caller that closes the deferral against
//! task 3.3 (`Command::RebindKey`/`UnbindKey`/`ResetKeymap` had no caller
//! that ever attached a `UserKeymapStore`, so dispatching them against a
//! real workspace always answered `KeymapIo("no user keymap store
//! configured")`).
//!
//! Every expected "what does this chord resolve to by default" value is
//! MEASURED at test runtime via a real `keymap resolve` invocation on a
//! fresh (nonexistent) store, never hardcoded — the shipped map is free to
//! change which command a chord reaches without invalidating these tests,
//! per the implementer brief's "derive expected values from the composed
//! map in code" rule.
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::path::Path;
use std::process::{Command, Output};

fn quickthorn_cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
}

fn run(args: &[&str]) -> Output {
    quickthorn_cli()
        .args(args)
        .output()
        .expect("quickthorn-cli binary must spawn and run to completion")
}

/// Real product entry points must expose terminal composition without
/// changing the default CLI/desktop layer stack or flattening overrides.
#[test]
fn terminal_pane_details_binding_override_mask_reset_product_loop() {
    let stores = tempfile::tempdir().unwrap();
    let settings = stores.path().join("settings.toml");
    let keymap = stores.path().join("keymap.toml");
    let settings = settings.to_str().unwrap();
    let keymap = keymap.to_str().unwrap();
    let checked = |args: &[&str]| {
        let output = run(args);
        assert!(
            output.status.success(),
            "argv={args:?}, stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let read = || {
        checked(&[
            "keymap",
            "resolve",
            "F12",
            "--terminal",
            "--settings-store",
            settings,
            "--keymap-store",
            keymap,
        ])
    };
    assert_eq!(read().trim(), "ui.pane_details_open");
    let listed = checked(&[
        "keymap",
        "list",
        "--terminal",
        "--query",
        "ui.pane_details_open",
        "--settings-store",
        settings,
        "--keymap-store",
        keymap,
    ]);
    assert_eq!(
        listed.trim(),
        "ui.pane_details_open Alt+Enter F12\targs={\"Alt+Enter\":null,\"F12\":null}\ttargets={\"Alt+Enter\":null,\"F12\":null}"
    );
    assert_eq!(
        checked(&[
            "keymap",
            "resolve",
            "F12",
            "--settings-store",
            settings,
            "--keymap-store",
            keymap
        ])
        .trim(),
        "no binding"
    );
    checked(&[
        "keymap",
        "set",
        "F12",
        "panel.switch",
        "--settings-store",
        settings,
        "--keymap-store",
        keymap,
    ]);
    assert_eq!(read().trim(), "panel.switch");
    let document = std::fs::read_to_string(keymap).unwrap();
    assert!(document.contains("panel.switch"));
    assert!(
        !document.contains("file.copy"),
        "only the override is persisted"
    );
    checked(&["keymap", "unset", "F12", "--keymap-store", keymap]);
    assert_eq!(read().trim(), "no binding");
    let listed = checked(&[
        "keymap",
        "list",
        "--terminal",
        "--query",
        "ui.pane_details_open",
        "--settings-store",
        settings,
        "--keymap-store",
        keymap,
    ]);
    assert_eq!(
        listed.trim(),
        "ui.pane_details_open Alt+Enter\targs={\"Alt+Enter\":null}\ttargets={\"Alt+Enter\":null}"
    );
    assert!(std::fs::read_to_string(keymap)
        .unwrap()
        .contains("[[unbind]]"));
    checked(&[
        "keymap",
        "reset",
        "--chord",
        "F12",
        "--keymap-store",
        keymap,
    ]);
    assert_eq!(read().trim(), "ui.pane_details_open");
    assert_eq!(
        checked(&[
            "keymap",
            "resolve",
            "F12",
            "--settings-store",
            settings,
            "--keymap-store",
            keymap
        ])
        .trim(),
        "no binding"
    );
}

#[test]
fn terminal_keymap_set_validates_prefix_and_reports_displacement() {
    let stores = tempfile::tempdir().unwrap();
    let settings = stores.path().join("settings.toml");
    let keymap = stores.path().join("keymap.toml");
    let args = |chord: &str| {
        run(&[
            "keymap",
            "set",
            chord,
            "panel.switch",
            "--terminal",
            "--settings-store",
            settings.to_str().unwrap(),
            "--keymap-store",
            keymap.to_str().unwrap(),
        ])
    };
    let prefix = args("F12, Ctrl+U");
    assert!(!prefix.status.success());
    let error = String::from_utf8_lossy(&prefix.stderr);
    assert!(
        error.contains("ui.pane_details_open") && error.contains("could never fire"),
        "{error}"
    );
    assert!(
        !keymap.exists(),
        "rejected unreachable sequence writes nothing"
    );
    let replaced = args("F12");
    assert!(
        replaced.status.success(),
        "{}",
        String::from_utf8_lossy(&replaced.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&replaced.stdout).trim(),
        "bound: F12 -> panel.switch (displaced: ui.pane_details_open)\ndisplaced-bindings: [{\"command\":\"ui.pane_details_open\",\"binding\":{\"chord\":\"F12\",\"args\":null,\"target\":null}}]"
    );
    let base = stores.path().join("base-keymap.toml");
    let output = run(&[
        "keymap",
        "set",
        "F12",
        "panel.switch",
        "--settings-store",
        settings.to_str().unwrap(),
        "--keymap-store",
        base.to_str().unwrap(),
    ]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "bound: F12 -> panel.switch"
    );
}

/// Resolve `chord` against the stores at `settings`/`keymap` (which need not
/// exist yet — a missing file means "no overrides/preset", same as
/// `keymap resolve` documents) and return the trimmed stdout line.
fn resolve(chord: &str, settings: &Path, keymap: &Path) -> String {
    let out = run(&[
        "keymap",
        "resolve",
        chord,
        "--settings-store",
        settings.to_str().expect("utf8 path"),
        "--keymap-store",
        keymap.to_str().expect("utf8 path"),
    ]);
    assert!(
        out.status.success(),
        "resolve({chord}) must succeed, stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim_end().to_owned()
}

/// Parse `keymap list`'s output into `(id, trailing-tokens)` pairs — the
/// same shape `commands_list.rs::parse_lines` uses, since `keymap list`
/// shares its renderer with `commands list` (see `render_commands_query` in
/// `apps/quickthorn-cli/src/lib.rs`).
fn parse_lines(stdout: &str) -> Vec<(String, Vec<String>)> {
    stdout
        .lines()
        .map(|line| {
            let mut columns = line.split('\t');
            let legacy = columns.next().expect("legacy id/chord column");
            let args: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
                columns
                    .next()
                    .expect("args column")
                    .strip_prefix("args=")
                    .expect("args label"),
            )
            .expect("argument JSON");
            let targets: serde_json::Map<String, serde_json::Value> = serde_json::from_str(
                columns
                    .next()
                    .expect("targets column")
                    .strip_prefix("targets=")
                    .expect("targets label"),
            )
            .expect("target JSON");
            assert!(columns.next().is_none(), "exactly three table columns");
            let mut parts = legacy.splitn(2, ' ');
            let id = parts.next().expect("line must have an id").to_owned();
            let rest = parts.next().unwrap_or("");
            let tokens: Vec<String> = rest.split(' ').map(str::to_owned).collect();
            let chords = args.keys().cloned().collect::<Vec<_>>();
            assert_eq!(targets.keys().cloned().collect::<Vec<_>>(), chords);
            assert_eq!(
                rest,
                if chords.is_empty() {
                    "(unbound)".to_owned()
                } else {
                    chords.join(" ")
                }
            );
            (id, tokens)
        })
        .collect()
}

fn list(settings: &Path, keymap: &Path) -> Vec<(String, Vec<String>)> {
    let out = run(&[
        "keymap",
        "list",
        "--settings-store",
        settings.to_str().expect("utf8 path"),
        "--keymap-store",
        keymap.to_str().expect("utf8 path"),
    ]);
    assert!(
        out.status.success(),
        "keymap list must succeed, stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    parse_lines(&String::from_utf8_lossy(&out.stdout))
}

fn bindings_of<'a>(rows: &'a [(String, Vec<String>)], id: &str) -> &'a [String] {
    &rows
        .iter()
        .find(|(row_id, _)| row_id == id)
        .unwrap_or_else(|| panic!("{id} must be listed, got rows: {rows:?}"))
        .1
}

/// Two chords the shipped default map binds to DIFFERENT commands — used
/// here only as INPUT chords; what they currently resolve to is measured at
/// test runtime, never assumed. `CHORD_A` is exercised (as a different
/// chord, resolving to whatever it resolves to) by `keymap_resolve.rs`.
/// `CHORD_B` must resolve to a command a bare chord can dispatch with no
/// arguments (`RebindKey` refuses anything else) — a first attempt using
/// `"PgUp"` (-> `cursor.page_up`) failed for exactly that reason:
/// `cursor.page_up` requires `PageArgs`, so the shipped binding must itself
/// carry non-null args, contradicting the assumption that every shipped
/// binding is bare-chord-compatible. `"F3"` -> `view.open` is one of the
/// three ids `quickthorn_core::dispatch`'s `Command::RebindKey` arm documents as
/// deserializing from a bare `null` (`view.open`, `file.edit`,
/// `file.multi_rename.preview`), confirmed in `crates/quickthorn-core/src/keymap/default.rs`.
const CHORD_A: &str = "Ctrl+PgUp";
const CHORD_B: &str = "F3";

/// quickthorn-cli-ls-workspace-session / keymap-customization spec, "The CLI
/// drives the full override lifecycle" scenario (Task 8.3), driven through
/// the REAL BINARY across separate invocations: rebind a chord, resolve it,
/// reset it, resolve it again. The first resolution yields the rebound
/// command, the second yields the shipped default's — and "the shipped
/// default's" is measured from a fresh store at the top of the test, never
/// typed into an assertion as a literal command id.
#[test]
fn rebind_resolve_reset_resolve_lifecycle_through_the_real_binary() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");
    let keymap = dir.path().join("keymap.toml");

    // Measure the shipped defaults for both chords BEFORE anything is
    // written — these are the ground truth this test proves against, not a
    // hardcoded id.
    let original_a = resolve(CHORD_A, &settings, &keymap);
    let original_b = resolve(CHORD_B, &settings, &keymap);
    assert_ne!(
        original_a, "no binding",
        "{CHORD_A} must have a real shipped default for this lifecycle to be meaningful"
    );
    assert_ne!(
        original_b, "no binding",
        "{CHORD_B} must have a real shipped default for this lifecycle to be meaningful"
    );
    // Discriminating fixture: the rebind target must differ from the
    // chord's own shipped default, or "rebind changed the answer" cannot be
    // told apart from "rebind was a no-op".
    assert_ne!(
        original_a, original_b,
        "the two probe chords must resolve to DIFFERENT shipped commands, or this test cannot \
         tell a real rebind from a no-op"
    );

    // Rebind CHORD_A to CHORD_B's (already bare-chord-compatible, since it
    // is bound from a bare chord in the shipped map itself) command.
    let set_out = run(&[
        "keymap",
        "set",
        CHORD_A,
        &original_b,
        "--settings-store",
        settings.to_str().unwrap(),
        "--keymap-store",
        keymap.to_str().unwrap(),
    ]);
    assert!(
        set_out.status.success(),
        "keymap set must succeed, stderr:\n{}",
        String::from_utf8_lossy(&set_out.stderr)
    );
    let set_stdout = String::from_utf8_lossy(&set_out.stdout);
    assert!(
        set_stdout.contains(&original_a),
        "rebinding {CHORD_A} away from its exact shipped binding must report {original_a} as \
         displaced, got: {set_stdout}"
    );

    // Runtime integrity: the write must have actually reached
    // `keymap.toml`, not merely printed a success line.
    let keymap_toml = std::fs::read_to_string(&keymap).expect("keymap.toml must now exist");
    assert!(
        keymap_toml.contains(&original_b),
        "keymap.toml must persist the new command id, got:\n{keymap_toml}"
    );
    assert!(
        keymap_toml.contains(CHORD_A),
        "keymap.toml must persist the chord, got:\n{keymap_toml}"
    );

    // First resolution: the rebound command, not the shipped default.
    let after_set = resolve(CHORD_A, &settings, &keymap);
    assert_eq!(after_set, original_b);

    // Reset just this chord.
    let reset_out = run(&[
        "keymap",
        "reset",
        "--chord",
        CHORD_A,
        "--keymap-store",
        keymap.to_str().unwrap(),
    ]);
    assert!(
        reset_out.status.success(),
        "keymap reset must succeed, stderr:\n{}",
        String::from_utf8_lossy(&reset_out.stderr)
    );

    // Runtime integrity: the override must actually be gone from disk.
    let keymap_toml_after_reset =
        std::fs::read_to_string(&keymap).expect("keymap.toml must still exist");
    assert!(
        !keymap_toml_after_reset.contains(CHORD_A),
        "resetting {CHORD_A}'s override must remove it from keymap.toml, got:\n{keymap_toml_after_reset}"
    );

    // Second resolution: back to the MEASURED shipped default, never a
    // hardcoded id.
    let after_reset = resolve(CHORD_A, &settings, &keymap);
    assert_eq!(after_reset, original_a);
}

/// "The CLI lists commands with their live bindings" scenario (Task 8.1):
/// after a chord has been rebound, `keymap list` shows the rebound chord
/// against its NEW command, not the shipped default — the guard that a
/// listing generated from the wrong source (or a cached/stale one) is
/// exactly the drift the keymap-customization spec's headless requirement
/// exists to prevent.
#[test]
fn keymap_list_reflects_a_rebind_not_the_shipped_default() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");
    let keymap = dir.path().join("keymap.toml");

    let original_a = resolve(CHORD_A, &settings, &keymap);
    let original_b = resolve(CHORD_B, &settings, &keymap);
    assert_ne!(original_a, "no binding");
    assert_ne!(original_b, "no binding");
    assert_ne!(original_a, original_b);

    let baseline = list(&settings, &keymap);
    assert!(
        bindings_of(&baseline, &original_a).contains(&CHORD_A.to_owned()),
        "before any rebind, {original_a}'s listed bindings must include its shipped chord \
         {CHORD_A}, got: {:?}",
        bindings_of(&baseline, &original_a)
    );
    assert!(
        !bindings_of(&baseline, &original_b).contains(&CHORD_A.to_owned()),
        "sanity: {original_b} must not already be bound at {CHORD_A}"
    );

    let set_out = run(&[
        "keymap",
        "set",
        CHORD_A,
        &original_b,
        "--settings-store",
        settings.to_str().unwrap(),
        "--keymap-store",
        keymap.to_str().unwrap(),
    ]);
    assert!(set_out.status.success());

    let after = list(&settings, &keymap);
    assert!(
        !bindings_of(&after, &original_a).contains(&CHORD_A.to_owned()),
        "THE GUARD: after rebinding {CHORD_A} away from {original_a}, the listing must NOT still \
         show {CHORD_A} against {original_a} (that would mean the listing is generated from the \
         shipped default, not the keymap actually in effect); got: {:?}",
        bindings_of(&after, &original_a)
    );
    assert!(
        bindings_of(&after, &original_b).contains(&CHORD_A.to_owned()),
        "after rebinding, {original_b}'s listed bindings must include {CHORD_A}, got: {:?}",
        bindings_of(&after, &original_b)
    );

    // A completely untouched store must still show the ORIGINAL shipped
    // arrangement — proving the reflected change tracks the store's
    // content, not some process-global cache.
    let untouched_dir = tempfile::tempdir().expect("tempdir");
    let untouched = list(
        &untouched_dir.path().join("settings.toml"),
        &untouched_dir.path().join("keymap.toml"),
    );
    assert!(bindings_of(&untouched, &original_a).contains(&CHORD_A.to_owned()));
}

/// `keymap list --query` narrows the same way `commands list --query` does
/// — a smoke test that the flag wires through the shared renderer, not a
/// re-derivation of fuzzy-match semantics (already proven for `commands
/// list` in `commands_list.rs`).
#[test]
fn keymap_list_query_flag_narrows_the_listing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");
    let keymap = dir.path().join("keymap.toml");

    let full = list(&settings, &keymap);

    let out = run(&[
        "keymap",
        "list",
        "--query",
        "swppn",
        "--settings-store",
        settings.to_str().unwrap(),
        "--keymap-store",
        keymap.to_str().unwrap(),
    ]);
    assert!(out.status.success());
    let narrowed = parse_lines(&String::from_utf8_lossy(&out.stdout));
    assert!(narrowed.iter().any(|(id, _)| id == "panel.swap"));
    assert!(narrowed.len() < full.len());
}

/// `keymap set` refuses an unregistered command id with a typed, ACTIONABLE
/// refusal (the offending id named in the text, not a debug-formatted
/// struct) and touches nothing on disk — Runtime Integrity's "tests must
/// fail on a no-op": re-resolving the chord afterward must show it is still
/// unbound, proving the refusal really did stop the write rather than only
/// print a failure while writing anyway (or vice versa).
#[test]
fn keymap_set_refuses_an_unregistered_command_and_touches_nothing() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");
    let keymap = dir.path().join("keymap.toml");
    let probe_chord = "Ctrl+Alt+Shift+F12"; // unbound in the shipped map (see keymap_resolve.rs)

    let before = resolve(probe_chord, &settings, &keymap);
    assert_eq!(before, "no binding");

    let out = run(&[
        "keymap",
        "set",
        probe_chord,
        "no.such.command",
        "--settings-store",
        settings.to_str().unwrap(),
        "--keymap-store",
        keymap.to_str().unwrap(),
    ]);
    assert!(
        !out.status.success(),
        "rebinding to an unregistered command id must be refused"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("no.such.command"),
        "the refusal must name the offending command id, got:\n{stderr}"
    );
    assert!(
        !stderr.contains("CoreError"),
        "the refusal must be actionable text, not a debug-formatted Rust error, got:\n{stderr}"
    );

    assert!(
        !keymap.exists(),
        "a refused rebind must not create keymap.toml at all"
    );
    let after = resolve(probe_chord, &settings, &keymap);
    assert_eq!(
        after, "no binding",
        "a refused rebind must leave the chord exactly as unbound as before"
    );
}

/// `keymap unset` masks a chord to unbound REGARDLESS of the shipped
/// default beneath it (unlike `reset`, which restores that default) —
/// task 8.2's typed core behavior (`Command::UnbindKey`), driven for the
/// first time through a real caller.
#[test]
fn keymap_unset_masks_a_shipped_default_to_no_binding() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");
    let keymap = dir.path().join("keymap.toml");

    let original_a = resolve(CHORD_A, &settings, &keymap);
    assert_ne!(original_a, "no binding");

    let unset_out = run(&[
        "keymap",
        "unset",
        CHORD_A,
        "--keymap-store",
        keymap.to_str().unwrap(),
    ]);
    assert!(
        unset_out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&unset_out.stderr)
    );

    let keymap_toml = std::fs::read_to_string(&keymap).expect("keymap.toml must now exist");
    assert!(
        keymap_toml.contains(CHORD_A),
        "keymap.toml must persist the mask, got:\n{keymap_toml}"
    );

    let after_unset = resolve(CHORD_A, &settings, &keymap);
    assert_eq!(
        after_unset, "no binding",
        "an unset chord must resolve to no binding even though the shipped default still binds \
         it — masking, not merely falling through"
    );

    // `reset` with no `--chord` undoes an unset too (reset everything).
    let reset_out = run(&[
        "keymap",
        "reset",
        "--keymap-store",
        keymap.to_str().unwrap(),
    ]);
    assert!(reset_out.status.success());
    let after_reset = resolve(CHORD_A, &settings, &keymap);
    assert_eq!(after_reset, original_a);
}

/// `keymap reset` refuses a syntactically invalid `--chord` (a genuinely
/// different failure mode from "no such override") and leaves the store
/// untouched.
#[test]
fn keymap_reset_refuses_a_malformed_chord() {
    let dir = tempfile::tempdir().expect("tempdir");
    let keymap = dir.path().join("keymap.toml");

    let out = run(&[
        "keymap",
        "reset",
        "--chord",
        "Ctrl+NotAKey",
        "--keymap-store",
        keymap.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("NotAKey"),
        "the error must name the offending chord text, got:\n{stderr}"
    );
    assert!(
        !keymap.exists(),
        "a refused reset must not create keymap.toml"
    );
}

/// `keymap preset` is a thin, REAL delegate to `settings set keymap.preset`
/// — it must actually reach `settings.toml`, not merely print success.
#[test]
fn keymap_preset_persists_to_settings_toml() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");

    let out = run(&[
        "keymap",
        "preset",
        "vanilla-tc",
        "--settings-store",
        settings.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let settings_toml = std::fs::read_to_string(&settings).expect("settings.toml must now exist");
    assert!(
        settings_toml.contains("vanilla-tc"),
        "settings.toml must persist the preset, got:\n{settings_toml}"
    );

    let show = run(&["settings", "--store", settings.to_str().unwrap()]);
    assert!(show.status.success());
    let shown = String::from_utf8_lossy(&show.stdout);
    assert!(shown.contains("keymap.preset=vanilla-tc"), "got: {shown}");
}

/// An unknown preset name is refused with core's typed refusal, not
/// silently accepted (proves `keymap preset` really dispatches through the
/// same validated path `settings set` does, rather than a parallel,
/// unvalidated write).
#[test]
fn keymap_preset_refuses_an_unknown_name() {
    let dir = tempfile::tempdir().expect("tempdir");
    let settings = dir.path().join("settings.toml");

    let out = run(&[
        "keymap",
        "preset",
        "emacs",
        "--settings-store",
        settings.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("emacs"), "got: {stderr}");
}
