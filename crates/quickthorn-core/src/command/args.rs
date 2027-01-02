//! Typed argument shapes shared by multiple Phase-2A commands (Task 3.1).
//!
//! Each type here derives `schemars::JsonSchema` (consumed by
//! [`crate::CommandMeta::new`]) and `serde::Deserialize` (consumed by
//! [`crate::Registry::attach_handler`]'s dispatch-time validation) — see
//! `registry.rs`'s module docs for why deserializing into one of these types
//! *is* "validated against the registered schema" for our purposes, with no
//! separate JSON-Schema-validator dependency to keep in sync.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Explicit "this command takes no arguments" marker — Task 3.1's required
/// "no-args representation".
///
/// A true unit struct: `serde` derives `Deserialize` for it as expecting
/// JSON `null`, so a call carrying any other JSON value (an object, a
/// string, …) fails to deserialize into `NoArgs` and is rejected as a typed
/// [`crate::CoreError::InvalidArguments`] before a handler ever runs — the
/// command-registry spec's "a command registered as taking no arguments
/// MUST reject a call carrying arguments", satisfied without a hand-written
/// check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct NoArgs;

/// Number of vertical arrow steps combined by the desktop while a key is held.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CursorRowsArgs {
    pub rows: std::num::NonZeroU32,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CompareDirsArgs {
    /// Treat modification times at most this many seconds apart as equal.
    #[serde(default)]
    pub timestamp_tolerance_secs: u64,
}

/// A single filter/select pattern string, shared by every Phase-2A command
/// that takes one (`nav.quick_filter`, `select.pattern`,
/// `select.pattern_deselect`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PatternArgs {
    /// The glob/substring pattern to match against the active view.
    pub pattern: String,
}

pub use quickthorn_api::QuickSearchArgs;

/// Stable favorite ID, or an unambiguous legacy label, plus captured destination.
pub use quickthorn_api::HotlistGoArgs as HotlistTargetArgs;

/// Which pane a pane-targeted command acts on.
///
/// Group 4's P3 audit fix: `docs/ARCHITECTURE.md` §7.1 binds `Alt+F1`/
/// `Alt+F2` (drive/mount menu) and `Ctrl+Left`/`Ctrl+Right` (open dir under
/// cursor) to *the same command*, distinguished only by target pane — one
/// id with a pane argument, rather than two ids, so the two chords in each
/// pair are genuinely "the same command" per the founding doc.
///
/// Group 7: this type now lives in `quickthorn-api` (`quickthorn_api::PaneSide`) and is
/// re-exported here — it already crossed the wire inside command argument
/// payloads like [`PaneArgs`], so its schema was always part of the public
/// surface even before `quickthorn-api` had a copy of its own. Re-exporting the
/// one definition keeps every existing `crate::command::PaneSide`/
/// `PaneSide::other()` call site in this crate working unchanged, without a
/// second parallel type and a boundary conversion between them.
pub use quickthorn_api::PaneSide;
pub use quickthorn_api::{
    ChangeAttributesArgs, CombineFilesArgs, SplitFileArgs, SplitManifestKind, ViewGotoLineArgs,
    ViewSearchArgs, ViewSearchNavigateArgs, ViewTarget, ViewTargetArgs,
};

/// A single pane-side argument, shared by `panel.drive_menu` and
/// `nav.open_in_other_pane` (see [`PaneSide`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PaneArgs {
    /// The targeted pane.
    pub pane: PaneSide,
}

/// `view.sort`'s arguments: reuses `quickthorn_api`'s wire-level `SortKey`/
/// `SortDirection` directly (the same pair `Command::SetSort` already
/// carries) rather than yet a THIRD parallel enum pair alongside
/// `quickthorn_api`'s and the listing engine's own
/// (`crate::listing::SortKey`/`SortDirection`) — `crate::dispatch` already
/// maps the wire pair onto the engine's, and `workspace::commands` reuses
/// that same mapping for `view.sort`.
///
/// `direction` is deliberately `Option`, not a plain `SortDirection`
/// defaulted to `Asc`: the handler needs to tell "omitted" apart from
/// "explicitly ascending" so a chord that names only `key` (e.g.
/// `Ctrl+F3` -> `{key: name}`) can toggle direction on a repeat of the
/// same key rather than always forcing ascending — see
/// `workspace::commands`'s module docs for the exact rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SortArgs {
    pub key: quickthorn_api::SortKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<quickthorn_api::SortDirection>,
}

/// The frontend-supplied page size for `cursor.page_up`/`cursor.page_down`.
///
/// Core has no notion of viewport geometry — a page is however many rows
/// the renderer currently shows, which only the frontend knows — so this is
/// how it tells core. `rows` defaults to `1` when omitted: with no
/// viewport information at all, degrading to the smallest meaningful step
/// (the same movement `cursor.up`/`cursor.down` makes) is the one choice
/// that carries no assumption about screen geometry; an arbitrary constant
/// like `10` would be exactly that, a guess this crate has no basis for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
pub struct PageArgs {
    /// Rows to move. `0` is a legal, if degenerate, no-move page size.
    #[serde(default = "default_page_rows")]
    pub rows: u32,
}

impl Default for PageArgs {
    fn default() -> Self {
        Self {
            rows: default_page_rows(),
        }
    }
}

/// Deserializes from JSON `null` as well as `{}`, both meaning "no viewport
/// information" — because a keymap chord dispatches with `null` and the
/// shipped map binds `PgUp`/`PgDn` with no fixed args. The derived impl
/// accepted `{}` but rejected `null`, so both shipped bindings failed at
/// keypress in every frontend (all of them forward the resolution's args
/// verbatim). Same shape, and same reason, as [`FileEditArgs`].
impl<'de> Deserialize<'de> for PageArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default = "default_page_rows")]
            rows: u32,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self { rows: r.rows },
        })
    }
}

fn default_page_rows() -> u32 {
    1
}

/// Keyboard range step (`select.range_up`/`down`/`first`/`last`).
/// `additive` defaults to false (plain Shift). Ctrl+Shift sends `true`.
/// A keymap chord dispatches `null`, which must mean the same as `{}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct SelectRangeMoveArgs {
    #[serde(default)]
    pub additive: bool,
}

impl<'de> Deserialize<'de> for SelectRangeMoveArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            additive: bool,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                additive: r.additive,
            },
        })
    }
}

/// Keyboard page-range (`select.range_page_up`/`select.range_page_down`).
/// `rows` is the frontend-injected viewport height, same default as
/// [`PageArgs`]. `additive` is Ctrl+Shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
pub struct SelectRangePageArgs {
    #[serde(default)]
    pub additive: bool,
    #[serde(default = "default_page_rows")]
    pub rows: u32,
}

impl Default for SelectRangePageArgs {
    fn default() -> Self {
        Self {
            additive: false,
            rows: default_page_rows(),
        }
    }
}

impl<'de> Deserialize<'de> for SelectRangePageArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            additive: bool,
            #[serde(default = "default_page_rows")]
            rows: u32,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                additive: r.additive,
                rows: r.rows,
            },
        })
    }
}

/// `cursor.to`'s public plain-data argument contract.
pub use quickthorn_api::CursorToArgs;

/// `select.range_to`'s pointer-modifier arguments. `additive` defaults to
/// false so a frontend may send only the target index for ordinary Shift
/// replace behavior. `deselect` unmarks the range instead and leaves every
/// other mark alone (a right-button drag that started on a marked row).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SelectRangeToArgs {
    pub index: u64,
    #[serde(default)]
    pub additive: bool,
    #[serde(default)]
    pub deselect: bool,
}

/// `select.toggle_at`'s argument: a position in the active tab's current
/// sorted-and-filtered view. Invalid positions are refused without changing
/// cursor or selection state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SelectToggleAtArgs {
    pub index: u64,
}

/// `select.context_prepare` captures the menu scope and preserves all marks.
/// With a pointer `index` on an unmarked content row, file commands and
/// captures target that row alone while the scope is current. Without an
/// `index` (keyboard) or on a marked row, they target the marked rows, or the
/// cursor row when nothing is marked. Optional source identity and generation
/// checks reject stale row requests.
///
/// `folder: true` captures the pane's current folder for a background menu
/// instead of a row: it takes no index, moves no cursor and changes no marks,
/// and the answer carries the typed `ContextScope::folder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct SelectContextPrepareArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folder: bool,
}

impl<'de> Deserialize<'de> for SelectContextPrepareArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            index: Option<u64>,
            #[serde(default)]
            generation: Option<u64>,
            #[serde(default)]
            source_id: Option<u64>,
            #[serde(default)]
            pane: Option<PaneSide>,
            #[serde(default)]
            tab: Option<u64>,
            #[serde(default)]
            folder: bool,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                index: r.index,
                generation: r.generation,
                source_id: r.source_id,
                pane: r.pane,
                tab: r.tab,
                folder: r.folder,
            },
        })
    }
}

/// `select.context_validate` / `select.context_release`: the token returned
/// by prepare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SelectContextValidateArgs {
    pub token: u64,
}

/// `tab.activate`'s required opaque tab identity.
///
/// The owning pane is intentionally not transported: core locates the id
/// across both columns and activates that pane atomically with the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TabActivateArgs {
    /// The tab to activate.
    pub tab: u64,
}

/// `tab.close`'s optional argument: which tab to close, named by the opaque
/// [`quickthorn_api::TabId`] the frontend already holds (it is how `PaneSnapshot`
/// lists tabs and how `Query::ListWindow` addresses them).
///
/// Omitted means the active pane's active tab — the `Ctrl+W` behavior. A
/// frontend with a per-tab close affordance (a tabstrip ✕) names the tab
/// explicitly, so closing a background tab does not require activating it
/// first. Unknown ids are refused with [`crate::CoreError::UnknownTab`], and
/// closing the last tab of a column stays refused either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct TabCloseArgs {
    /// The tab to close; `None` = the active tab of the active pane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<u64>,
}

