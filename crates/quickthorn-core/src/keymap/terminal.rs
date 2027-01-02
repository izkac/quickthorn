//! Terminal keymap variant (Phase 3½): terminal-safe alternates layered
//! over the shipped Total Commander default map.
//!
//! See `terminal.toml`'s header and `docs/ARCHITECTURE.md` §7.2's terminal
//! variant paragraph for rationale. `quickthorn-tui` loads this variant through
//! the composed terminal-and-user keymap path; [`default_keymap_with_terminal`]
//! exposes the same base-plus-terminal shape directly.

use super::default::default_keymap;
use super::loader::load;
use super::resolve::Keymap;
use crate::command::phase2a_catalog;
use crate::error::Result;

/// TOML source for the terminal keymap variant — alternates only, not a
/// full replacement map. Layer over [`default_keymap`] with
/// [`default_keymap_with_terminal`].
const TERMINAL_KEYMAP_TOML: &str = include_str!("terminal.toml");

/// Load the terminal variant bindings alone (no base map). Useful for
/// tests and for callers that layer manually.
///
/// # Errors
/// Same contract as [`super::load_keymap`]: malformed TOML, unparseable
/// chord, or binding to an unregistered command id.
pub fn terminal_keymap() -> Result<Keymap> {
    load(TERMINAL_KEYMAP_TOML, phase2a_catalog()).map(Keymap::with_shipped_bindings)
}

/// Build the shipped default [`Keymap`] layered with the terminal variant:
/// every base binding is kept unless the variant overrides the same chord
/// sequence; variant bindings add alternates for terminal-hostile chords.
///
/// # Errors
/// If either `default.toml` or `terminal.toml` regresses.
pub fn default_keymap_with_terminal() -> Result<Keymap> {
    let base = default_keymap()?;
    let variant = terminal_keymap()?;
    Ok(Keymap::layered(&base, &variant))
}

#[cfg(test)]
mod tests {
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

    mod terminal_variant {
        use super::*;
        use crate::keymap::{compose, load_keymap};

        #[test]
        fn terminal_variant_loads() {
            terminal_keymap().expect("shipped terminal.toml must load without error");
            default_keymap_with_terminal().expect("layered map must load without error");
        }

        /// keymap spec: layered map keeps F8 on trash.
        #[test]
        fn terminal_variant_keeps_f8_on_trash() {
            let keymap = default_keymap_with_terminal().expect("load");
            assert_eq!(
                command_id(&resolve_one(&keymap, "F8")),
                "file.trash",
                "F8 must stay bound to recoverable delete on the layered map"
            );
        }

        /// The terminal has no system Properties window to open.
        #[test]
        fn terminal_variant_shows_pane_details_on_alt_enter() {
            let keymap = default_keymap_with_terminal().expect("load");
            assert_eq!(
                command_id(&resolve_one(&keymap, "Alt+Enter")),
                "ui.pane_details_open"
            );
        }

        #[test]
        fn terminal_variant_preserves_ctrl_z_global_undo() {
            let keymap = default_keymap_with_terminal().expect("load");
            assert_eq!(
                resolve_one(&keymap, "Ctrl+Z"),
                Resolution::Command {
                    id: "file.undo".into(),
                    args: serde_json::Value::Null,
                }
            );
        }

        #[test]
        fn terminal_variant_preserves_global_redo_chords() {
            let keymap = default_keymap_with_terminal().expect("load");
            for chord in ["Ctrl+Y", "Ctrl+Shift+Z"] {
                assert_eq!(command_id(&resolve_one(&keymap, chord)), "file.redo");
            }
        }

        /// keymap spec: variant adds an alternate without removing the base chord.
        #[test]
        fn terminal_variant_adds_alternate_without_removing_base_chord() {
            let keymap = default_keymap_with_terminal().expect("load");
            assert_eq!(
                command_id(&resolve_one(&keymap, "Num +")),
                "select.pattern",
                "base Num + chord must still resolve"
            );
            assert_eq!(
                command_id(&resolve_one(&keymap, "+")),
                "select.pattern",
                "terminal alternate + must resolve to the same command"
            );
        }

