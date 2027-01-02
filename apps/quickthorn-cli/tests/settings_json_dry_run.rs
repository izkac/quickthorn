#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use quickthorn_api::FavoritePathSegment;
use quickthorn_core::suggestions::{
    SuggestionDay, SuggestionDocument, SuggestionFolder, SuggestionPath, SCHEMA_VERSION,
};
use quickthorn_core::{FindStartArgs, SavedSearchStore};
use serde_json::{json, Value};

fn settings(store: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
        .args(["settings", "--store"])
        .arg(store)
        .args(args)
        .output()
        .unwrap()
}

fn success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn desktop_icon_sets_round_trip_and_reject_invalid_packs() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");
    let shown = success(settings(&store, &["show", "--json"]));
    let files = if cfg!(target_os = "windows") {
        "system"
    } else {
        "outline"
    };
    assert_eq!(shown["ui"]["file_icon_set"], files);
    assert_eq!(shown["ui"]["toolbar_icon_set"], "outline");
    assert_eq!(shown["ui"]["native_app_icons"], true);
    for (field, input, value) in [
        ("ui.file_icon_set", "prism", json!("prism")),
        ("ui.toolbar_icon_set", "solid", json!("solid")),
        ("ui.file_icon_set", "linea", json!("linea")),
        ("ui.toolbar_icon_set", "offset", json!("offset")),
        ("ui.file_icon_set", "offset", json!("offset")),
        ("ui.toolbar_icon_set", "linea", json!("linea")),
        ("ui.folder_color", "#0088CC", json!("#0088CC")),
        ("ui.native_app_icons", "false", json!(false)),
        (
            "ui.icon_pack",
            r#"{"folder":"M 4 8 H 60 V 56 H 4 Z"}"#,
            json!({"folder":"M 4 8 H 60 V 56 H 4 Z"}),
        ),
        ("ui.file_icon_set", "imported", json!("imported")),
    ] {
        let before = fs::read(&store).ok();
        let preview = success(settings(
            &store,
            &["set", field, input, "--dry-run", "--json"],
        ));
        assert_eq!(preview["value"], value);
        assert_eq!(fs::read(&store).ok(), before);
        success(settings(&store, &["set", field, input, "--json"]));
        assert_eq!(
            success(settings(&store, &["get", field, "--json"]))["value"],
            value
        );
    }
    let saved = fs::read(&store).unwrap();
    for (field, value) in [
        ("ui.file_icon_set", "rainbow"),
        ("ui.toolbar_icon_set", "imported"),
        ("ui.folder_color", "url(example)"),
        ("ui.icon_pack", r#"{"pdf":"<svg/>"}"#),
        ("ui.icon_pack", r#"{"folder":"M 0 0 L 12 99"}"#),
        ("ui.icon_pack", r#"{"unknown":"M 0 0 L 12 9"}"#),
        ("ui.icon_pack", "{}"),
    ] {
        assert!(!settings(&store, &["set", field, value, "--json"])
            .status
            .success());
        assert_eq!(fs::read(&store).unwrap(), saved);
    }
}

#[test]
fn archive_password_settings_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");
    let original = b"version = 1\n# Legacy file without archive settings.\n";
    fs::write(&store, original).unwrap();
    let field = "archive.remember_passwords";
    let get = || success(settings(&store, &["get", field, "--json"]));
    assert_eq!(get()["value"], "while_open");

    let preview = success(settings(
        &store,
        &["set", field, "until_exit", "--dry-run", "--json"],
    ));
    assert_eq!(
        preview,
        json!({"field": field, "before": "while_open", "value": "until_exit", "dry_run": true})
    );
    assert_eq!(fs::read(&store).unwrap(), original);

    let written = success(settings(&store, &["set", field, "until_exit", "--json"]));
    assert_eq!(written["value"], "until_exit");
    assert_eq!(get()["value"], "until_exit");
    let shown = settings(&store, &["show"]);
    assert!(shown.status.success());
    assert!(
        String::from_utf8_lossy(&shown.stdout).contains("archive.remember_passwords=until_exit")
    );
    let saved = fs::read(&store).unwrap();
    let saved_doc: toml::Value = toml::from_str(std::str::from_utf8(&saved).unwrap()).unwrap();
    assert_eq!(saved_doc["version"].as_integer(), Some(1));
    assert_eq!(
        saved_doc["archive"].as_table().unwrap().len(),
        1,
        "only the preference belongs in the archive section"
    );

    let rejected = settings(&store, &["set", field, "forever", "--json"]);
    assert_eq!(rejected.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&rejected.stderr).unwrap();
    assert_eq!(error["kind"], "SettingsInvalidChoice");
    assert_eq!(error["target"], field);
    let fix = error["action"].as_str().unwrap();
    assert!(fix.contains("while_open") && fix.contains("until_exit"));
    assert_eq!(fs::read(&store).unwrap(), saved);
    assert_eq!(get()["value"], "until_exit");
}

#[test]
fn preview_reports_the_change_without_touching_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");
    let original = b"version = 1\n# Keep this exact file during a dry run.\n";
    fs::write(&store, original).unwrap();
    let modified = fs::metadata(&store).unwrap().modified().unwrap();

    let shown = success(settings(&store, &["show", "--json", "--dry-run"]));
    assert_eq!(shown["find"]["use_system_index"], "auto");
    assert_eq!(shown["safety"]["confirm_trash"], true);
    assert_eq!(shown["vcs"]["git"], false);
    assert_eq!(shown["vcs"]["svn"], false);
    for (field, input, before, value) in [
        ("find.use_system_index", "off", json!("auto"), json!("off")),
        ("ui.pane_split_percent", "65", json!(50), json!(65)),
        ("safety.confirm_trash", "false", json!(true), json!(false)),
        ("vcs.git", "false", json!(false), json!(false)),
        // Merge with SVN Changes: the SVN switch previews like the Git one.
        ("vcs.svn", "false", json!(false), json!(false)),
        ("vcs.quick_actions", "false", json!(true), json!(false)),
    ] {
        let preview = success(settings(
            &store,
            &["set", field, input, "--dry-run", "--json"],
        ));
        assert_eq!(
            preview,
            json!({"field": field, "before": before, "value": value, "dry_run": true})
        );
    }
    assert_eq!(fs::read(&store).unwrap(), original);
    assert_eq!(fs::metadata(&store).unwrap().modified().unwrap(), modified);

    let written = success(settings(
        &store,
        &["set", "find.use_system_index", "off", "--json"],
    ));
    assert_eq!(written["value"], "off");
    assert_eq!(written["dry_run"], false);
    let shown = success(settings(&store, &["show", "--json"]));
    assert_eq!(shown["find"]["use_system_index"], "off");

    let missing = dir.path().join("missing.toml");
    let output = settings(
        &missing,
        &["set", "find.use_system_index", "off", "--dry-run"],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("auto -> off"));
    assert!(!missing.exists());
}