/// Deserializes from JSON `null` as well as `{}`, both meaning "close the
/// active tab" — because a keymap chord dispatches with `null` and the
/// shipped map binds `Ctrl+W` with no fixed args. Same shape, and same
/// reason, as [`PageArgs`].
impl<'de> Deserialize<'de> for TabCloseArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            tab: Option<u64>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self { tab: r.tab },
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GroupedArgs {
    pub by: quickthorn_api::GroupBy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FoldArgs {
    /// Omit to fold or expand all sections.
    pub group: Option<String>,
    pub collapsed: bool,
}

/// `view.column_set`'s argument: which built-in column profile the active
/// tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ColumnSetArgs {
    pub set: quickthorn_api::ColumnSetId,
}

/// `view.grid_columns`'s argument: tiles per grid row in Thumbnails view,
/// as laid out by the frontend. Core clamps it to `1..=64`. `pane` names
/// whose active tab it is (both panes lay out a grid); omitted means the
/// active pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GridColumnsArgs {
    pub columns: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<quickthorn_api::PaneSide>,
}

/// `tab.lock_toggle`'s optional argument (UX-31): the tab to lock or
/// unlock, named by its opaque [`quickthorn_api::TabId`]; omitted means the active
/// pane's active tab, so the palette (which sends `null`) toggles that one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct TabLockArgs {
    /// The tab to toggle; `None` = the active tab of the active pane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<u64>,
}

/// Accepts JSON `null` as well as `{}`, like [`TabCloseArgs`].
impl<'de> Deserialize<'de> for TabLockArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        let close = TabCloseArgs::deserialize(deserializer)?;
        Ok(Self { tab: close.tab })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_args_only_deserializes_from_json_null() {
        assert!(
            serde_json::from_value::<NoArgs>(serde_json::Value::Null).is_ok(),
            "null must deserialize into NoArgs"
        );
        assert!(
            serde_json::from_value::<NoArgs>(serde_json::json!({})).is_err(),
            "an empty object must NOT deserialize into NoArgs — a caller passing any \
             value, even `{{}}`, is carrying arguments"
        );
        assert!(
            serde_json::from_value::<NoArgs>(serde_json::json!("x")).is_err(),
            "a string must not deserialize into NoArgs"
        );
    }

    #[test]
    fn view_open_args_accept_null_and_empty_object() {
        let from_null: ViewOpenArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null");
        assert_eq!(from_null, ViewOpenArgs::default());
        let from_obj: ViewOpenArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(from_obj, ViewOpenArgs::default());
        let with_path: ViewOpenArgs =
            serde_json::from_value(serde_json::json!({ "path": "/a.txt", "mode": "hex" }))
                .expect("full");
        assert_eq!(with_path.path.as_deref(), Some("/a.txt"));
        assert_eq!(with_path.mode, Some(ViewModeArg::Hex));
    }

    #[test]
    fn find_start_args_accept_null_and_empty_object() {
        let from_null: FindStartArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null");
        assert_eq!(from_null, FindStartArgs::default());
        assert_eq!(from_null.name, "");
        assert!(from_null.content.is_none());
        assert!(from_null.root.is_none());
        let from_obj: FindStartArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(from_obj, FindStartArgs::default());
        // Discriminating: an explicit name must survive — null defaults must
        // not erase a real pattern.
        let with_name: FindStartArgs = serde_json::from_value(serde_json::json!({
            "name": "*.txt",
            "root": "/search"
        }))
        .expect("named");
        assert_eq!(with_name.name, "*.txt");
        assert_eq!(with_name.root.as_deref(), Some("/search"));
        assert_ne!(with_name.name, from_null.name);
    }

    #[test]
    fn delete_permanent_args_accept_null_and_empty_object_as_unconfirmed() {
        let from_null: DeletePermanentArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null");
        assert_eq!(
            from_null,
            DeletePermanentArgs::default(),
            "the shipped Shift+Delete chord dispatches with args: null — it must \
             deserialize into the default (unconfirmed) shape, not fail"
        );
        assert!(
            !from_null.confirmed,
            "null must mean unconfirmed, not silently confirmed"
        );
        let from_obj: DeletePermanentArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(from_obj, DeletePermanentArgs::default());
    }

    #[test]
    fn delete_permanent_args_explicit_confirmed_true_round_trips() {
        let confirmed: DeletePermanentArgs =
            serde_json::from_value(serde_json::json!({ "confirmed": true }))
                .expect("explicit confirmed: true");
        assert!(confirmed.confirmed);
        let value = serde_json::to_value(&confirmed).expect("serializes");
        let round_tripped: DeletePermanentArgs =
            serde_json::from_value(value).expect("round trips");
        assert_eq!(round_tripped, confirmed);
    }

    #[test]
    fn delete_permanent_args_rejects_unrecognized_fields() {
        // The generic bad-arguments probe in `quickthorn-core/tests/file_commands.rs`
        // dispatches every probeable `file.*` command with `{"name": 42}` and
        // requires a typed `InvalidArguments` refusal. Without
        // `deny_unknown_fields` on the hand-written `Deserialize` impl, an
        // unrecognized `name` field would be silently ignored (the way
        // `FileEditArgs`'s `path` field would be, if probed the same way) and
        // this command would wrongly accept it.
        assert!(
            serde_json::from_value::<DeletePermanentArgs>(serde_json::json!({ "name": 42 }))
                .is_err(),
            "an unrecognized field must be refused, not silently ignored"
        );
    }

    // ---------------------------------------------------- confirm-trash-delete 1.2 ---

    #[test]
    fn trash_args_accept_null_and_empty_object_as_unconfirmed() {
        let from_null: TrashArgs = serde_json::from_value(serde_json::Value::Null).expect("null");
        assert_eq!(
            from_null,
            TrashArgs::default(),
            "the shipped F8/Delete chords dispatch with args: null — it must \
             deserialize into the default (unconfirmed) shape, not fail"
        );
        assert!(
            !from_null.confirmed,
            "null must mean unconfirmed, not silently confirmed"
        );
        let from_obj: TrashArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(from_obj, TrashArgs::default());
    }

    #[test]
    fn trash_args_explicit_confirmed_true_round_trips() {
        let confirmed: TrashArgs = serde_json::from_value(serde_json::json!({ "confirmed": true }))
            .expect("explicit confirmed: true");
        assert!(confirmed.confirmed);
        let value = serde_json::to_value(&confirmed).expect("serializes");
        let round_tripped: TrashArgs = serde_json::from_value(value).expect("round trips");
        assert_eq!(round_tripped, confirmed);
    }

    #[test]
    fn trash_args_rejects_unrecognized_fields() {
        assert!(
            serde_json::from_value::<TrashArgs>(serde_json::json!({ "name": 42 })).is_err(),
            "an unrecognized field must be refused, not silently ignored"
        );
    }

    #[test]
    fn file_edit_args_accept_null_and_empty_object() {
        let from_null: FileEditArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null");
        assert_eq!(from_null, FileEditArgs::default());
        let from_obj: FileEditArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(from_obj, FileEditArgs::default());
        let with_path: FileEditArgs =
            serde_json::from_value(serde_json::json!({ "path": "/notes.txt" })).expect("path");
        assert_eq!(with_path.path.as_deref(), Some("/notes.txt"));
    }

    #[test]
    fn file_open_system_args_accept_null_and_empty_but_refuse_unknown_fields() {
        let from_null: FileOpenSystemArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null");
        assert_eq!(from_null, FileOpenSystemArgs::default());
        let from_obj: FileOpenSystemArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(from_obj, FileOpenSystemArgs::default());
        let with_path: FileOpenSystemArgs =
            serde_json::from_value(serde_json::json!({ "path": "/notes.pdf" })).expect("path");
        assert_eq!(with_path.path.as_deref(), Some("/notes.pdf"));
        // The generic bad-arguments probe dispatches `{"name": 42}` and
        // requires a typed `InvalidArguments` refusal, not silent acceptance.
        assert!(
            serde_json::from_value::<FileOpenSystemArgs>(serde_json::json!({ "name": 42 }))
                .is_err(),
            "an unrecognized field must be refused, not silently ignored"
        );
    }

    #[test]
    fn file_activate_args_accept_null_as_the_current_row() {
        let omitted: FileActivateArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null means current row");
        let from_empty: FileActivateArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(omitted, from_empty);
        assert_eq!(omitted.index, None);
        assert_eq!(omitted.generation, None);
        assert_eq!(omitted.source_id, None);
    }

    #[test]
    fn pattern_args_round_trips_through_json() {
        let args = PatternArgs {
            pattern: "*.rs".into(),
        };
        let value = serde_json::to_value(&args).expect("PatternArgs should serialize");
        let round_tripped: PatternArgs =
            serde_json::from_value(value).expect("PatternArgs should deserialize");
        assert_eq!(round_tripped, args);
    }

    #[test]
    fn hotlist_target_args_round_trips_through_json() {
        let args = HotlistTargetArgs {
            name: Some("projects".into()),
            ..Default::default()
        };
        let value = serde_json::to_value(&args).expect("HotlistTargetArgs should serialize");
        let round_tripped: HotlistTargetArgs =
            serde_json::from_value(value).expect("HotlistTargetArgs should deserialize");
        assert_eq!(round_tripped, args);
    }

    #[test]
    fn pane_args_serializes_as_lowercase_snake_case() {
        let left = serde_json::to_value(PaneArgs {
            pane: PaneSide::Left,
        })
        .expect("PaneArgs should serialize");
        assert_eq!(left, serde_json::json!({"pane": "left"}));

        let right = serde_json::to_value(PaneArgs {
            pane: PaneSide::Right,
        })
        .expect("PaneArgs should serialize");
        assert_eq!(right, serde_json::json!({"pane": "right"}));
    }

    #[test]
    fn pane_side_other_is_its_own_inverse() {
        assert_eq!(PaneSide::Left.other(), PaneSide::Right);
        assert_eq!(PaneSide::Right.other(), PaneSide::Left);
        assert_eq!(PaneSide::Left.other().other(), PaneSide::Left);
    }

    #[test]
    fn pane_args_round_trips_through_json() {
        for pane in [PaneSide::Left, PaneSide::Right] {
            let args = PaneArgs { pane };
            let value = serde_json::to_value(args).expect("PaneArgs should serialize");
            let round_tripped: PaneArgs =
                serde_json::from_value(value).expect("PaneArgs should deserialize");
            assert_eq!(round_tripped, args);
        }
    }

    #[test]
    fn sort_args_direction_defaults_to_absent_when_omitted() {
        let args: SortArgs =
            serde_json::from_value(serde_json::json!({"key": "Name"})).expect("key alone");
        assert_eq!(args.key, quickthorn_api::SortKey::Name);
        assert_eq!(
            args.direction, None,
            "an omitted direction must deserialize to None, not a forced Asc, so the \
             handler can tell 'omitted' apart from 'explicitly Asc'"
        );
    }

    #[test]
    fn sort_args_round_trips_an_explicit_direction() {
        let args = SortArgs {
            key: quickthorn_api::SortKey::Size,
            direction: Some(quickthorn_api::SortDirection::Desc),
        };
        let value = serde_json::to_value(args).expect("SortArgs should serialize");
        let round_tripped: SortArgs =
            serde_json::from_value(value).expect("SortArgs should deserialize");
        assert_eq!(round_tripped, args);
    }

    #[test]
    fn page_args_rows_defaults_to_one_when_omitted() {
        let args: PageArgs = serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(args.rows, 1);
    }

    /// A keymap chord dispatches with `args: null`, and `PgUp`/`PgDn` are
    /// bound in the shipped map with no fixed args — so `null` MUST mean the
    /// same thing `{}` already means. Before this was fixed, both shipped
    /// bindings failed at keypress with `invalid type: null, expected struct
    /// PageArgs`, in every frontend that forwards the resolution's args
    /// verbatim (all of them).
    #[test]
    fn page_args_accept_null_as_the_omitted_row_count() {
        let args: PageArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null means no viewport info");
        let from_empty: PageArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(
            args, from_empty,
            "a bare chord (null) must deserialize exactly as an empty object does"
        );
    }

    #[test]
    fn page_args_round_trips_an_explicit_row_count() {
        let args = PageArgs { rows: 20 };
        let value = serde_json::to_value(args).expect("PageArgs should serialize");
        let round_tripped: PageArgs =
            serde_json::from_value(value).expect("PageArgs should deserialize");
        assert_eq!(round_tripped, args);
    }

    #[test]
    fn cursor_to_args_round_trips_through_json() {
        let args = CursorToArgs {
            index: 42,
            generation: Some(7),
        };
        let value = serde_json::to_value(args).expect("CursorToArgs should serialize");
        let round_tripped: CursorToArgs =
            serde_json::from_value(value).expect("CursorToArgs should deserialize");
        assert_eq!(round_tripped, args);

        let omitted: CursorToArgs = serde_json::from_value(serde_json::json!({ "index": 42 }))
            .expect("generation may be omitted");
        assert_eq!(omitted.generation, None);
    }

    #[test]
    fn select_range_to_args_default_to_replace_and_expose_typed_schema() {
        let fixture_index = "target-row".len() as u64;
        let omitted: SelectRangeToArgs = serde_json::from_value(serde_json::json!({
            "index": fixture_index
        }))
        .expect("additive may be omitted");
        assert_eq!(omitted.index, fixture_index);
        assert!(
            !omitted.additive,
            "omitted additive must mean ordinary replace"
        );

        let additive: SelectRangeToArgs = serde_json::from_value(serde_json::json!({
            "index": fixture_index,
            "additive": true
        }))
        .expect("explicit additive args");
        assert!(additive.additive);
        assert!(!additive.deselect, "omitted deselect must mark the range");

        let schema = schemars::schema_for!(SelectRangeToArgs);
        let schema = serde_json::to_value(schema).expect("schema serializes");
        assert_eq!(schema["required"], serde_json::json!(["index"]));
        assert_eq!(schema["properties"]["index"]["type"], "integer");
        assert_eq!(schema["properties"]["additive"]["type"], "boolean");
    }

    #[test]
    fn select_context_prepare_args_accept_null_as_the_current_row() {
        let omitted: SelectContextPrepareArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null means current row");
        let from_empty: SelectContextPrepareArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(
            omitted, from_empty,
            "a bare exec (null) must mean the same as an empty object"
        );
        assert_eq!(omitted.index, None);
        assert_eq!(omitted.generation, None);
        assert_eq!(omitted.source_id, None);
    }

    #[test]
    fn select_toggle_at_args_round_trip_and_require_index_in_schema() {
        let fixture_index = "row".len() as u64;
        let args = SelectToggleAtArgs {
            index: fixture_index,
        };
        let value = serde_json::to_value(args).expect("SelectToggleAtArgs should serialize");
        let round_tripped: SelectToggleAtArgs =
            serde_json::from_value(value).expect("SelectToggleAtArgs should deserialize");
        assert_eq!(round_tripped, args);

        let schema = schemars::schema_for!(SelectToggleAtArgs);
        let schema = serde_json::to_value(schema).expect("schema serializes");
        assert_eq!(schema["required"], serde_json::json!(["index"]));
        assert_eq!(schema["properties"]["index"]["type"], "integer");
    }

    /// A keymap chord dispatches with `args: null`, and `Ctrl+W` is bound in
    /// the shipped map with no fixed args — so `null` MUST mean "close the
    /// active tab", exactly as `{}` does. Same contract as [`PageArgs`].
    #[test]
    fn tab_close_args_accept_null_and_empty_object_as_the_active_tab() {
        let from_null: TabCloseArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null means active tab");
        let from_empty: TabCloseArgs =
            serde_json::from_value(serde_json::json!({})).expect("empty object");
        assert_eq!(from_null, TabCloseArgs::default());
        assert_eq!(from_null, from_empty);
        assert_eq!(from_null.tab, None);
    }

    #[test]
    fn tab_close_args_round_trips_an_explicit_tab_id() {
        let args = TabCloseArgs { tab: Some(7) };
        let value = serde_json::to_value(args).expect("TabCloseArgs should serialize");
        assert_eq!(value, serde_json::json!({ "tab": 7 }));
        let round_tripped: TabCloseArgs =
            serde_json::from_value(value).expect("TabCloseArgs should deserialize");
        assert_eq!(round_tripped, args);
    }

    #[test]
    fn job_id_args_round_trips_through_json() {
        let args = JobIdArgs {
            job: quickthorn_api::JobId::new(7),
        };
        let value = serde_json::to_value(args).expect("JobIdArgs should serialize");
        assert_eq!(value, serde_json::json!({ "job": 7 }));
        let round_tripped: JobIdArgs =
            serde_json::from_value(value).expect("JobIdArgs should deserialize");
        assert_eq!(round_tripped, args);
    }

    #[test]
    fn job_id_args_rejects_a_missing_job_field() {
        assert!(
            serde_json::from_value::<JobIdArgs>(serde_json::json!({})).is_err(),
            "an empty object must not deserialize into JobIdArgs"
        );
        assert!(
            serde_json::from_value::<JobIdArgs>(serde_json::Value::Null).is_err(),
            "null must not deserialize into JobIdArgs"
        );
    }

    #[test]
    fn locations_connect_args_debug_redacts_password() {
        let args = LocationsConnectArgs {
            transport: Default::default(),
            kind: "sftp".into(),
            pane: None,
            host: "127.0.0.1".into(),
            port: 22,
            username: "quickthorn".into(),
            password: "super-secret".into(),
            auth: Default::default(),
            key_file: None,
            remote_root: "/".into(),
            insecure_accept_any_host_key: false,
            accept_new_host_key: false,
            store_password: false,
            known_hosts_path: None,
        };
        let rendered = format!("{args:?}");
        assert!(
            rendered.contains("<redacted>"),
            "Debug must mark password redacted, got {rendered}"
        );
        assert!(
            !rendered.contains("super-secret"),
            "Debug must not leak password, got {rendered}"
        );
    }
}

