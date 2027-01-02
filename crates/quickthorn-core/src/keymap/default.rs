//! The shipped Total Commander default keymap (Task 4.5) and its
//! default-binding snapshot guard (Task 4.6).

use std::sync::LazyLock;

use super::loader::load;
use super::resolve::Keymap;
use crate::command::phase2a_catalog;
use crate::error::Result;

/// TOML source for Quickthorn's default keymap — see `default.toml`'s own header
/// comment for the full rationale and the §7.2 deviations.
const DEFAULT_KEYMAP_TOML: &str = include_str!("default.toml");

/// Build the shipped default [`Keymap`]: Total Commander bindings for
/// every command Phase 2A registers, loaded and validated the same way
/// any custom keymap would be ([`super::load_keymap`]), against the real
/// Phase-2A catalog ([`crate::phase2a_commands`]).
///
/// # Errors
/// Only if `default.toml` itself regresses — an unparseable chord, or a
/// binding to a since-renamed/removed command id. That would be a bug in
/// this crate, not something a caller can trigger.
static DEFAULT_KEYMAP: LazyLock<Option<Keymap>> = LazyLock::new(|| {
    load(DEFAULT_KEYMAP_TOML, phase2a_catalog())
        .map(Keymap::with_shipped_bindings)
        .ok()
});

pub fn default_keymap() -> Result<Keymap> {
    if let Some(keymap) = DEFAULT_KEYMAP.as_ref() {
        return Ok(keymap.clone());
    }
    load(DEFAULT_KEYMAP_TOML, phase2a_catalog()).map(Keymap::with_shipped_bindings)
}

#[cfg(test)]
mod tests {
    use super::super::chord::display_sequence;
    use super::*;
    use crate::keymap::Resolution;

    fn resolve_one(keymap: &Keymap, chord_text: &str) -> Resolution {
        let chord = chord_text.parse().expect("test chord text must parse");
        keymap.resolver().feed(chord)
    }

    fn command_id(resolution: &Resolution) -> &str {
        match resolution {
            Resolution::Command { id, .. } => id,
            other => panic!("expected Resolution::Command, got {other:?}"),
        }
    }

    #[test]
    fn default_keymap_loads() {
        default_keymap().expect("shipped default.toml must load without error");
    }