fn assert_preview_preserves_stores(
    field: &str,
    assert_real_effect: impl FnOnce(&SavedSearchStore, &Path),
) {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");
    let saved = dir.path().join("saved-searches.json");
    let suggestions = dir.path().join("folder-suggestions.toml");
    let settings = b"version = 1\n[find]\nrecord_recent_searches = true\n\
        [navigation]\nrecord_recent_folders = true\nfolder_suggestions = true\n";
    fs::write(&store, settings).unwrap();

    let searches = SavedSearchStore::at(&saved);
    let args: FindStartArgs = serde_json::from_value(json!({"name": "*.log"})).unwrap();
    let criteria = args.saved_criteria().unwrap();
    searches.save("Logs", &criteria, false).unwrap();
    searches.record_recent(&criteria).unwrap();

    let learned = SuggestionDocument {
        version: SCHEMA_VERSION,
        instance: "settings-preview-test".to_owned(),
        epoch: 1,
        folder: vec![SuggestionFolder {
            path: SuggestionPath::Local {
                segments: vec![FavoritePathSegment::Text {
                    value: "Logs".to_owned(),
                }],
            },
            visits: 1.0,
            last_visit: SuggestionDay {
                year: 2026,
                month: 12,
                day: 4,
            },
        }],
    };
    fs::write(&suggestions, toml::to_string(&learned).unwrap()).unwrap();

    let history = searches.recent_path();
    let files = [&history, &suggestions, &saved, &store];
    let originals = files.map(|path| fs::read(path).unwrap());
    let set = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_quickthorn-cli"))
            .args(["settings", "--store"])
            .arg(&store)
            .arg("--saved-searches-store")
            .arg(&saved)
            .arg("--suggestions-store")
            .arg(&suggestions)
            .args(["set", field, "false", "--json"])
            .args(extra)
            .output()
            .unwrap()
    };

    let preview = success(set(&["--dry-run"]));
    for (path, original) in files.into_iter().zip(&originals) {
        assert_eq!(
            fs::read(path).ok().as_deref(),
            Some(original.as_slice()),
            "dry run for {field} changed {}",
            path.display()
        );
    }
    assert_eq!(
        preview,
        json!({"field": field, "before": true, "value": false, "dry_run": true})
    );

    let written = success(set(&[]));
    assert_eq!(written["value"], false);
    assert_eq!(written["dry_run"], false);
    assert_ne!(fs::read(&store).unwrap(), settings);
    assert_real_effect(&searches, &suggestions);
}