/// A single name — the new name for a rename, or the name of a directory to
/// create.
///
/// A *name*, deliberately not a path: `Shift+F6` renames in place and `F7`
/// creates a directory beside the cursor, both relative to the tab the
/// command was dispatched against. Accepting a path would let a keystroke
/// write anywhere on the disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NameArgs {
    pub name: String,
}

/// Arguments for `file.create` (`Shift+F4`): the basename to create in the
/// active folder plus an optional post-publish external editor launch override.
///
/// When `open_in_editor` is omitted (`None`), core consults
/// `tools.open_created_file_in_editor` (default `false`); explicit `true` or
/// `false` overrides the setting for that invocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileCreateArgs {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_in_editor: Option<bool>,
}

/// `file.rename`'s public plain-data argument contract: the new name, plus
/// the optional captured row identity a frontend holds while an inline editor
/// is open.
///
/// Deliberately **not** [`NameArgs`], even though the `name` field is
/// identical: `NameArgs` is shared by `file.mkdir` / `file.pack`, and a
/// rename-only edit intent has no business appearing in other commands'
/// public arg schemas. Same optional-field conventions
/// as [`FileActivateArgs`] — `index` is the position in the rendered view,
/// `generation`/`source_id` are the listing identity that position belongs to,
/// and `pane`/`tab` say which column and tab captured it. `entry_token` is the
/// opaque object token core mints onto the listing row (`Row::entry_token`) and
/// [`Query::RenameTargetValidate`] re-derives for that row, checked under the
/// same lock hold that resolves the row so a slot recycled
/// between the frontend's own revalidation and this dispatch cannot be renamed
/// in the captured object's place.
///
/// Omitted identity keeps the historical meaning exactly: rename the entry
/// under the cursor of the active tab. That is what `quickthorn-cli`, the TUI and
/// the Shift+F6 chord send, and it is why this type has to tolerate JSON
/// `null` (see the hand-written `Deserialize` below) rather than inheriting
/// `NameArgs`'s strict derive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct RenameArgs {
    /// The new basename.
    pub name: String,
    /// Optional fed-Find ownership from Query::ChosenScope. Only its Find
    /// variant is valid here; rename addresses one hit, never directory marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "quickthorn_api::ChosenScope")]
    pub find_capture: Option<quickthorn_api::ChosenScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_token: Option<String>,
}