    /// operation-undo: the shipped shortcut resolves through core to the
    /// one registered global file-operation undo command.
    #[test]
    fn ctrl_z_resolves_exactly_to_global_file_undo() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            resolve_one(&keymap, "Ctrl+Z"),
            Resolution::Command {
                id: "file.undo".into(),
                args: serde_json::Value::Null,
            }
        );
    }

    /// keymap spec, "Redo chords resolve in default keymap": both redo
    /// chords reach the one global redo command and Ctrl+Z stays on undo.
    #[test]
    fn ctrl_y_and_ctrl_shift_z_resolve_to_global_file_redo() {
        let keymap = default_keymap().expect("load");
        let redo = Resolution::Command {
            id: "file.redo".into(),
            args: serde_json::Value::Null,
        };
        assert_eq!(resolve_one(&keymap, "Ctrl+Y"), redo);
        assert_eq!(resolve_one(&keymap, "Ctrl+Shift+Z"), redo);
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+Z")), "file.undo");
    }

    /// keymap spec, "TC navigation bindings resolve" scenario.
    #[test]
    fn thumbnails_and_grid_bindings_resolve() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Ctrl+Shift+F1")),
            "view.thumbnails_toggle"
        );
        assert_eq!(command_id(&resolve_one(&keymap, "Left")), "cursor.left");
        assert_eq!(command_id(&resolve_one(&keymap, "Right")), "cursor.right");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Shift+Left")),
            "select.range_left"
        );
        assert_eq!(
            command_id(&resolve_one(&keymap, "Shift+Right")),
            "select.range_right"
        );
    }

    #[test]
    fn tc_navigation_bindings_resolve() {
        let keymap = default_keymap().expect("load");
        assert_eq!(command_id(&resolve_one(&keymap, "Tab")), "panel.switch");
        assert_eq!(command_id(&resolve_one(&keymap, "Enter")), "file.activate");
        assert_eq!(command_id(&resolve_one(&keymap, "Backspace")), "nav.parent");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+PgUp")), "nav.parent");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+PgDn")), "nav.enter");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+\\")), "nav.root");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+<")), "nav.root");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+R")), "nav.refresh");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+U")), "panel.swap");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+T")), "tab.new");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+W")), "tab.close");
    }

    /// keymap spec, "TC selection bindings resolve" scenario.
    #[test]
    fn tc_selection_bindings_resolve() {
        let keymap = default_keymap().expect("load");
        assert_eq!(command_id(&resolve_one(&keymap, "Insert")), "select.toggle");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Space")),
            "select.toggle_size"
        );
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+A")), "select.all");
        assert_eq!(command_id(&resolve_one(&keymap, "Num +")), "select.pattern");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Num -")),
            "select.pattern_deselect"
        );
        assert_eq!(command_id(&resolve_one(&keymap, "Num *")), "select.invert");
    }

    /// §7.2 deviations: documented, not accidental.
    #[test]
    fn documented_deviations_resolve_to_their_quickthorn_meaning() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            resolve_one(&keymap, "Ctrl+F"),
            Resolution::Command {
                id: "ui.quick_filter_open".into(),
                args: serde_json::Value::Null,
            }
        );
        assert_eq!(
            resolve_one(&keymap, "Ctrl+S"),
            Resolution::Command {
                id: "ui.quick_filter_open".into(),
                args: serde_json::Value::Null,
            }
        );
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+P")), "palette.open");
        // UX-09: Ctrl+L edits the active pane's path inline.
        assert_eq!(
            resolve_one(&keymap, "Ctrl+L"),
            Resolution::Command {
                id: "ui.path_edit_open".into(),
                args: serde_json::Value::Null,
            }
        );
    }

    #[test]
    fn viewer_search_chords_preserve_pane_filter_ownership() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            resolve_one(&keymap, "Ctrl+Shift+F"),
            Resolution::Command {
                id: "view.quick_search_open".into(),
                args: serde_json::Value::Null,
            }
        );
        assert_eq!(
            command_id(&resolve_one(&keymap, "Ctrl+F")),
            "ui.quick_filter_open"
        );
    }

    /// keymap spec, "Ctrl+H toggles hidden entries" scenario. TC-authentic
    /// addition (§7.1), not a deviation: `panel.toggle_hidden`'s catalog
    /// entry already names `Ctrl+H` as its `default_binding` (task 4.2);
    /// this proves the shipped `default.toml` actually wires the chord.
    #[test]
    fn ctrl_h_resolves_to_panel_toggle_hidden() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Ctrl+H")),
            "panel.toggle_hidden"
        );
    }

    /// Group 4 P3 audit fix: the two pane-targeted commands resolve at
    /// both their chords, each carrying the pane that disambiguates them.
    #[test]
    fn pane_targeted_commands_resolve_both_chords_with_distinct_args() {
        let keymap = default_keymap().expect("load");

        assert_eq!(
            resolve_one(&keymap, "Alt+F1"),
            Resolution::Command {
                id: "panel.drive_menu".to_string(),
                args: serde_json::json!({"pane": "left"}),
            }
        );
        assert_eq!(
            resolve_one(&keymap, "Alt+F2"),
            Resolution::Command {
                id: "panel.drive_menu".to_string(),
                args: serde_json::json!({"pane": "right"}),
            }
        );
        assert_eq!(
            resolve_one(&keymap, "Ctrl+Left"),
            Resolution::Command {
                id: "nav.open_in_other_pane".to_string(),
                args: serde_json::json!({"pane": "left"}),
            }
        );
        assert_eq!(
            resolve_one(&keymap, "Ctrl+Right"),
            Resolution::Command {
                id: "nav.open_in_other_pane".to_string(),
                args: serde_json::json!({"pane": "right"}),
            }
        );
    }

    /// Group 5 follow-up: the four sort chords resolve to `view.sort`,
    /// each carrying its own `key` argument.
    #[test]
    fn sort_chords_resolve_to_view_sort_with_distinct_key_args() {
        let keymap = default_keymap().expect("load");

        for (chord, key) in [
            ("Ctrl+F3", "Name"),
            ("Ctrl+F4", "Ext"),
            ("Ctrl+F5", "Mtime"),
            ("Ctrl+F6", "Size"),
        ] {
            assert_eq!(
                resolve_one(&keymap, chord),
                Resolution::Command {
                    id: "view.sort".to_string(),
                    args: serde_json::json!({"key": key}),
                },
                "{chord} must resolve to view.sort with key={key}"
            );
        }
    }

    /// Group 5 follow-up: tab switching chords resolve, wrapping semantics
    /// live in `Workspace::next_tab`/`prev_tab`, not the keymap.
    #[test]
    fn tab_switching_chords_resolve() {
        let keymap = default_keymap().expect("load");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+Tab")), "tab.next");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Ctrl+Shift+Tab")),
            "tab.prev"
        );
    }

    /// Group 5 follow-up: cursor movement chords resolve to their commands.
    #[test]
    fn cursor_movement_chords_resolve() {
        let keymap = default_keymap().expect("load");
        assert_eq!(command_id(&resolve_one(&keymap, "Up")), "cursor.up");
        assert_eq!(command_id(&resolve_one(&keymap, "Down")), "cursor.down");
        assert_eq!(command_id(&resolve_one(&keymap, "Home")), "cursor.first");
        assert_eq!(command_id(&resolve_one(&keymap, "End")), "cursor.last");
        assert_eq!(command_id(&resolve_one(&keymap, "PgUp")), "cursor.page_up");
        assert_eq!(
            command_id(&resolve_one(&keymap, "PgDn")),
            "cursor.page_down"
        );
    }

    /// The coordinator's explicit constraint: `Ctrl+PgUp`/`Ctrl+PgDn` must
    /// stay bound to `nav.parent`/`nav.enter` — adding the UNMODIFIED
    /// `PgUp`/`PgDn` chords for cursor paging must not have touched them.
    #[test]
    fn ctrl_pgup_pgdn_are_unchanged_by_the_new_bare_pgup_pgdn_bindings() {
        let keymap = default_keymap().expect("load");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+PgUp")), "nav.parent");
        assert_eq!(command_id(&resolve_one(&keymap, "Ctrl+PgDn")), "nav.enter");
        assert_eq!(command_id(&resolve_one(&keymap, "PgUp")), "cursor.page_up");
        assert_eq!(
            command_id(&resolve_one(&keymap, "PgDn")),
            "cursor.page_down"
        );
    }

    #[test]
    fn history_list_is_bound_at_alt_down() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Alt+Down")),
            "nav.history_list"
        );
    }

    #[test]
    fn hotlist_add_has_no_default_chord() {
        let keymap = default_keymap().expect("load");
        // No chord in the shipped map should target hotlist.add at all —
        // it only appears from inside the Ctrl+D popup, per catalog.rs.
        assert!(
            keymap
                .bindings()
                .all(|(_, binding)| binding.command != "hotlist.add"),
            "hotlist.add must not have a default chord"
        );
    }

    /// Task 4.6: a committed snapshot of every command id and its
    /// default binding(s) — deliberately just `command -> chord [args]`,
    /// not titles/categories (those churn cosmetically and would make the
    /// gate noisy enough to rubber-stamp). Sorted by (command, chord) so
    /// the diff is stable and easy to audit line by line against
    /// `docs/ARCHITECTURE.md` §7.1.
    #[test]
    fn default_bindings_snapshot() {
        let keymap = default_keymap().expect("load");

        let mut lines: Vec<String> = keymap
            .bindings()
            .map(|(seq, binding)| {
                let chord = display_sequence(seq);
                if binding.args.is_null() {
                    format!("{} -> {chord}", binding.command)
                } else {
                    format!("{} -> {chord} {}", binding.command, binding.args)
                }
            })
            .collect();
        lines.sort();

        insta::assert_snapshot!(lines.join("\n"));
    }

    /// Task 9.1: the registry snapshot gate (ci-reliability spec, "Command
    /// registry snapshot gate enforces the keymap contract"). Unlike
    /// [`default_bindings_snapshot`] above (chord -> command, useful for
    /// auditing against `docs/ARCHITECTURE.md` §7.1), this is command ->
    /// contract: every id `phase2a_commands()` registers, paired with its
    /// typed argument schema AND every chord it currently resolves at in
    /// the shipped keymap. Closing this gate closes the real hole named in
    /// the group-9 brief: `args_schema` is `serde_json::Value` on the wire,
    /// so changing a command's argument type (e.g. `select.pattern` from
    /// `PatternArgs` to something else) silently changes the
    /// `Command::Execute` wire contract while every OTHER snapshot
    /// (bindings-only, or "this field is arbitrary JSON") stays green.
    ///
    /// `bindings` mirrors `quickthorn_api::CommandInfo::bindings`'s contract
    /// exactly: EVERY chord in `Keymap::bindings()` whose `command` matches
    /// this id, never `CommandMeta::default_binding` — that field is a
    /// single catalog-authored representative chord by construction (e.g.
    /// `nav.parent`'s `Backspace`), so deriving from it would under-report
    /// alternates like `Ctrl+PgUp` and reproduce the exact single-binding
    /// gap `quickthorn_api::CommandInfo::bindings` was built to close.
    ///
    /// Deliberately excludes title and category, per the spec: those churn
    /// for cosmetic reasons and would make this gate noisy enough to
    /// rubber-stamp. Sorted by id — [`Registry`](crate::Registry)'s
    /// `BTreeMap`-backed `enumerate()` already does this — so the diff is
    /// stable and reviewable line by line, not spuriously reordered.
    #[test]
    fn registry_snapshot() {
        let keymap = default_keymap().expect("load");

        let mut registry = crate::Registry::<()>::new();
        for meta in crate::phase2a_commands() {
            registry
                .register_meta(meta)
                .expect("catalog ids must be unique");
        }

        #[derive(serde::Serialize)]
        struct RegistryEntry {
            id: &'static str,
            args_schema: serde_json::Value,
            binding_args_schema: Option<serde_json::Value>,
            bindings: Vec<String>,
        }

        let entries: Vec<RegistryEntry> = registry
            .enumerate()
            .into_iter()
            .map(|meta| {
                let mut bindings: Vec<String> = keymap
                    .bindings()
                    .filter(|(_, binding)| binding.command == meta.id.as_str())
                    .map(|(seq, _)| display_sequence(seq))
                    .collect();
                bindings.sort();
                RegistryEntry {
                    id: meta.id.as_str(),
                    args_schema: serde_json::to_value(&meta.args_schema)
                        .expect("args_schema must serialize"),
                    binding_args_schema: meta.binding_args_schema.as_ref().map(|schema| {
                        serde_json::to_value(schema).expect("binding schema must serialize")
                    }),
                    bindings,
                }
            })
            .collect();

        let rendered =
            serde_json::to_string_pretty(&entries).expect("registry snapshot must serialize");
        insta::assert_snapshot!(rendered);
    }

    /// The Total Commander file-operation chords resolve.
    #[test]
    fn tc_file_operation_chords_resolve() {
        let keymap = default_keymap().expect("load");
        for (chord, id) in [
            ("F3", "view.open"),
            ("F4", "file.edit"),
            ("F5", "file.copy"),
            ("Alt+F5", "file.pack"),
            ("F6", "file.move"),
            ("Shift+F6", "file.rename"),
            // UX-13: secondary rename alias (Explorer/DOpus/DC muscle memory).
            ("F2", "file.rename"),
            ("Ctrl+M", "file.multi_rename.preview"),
            ("F7", "file.mkdir"),
            ("Alt+F7", "find.start"),
            ("Shift+F4", "file.create"),
            ("F8", "file.trash"),
            ("F9", "shell.open_terminal"),
            ("Delete", "file.trash"),
            ("Shift+Delete", "file.delete_permanent"),
        ] {
            assert_eq!(command_id(&resolve_one(&keymap, chord)), id, "{chord}");
        }
    }

    /// keymap spec: F3 resolves to view.open (Phase 6 internal viewer).
    #[test]
    fn f3_resolves_to_view_open() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "F3")),
            "view.open",
            "F3 must bind view.open"
        );
    }

    /// keymap spec: F4 resolves to file.edit (Phase 6 external editor).
    #[test]
    fn f4_resolves_to_file_edit() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "F4")),
            "file.edit",
            "F4 must bind file.edit"
        );
    }

    /// keymap spec: F9 resolves to shell.open_terminal (Phase 6 open terminal).
    #[test]
    fn f9_resolves_to_shell_open_terminal() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "F9")),
            "shell.open_terminal",
            "F9 must bind shell.open_terminal"
        );
    }

    /// keymap spec: Space remains select.toggle_size (not open-terminal).
    #[test]
    fn space_remains_select_toggle_size() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Space")),
            "select.toggle_size",
            "Space must stay select.toggle_size"
        );
    }

    /// keymap spec (space-usage): Alt+Shift+Enter resolves to
    /// select.calculate_all_dir_sizes across default, vanilla-tc, and terminal
    /// keymaps, while select.clear_dir_sizes ships without a default chord and
    /// stays in the command registry.
    #[test]
    fn alt_shift_enter_resolves_to_calculate_all_dir_sizes_and_clear_is_unbound() {
        let default = default_keymap().expect("default keymap");
        assert_eq!(
            command_id(&resolve_one(&default, "Alt+Shift+Enter")),
            "select.calculate_all_dir_sizes",
            "Alt+Shift+Enter must bind select.calculate_all_dir_sizes"
        );

        let vanilla_overlay = crate::keymap::presets::vanilla_tc_keymap().expect("vanilla-tc");
        let vanilla = Keymap::layered(&default, &vanilla_overlay);
        assert_eq!(
            command_id(&resolve_one(&vanilla, "Alt+Shift+Enter")),
            "select.calculate_all_dir_sizes",
            "vanilla-tc must not conflict with Alt+Shift+Enter"
        );

        let terminal = crate::default_keymap_with_terminal().expect("terminal keymap");
        assert_eq!(
            command_id(&resolve_one(&terminal, "Alt+Shift+Enter")),
            "select.calculate_all_dir_sizes",
            "terminal variant must not conflict with Alt+Shift+Enter"
        );

        assert!(
            !default
                .bindings()
                .any(|(_, b)| b.command.as_str() == "select.clear_dir_sizes"),
            "select.clear_dir_sizes must ship without a default chord"
        );
        assert!(
            crate::phase2a_commands()
                .iter()
                .any(|m| m.id.as_str() == "select.clear_dir_sizes"),
            "select.clear_dir_sizes must remain listed in the command registry"
        );
    }

    /// keymap spec: Shift+F4 binds file.create (optional editor launch is
    /// controlled by file.create arguments and settings).
    #[test]
    fn shift_f4_resolves_to_file_create() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Shift+F4")),
            "file.create",
            "Shift+F4 must stay file.create"
        );
    }

    /// keymap spec: Ctrl+Q resolves to view.quick_toggle (Phase 6 quick view).
    #[test]
    fn ctrl_q_resolves_to_view_quick_toggle() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Ctrl+Q")),
            "view.quick_toggle",
            "Ctrl+Q must bind view.quick_toggle"
        );
    }

    /// keymap spec: Ctrl+M resolves to file.multi_rename.preview (Phase 6).
    #[test]
    fn ctrl_m_resolves_to_multi_rename_preview() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Ctrl+M")),
            "file.multi_rename.preview",
            "Ctrl+M must bind file.multi_rename.preview"
        );
    }

    /// keymap spec: Alt+F7 resolves to find.start (Phase 6 find-files).
    #[test]
    fn alt_f7_resolves_to_find_start() {
        let keymap = default_keymap().expect("load");
        assert_eq!(
            command_id(&resolve_one(&keymap, "Alt+F7")),
            "find.start",
            "Alt+F7 must bind find.start"
        );
    }

    /// `F8` and `Delete` both resolve to recoverable trash — never permanent.
    ///
    /// To a Total Commander user these two keys mean *delete to the recycle
    /// bin* — recoverable, reflexive, pressed without looking. Binding them
    /// to an unrecoverable delete would meet the letter of §7.1 and invert
    /// its meaning. Permanent delete stays at `Shift+Delete` and `Shift+F8` only.
    #[test]
    fn f8_and_delete_resolve_to_file_trash() {
        let keymap = default_keymap().expect("load");
        for chord in ["F8", "Delete"] {
            assert_eq!(
                command_id(&resolve_one(&keymap, chord)),
                "file.trash",
                "{chord} means *delete to the recycle bin* to a TC user"
            );
        }
    }

    /// Permanent delete is bound only to the explicit shifted delete chords
    /// (`Shift+Delete` and Total Commander's `Shift+F8`), never bare `F8` or
    /// `Delete`.
    #[test]
    fn permanent_delete_is_bound_only_at_shifted_delete_chords() {
        let keymap = default_keymap().expect("load");
        let mut chords: Vec<String> = keymap
            .bindings()
            .filter(|(_, binding)| binding.command == "file.delete_permanent")
            .map(|(sequence, _)| {
                sequence
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .collect();
        chords.sort();
        assert_eq!(
            chords,
            vec!["Shift+Delete".to_string(), "Shift+F8".to_string()]
        );
    }

    #[test]
    fn daily_tc_ergonomics_chords_resolve_to_registered_commands() {
        let keymap = default_keymap().expect("load");
        let registry = crate::build_registry().expect("registry");
        for (chord, expected) in [
            ("Ctrl+Equal", "nav.match_other_pane"),
            ("Alt+Num +", "select.same_extension"),
            ("Alt+Num -", "select.deselect_same_extension"),
            ("Num /", "select.restore_previous"),
            ("Shift+F4", "file.create"),
            ("Ctrl+Up", "nav.open_in_new_tab"),
            ("Shift+F5", "file.copy_same_folder"),
            ("Alt+Enter", "file.properties"),
            ("Ctrl+Num +", "select.all"),
            ("Ctrl+Num -", "select.clear"),
            ("Ctrl+F1", "view.compact"),
            ("Ctrl+F2", "view.details"),
        ] {
            assert_eq!(
                command_id(&resolve_one(&keymap, chord)),
                expected,
                "{chord} must resolve to {expected}"
            );
            assert!(
                registry
                    .enumerate()
                    .iter()
                    .any(|m| m.id.as_str() == expected),
                "{expected} must be registered in the command catalog"
            );
        }
    }
}