#[test]
fn preview_disabling_recent_searches_preserves_both_stores() {
    assert_preview_preserves_stores("find.record_recent_searches", |searches, _| {
        assert!(searches.recent().unwrap().is_empty());
    });
}

#[test]
fn preview_disabling_folder_suggestions_preserves_both_stores() {
    assert_preview_preserves_stores("navigation.folder_suggestions", |_, suggestions| {
        assert_eq!(
            fs::read(suggestions).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    });
}

#[test]
fn rejected_index_defaults_return_a_typed_error_and_fix() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");
    let key = "find.use_system_index";
    for (input, dry_run) in [("require", true), ("garbage", false)] {
        let mut args = vec!["set", key, input];
        if dry_run {
            args.push("--dry-run");
        }
        let human = settings(&store, &args);
        assert_eq!(human.status.code(), Some(1));
        let human = String::from_utf8_lossy(&human.stderr);
        assert!(
            human.contains("SettingsInvalidChoice") && human.contains(key),
            "{human}"
        );
        assert!(human.contains("off or auto"), "{human}");
        args.push("--json");
        let error = settings(&store, &args);
        assert_eq!(error.status.code(), Some(1));
        let error: Value = serde_json::from_slice(&error.stderr).unwrap();
        assert_eq!(error["kind"], "SettingsInvalidChoice");
        assert_eq!(error["target"], key);
        assert!(error["action"].as_str().unwrap().contains("off or auto"));
        assert!(!store.exists());
    }
}

#[test]
fn performance_settings_preview_save_and_reject_invalid_write_mode() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");

    // Defaults
    assert_eq!(
        success(settings(
            &store,
            &["get", "performance.write_mode", "--json"]
        )),
        json!({"field": "performance.write_mode", "value": "safe"})
    );
    assert_eq!(
        success(settings(
            &store,
            &["get", "performance.ntfs_mft_scan", "--json"]
        )),
        json!({"field": "performance.ntfs_mft_scan", "value": false})
    );

    // Dry-run preview writes nothing
    assert_eq!(
        success(settings(
            &store,
            &[
                "set",
                "performance.write_mode",
                "fast",
                "--dry-run",
                "--json"
            ]
        )),
        json!({"field": "performance.write_mode", "before": "safe", "value": "fast", "dry_run": true})
    );
    assert!(!store.exists());

    // Invalid write_mode returns typed refusal with fix
    let invalid = settings(
        &store,
        &[
            "set",
            "performance.write_mode",
            "turbo",
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!(invalid.status.code(), Some(1));
    let invalid_json: Value = serde_json::from_slice(&invalid.stderr).unwrap();
    assert_eq!(invalid_json["kind"], "SettingsInvalidChoice");
    assert_eq!(invalid_json["target"], "performance.write_mode");
    assert!(invalid_json["action"]
        .as_str()
        .unwrap()
        .contains("safe or fast"));

    // Save both settings and read them back
    assert_eq!(
        success(settings(
            &store,
            &["set", "performance.write_mode", "fast", "--json"]
        )),
        json!({"field": "performance.write_mode", "value": "fast", "dry_run": false})
    );
    assert_eq!(
        success(settings(
            &store,
            &["set", "performance.ntfs_mft_scan", "true", "--json"]
        )),
        json!({"field": "performance.ntfs_mft_scan", "value": true, "dry_run": false})
    );
    let shown = success(settings(&store, &["show", "--json"]));
    assert_eq!(shown["performance"]["write_mode"], "fast");
    assert_eq!(shown["performance"]["ntfs_mft_scan"], true);
}

#[test]
fn automatic_folder_views_are_opt_in_and_preview_does_not_write() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");
    let preview = success(settings(
        &store,
        &["set", "ui.auto_view", "true", "--dry-run", "--json"],
    ));
    assert_eq!(preview["before"], false);
    assert_eq!(preview["value"], true);
    assert!(!store.exists());
    for (value, enabled) in [("true", true), ("false", false)] {
        success(settings(&store, &["set", "ui.auto_view", value, "--json"]));
        let shown = success(settings(&store, &["show", "--json"]));
        assert_eq!(shown["ui"]["auto_view"], enabled);
    }
}