/// Same optional-field conventions as [`FileActivateArgs`], and the same
/// hand-written `Option<Raw>` wrapper so the accepted JSON shapes are explicit
/// at one site: a full object, or a set of explicit `null`s for the optional
/// fields.
///
/// A **missing `name` is an argument error**, not an empty name. That is what
/// `quickthorn-core/tests/file_commands.rs`'s generic `file.*` argument probe relies
/// on (`dispatch_with_registered_args` probes every registered file operation
/// with `null` first and only then re-dispatches with `{"name": …}`), and it
/// is the honest classification: the caller sent the wrong argument shape, so
/// no edit intent was ever formed.
impl<'de> Deserialize<'de> for RenameArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            name: String,
            #[serde(default, deserialize_with = "deserialize_chosen_capture")]
            find_capture: Option<quickthorn_api::ChosenScope>,
            #[serde(default)]
            index: Option<u64>,
            #[serde(default)]
            generation: Option<u64>,
            #[serde(default)]
            source_id: Option<u64>,
            #[serde(default)]
            pane: Option<PaneSide>,
            #[serde(default)]
            tab: Option<u64>,
            #[serde(default)]
            entry_token: Option<String>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        let raw = raw.ok_or_else(|| serde::de::Error::custom("missing field `name`"))?;
        Ok(Self {
            name: raw.name,
            find_capture: raw.find_capture,
            index: raw.index,
            generation: raw.generation,
            source_id: raw.source_id,
            pane: raw.pane,
            tab: raw.tab,
            entry_token: raw.entry_token,
        })
    }
}

/// One job identifier for queue-control registry commands.
///
/// The field matches the wire payloads for [`quickthorn_api::Command::ResumeRecovered`]
/// and [`quickthorn_api::Command::RetryFailed`], so the same id works with
/// `Command::Execute`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct JobIdArgs {
    /// The job to act on.
    pub job: quickthorn_api::JobId,
}

/// Arguments for `queue.reveal`, matching [`quickthorn_api::Command::RevealJobPath`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RevealJobArgs {
    /// The finished job to show.
    pub job: quickthorn_api::JobId,
    /// `source` or `destination`.
    pub which: quickthorn_api::RevealWhich,
    /// The pane to use; by default the active pane for `source` and the
    /// other pane for `destination`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneSide>,
}

/// Optional refresh flag for `locations.list`.
///
/// Omitted / false reuses the drive cache; `true` re-probes before listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocationsListArgs {
    /// When true, force a fresh platform probe before listing.
    #[serde(default)]
    pub refresh: bool,
}

/// Target location + pane for `locations.open`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocationsOpenArgs {
    /// Stable location id from `locations.list`.
    pub id: String,
    /// Pane whose active tab should navigate to the location root.
    pub pane: PaneSide,
}

/// Explicit SMB endpoint for `locations.open_smb_assist`.
///
/// The command rebuilds the canonical URL from these fields. Unknown fields
/// are refused so a caller cannot smuggle an arbitrary URL to the OS opener.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LocationsOpenSmbAssistArgs {
    /// SMB server hostname or IP address.
    pub host: String,
    /// Explicit share name on that server.
    pub share: String,
    /// Optional pane whose active tab should navigate after a successful assist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneSide>,
}

/// SFTP connection parameters for `locations.connect`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocationsConnectArgs {
    #[serde(default = "default_connection_kind")]
    pub kind: String,
    #[serde(flatten)]
    pub transport: quickthorn_api::RemoteFields,
    /// Open the connected root in this pane; omitted preserves connect-only callers.
    #[serde(default)]
    pub pane: Option<PaneSide>,
    /// Hostname or IP.
    pub host: String,
    /// TCP port (defaults to 22).
    #[serde(default)]
    pub port: u16,
    /// SSH username.
    pub username: String,
    /// Password, or the key file's passphrase when `auth` is `key`.
    ///
    /// Empty / omitted → resolve from the OS keychain (`quickthorn.sftp` /
    /// `user@host:port`, or `key:<path>` for a passphrase). Explicit values
    /// (including CLI/env fixtures) win.
    #[serde(default)]
    pub password: String,
    /// SFTP sign-in method: `password` (default), `key` or `agent`.
    #[serde(default)]
    pub auth: quickthorn_api::SftpAuthMethod,
    /// Private key file path; required when `auth` is `key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
    /// Absolute remote start path (defaults to `/`).
    #[serde(default = "default_remote_root")]
    pub remote_root: String,
    /// Accept any server host key (fixture / e2e only; rejected in production).
    #[serde(default)]
    pub insecure_accept_any_host_key: bool,
    /// Learn an unknown host key into known_hosts (OpenSSH accept-new).
    #[serde(default)]
    pub accept_new_host_key: bool,
    /// After successful auth, store the password in the OS keychain.
    #[serde(default)]
    pub store_password: bool,
    /// OpenSSH-format known_hosts path. Omitted → `~/.ssh/known_hosts`.
    #[serde(default)]
    pub known_hosts_path: Option<String>,
}

impl std::fmt::Debug for LocationsConnectArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocationsConnectArgs")
            .field("pane", &self.pane)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("auth", &self.auth)
            .field("key_file", &self.key_file)
            .field("remote_root", &self.remote_root)
            .field(
                "insecure_accept_any_host_key",
                &self.insecure_accept_any_host_key,
            )
            .field("accept_new_host_key", &self.accept_new_host_key)
            .field("store_password", &self.store_password)
            .field("known_hosts_path", &self.known_hosts_path)
            .finish()
    }
}

fn default_remote_root() -> String {
    "/".to_owned()
}

/// Location id for `locations.disconnect`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocationsDisconnectArgs {
    /// Stable location id from `locations.list` / `locations.connect`.
    pub id: String,
}

/// Optional timeout for `locations.discover`.
///
/// Omitted → default one-shot browse timeout of 2000 ms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocationsDiscoverArgs {
    /// Browse timeout in milliseconds (default 2000).
    #[serde(default = "default_discover_timeout_ms")]
    pub timeout_ms: u64,
}

fn default_discover_timeout_ms() -> u64 {
    2000
}

/// Which view holds (or drops) refresh interest in the shared discovery
/// worker — `locations.refresh_discovery` / `locations.stop_discovery`.
///
/// The id identifies one *view*, not a user: two panes watching Nearby hold
/// two subscriptions, so one pressing Stop search cannot cancel the other's
/// round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DiscoverySubscriberArgs {
    /// Caller-chosen, workspace-local view id.
    pub subscriber: u64,
}

fn default_connection_kind() -> String {
    "sftp".to_owned()
}

/// Persist a saved remote connection (`connections.save`). No password field —
/// credentials stay in the OS keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionsSaveArgs {
    #[serde(flatten)]
    pub transport: quickthorn_api::RemoteFields,
    /// Unique nickname within the store.
    pub nickname: String,
    /// Hostname or IP.
    pub host: String,
    /// Login username. Optional on the wire for SMB (defaults empty).
    #[serde(default)]
    pub username: String,
    /// TCP port (defaults to 22).
    #[serde(default)]
    pub port: u16,
    /// Connection kind wire form (`"sftp"` or `"smb"`).
    #[serde(default = "default_connection_kind")]
    pub kind: String,
    /// Optional remote start path after connect.
    #[serde(default)]
    pub remote_root: Option<String>,
    /// SMB share name. Present for `kind=smb`; omitted for SFTP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    /// When true, workspace open may attempt a best-effort reconnect.
    #[serde(default)]
    pub auto_reconnect: bool,
    /// SFTP sign-in method: `password` (default), `key` or `agent`.
    #[serde(default)]
    pub auth: quickthorn_api::SftpAuthMethod,
    /// Private key file path; required when `auth` is `key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
}

/// Nickname for `connections.delete`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionsDeleteArgs {
    /// Saved connection nickname to remove.
    pub nickname: String,
}

/// Connect by saved nickname (`connections.connect`). Password is never an
/// argument — the workspace keychain resolves it (empty password path).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionsConnectArgs {
    /// Saved connection nickname.
    pub nickname: String,
    /// Accept any server host key (fixture / e2e only; rejected in production).
    #[serde(default)]
    pub insecure_accept_any_host_key: bool,
    /// Learn an unknown host key into known_hosts (OpenSSH accept-new).
    #[serde(default)]
    pub accept_new_host_key: bool,
    /// OpenSSH-format known_hosts path. Omitted → `~/.ssh/known_hosts`.
    #[serde(default)]
    pub known_hosts_path: Option<String>,
    /// Drive-menu target pane. Omitted → workspace active pane (CLI).
    #[serde(default)]
    pub pane: Option<PaneSide>,
}

