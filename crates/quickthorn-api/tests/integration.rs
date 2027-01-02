//! Integration tests for this crate, compiled as ONE test binary.
//!
//! Each `tests/<name>.rs` file is a module here. Cargo's test auto-discovery is off
//! (`autotests = false`), so a new test file must be added as `mod <name>;` below.
//! Run one file's tests: `cargo test -p <crate> --test integration <name>::`.

mod alias_existing_tabs;
mod alias_path_contract;
mod alias_transfer_preview;
mod archive_search_contract;
mod binding_preview_wire;
mod command_dock_contract;
mod connection_attempt_wire;
mod discovered_locations;
mod favorite_observation_contract;
mod favorites_destination_contract;
mod favorites_interchange_contract;
mod favorites_interchange_query_privacy;
mod favorites_interchange_runtime_contract;
mod find_index_contract;
mod folder_outline_contract;
mod folder_suggestions_contract;
mod hotlist_destination_contract;
mod initial_read_progress;
mod location_availability;
mod multi_rename_wire;
mod named_conflict_resolution;
mod observation_contracts;
mod pane_chrome;
mod parent_entry_wire;
mod phase5_contract;
mod provider_kind;
mod quick_access_contract;
mod read_only_delete_contract;
mod redo_contract;
mod selection_summary;
mod smb_connection_info_contract;
mod smb_mount_assistance_contract;
mod transfer_contract;
mod transfer_options_wire;
mod undo_contract;
mod viewer_search_contract;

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
