//! Integration tests for this crate, compiled as ONE test binary.
//!
//! Each `tests/<name>.rs` file is a module here. Cargo's test auto-discovery is off
//! (`autotests = false`), so a new test file must be added as `mod <name>;` below.
//! Run one file's tests: `cargo test -p <crate> --test integration <name>::`.

// Helpers shared by several test modules.
#[path = "support/folder_news.rs"]
mod folder_news;
#[path = "support/queued_recovery.rs"]
mod queued_recovery;
#[path = "support/favorite_identity.rs"]
mod support;

mod alias_content_paths;
mod appearance_settings;
mod archive_formats_encryption_e2e;
mod bench;
mod bench_newest_file;
mod binding_metadata;
mod change_attributes_and_split_files;
mod cmdline_run;
mod commands_list;
mod compare_dirs_product_loop;
mod copy_move_dialog;
mod crash_recovery;
mod dir_size;
mod directory_sync_product_loop;
mod discover;
mod drives;
mod drives_kind;
mod drives_media;
mod drives_space;
mod drop_destination_args;
mod dynamic_bench;
mod dynamic_cli_contract;
mod dynamic_pick_cli;
mod dynamic_product_loop;
mod edit;
mod edit_sessions;
mod elevated_retry;
mod favorite_alias_paths;
mod favorite_alias_paths_baseline;
mod favorite_alias_store;
mod favorite_capture_runtime_cli;
mod favorite_destinations;
mod favorite_durable_identity_failures;
mod favorite_durable_identity_product_loop;
mod favorite_health_runtime_cli;
mod favorite_health_settings_cli;
mod favorite_places;
mod favorite_places_cli;
mod favorite_places_remote;
mod favorites_interchange;
mod favorites_interchange_dispatch;
mod favorites_outline;
mod favorites_quick_access;
mod file_activate_product;
mod file_colors_product_loop;
mod file_diff_product_loop;
mod file_interchange;
mod file_tools;
mod find_archive_search;
mod find_content_coverage;
mod find_contracts;
mod find_criteria;
mod find_files;
mod find_ignore_rules_and_line_jump;
mod find_index_product_loop;
mod find_preview;
mod find_product_loop;
mod find_results;
mod folder_retry;
mod folder_suggestions_gate_cli;
mod folder_suggestions_product;
mod folder_suggestions_regressions;
mod folder_tree_product_loop;
mod git_changes;
mod git_dim_ignored;
mod git_file_diff;
mod git_markers_ls;
mod git_revision_browse;
mod git_stage_and_worktrees;
mod git_status_badges;
mod help_command;
mod history_cleanup;
mod history_product;
mod history_retention;
mod hotlist_persistence;
mod keymap_admin;
mod keymap_resolve;
mod layering;
mod link_creation;
mod ls_fixture;
mod ls_local;
mod managed_agent_wiring;
mod managed_apply;
mod managed_cleanup_loop;
mod managed_exec_and_project_rules;
mod managed_plan;
mod managed_product_loop;
mod managed_protection;
mod managed_schedule;
mod managed_unified_root;
mod managed_view;
mod multi_rename;
mod native_name_refusal;
mod network_share_controls;
mod open_system;
mod overwrite_older;
mod pane_background_scope;
mod pane_item_activation_bindings;
mod pane_mouse_actions_product;
mod pane_operation_reconciliation;
mod pane_rename_captured_product;
mod parent_entry_output;
mod picker_scoped_bindings;
mod project_places_cli;
mod project_places_command_lock;
mod project_places_workspace;
mod properties_route;
mod queue_entry_point_operations;
mod queue_history;
mod queue_observation_retained;
mod queue_observation_scripted;
mod queue_ops;
mod queue_retry;
mod queue_reveal;
mod quick_access_cli;
mod read_only_delete;
mod recent_folders;
mod recent_searches;
mod recovery_wire_cli;
mod saved_searches;
mod selection_commands_list;
mod selection_context;
mod selection_product_loop;
mod selection_summary;
mod settings_folder_tree;
mod settings_json_dry_run;
mod sftp_fixture_disconnect;
mod sftp_key_agent_sign_in;
mod shell_menu;
mod small_file_bench;
mod smb_assist;
mod smb_identity;
mod sort_filter;
mod space_usage;
mod svn_changes;
mod tc_daily_ergonomics;
mod terminal;
mod thumbnails_and_columns;
mod transfer_options_cli;
mod transfer_options_product;
mod trash_bin;
mod trusted_connection_context;
mod typed_network_routes;
mod undo;
mod undo_limits;
mod undo_redo_product_loop;
mod unpack_cli;
mod updates_check;
mod user_commands;
mod vcs_quick_actions;
mod viewer;
mod viewer_previews;
mod watch;
mod workspace_chrome_queries;
mod workspace_dispatch_errors;
mod workspace_file_ops;
mod workspace_locations;
mod workspace_navigation;
mod workspace_network_browser;
mod workspace_network_connections;
mod workspace_network_recovery;
mod workspace_root;
mod workspace_selection;
mod write_ops;

/// With `autotests = false`, Cargo ignores new `tests/*.rs` files unless a test-crate root
/// declares them. This fails if a file was added without a `mod` line, so no test is
/// silently skipped.
#[test]
fn every_test_file_is_registered() {
    let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let tests_dir = crate_dir.join("tests");
    let manifest = std::fs::read_to_string(crate_dir.join("Cargo.toml")).expect("read Cargo.toml");
    let roots: Vec<String> = manifest
        .lines()
        .filter_map(|l| l.trim().strip_prefix("path = \"tests/"))
        .filter_map(|l| l.strip_suffix('"'))
        .map(str::to_owned)
        .collect();
    let mut declared = String::new();
    for root in &roots {
        declared.push_str(&std::fs::read_to_string(tests_dir.join(root)).expect("read test root"));
    }
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(&tests_dir).expect("read tests dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let file = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let stem = file.trim_end_matches(".rs");
        if !roots.contains(&file) && !declared.contains(&format!("mod {stem};")) {
            missing.push(file);
        }
    }
    assert!(
        missing.is_empty(),
        "tests/ files not registered in a test root (add `mod <name>;` to tests/integration.rs): {missing:?}"
    );
}