/// Create a saved record under a fresh stable id (`connections.create`).
///
/// The stable-ID counterpart of [`ConnectionsSaveArgs`]: an existing nickname
/// is a typed collision error instead of the legacy upsert. No password field —
/// credentials stay in the OS keychain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionsCreateArgs {
    #[serde(flatten)]
    pub transport: quickthorn_api::RemoteFields,
    /// Nickname to claim. Must not already belong to another record.
    pub nickname: String,
    /// Connection kind wire form (`"sftp"` or `"smb"`).
    #[serde(default = "default_connection_kind")]
    pub kind: String,
    /// Hostname or IP.
    pub host: String,
    /// Login username. Optional on the wire for SMB (defaults empty).
    #[serde(default)]
    pub username: String,
    /// TCP port (defaults to 22).
    #[serde(default)]
    pub port: u16,
    /// Optional remote start path after connect.
    #[serde(default)]
    pub remote_root: Option<String>,
    /// SMB share name. Required for `kind=smb`; omitted for SFTP.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share: Option<String>,
    /// When true, workspace open may attempt a best-effort reconnect.
    #[serde(default)]
    pub auto_reconnect: bool,
    /// SFTP sign-in method: `password` (default), `key` or `agent`.
    #[serde(default)]
    pub auth: quickthorn_api::SftpAuthMethod,
    /// Private key file path; required when `auth` is `key`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
}

/// Update the record a stable id addresses (`connections.update`).
///
/// Every field but the address is optional: an omitted field keeps its stored
/// value. A field is never reset to a default implicitly — send the record's
/// full values when a replace is intended. A nickname owned by a *different*
/// record is a typed collision error.
///
/// `remote_root` and `share` are the exception that proves the rule: they are
/// genuinely optional on the record, so "keep" and "clear" must be
/// distinguishable. They use [`ConnectionFieldUpdate`] — a bare JSON value
/// sets, a bare `null` clears, an absent field keeps — because a plain
/// `Option<String>` maps both `null` and an omitted field to `None` and would
/// make clearing a stored start folder or share impossible (group-2
/// carry-over finding).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionsUpdateArgs {
    #[serde(flatten)]
    pub transport: quickthorn_api::RemoteFields,
    /// Stable record id from `connections.create` / `Query::Connections`.
    pub id: String,
    /// Replacement nickname. Omitted → keep the current label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nickname: Option<String>,
    /// Replacement kind wire form. Omitted → keep the current kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Replacement hostname or IP. Omitted → keep the current host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Replacement TCP port. Omitted → keep the current port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Replacement username. Omitted → keep the current username.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    /// Replacement remote start path: absent keeps it, `null` clears it, a
    /// string sets it.
    ///
    /// The schema is overridden to the wire shape itself (a nullable string)
    /// rather than the auto-derived `ConnectionFieldUpdate` enum: the enum's
    /// externally-tagged `keep`/`clear`/`{"set":…}` spelling is the Rust-level
    /// intent type, not what this field accepts — a schema-following client
    /// sending `"keep"` would store the literal start folder `"keep"`.
    #[serde(
        default,
        skip_serializing_if = "quickthorn_api::ConnectionFieldUpdate::is_keep",
        deserialize_with = "quickthorn_api::deserialize_optional_field_update",
        serialize_with = "quickthorn_api::serialize_optional_field_update"
    )]
    #[schemars(with = "Option<String>")]
    pub remote_root: quickthorn_api::ConnectionFieldUpdate<String>,
    /// Replacement SMB share: absent keeps it, `null` clears it, a string sets
    /// it.
    ///
    /// Schema override as for [`Self::remote_root`]: the published shape must
    /// be the nullable string this field really deserializes.
    #[serde(
        default,
        skip_serializing_if = "quickthorn_api::ConnectionFieldUpdate::is_keep",
        deserialize_with = "quickthorn_api::deserialize_optional_field_update",
        serialize_with = "quickthorn_api::serialize_optional_field_update"
    )]
    #[schemars(with = "Option<String>")]
    pub share: quickthorn_api::ConnectionFieldUpdate<String>,
    /// Replacement startup choice. Omitted → keep the current flag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_reconnect: Option<bool>,
    /// Replacement SFTP sign-in method. Omitted → keep the current method.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<quickthorn_api::SftpAuthMethod>,
    /// Replacement key file path. Omitted → keep the current path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
}

/// Rename the record a stable id addresses (`connections.rename`).
///
/// The label field is `name` — the argument name the CLI and desktop row
/// action pin — and it changes nothing else on the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionsRenameArgs {
    /// Stable record id from `connections.create` / `Query::Connections`.
    pub id: String,
    /// New unique nickname for that record.
    pub name: String,
}

/// Forget the record a stable id addresses (`connections.forget`).
///
/// Removes the record and its startup preference only. Keychain credentials
/// and live mounts are not the store's to remove and survive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectionsForgetArgs {
    /// Stable record id from `connections.create` / `Query::Connections`.
    pub id: String,
}

/// Start a recursive find (`find.start`) — the typed find criteria model on
/// the wire.
///
/// `name` is the name pattern: `;`-separated OR'ed alternatives matched per
/// `name_mode` (default `text`: substring, or `*`/`?` wildcard). An empty
/// `name` with `content` scans all regular files. Omitted scope/roots = the
/// active pane's folder.
///
/// This one struct carries both the original (legacy) arguments and the
/// expanded criteria; [`FindStartArgs::criteria`] maps and validates them
/// into a resolved [`crate::FindCriteria`]. Legacy arguments keep their
/// meaning when the new fields are omitted — see the compatibility table on
/// [`crate::FindCriteria`]. Unknown keys are refused, so a misspelled
/// criterion can never read as "no criterion".
///
/// Deserializes from JSON `null` as well as `{}` so the Alt+F7 keymap chord
/// (no fixed args) can dispatch without a dialog — same reason as
/// [`ViewOpenArgs`] / [`MultiRenameArgs`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindStartArgs {
    /// Skip entries ignored by Git in local worktrees (default `false`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_git_ignored: bool,
    /// Search method override. Omitted uses the setting at submission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<quickthorn_api::FindIndexMode>,
    /// Transient preview fences, indexed by the submitted custom roots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alias_expectations: Vec<quickthorn_api::FindAliasExpectation>,
    /// Name pattern; `;` separates OR'ed alternatives (e.g. `"*.rs; README*"`).
    #[serde(default)]
    pub name: String,
    /// Optional UTF-8 content text. Empty / omitted disables content search.
    #[serde(default)]
    pub content: Option<String>,
    /// Legacy: one walk root as a display path (= `scope: custom` with that
    /// single root). Omitted → active pane path.
    #[serde(default)]
    pub root: Option<String>,
    /// Legacy: case-sensitive name and content matching (default false).
    /// `true` is the default of both `name_match_case` and
    /// `content_match_case`; a per-field flag set to `false` contradicts it.
    #[serde(default)]
    pub match_case: bool,
    /// Legacy: every `;`-separated `name` part is a regular expression
    /// (= `name_mode: regex`; any other `name_mode` contradicts it).
    #[serde(default)]
    pub regex: bool,
    /// Legacy: content matches must be whole words (ASCII word bytes)
    /// (= `content_whole_word: true`; `false` there contradicts it).
    #[serde(default)]
    pub whole_words: bool,
    /// Entry kind: files, directories, or both. Omitted → all entries.
    #[serde(default)]
    pub target: Option<FindTargetArg>,
    /// Minimum entry size in bytes (inclusive).
    #[serde(default)]
    pub size_min: Option<u64>,
    /// Maximum entry size in bytes (inclusive).
    #[serde(default)]
    pub size_max: Option<u64>,
    /// Legacy: only entries modified within the last N days (= `modified:
    /// {kind: within, amount: N, unit: days}`; a different `modified`
    /// contradicts it). Converted to an absolute cut-off at start.
    #[serde(default)]
    pub modified_within_days: Option<u32>,
    /// Walk depth cap: `0` = root entries only, `1` = one level down,
    /// omitted = unlimited.
    #[serde(default)]
    pub max_depth: Option<u32>,
    /// Where to search. Omitted → `custom` when `root`/`roots` is given,
    /// else `current_pane`. Pane scopes resolve at submission.
    #[serde(default)]
    pub scope: Option<quickthorn_api::FindScope>,
    /// Folders to search (`scope: custom`), at most
    /// [`quickthorn_api::FIND_MAX_ROOTS`].
    #[serde(default)]
    pub roots: Option<Vec<quickthorn_api::FindRoot>>,
    /// How name parts match. Omitted → `regex` when `regex: true`, else `text`.
    #[serde(default)]
    pub name_mode: Option<quickthorn_api::FindNameMode>,
    /// What the name pattern matches. Omitted → the entry name.
    #[serde(default)]
    pub name_target: Option<quickthorn_api::FindNameTarget>,
    /// Case-sensitive name matching. Omitted → `match_case`.
    #[serde(default)]
    pub name_match_case: Option<bool>,
    /// How the content text matches. Omitted → `contains`.
    #[serde(default)]
    pub content_mode: Option<quickthorn_api::FindContentMode>,
    /// Case-sensitive content matching. Omitted → `match_case`.
    #[serde(default)]
    pub content_match_case: Option<bool>,
    /// Content matches must be whole words. Omitted → `whole_words`.
    #[serde(default)]
    pub content_whole_word: Option<bool>,
    /// Extension group ids a file must belong to (any of them), at most
    /// [`quickthorn_api::FIND_MAX_EXTENSION_GROUPS`].
    #[serde(default)]
    pub extension_groups: Vec<String>,
    /// Modified-date criterion. Omitted → `modified_within_days`, if any.
    #[serde(default)]
    pub modified: Option<quickthorn_api::FindModified>,
    /// Hidden-entry handling. Omitted → `include` (today's behavior).
    #[serde(default)]
    pub hidden: Option<quickthorn_api::FindHidden>,
    /// File basename patterns that are never hits, at most
    /// [`quickthorn_api::FIND_MAX_EXCLUDE_PATTERNS`].
    #[serde(default)]
    pub exclude_files: Vec<String>,
    /// Folder basename patterns that are neither hits nor searched, at most
    /// [`quickthorn_api::FIND_MAX_EXCLUDE_PATTERNS`].
    #[serde(default)]
    pub exclude_folders: Vec<String>,
    /// Also inspect allowlisted archive files (default `false`).
    #[serde(default)]
    pub search_archives: bool,
    /// Maximum archive nesting depth (`1..=FIND_ARCHIVE_DEPTH_MAX`; omitted →
    /// [`quickthorn_api::FIND_ARCHIVE_DEPTH_DEFAULT`]).
    #[serde(default)]
    pub max_archive_depth: Option<u8>,
}