#[test]
fn date_and_time_formats_preview_save_and_validate() {
    for (field, value, stored, default, refused, hint) in [
        (
            "date_format",
            "dd.mm.yyyy",
            "DD.MM.YYYY",
            "standard",
            "DD.MM",
            "YYYY-MM-DD",
        ),
        ("time_format", "12h", "12h", "24h", "noon", "24h"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("settings.toml");
        let key = &format!("ui.{field}");

        let preview = success(settings(
            &store,
            &["set", key, value, "--dry-run", "--json"],
        ));
        assert_eq!(preview["before"], default);
        assert_eq!(preview["value"], stored);
        let bad = settings(&store, &["set", key, refused]);
        assert!(!bad.status.success());
        let message = String::from_utf8_lossy(&bad.stderr).into_owned();
        assert!(message.contains(hint), "{message}");
        assert!(!store.exists());

        for (value, stored) in [(value, stored), (default, default)] {
            success(settings(&store, &["set", key, value, "--json"]));
            let shown = success(settings(&store, &["show", "--json"]));
            assert_eq!(shown["ui"][field], stored);
        }
    }
}

#[test]
fn total_commander_switches_preview_save_and_validate() {
    for key in [
        "right_click_selects",
        "exact_sizes",
        "folder_brackets",
        "confirm_drop",
        "keep_marks",
        "rename_selects_extension",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("settings.toml");
        let field = &format!("ui.{key}");

        success(settings(
            &store,
            &["set", field, "true", "--dry-run", "--json"],
        ));
        assert!(!store.exists());
        assert!(!settings(&store, &["set", field, "sometimes"])
            .status
            .success());
        assert!(!store.exists());

        for (value, enabled) in [("true", true), ("false", false)] {
            success(settings(&store, &["set", field, value, "--json"]));
            let shown = success(settings(&store, &["show", "--json"]));
            assert_eq!(shown["ui"][key], enabled, "{field}");
        }
    }
}

#[test]
fn mouse_back_button_previews_saves_and_validates() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");
    let field = "ui.mouse_back_button";

    assert_eq!(
        success(settings(
            &store,
            &["set", field, "parent", "--dry-run", "--json"]
        )),
        json!({"field": field, "before": "previous", "value": "parent", "dry_run": true})
    );
    assert!(!store.exists());

    let refused = settings(&store, &["set", field, "up", "--json"]);
    assert_eq!(refused.status.code(), Some(1));
    let refused: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(refused["kind"], "SettingsInvalidChoice");
    assert_eq!(refused["target"], field);
    assert_eq!(
        refused["action"],
        "Set ui.mouse_back_button to previous or parent."
    );
    assert!(!store.exists());

    for choice in ["parent", "previous"] {
        success(settings(&store, &["set", field, choice, "--json"]));
        assert_eq!(
            success(settings(&store, &["get", field, "--json"]))["value"],
            choice
        );
    }
}

#[test]
fn clipboard_privacy_settings_preview_save_and_validate() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");
    let clear_after = "clipboard.clear_after";
    let skip_history = "clipboard.skip_history";

    assert_eq!(
        success(settings(
            &store,
            &["set", clear_after, "30s", "--dry-run", "--json"]
        )),
        json!({"field": clear_after, "before": "off", "value": "30s", "dry_run": true})
    );
    assert!(!store.exists());

    let refused = settings(&store, &["set", clear_after, "2h", "--json"]);
    assert_eq!(refused.status.code(), Some(1));
    let refused: Value = serde_json::from_slice(&refused.stderr).unwrap();
    assert_eq!(refused["kind"], "SettingsInvalidChoice");
    assert_eq!(refused["target"], clear_after);
    assert_eq!(
        refused["action"],
        "Set clipboard.clear_after to off, 30s, 1m or 5m."
    );
    assert!(!store.exists());

    // Saving one keeps the other.
    success(settings(&store, &["set", clear_after, "5m", "--json"]));
    success(settings(&store, &["set", skip_history, "true", "--json"]));
    let shown = success(settings(&store, &["show", "--json"]));
    assert_eq!(
        shown["clipboard"],
        json!({"clear_after": "5m", "skip_history": true})
    );
}