        /// The base map binds F2 as a rename alias (UX-13); the terminal
        /// layer replaces it with the job panel, and the user layer still
        /// has final say over it.
        #[test]
        fn terminal_variant_adds_user_overridable_f2_queue_binding() {
            let base = default_keymap().expect("load base");
            let variant = terminal_keymap().expect("load terminal variant");

            assert_eq!(
                command_id(&resolve_one(&base, "F2")),
                "file.rename",
                "the base map must not acquire the terminal-only F2 binding"
            );

            let terminal = compose(&base, None, Some(&variant), &Keymap::default());
            assert_eq!(
                command_id(&resolve_one(&terminal, "F2")),
                "queue.panel_open",
                "the terminal layer must bind F2 to the queue panel"
            );

            let replacement = command_id(&resolve_one(&base, "F3")).to_string();
            assert_ne!(replacement, "queue.panel_open", "fixture sanity");
            let replacement_source =
                format!("[[binding]]\nchord = \"F2\"\ncommand = \"{replacement}\"\n");
            let user_replacement = load_keymap(&replacement_source, phase2a_catalog())
                .expect("load discriminating user replacement");
            let replaced = compose(&base, None, Some(&variant), &user_replacement);
            assert_eq!(
                command_id(&resolve_one(&replaced, "F2")),
                replacement,
                "a user binding applied after the terminal layer must replace F2"
            );

            let user_mask = load_keymap("[[unbind]]\nchord = \"F2\"\n", phase2a_catalog())
                .expect("load user mask");
            let masked = compose(&base, None, Some(&variant), &user_mask);
            assert_eq!(
                resolve_one(&masked, "F2"),
                Resolution::Unbound,
                "a user mask applied after the terminal layer must unbind F2"
            );
        }

        #[test]
        fn terminal_variant_adds_user_overridable_f12_pane_details_binding() {
            let base = default_keymap().expect("base");
            let variant = terminal_keymap().expect("terminal");
            assert_eq!(resolve_one(&base, "F12"), Resolution::Unbound);
            let terminal = compose(&base, None, Some(&variant), &Keymap::default());
            assert_eq!(
                command_id(&resolve_one(&terminal, "F12")),
                "ui.pane_details_open"
            );
            let replacement = load_keymap(
                "[[binding]]\nchord = \"F12\"\ncommand = \"panel.switch\"\n",
                phase2a_catalog(),
            )
            .expect("replacement");
            let rebound = compose(&base, None, Some(&variant), &replacement);
            assert_eq!(command_id(&resolve_one(&rebound, "F12")), "panel.switch");
            let mask =
                load_keymap("[[unbind]]\nchord = \"F12\"\n", phase2a_catalog()).expect("mask");
            assert_eq!(
                resolve_one(&compose(&base, None, Some(&variant), &mask), "F12"),
                Resolution::Unbound
            );
        }

        /// F3–F8, Tab, Enter, and Backspace stay on their default commands.
        #[test]
        fn terminal_variant_preserves_core_tc_chords() {
            let keymap = default_keymap_with_terminal().expect("load");

            for (chord, id) in [
                ("Tab", "panel.switch"),
                ("Enter", "file.activate"),
                ("Backspace", "nav.parent"),
                ("F3", "view.open"),
                ("F4", "file.edit"),
                ("F5", "file.copy"),
                ("F6", "file.move"),
                ("F7", "file.mkdir"),
                ("F8", "file.trash"),
            ] {
                assert_eq!(
                    command_id(&resolve_one(&keymap, chord)),
                    id,
                    "{chord} must keep its default binding on the layered map"
                );
            }
        }
    }
}