impl<'de> Deserialize<'de> for FindStartArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            alias_expectations: Vec<quickthorn_api::FindAliasExpectation>,
            #[serde(default)]
            skip_git_ignored: bool,
            #[serde(default)]
            name: String,
            #[serde(default)]
            content: Option<String>,
            #[serde(default)]
            root: Option<String>,
            #[serde(default)]
            match_case: bool,
            #[serde(default)]
            regex: bool,
            #[serde(default)]
            whole_words: bool,
            #[serde(default)]
            target: Option<FindTargetArg>,
            #[serde(default)]
            size_min: Option<u64>,
            #[serde(default)]
            size_max: Option<u64>,
            #[serde(default)]
            modified_within_days: Option<u32>,
            #[serde(default)]
            max_depth: Option<u32>,
            #[serde(default)]
            scope: Option<quickthorn_api::FindScope>,
            #[serde(default)]
            roots: Option<Vec<quickthorn_api::FindRoot>>,
            #[serde(default)]
            name_mode: Option<quickthorn_api::FindNameMode>,
            #[serde(default)]
            name_target: Option<quickthorn_api::FindNameTarget>,
            #[serde(default)]
            name_match_case: Option<bool>,
            #[serde(default)]
            content_mode: Option<quickthorn_api::FindContentMode>,
            #[serde(default)]
            content_match_case: Option<bool>,
            #[serde(default)]
            content_whole_word: Option<bool>,
            #[serde(default)]
            extension_groups: Vec<String>,
            #[serde(default)]
            modified: Option<quickthorn_api::FindModified>,
            #[serde(default)]
            hidden: Option<quickthorn_api::FindHidden>,
            #[serde(default)]
            exclude_files: Vec<String>,
            #[serde(default)]
            exclude_folders: Vec<String>,
            #[serde(default)]
            search_archives: bool,
            #[serde(default)]
            max_archive_depth: Option<u8>,
            #[serde(default)]
            index: Option<quickthorn_api::FindIndexMode>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                alias_expectations: r.alias_expectations,
                skip_git_ignored: r.skip_git_ignored,
                name: r.name,
                content: r.content,
                root: r.root,
                match_case: r.match_case,
                regex: r.regex,
                whole_words: r.whole_words,
                target: r.target,
                size_min: r.size_min,
                size_max: r.size_max,
                modified_within_days: r.modified_within_days,
                max_depth: r.max_depth,
                scope: r.scope,
                roots: r.roots,
                name_mode: r.name_mode,
                name_target: r.name_target,
                name_match_case: r.name_match_case,
                content_mode: r.content_mode,
                content_match_case: r.content_match_case,
                content_whole_word: r.content_whole_word,
                extension_groups: r.extension_groups,
                modified: r.modified,
                hidden: r.hidden,
                exclude_files: r.exclude_files,
                exclude_folders: r.exclude_folders,
                search_archives: r.search_archives,
                max_archive_depth: r.max_archive_depth,
                index: r.index,
            },
        })
    }
}

/// Entry-kind restriction for `find.start` (wire string).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum FindTargetArg {
    /// Files and directories.
    All,
    /// Non-directories only.
    Files,
    /// Directories only.
    Dirs,
}

/// Jump from a find hit into the active pane (`find.jump`).
///
/// `hit` names a hit by its stable id and needs `session` (the find session
/// it came from), so a replaced search is refused instead of acted on.
/// Legacy `index` is an index into the unfiltered session in discovery
/// order — whatever the refined view shows — which is the same number as
/// the hit id. Both omitted → the active tab's cursor hit when that tab
/// shows find results, else the session's result cursor (hit `0` before
/// one is set). `session`, when given, must name the active session.
/// `index` together with `hit`, `hit` without `session`, and unknown keys
/// are refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindJumpArgs {
    /// Legacy: hit index in discovery order of the unfiltered session.
    #[serde(default)]
    pub index: Option<u64>,
    /// Stable hit id ([`quickthorn_api::FindResultHit::hit`]); needs `session`.
    #[serde(default)]
    pub hit: Option<u64>,
    /// The find session the caller is acting on
    /// ([`quickthorn_api::FindResultsPage::session`]).
    #[serde(default)]
    pub session: Option<u64>,
}

/// Replace the find session's refined result view (`find.refine`): the whole
/// view spec at once — omitted fields reset to no filter, discovery order,
/// ascending. `filter` is case-insensitive text matched against each hit's
/// name and full path (`;` alternatives; a part with `*`/`?` is a wildcard),
/// at most [`quickthorn_api::FIND_QUERY_TEXT_MAX_BYTES`]. `session`, when given,
/// must name the active session.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindRefineArgs {
    #[serde(default)]
    pub session: Option<u64>,
    #[serde(default)]
    pub filter: String,
    #[serde(default)]
    pub sort: quickthorn_api::FindResultSort,
    #[serde(default)]
    pub descending: bool,
}

/// Put the find session's result cursor on one hit (`find.set_cursor`),
/// named by its stable id within `session`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindSetCursorArgs {
    /// The find session the hit belongs to.
    pub session: u64,
    /// Stable hit id ([`quickthorn_api::FindResultHit::hit`]).
    pub hit: u64,
}

/// `find.close_results`' optional argument: which tab leaves its
/// find-results overlay, named by the opaque [`quickthorn_api::TabId`] in `tab` —
/// the same key [`TabCloseArgs`], [`TabActivateArgs`] and
/// [`FileActivateArgs`] use.
///
/// Omitted (`null`, `{}` or `{"tab": null}`) means the active tab at
/// dispatch. An explicit id resolves that exact live tab in either column
/// without activating it; an unknown id is refused with
/// [`crate::CoreError::UnknownTab`], never retargeted. Unknown keys are
/// refused too, so a misnamed tab key can never read as "no tab" and close
/// whatever tab happens to be active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindCloseResultsArgs {
    /// The tab to close results in; `None` = the active tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<u64>,
}

/// Deserializes from JSON `null` as well as an object — a palette entry or a
/// keymap chord dispatches with `null`. Same shape as [`TabCloseArgs`].
impl<'de> Deserialize<'de> for FindCloseResultsArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            tab: Option<u64>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self { tab: r.tab },
        })
    }
}

/// Save find criteria under a name (`find.saved.save`) without running them.
///
/// `criteria` is a `find.start` argument object — the same draft a
/// frontend would submit — validated the way `find.start` validates it plus
/// the saved-search bounds (`crate::FindStartArgs::saved_criteria`); a
/// refusal is `InvalidFindCriteria` naming the `find.start` field. `name` is
/// trimmed and compared case-insensitively (see `crate::SavedSearchStore`).
/// A name already saved is refused unless `overwrite` is `true`, which
/// replaces that entry in place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindSavedSaveArgs {
    /// Name to save under, at most [`quickthorn_api::SAVED_SEARCH_NAME_MAX_BYTES`]
    /// UTF-8 bytes after trimming.
    pub name: String,
    /// The criteria, as `find.start` takes them.
    pub criteria: FindStartArgs,
    /// Replace an entry that already has this name (default `false`).
    #[serde(default)]
    pub overwrite: bool,
}

/// Rename a saved search (`find.saved.rename`); a name another entry has is
/// refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindSavedRenameArgs {
    /// Current name (trimmed, case-insensitive).
    pub name: String,
    /// New name, under the same rules as saving.
    pub new_name: String,
}

/// Delete a saved search (`find.saved.delete`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindSavedDeleteArgs {
    /// Name of the saved search (trimmed, case-insensitive).
    pub name: String,
}

/// Viewer display mode for `view.open` / `view.set_mode` (wire string).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ViewModeArg {
    Text,
    Hex,
    Image,
    Auto,
}

/// Open the internal viewer (`view.open`).
///
/// `path` omitted → active pane cursor file. `mode` omitted → the
/// configured `[viewer] default_mode` (falling back to Auto when nothing is
/// configured). An explicit `mode` — even `"auto"` — always wins over the
/// configuration.
///
/// Deserializes from JSON `null` as well as `{}` so the F3 keymap chord
/// (no fixed args) can dispatch without a dialog.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct ViewOpenArgs {
    /// Optional file path (display form). Omitted → cursor entry.
    #[serde(default)]
    pub path: Option<String>,
    /// Find session for a dialog hit, used together with `find_hit` instead of `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_session: Option<u64>,
    /// Stable hit ID within that Find session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_hit: Option<u64>,
    /// Optional mode override. Omitted → the configured `[viewer]
    /// default_mode`, falling back to Auto when nothing is configured.
    #[serde(default)]
    pub mode: Option<ViewModeArg>,
    /// One-based text line to open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

impl<'de> Deserialize<'de> for ViewOpenArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            path: Option<String>,
            find_session: Option<u64>,
            find_hit: Option<u64>,
            #[serde(default)]
            mode: Option<ViewModeArg>,
            line: Option<u64>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                path: r.path,
                find_session: r.find_session,
                find_hit: r.find_hit,
                mode: r.mode,
                line: r.line,
            },
        })
    }
}