#[test]
fn row_hover_settings_preview_save_and_validate() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");

    // Defaults
    let shown = success(settings(&store, &["show", "--json"]));
    assert_eq!(shown["ui"]["row_hover"], true);
    assert_eq!(shown["ui"]["row_hover_color"], "subtle");

    // Dry-run previews leave store untouched
    assert_eq!(
        success(settings(
            &store,
            &["set", "ui.row_hover", "false", "--dry-run", "--json"]
        )),
        json!({"field": "ui.row_hover", "before": true, "value": false, "dry_run": true})
    );
    assert_eq!(
        success(settings(
            &store,
            &["set", "ui.row_hover_color", "teal", "--dry-run", "--json"]
        )),
        json!({"field": "ui.row_hover_color", "before": "subtle", "value": "teal", "dry_run": true})
    );
    assert!(!store.exists());

    // Invalid row_hover_color returns typed refusal with actionable hint
    let invalid = settings(
        &store,
        &["set", "ui.row_hover_color", "gold", "--dry-run", "--json"],
    );
    assert_eq!(invalid.status.code(), Some(1));
    let invalid_json: Value = serde_json::from_slice(&invalid.stderr).unwrap();
    assert_eq!(invalid_json["kind"], "SettingsInvalidChoice");
    assert_eq!(invalid_json["target"], "ui.row_hover_color");
    assert!(invalid_json["action"]
        .as_str()
        .unwrap()
        .contains("subtle, teal, green, purple, or rose"));

    // Save both and verify round-trip
    assert_eq!(
        success(settings(
            &store,
            &["set", "ui.row_hover", "false", "--json"]
        )),
        json!({"field": "ui.row_hover", "value": false, "dry_run": false})
    );
    assert_eq!(
        success(settings(
            &store,
            &["set", "ui.row_hover_color", "purple", "--json"]
        )),
        json!({"field": "ui.row_hover_color", "value": "purple", "dry_run": false})
    );
    let shown = success(settings(&store, &["show", "--json"]));
    assert_eq!(shown["ui"]["row_hover"], false);
    assert_eq!(shown["ui"]["row_hover_color"], "purple");
}

#[test]
fn settings_json_dry_run_thumbnail_and_column_set_settings() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("settings.toml");

    let shown = success(settings(&store, &["show", "--json"]));
    assert_eq!(shown["ui"]["thumbnail_size"], "medium");
    assert_eq!(shown["ui"]["thumbnail_cache_max_mb"], 64);
    assert_eq!(shown["ui"]["default_column_set"], "default");

    assert_eq!(
        success(settings(
            &store,
            &["set", "ui.thumbnail_size", "large", "--dry-run", "--json"]
        )),
        json!({"field": "ui.thumbnail_size", "before": "medium", "value": "large", "dry_run": true})
    );
    assert_eq!(
        success(settings(
            &store,
            &[
                "set",
                "ui.default_column_set",
                "media",
                "--dry-run",
                "--json"
            ]
        )),
        json!({"field": "ui.default_column_set", "before": "default", "value": "media", "dry_run": true})
    );
    assert!(!store.exists());

    let invalid = settings(
        &store,
        &["set", "ui.thumbnail_size", "huge", "--dry-run", "--json"],
    );
    assert_eq!(invalid.status.code(), Some(1));
    let invalid: Value = serde_json::from_slice(&invalid.stderr).unwrap();
    assert_eq!(invalid["kind"], "SettingsInvalidChoice");
    assert!(invalid["action"]
        .as_str()
        .unwrap()
        .contains("small, medium, or large"));
    let range = settings(
        &store,
        &[
            "set",
            "ui.thumbnail_cache_max_mb",
            "4",
            "--dry-run",
            "--json",
        ],
    );
    assert_eq!(range.status.code(), Some(1));
    let range: Value = serde_json::from_slice(&range.stderr).unwrap();
    assert_eq!(range["kind"], "SettingsInvalidChoice");
    assert_eq!(range["target"], "ui.thumbnail_cache_max_mb");
    assert!(range["action"].as_str().unwrap().contains("8 to 1024"));

    success(settings(
        &store,
        &["set", "ui.thumbnail_cache_max_mb", "128", "--json"],
    ));
    success(settings(
        &store,
        &["set", "ui.default_column_set", "git", "--json"],
    ));
    let shown = success(settings(&store, &["show", "--json"]));
    assert_eq!(shown["ui"]["thumbnail_cache_max_mb"], 128);
    assert_eq!(shown["ui"]["default_column_set"], "git");
}