/// Open the external editor (`file.edit`).
///
/// `path` omitted or empty → active pane cursor file.
///
/// Deserializes from JSON `null` as well as `{}` so the F4 keymap chord
/// (no fixed args) can dispatch without a dialog.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct FileEditArgs {
    /// Optional file path (display form). Omitted/empty → cursor entry.
    #[serde(default)]
    pub path: Option<String>,
    /// Find session for a dialog hit, used together with `find_hit` instead of `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_session: Option<u64>,
    /// Stable hit ID within that Find session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub find_hit: Option<u64>,
    /// Optional external editor command override (powers "Edit with…").
    /// Omitted/empty → resolve from per-extension rules, `tools.editor`,
    /// `VISUAL`, `EDITOR`, or platform default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// One-based line and column to pass to the configured editor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
}

impl<'de> Deserialize<'de> for FileEditArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            path: Option<String>,
            find_session: Option<u64>,
            find_hit: Option<u64>,
            #[serde(default)]
            editor: Option<String>,
            line: Option<u64>,
            column: Option<u64>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                path: r.path,
                find_session: r.find_session,
                find_hit: r.find_hit,
                editor: r.editor,
                line: r.line,
                column: r.column,
            },
        })
    }
}

/// Write an external editor copy back to its source (`edit_session.sync`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditSessionSyncArgs {
    /// Opaque edit session ID from `Query::EditSessions`.
    pub id: String,
    /// Publish even if the source changed since it was opened.
    #[serde(default)]
    pub force: bool,
}

/// Discard local edits without updating the source (`edit_session.discard`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditSessionDiscardArgs {
    /// Opaque edit session ID from `Query::EditSessions`.
    pub id: String,
}

/// Remove a private editor copy (`edit_session.close`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct EditSessionCloseArgs {
    /// Opaque edit session ID from `Query::EditSessions`.
    pub id: String,
    /// Close even if the copy has unsynced edits.
    #[serde(default)]
    pub force: bool,
}

/// Open the OS default handler on a file (`file.open_system`).
///
/// `path` omitted or empty → active pane cursor file. Same null/`{}`
/// tolerance as [`FileEditArgs`] (no default keybinding to dispatch bare
/// args from, but the palette and a document-card button both call this
/// with an omitted path just as often as an explicit one).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct FileOpenSystemArgs {
    /// Optional file path (display form). Omitted/empty → cursor entry.
    #[serde(default)]
    pub path: Option<String>,
}

impl<'de> Deserialize<'de> for FileOpenSystemArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        // `deny_unknown_fields` so junk args are a typed `InvalidArguments`
        // refusal rather than silently accepted (same reasoning as
        // `DeletePermanentArgs`); `Option<Raw>` keeps the `null`/`{}`
        // tolerance the palette and document-card button rely on.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            path: Option<String>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self { path: r.path },
        })
    }
}

/// `file.activate`: optional row index (omitted = current cursor), plus
/// optional source identity/generation so a stale click cannot land.
/// Same optional-field conventions as [`SelectContextPrepareArgs`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct FileActivateArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<PaneSide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<u64>,
    /// The clicked row's `entry_token`. With it, a listing that changed since
    /// the row was drawn still activates that object wherever it now sits;
    /// a gone or replaced object is refused. Without it, the generation must
    /// match exactly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_token: Option<String>,
}

impl<'de> Deserialize<'de> for FileActivateArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            index: Option<u64>,
            #[serde(default)]
            generation: Option<u64>,
            #[serde(default)]
            source_id: Option<u64>,
            #[serde(default)]
            pane: Option<PaneSide>,
            #[serde(default)]
            tab: Option<u64>,
            #[serde(default)]
            entry_token: Option<String>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                index: r.index,
                generation: r.generation,
                source_id: r.source_id,
                pane: r.pane,
                tab: r.tab,
                entry_token: r.entry_token,
            },
        })
    }
}

/// Confirmation flag for `file.delete_permanent` (Shift+Delete).
///
/// Defaults to unconfirmed (`confirmed: false`) — the os-trash spec's
/// "Permanent delete requires explicit confirmation while configured": the
/// `[safety] confirm_permanent_delete` setting (on by default) refuses an
/// unconfirmed call with a typed `ConfirmationRequired` error naming the
/// target, and a frontend that gets that back re-issues the SAME command id
/// with `{"confirmed": true}`.
///
/// Deserializes from JSON `null` as well as `{}` (both -> unconfirmed) —
/// same shape and same reason as [`FileEditArgs`]: the shipped
/// `Shift+Delete` keymap chord carries no fixed args, so it dispatches
/// `null`, and this type has to accept that or the binding breaks at
/// keypress (and `Registry::validate_args` would refuse to let it be
/// rebound at all — see that method's doc comment). Confirmation is not a
/// keymap concept — no chord ever carries `{"confirmed": true}` — so
/// `null`/`{}` always means unconfirmed; only an explicit wire-level
/// re-dispatch can confirm.
///
/// The hand-written `Raw` shape denies unknown fields (unlike
/// `FileEditArgs`'s): `file.delete_permanent` is probed by
/// `quickthorn-core/tests/file_commands.rs`'s generic bad-arguments check, which
/// expects `{"name": 42}` refused as `InvalidArguments` for every probed
/// `file.*` command, and an unknown field silently ignored would accept it
/// instead.
///
/// A supplied `capture` pins the chosen scope through confirmation. Its
/// absence retains current-selection behavior; a null or malformed capture
/// is refused. The bounded envelope never exports selected paths or IDs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct DeletePermanentArgs {
    /// Explicit confirmation. Omitted / `false` -> unconfirmed.
    #[serde(default)]
    pub confirmed: bool,
    /// Optional pinned scope. Omission preserves legacy current-selection semantics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "quickthorn_api::ChosenScope")]
    pub capture: Option<quickthorn_api::ChosenScope>,
}

/// Confirmation flag for `file.trash` (F8/Delete).
///
/// Mirrors [`DeletePermanentArgs`] exactly — same defaulting, same
/// null/`{}` tolerance, same `deny_unknown_fields` — for the same reasons:
/// os-trash spec's "`file.trash` SHALL accept a confirmation argument
/// defaulting to unconfirmed", and the shipped F8/Delete keymap chords
/// dispatch with no fixed args, so this type has to accept `null`/`{}` as
/// unconfirmed or those bindings break at keypress. Confirmation is not a
/// keymap concept — no chord ever carries `{"confirmed": true}` — so
/// `null`/`{}` always means unconfirmed; only an explicit wire-level
/// re-dispatch can confirm.
///
/// `deny_unknown_fields` for the same reason as `DeletePermanentArgs`'s own:
/// `quickthorn-core/tests/file_commands.rs`'s generic bad-arguments probe
/// dispatches every probeable `file.*` command with `{"name": 42}` and
/// requires a typed `InvalidArguments` refusal.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct TrashArgs {
    /// Explicit confirmation. Omitted / `false` -> unconfirmed.
    #[serde(default)]
    pub confirmed: bool,
    /// Optional pinned scope; malformed supplied scopes are never legacy calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "quickthorn_api::ChosenScope")]
    pub capture: Option<quickthorn_api::ChosenScope>,
}

impl<'de> Deserialize<'de> for TrashArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            confirmed: bool,
            #[serde(default, deserialize_with = "deserialize_chosen_capture")]
            capture: Option<quickthorn_api::ChosenScope>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                confirmed: r.confirmed,
                capture: r.capture,
            },
        })
    }
}

impl<'de> Deserialize<'de> for DeletePermanentArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            confirmed: bool,
            #[serde(default, deserialize_with = "deserialize_chosen_capture")]
            capture: Option<quickthorn_api::ChosenScope>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                confirmed: r.confirmed,
                capture: r.capture,
            },
        })
    }
}

/// A supplied capture must be an actual scope; only omission means legacy.
fn deserialize_chosen_capture<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<quickthorn_api::ChosenScope>, D::Error> {
    quickthorn_api::ChosenScope::deserialize(deserializer).map(Some)
}

/// Optional row address for the four clipboard capture commands
/// (`file.clipboard_copy`, `file.clipboard_cut`, `file.copy_path`,
/// `file.copy_names`).
///
/// The same address [`quickthorn_api::Query::ExportFiles`] already carries, under
/// the same name, and resolved by the same code
/// (`Workspace::export_files`): a frontend that opened a context menu over a
/// row that is **not** the cursor's names that row here, and the capture —
/// and the Cut offer it stages — is about that row. Deliberately an index
/// into the pane's rendered view rather than a set of paths: `AGENTS.md` P1
/// keeps the chosen set in core, and a frontend that could post its own
/// source list would be the one deciding what a Cut is about.
///
/// Additive and optional. Omitted, `null` or `{}` all mean "no address",
/// which is exactly what these commands did before it existed: the pane's
/// chosen set, or the cursor's row when nothing is marked. A chosen set
/// still wins — the address is the *fallback*, as its name says.
///
/// `null` matters as much as it does for [`TrashArgs`]: the shipped
/// `Ctrl+C`/`Ctrl+X` chords carry no args, so a bare chord dispatches
/// `null`, and a type that refused it would break those bindings at
/// keypress (and `Registry::validate_args` would refuse to let them be
/// rebound). `deny_unknown_fields` for the same reason as
/// [`DeletePermanentArgs`]'s: `quickthorn-core/tests/file_commands.rs`'s generic
/// bad-arguments probe requires `{"name": 42}` refused as
/// `InvalidArguments` for every probed `file.*` command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct ClipboardCaptureArgs {
    /// Rendered view index of the row to capture when nothing is marked.
    /// Omitted -> the cursor's row, as before.
    #[serde(default)]
    pub fallback_index: Option<u64>,
}

/// `file.copy` / `file.move`: an optional captured drop destination.
///
/// Omitted (or JSON `null` args, which the F5/F6 chords send) keeps the
/// historical meaning: the other pane's folder. Present, it is resolved by the
/// same rule `Command::ImportFiles` uses (see [`quickthorn_api::FileDestination`]),
/// and it must name the other pane — an internal drop onto its own source
/// pane does no work.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransferArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<quickthorn_api::FileDestination>,
}

/// Native asynchronous callbacks name the exact offer they observed. The
/// command accepts `None` (JSON null) only for explicit current-offer loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipboardOfferLostArgs {
    pub offer: u64,
}

impl<'de> Deserialize<'de> for ClipboardCaptureArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            fallback_index: Option<u64>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                fallback_index: r.fallback_index,
            },
        })
    }
}

/// Switch viewer mode on an open session (`view.set_mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewSetModeArgs {
    /// Target mode (`text` / `hex` / `image` / `auto`).
    pub mode: ViewModeArg,
    #[serde(default)]
    pub target: ViewTarget,
}

/// Set the scripting window offset (`view.goto`).
///
/// Offset is a text line index or hex row index, depending on mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ViewGotoArgs {
    /// Window start offset (0-based).
    pub offset: u64,
}

/// Case transform for multi-rename rules (`none` / `upper` / `lower` / `title`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CaseArg {
    #[default]
    None,
    Upper,
    Lower,
    Title,
}

/// Rules for `file.multi_rename.preview` / `file.multi_rename.apply`.
///
/// Deserializes from JSON `null` as well as `{}` so the Ctrl+M keymap chord
/// (no fixed args) can dispatch preview without a dialog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
pub struct MultiRenameArgs {
    /// Rename mask, for example `[YMD]_[N]_[C].[E]`. Empty keeps the old name.
    #[serde(default)]
    pub mask: String,
    /// Substring (or, with `regex`, regular expression) to find in each
    /// masked name.
    #[serde(default)]
    pub search: String,
    /// Replacement template; may contain `[C]` for the counter, and `$1` /
    /// `${name}` capture references when `regex` is set.
    #[serde(default)]
    pub replace: String,
    /// Treat `search` as a regular expression (default false: literal).
    #[serde(default)]
    pub regex: bool,
    /// Counter start value (default 1).
    #[serde(default = "default_counter_start")]
    pub counter_start: u64,
    /// Counter step per row (default 1).
    #[serde(default = "default_counter_step")]
    pub counter_step: u64,
    /// Zero-pad width for `[C]` (default 1).
    #[serde(default = "default_counter_width")]
    pub counter_width: usize,
    /// Case transform applied after search/replace + counter.
    #[serde(default)]
    pub case: CaseArg,
    /// Optional per-row basenames in preview source order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_names: Option<Vec<String>>,
}

impl Default for MultiRenameArgs {
    fn default() -> Self {
        Self {
            mask: String::new(),
            search: String::new(),
            replace: String::new(),
            regex: false,
            counter_start: default_counter_start(),
            counter_step: default_counter_step(),
            counter_width: default_counter_width(),
            case: CaseArg::None,
            explicit_names: None,
        }
    }
}

impl MultiRenameArgs {
    pub(crate) fn rules(&self) -> crate::MultiRenameRules {
        crate::MultiRenameRules {
            mask: self.mask.clone(),
            search: self.search.clone(),
            replace: self.replace.clone(),
            regex: self.regex,
            counter_start: self.counter_start,
            counter_step: self.counter_step,
            counter_width: self.counter_width,
            case: match self.case {
                CaseArg::None => quickthorn_api::MultiRenameCase::None,
                CaseArg::Upper => quickthorn_api::MultiRenameCase::Upper,
                CaseArg::Lower => quickthorn_api::MultiRenameCase::Lower,
                CaseArg::Title => quickthorn_api::MultiRenameCase::Title,
            },
        }
    }
}

impl From<quickthorn_api::MultiRenameRulesSnapshot> for MultiRenameArgs {
    fn from(rules: quickthorn_api::MultiRenameRulesSnapshot) -> Self {
        Self {
            mask: rules.mask,
            search: rules.search,
            replace: rules.replace,
            regex: rules.regex,
            counter_start: rules.counter_start,
            counter_step: rules.counter_step,
            counter_width: rules.counter_width,
            case: match rules.case {
                quickthorn_api::MultiRenameCase::None => CaseArg::None,
                quickthorn_api::MultiRenameCase::Upper => CaseArg::Upper,
                quickthorn_api::MultiRenameCase::Lower => CaseArg::Lower,
                quickthorn_api::MultiRenameCase::Title => CaseArg::Title,
            },
            explicit_names: None,
        }
    }
}

fn default_counter_start() -> u64 {
    1
}

fn default_counter_step() -> u64 {
    1
}

fn default_counter_width() -> usize {
    1
}

impl<'de> Deserialize<'de> for MultiRenameArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(default)]
            mask: String,
            #[serde(default)]
            search: String,
            #[serde(default)]
            replace: String,
            #[serde(default)]
            regex: bool,
            #[serde(default = "default_counter_start")]
            counter_start: u64,
            #[serde(default = "default_counter_step")]
            counter_step: u64,
            #[serde(default = "default_counter_width")]
            counter_width: usize,
            #[serde(default)]
            case: CaseArg,
            #[serde(default)]
            explicit_names: Option<Vec<String>>,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        // Refuse an uncompilable pattern at the argument check, so the
        // caller learns why instead of seeing every row marked invalid.
        if let Some(r) = raw
            .as_ref()
            .filter(|r| r.explicit_names.is_none() && r.regex && !r.search.is_empty())
        {
            regex::Regex::new(&r.search).map_err(|err| {
                serde::de::Error::custom(format!("search is not a valid regular expression: {err}"))
            })?;
        }
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                mask: r.mask,
                search: r.search,
                replace: r.replace,
                regex: r.regex,
                counter_start: r.counter_start,
                counter_step: r.counter_step,
                counter_width: r.counter_width,
                case: r.case,
                explicit_names: r.explicit_names,
            },
        })
    }
}

#[cfg(test)]
mod multi_rename_args_tests {
    use super::*;

    /// UX-11: mask and regex are additive; old callers keep literal search.
    #[test]
    fn mask_and_regex_default_off_and_round_trip() {
        let old: MultiRenameArgs =
            serde_json::from_value(serde_json::json!({ "search": "a", "replace": "b" }))
                .expect("pre-mask args still decode");
        assert_eq!(old.mask, "");
        assert!(!old.regex);
        let null: MultiRenameArgs =
            serde_json::from_value(serde_json::Value::Null).expect("null decodes");
        assert_eq!(null, MultiRenameArgs::default());
        let args: MultiRenameArgs = serde_json::from_value(serde_json::json!({
            "mask": "[N]_[C].[E]", "search": "^(a)", "replace": "$1", "regex": true
        }))
        .expect("mask + regex decode");
        assert_eq!(args.mask, "[N]_[C].[E]");
        assert!(args.regex);
    }

    #[test]
    fn an_uncompilable_regex_is_refused_with_its_reason() {
        let err = serde_json::from_value::<MultiRenameArgs>(
            serde_json::json!({ "search": "(", "regex": true }),
        )
        .expect_err("an unclosed group is not a valid pattern");
        assert!(
            err.to_string().contains("not a valid regular expression"),
            "{err}"
        );
        // The same text is a fine literal search.
        assert!(
            serde_json::from_value::<MultiRenameArgs>(serde_json::json!({ "search": "(" })).is_ok()
        );
    }
}

#[cfg(test)]
mod tab_activate_tests {
    use super::*;

    #[test]
    fn tab_activate_args_requires_and_round_trips_the_opaque_tab_id() {
        let args = TabActivateArgs { tab: 41 };
        let value = serde_json::to_value(args).expect("TabActivateArgs should serialize");
        assert_eq!(value, serde_json::json!({ "tab": 41 }));
        let round_tripped: TabActivateArgs =
            serde_json::from_value(value).expect("TabActivateArgs should deserialize");
        assert_eq!(round_tripped, args);
        assert!(
            serde_json::from_value::<TabActivateArgs>(serde_json::json!({})).is_err(),
            "tab.activate must require an opaque tab id"
        );
    }
}

/// Explicit bounded SMB enumeration, independent from background discovery.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LocationsBrowseSharesArgs {
    pub host: String,
    pub request_id: u64,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub max_results: Option<usize>,
}

/// Optional target override and dry-run flag for `vcs.git.*` and `vcs.svn.*` commands.
///
/// Deserializes from `null` or `{}` so custom keymap bindings and command-palette
/// invocations require zero arguments while row/folder context menus can pass an
/// exact captured [`quickthorn_api::ContextScope`] and `quickthorn-cli` can pass `paths`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, JsonSchema)]
pub struct VcsQuickActionArgs {
    /// Captured desktop context scope (row selection/focus or folder background).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<quickthorn_api::ContextScope>,
    /// Explicit local paths (used by headless CLI or scripts).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// When `true`, resolve and validate without spawning any external client.
    #[serde(default)]
    pub dry_run: bool,
}

impl<'de> Deserialize<'de> for VcsQuickActionArgs {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            #[serde(default)]
            scope: Option<quickthorn_api::ContextScope>,
            #[serde(default)]
            paths: Vec<String>,
            #[serde(default)]
            dry_run: bool,
        }
        let raw = Option::<Raw>::deserialize(deserializer)?;
        Ok(match raw {
            None => Self::default(),
            Some(r) => Self {
                scope: r.scope,
                paths: r.paths,
                dry_run: r.dry_run,
            },
        })
    }
}

/// Validated keybinding argument for `user_command.run` in `keymap.toml` (ADR-0125).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UserCommandBindingArgs {
    /// Stable user command ID from `commands.toml`.
    pub id: String,
}

/// Dispatch arguments for `user_command.run`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UserCommandRunArgs {
    /// Stable user command ID from `commands.toml`.
    pub id: String,
    /// Optional captured context scope (row/selection or folder background).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<quickthorn_api::ContextScope>,
    /// When `true`, resolve and validate without spawning any process.
    #[serde(default)]
    pub dry_run: bool,
    /// Must be `true` to spawn a command configured with `confirm = true`.
    #[serde(default)]
    pub confirmed: bool,
}
