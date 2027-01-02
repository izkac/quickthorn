//! Wires this group's `Workspace` methods onto [`crate::phase2a_commands`]'s
//! ids (Task 5.4's registry half; also 5.6, 5.9, 5.10).
//!
//! [`build_registry`] is the pattern `command::registry`'s module docs
//! describe: register every catalog id's metadata first, then attach a
//! handler only for the ids this group implements. Every id NOT attached
//! here keeps failing closed with [`crate::CoreError::CommandNotWired`] —
//! see the list below.
//!
//! # Wired here
//! `panel.switch`, `panel.swap`, `nav.enter`, `nav.parent`, `nav.root`,
//! `nav.refresh`, `nav.open_in_other_pane`, `nav.quick_filter`, `view.sort`,
//! `cursor.up`, `cursor.down`, `cursor.first`, `cursor.last`,
//! `cursor.page_up`, `cursor.page_down`, `cursor.to`, `tab.new`,
//! `tab.activate`, `tab.close`, `tab.close_others`, `tab.next`, `tab.prev`,
//! `nav.history_back`,
//! `nav.history_forward`, `nav.history_list`, `hotlist.add`, `hotlist.go`,
//! `select.toggle`, `select.toggle_size`, `select.pattern`,
//! `select.pattern_deselect`, `select.invert`, `select.all`,
//! `palette.open`, `panel.drive_menu`, `queue.panel_open` — 35 ids (including UI entry-point
//! no-ops). `panel.toggle_hidden` is a 36th, added below alongside the
//! others.
//!
//! Phase 3A-ii added the file operations, wired by [`attach_file_handlers`]
//! rather than in the block below because each one turns pane state into a
//! list of paths before it submits: `file.copy`, `file.move`,
//! `file.rename`, `file.mkdir`, `file.create`, `file.trash`,
//! `file.delete_permanent` — 7 ids. Phase 4 adds `file.pack` (NameArgs;
//! selection-or-cursor → other-pane archive path).
//! Phase 3B adds `queue.resume_recovered` beside them (job-id arg, unbound).
//! Phase 5 adds `locations.list` / `locations.open` /
//! `locations.connect` / `locations.disconnect` / `locations.discover`
//! (drive-menu + remote connect + LAN discovery product path) and
//! `connections.list` / `connections.save` / `connections.delete` /
//! `connections.connect` (saved-connection manager).
//! `workspace-network-connections` task 2.2 adds the stable-ID mutations
//! `connections.create` / `connections.update` / `connections.rename` /
//! `connections.forget`, which address a record by its opaque id while the
//! legacy nickname commands above keep their upsert/lookup behaviour.
//! Phase 6 adds `find.start` / `find.cancel` / `find.jump` /
//! `find.feed_to_listbox` (recursive find session on the workspace;
//! `workspace-find-redesign` adds `find.close_results`, the fed tab's
//! non-navigating exit) and
//! `view.open` / `view.close` / `view.set_mode` / `view.goto` (internal
//! viewer session) and `view.quick_toggle` (quick-view overlay) and
//! `file.edit` (external editor via platform launcher) and
//! `shell.open_terminal` (external terminal via platform launcher).
//! Phase 7 adds `ui.theme_cycle` (persisted-theme cycling through
//! [`Workspace::update_settings`], the same path `Command::UpdateSettings`
//! dispatches to), `file.copy_path` (task 4.1), and `panel.toggle_hidden`
//! (task 5.3 — flips the active pane's hidden-entry visibility predicate,
//! `Workspace::toggle_hidden` in `navigation.rs`).
//! Phase 7-ii (`phase-7-ii-config-ui`) task 3.3 adds `ui.settings_open` —
//! the Config UI overlay's entry point, same UI entry-point no-op shape as
//! `palette.open` / `nav.history_list` / `panel.drive_menu` below.
//! `ui.help_open` follows the same contract for Keyboard Help.
//! `pane-operation-reconciliation` task 1.4 adds `select.restore_previous`
//! (`Workspace::restore_previous_selection` in `reconcile.rs`).
//! `pane-mouse-actions` task 1.2 adds `select.clear`
//! (`Workspace::clear_selection` in `selection.rs`), the pane background click.
//!
//! # UI entry-point no-ops (wired, no workspace mutation)
//! - `nav.history_list` — surfaces a history menu; core returns `Ok(())`
//!   so frontends can open the overlay after a successful execute.
//! - `palette.open` — opens the command palette; same successful no-op
//!   contract.
//! - `panel.drive_menu` — Alt+F1/F2 chord; accepts [`PaneArgs`] and
//!   ignores the pane for mutation. Frontends open the locations overlay
//!   after `Ok`; drive selection's product path remains
//!   `locations.list` / `locations.open` (or later `Query::Locations`).
//! - `ui.settings_open` — opens the Config UI overlay; same successful
//!   no-op contract. No default binding (task 3.3 of
//!   `phase-7-ii-config-ui`): reachable from the palette only, per that
//!   change's design decision — see `command::catalog`'s doc comment on
//!   this id for the reasoning.
//! - `ui.help_open` — opens Keyboard Help after successful execution; F1
//!   resolves through the live keymap rather than frontend policy.
//! - `queue.panel_open` — confirms the frontend-owned job panel entry point;
//!   queue submission and control remain separate commands.
//!
//! # Clipboard command captures
//! Copy/Cut and Copy Path/Names resolve the coherent chosen set. The shared
//! command API returns that bounded export; desktop writes the native offer.
//! Paste requires the desktop adapter or explicit `ImportFiles` sources.
//! `file.properties` / `file.open_with` resolve the same chosen set and
//! discard it: they open no dialog and return no value, but a pane with
//! nothing chosen is refused rather than handed off (command-registry spec,
//! "UI entry commands SHALL validate applicable core context").
//! None of these reconcile the tab first — see
//! [`Workspace::capture_clipboard_files`](super::Workspace::capture_clipboard_files).
//!
//! # `view.sort`'s direction (Task 5.10 follow-up)
//! [`crate::SortArgs::direction`] is `Option`-al: an explicit direction is
//! absolute, and an omitted one toggles the active tab's direction if
//! `key` repeats the tab's current sort key (Total Commander's "click the
//! same column header again to reverse"), else defaults ascending — see
//! [`Workspace::apply_sort`](crate::workspace::Workspace::apply_sort)'s doc
//! comment for the exact rule. This is what lets a chord binding as small
//! as `Ctrl+F3 -> {key: name}` (no `direction` field at all) work.
//!
//! # Cursor movement (workspace-session follow-up)
//! `cursor.page_up`/`cursor.page_down` take [`crate::PageArgs`], whose
//! `rows` defaults to `1` when the frontend omits it (core has no notion of
//! viewport height — see that type's doc comment). Every other movement
//! rule (view order, stop-at-ends, absent-cursor handling, empty-view
//! no-ops, `cursor.to`'s reject-not-clamp) is pinned in
//! [`super::cursor`]'s module docs, not repeated here.

use quickthorn_vfs::{VPath, VfsError, VfsName};

use crate::command::{
    phase2a_catalog, ChangeAttributesArgs, ClipboardCaptureArgs, ClipboardOfferLostArgs,
    CombineFilesArgs, CommandId, ConnectionsConnectArgs, ConnectionsCreateArgs,
    ConnectionsDeleteArgs, ConnectionsForgetArgs, ConnectionsRenameArgs, ConnectionsSaveArgs,
    ConnectionsUpdateArgs, CursorToArgs, DeletePermanentArgs, EditSessionCloseArgs,
    EditSessionDiscardArgs, EditSessionSyncArgs, FileActivateArgs, FileCreateArgs, FileEditArgs,
    FileOpenSystemArgs, FindCloseResultsArgs, FindJumpArgs, FindStartArgs, JobIdArgs,
    LocationsConnectArgs, LocationsDisconnectArgs, LocationsDiscoverArgs, LocationsListArgs,
    LocationsOpenArgs, LocationsOpenSmbAssistArgs, MultiRenameArgs, NameArgs, NoArgs, PageArgs,
    PaneArgs, PatternArgs, Registry, RenameArgs, RevealJobArgs, SelectContextPrepareArgs,
    SelectContextValidateArgs, SelectRangeMoveArgs, SelectRangePageArgs, SelectRangeToArgs,
    SelectToggleAtArgs, SortArgs, SplitFileArgs, SplitManifestKind, TabActivateArgs, TabCloseArgs,
    TabLockArgs, TransferArgs, TrashArgs, ViewGotoArgs, ViewGotoLineArgs, ViewModeArg,
    ViewOpenArgs, ViewSearchArgs, ViewSearchNavigateArgs, ViewSetModeArgs, ViewTarget,
    ViewTargetArgs,
};
use crate::connections::{ConnectionKind, SavedAuth, SavedConnection};
use crate::error::{ConfirmationSubject, CoreError, Result, LARGE_TRASH_TARGETS};
use crate::view_shape::ViewShape;
use crate::viewer::{ResolvedMode, SearchCriteria, ViewerMode};
use crate::workspace::AutoReconnectOptions;
use crate::workspace::{
    ConnectionAttemptBeginArgs, ConnectionAttemptCancelArgs, ConnectionAttemptKeychainArgs,
    ConnectionAttemptOpenArgs, ConnectionAttemptRetryArgs,
};

use super::Workspace;

/// Build a fresh [`Registry<Workspace>`] with every Phase-2A command's
/// metadata registered and this group's handlers attached — see the module
/// docs for exactly which ids.
pub fn build_registry() -> Result<Registry<Workspace>> {
    let mut registry = Registry::<Workspace>::new();
    for meta in phase2a_catalog().iter().cloned() {
        registry.register_meta(meta)?;
    }
    attach_handlers(&mut registry)?;
    attach_edit_session_handlers(&mut registry)?;
    super::managed::attach_handlers(&mut registry)?;
    Ok(registry)
}

fn attach_edit_session_handlers(registry: &mut Registry<Workspace>) -> Result<()> {
    registry.attach_handler::<EditSessionSyncArgs, _>(
        CommandId::new("edit_session.sync"),
        |ws, args| ws.sync_edit_session(&args.id, args.force).map(|_| ()),
    )?;
    registry.attach_handler::<EditSessionDiscardArgs, _>(
        CommandId::new("edit_session.discard"),
        |ws, args| ws.discard_edit_session(&args.id),
    )?;
    registry.attach_handler::<EditSessionCloseArgs, _>(
        CommandId::new("edit_session.close"),
        |ws, args| ws.close_edit_session(&args.id, args.force),
    )
}

/// Paths a confirmation prompt shows before it switches to a summary.
const CONFIRMATION_LISTED: usize = 5;

/// What a delete/trash confirmation names: every path up to
/// [`CONFIRMATION_LISTED`], past that a count and the shared folder.
///
/// A 20k-item selection used to ship every path (twice — `target` and the
/// error's own text) to the dialog, which stalled it for seconds.
pub(crate) enum ChosenTargets {
    Children {
        parent: VPath,
        names: std::sync::Arc<[VfsName]>,
    },
    Paths(Vec<VPath>),
}

impl ChosenTargets {
    fn len(&self) -> usize {
        match self {
            Self::Children { names, .. } => names.len(),
            Self::Paths(paths) => paths.len(),
        }
    }

    fn confirmation_target(&self) -> String {
        match self {
            Self::Children { parent, names } => confirmation_target_children(parent, names),
            Self::Paths(paths) => confirmation_target(paths),
        }
    }

    fn refuse_git_revision_writes(&self, ws: &Workspace, op: &str) -> Result<()> {
        match self {
            Self::Children { parent, names } => ws.refuse_git_revision_children(parent, names, op),
            Self::Paths(paths) => ws.refuse_git_revision_writes(paths, op),
        }
    }
}

fn confirmation_target_children(parent: &VPath, names: &[VfsName]) -> String {
    if names.len() <= CONFIRMATION_LISTED {
        let prefix = parent.display();
        let prefix = prefix.trim_end_matches('/');
        return names
            .iter()
            .map(|name| format!("{prefix}/{}", name.display()))
            .collect::<Vec<_>>()
            .join(", ");
    }
    format!("{} items in {}", names.len(), parent.display())
}

fn confirmation_target(paths: &[VPath]) -> String {
    if paths.len() <= CONFIRMATION_LISTED {
        return paths
            .iter()
            .map(VPath::display)
            .collect::<Vec<_>>()
            .join(", ");
    }
    fn parent(p: &VPath) -> &[VfsName] {
        let s = p.segments();
        &s[..s.len().saturating_sub(1)]
    }
    let first = parent(&paths[0]);
    let place = if paths.iter().all(|p| parent(p) == first) {
        VPath::from_segments(first.to_vec()).display()
    } else {
        "several folders".to_owned()
    };
    format!("{} items in {place}", paths.len())
}

/// Why an unconfirmed `file.trash` over `count` targets must ask first, or
/// `None` to proceed. In precedence order: targets that would be permanently
/// deleted (ADR-0029, always asks); a selection over
/// [`LARGE_TRASH_TARGETS`] (always asks — the prompt offers the much faster
/// permanent delete); then the `[safety] confirm_trash` setting.
fn trash_confirmation_with_target(
    count: usize,
    permanent_target: Option<String>,
    setting_on: bool,
) -> Option<ConfirmationSubject> {
    if let Some(target) = permanent_target {
        Some(ConfirmationSubject::TrashPermanentFallback(target))
    } else if count > LARGE_TRASH_TARGETS {
        Some(ConfirmationSubject::TrashLarge(count))
    } else if setting_on {
        Some(ConfirmationSubject::Trash)
    } else {
        None
    }
}

#[cfg(test)]
fn trash_confirmation(
    count: usize,
    permanent_subset: &[VPath],
    setting_on: bool,
) -> Option<ConfirmationSubject> {
    let permanent_target =
        (!permanent_subset.is_empty()).then(|| confirmation_target(permanent_subset));
    trash_confirmation_with_target(count, permanent_target, setting_on)
}

pub(super) fn parse_command_vpath(cmd_id: &str, raw: &quickthorn_api::VPathRepr) -> Result<VPath> {
    VPath::parse(raw.as_str()).map_err(|err| CoreError::InvalidArguments {
        id: cmd_id.into(),
        message: format!("invalid path `{}`: {err}", raw.as_str()),
    })
}

fn current_unix_epoch_secs() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX),
        Err(err) => {
            let before = i64::try_from(err.duration().as_secs()).unwrap_or(i64::MAX);
            before.saturating_neg()
        }
    }
}

/// Parse a canonical 1-based split-part filename (`<stem>.001`..`<stem>.999`,
/// `<stem>.1000`..) into `(stem, part_index)`.
fn parse_combine_part(path: &VPath) -> Option<(String, u64)> {
    let name = path.segments().last()?.display();
    let dot = name.rfind('.')?;
    if dot == 0 {
        return None;
    }
    let stem = &name[..dot];
    let ext = &name[dot + 1..];
    if ext.len() < 3 || !ext.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let index = ext.parse::<u64>().ok()?;
    if index == 0 || format!("{index:03}") != ext {
        return None;
    }
    Some((stem.to_owned(), index))
}

/// Strip a canonical 1-based split-part extension (`.001`..`.999`, `.1000`..)
/// to derive the recombined filename stem.
fn derive_combine_stem(path: &VPath) -> Option<String> {
    parse_combine_part(path).map(|(stem, _)| stem)
}

fn delete_permanent(
    ws: &mut Workspace,
    confirmed: bool,
    capture: Option<&quickthorn_api::ChosenScope>,
) -> Result<()> {
    let targets = ws.chosen_targets_captured(capture)?;
    targets.refuse_git_revision_writes(ws, "file.delete_permanent")?;
    if !confirmed && ws.confirm_permanent_delete_required() {
        return Err(CoreError::ConfirmationRequired {
            target: targets.confirmation_target(),
            subject: ConfirmationSubject::PermanentDelete,
        });
    }
    let request = match targets {
        ChosenTargets::Children { parent, names } => quickthorn_ops::JobRequest::DeleteChildren {
            parent,
            names,
            recursive: true,
        },
        ChosenTargets::Paths(targets) => quickthorn_ops::JobRequest::Delete {
            targets,
            recursive: true,
        },
    };
    ws.submit_delete_job(request)
}

/// [`quickthorn_platform::trash::Trash::has_no_trash`], asked once per folder:
/// search results can name thousands of files.
struct NoTrashFolders {
    trash: std::sync::Arc<dyn quickthorn_platform::trash::Trash>,
    seen: std::cell::RefCell<std::collections::HashMap<std::path::PathBuf, bool>>,
}

impl NoTrashFolders {
    fn new(trash: std::sync::Arc<dyn quickthorn_platform::trash::Trash>) -> Self {
        Self {
            trash,
            seen: Default::default(),
        }
    }

    fn is(&self, folder: &std::path::Path) -> bool {
        if let Some(known) = self.seen.borrow().get(folder) {
            return *known;
        }
        let answer = self.trash.has_no_trash(folder);
        self.seen.borrow_mut().insert(folder.to_owned(), answer);
        answer
    }

    fn holds(&self, item: &std::path::Path) -> bool {
        item.parent().is_some_and(|folder| self.is(folder))
    }
}

fn delete_to_trash(
    ws: &mut Workspace,
    confirmed: bool,
    capture: Option<&quickthorn_api::ChosenScope>,
) -> Result<()> {
    let targets = ws.chosen_targets_captured(capture)?;
    targets.refuse_git_revision_writes(ws, "file.trash")?;
    let provider = ws.vfs_provider();
    let no_trash = NoTrashFolders::new(ws.trash());
    if !confirmed {
        // Gone for good: no OS path (ADR-0029), or a place that has no trash.
        let permanent = |path: &VPath| match provider.to_os_path(path) {
            Ok(os_path) => no_trash.holds(&os_path),
            Err(err) => matches!(err, VfsError::Unsupported { .. }),
        };
        let mounts = ws.mounted_provider();
        let permanent_target: Option<String> = match &targets {
            ChosenTargets::Children { parent, names } => {
                if !mounts.has_nested_mounts(parent) {
                    match provider.to_os_path(parent) {
                        Ok(folder) if no_trash.is(&folder) => {
                            Some(confirmation_target_children(parent, names))
                        }
                        Ok(_) => None,
                        Err(VfsError::Unsupported { .. }) => {
                            Some(confirmation_target_children(parent, names))
                        }
                        Err(_) => {
                            let parent_segs = parent.segments();
                            let subset: Vec<VPath> = names
                                .iter()
                                .filter_map(|name| {
                                    let mut segs = Vec::with_capacity(parent_segs.len() + 1);
                                    segs.extend_from_slice(parent_segs);
                                    segs.push(name.clone());
                                    let path = VPath::from_segments(segs);
                                    permanent(&path).then_some(path)
                                })
                                .collect();
                            (!subset.is_empty()).then(|| confirmation_target(&subset))
                        }
                    }
                } else {
                    let parent_segs = parent.segments();
                    let subset: Vec<VPath> = names
                        .iter()
                        .filter_map(|name| {
                            let mut segs = Vec::with_capacity(parent_segs.len() + 1);
                            segs.extend_from_slice(parent_segs);
                            segs.push(name.clone());
                            let path = VPath::from_segments(segs);
                            permanent(&path).then_some(path)
                        })
                        .collect();
                    (!subset.is_empty()).then(|| confirmation_target(&subset))
                }
            }
            ChosenTargets::Paths(paths) => {
                let single_mount_parent = paths.first().and_then(|first| {
                    let (_, parent_segs) = first.segments().split_last()?;
                    paths[1..]
                        .iter()
                        .all(|p| {
                            p.segments()
                                .split_last()
                                .is_some_and(|(_, segs)| segs == parent_segs)
                        })
                        .then(|| VPath::from_segments(parent_segs.to_vec()))
                        .filter(|parent| !mounts.has_nested_mounts(parent))
                });
                if let Some(parent) = single_mount_parent {
                    match provider.to_os_path(&parent) {
                        Ok(folder) if no_trash.is(&folder) => Some(confirmation_target(paths)),
                        Ok(_) => None,
                        Err(VfsError::Unsupported { .. }) => Some(confirmation_target(paths)),
                        Err(_) => {
                            let subset: Vec<VPath> = paths
                                .iter()
                                .filter(|target| permanent(target))
                                .cloned()
                                .collect();
                            (!subset.is_empty()).then(|| confirmation_target(&subset))
                        }
                    }
                } else {
                    let subset: Vec<VPath> = paths
                        .iter()
                        .filter(|target| permanent(target))
                        .cloned()
                        .collect();
                    (!subset.is_empty()).then(|| confirmation_target(&subset))
                }
            }
        };
        let setting_on = ws.confirm_trash_required();
        if let Some(subject) =
            trash_confirmation_with_target(targets.len(), permanent_target, setting_on)
        {
            return Err(CoreError::ConfirmationRequired {
                target: targets.confirmation_target(),
                subject,
            });
        }
    }
    // The trash job never deletes for good (ADR-0025), so what has no trash needs
    // its own delete job.
    let (to_trash, to_delete) = match targets {
        ChosenTargets::Children { parent, names } => {
            if provider
                .to_os_path(&parent)
                .is_ok_and(|folder| no_trash.is(&folder))
            {
                return ws.submit_delete_job(quickthorn_ops::JobRequest::DeleteChildren {
                    parent,
                    names,
                    recursive: true,
                });
            }
            return ws.submit_job(quickthorn_ops::JobRequest::TrashChildren { parent, names });
        }
        ChosenTargets::Paths(paths) => paths.into_iter().partition::<Vec<_>, _>(|path| {
            !provider
                .to_os_path(path)
                .is_ok_and(|os_path| no_trash.holds(&os_path))
        }),
    };
    if !to_trash.is_empty() {
        ws.submit_job(quickthorn_ops::JobRequest::Trash { targets: to_trash })?;
    }
    if !to_delete.is_empty() {
        ws.submit_delete_job(quickthorn_ops::JobRequest::Delete {
            targets: to_delete,
            recursive: true,
        })?;
    }
    Ok(())
}

/// Reorder multi-selected combine parts by numeric part index when every
/// selected path is a canonical split part of the same stem in the same
/// directory, so `.999` always precedes `.1000` instead of inheriting
/// `chosen_paths`'s lexicographical name order.
fn order_chosen_combine_parts(chosen: &mut Vec<VPath>) {
    let mut parsed = Vec::with_capacity(chosen.len());
    let mut expected_stem: Option<String> = None;
    let expected_parent = chosen
        .first()
        .and_then(|path| path.segments().split_last().map(|(_, parent)| parent));
    for path in chosen.iter() {
        let Some((stem, index)) = parse_combine_part(path) else {
            return;
        };
        let parent = path.segments().split_last().map(|(_, parent)| parent);
        if parent != expected_parent {
            return;
        }
        match &expected_stem {
            Some(existing) if existing != &stem => return,
            None => expected_stem = Some(stem),
            Some(_) => {}
        }
        parsed.push((index, path.clone()));
    }
    parsed.sort_by_key(|(index, _)| *index);
    *chosen = parsed.into_iter().map(|(_, path)| path).collect();
}

/// Attach the file-operation handlers.
///
/// Every one of them reads workspace state — what is selected, where the
/// other pane is pointing — and hands the engine a list of paths. The engine
/// knows nothing about panes; this is the layer that turns "what the user was
/// looking at" into "these files".
///
/// Most submit with [`ConflictPolicy::Ask`]: a keystroke has no place to
/// carry a policy, and an interactive frontend is exactly the caller that can
/// answer a parked job. **Exception — `file.create`:** submits
/// [`ConflictPolicy::Fail`] so an existing name never opens the conflict
/// card (queue-ui / design exception). A non-interactive caller uses
/// `Command::SubmitJob`, which states its own policy.
fn attach_file_handlers(registry: &mut Registry<Workspace>) -> Result<()> {
    registry.attach_handler::<Option<TransferArgs>, _>(
        CommandId::new("file.copy"),
        |ws, args| {
            let destination = ws.transfer_destination("file.copy", args)?;
            let sources = ws.chosen_paths()?;
            if ws.active_tab_in_find_mode() {
                ws.ensure_archive_chains_mounted(&sources)?;
            }
            let request = quickthorn_ops::JobRequest::Copy {
                sources,
                destination,
            };
            ws.submit_job(request)
        },
    )?;
    registry.attach_handler::<Option<TransferArgs>, _>(
        CommandId::new("file.move"),
        |ws, args| {
            if let Some(capture) = ws.active_trash_capture() {
                let destination = match args.and_then(|a| a.destination) {
                    Some(dest) => {
                        let path = ws.transfer_destination(
                            "file.move",
                            Some(TransferArgs {
                                destination: Some(dest),
                            }),
                        )?;
                        Some(quickthorn_api::VPathRepr::from(path.display()))
                    }
                    None => None,
                };
                ws.trash_restore_to_job(quickthorn_api::TrashRestoreToArgs {
                    capture,
                    destination,
                    conflict_policy: None,
                })?;
                return Ok(());
            }
            let destination = ws.transfer_destination("file.move", args)?;
            let sources = ws.chosen_paths()?;
            if ws.active_tab_in_find_mode() {
                ws.ensure_archive_chains_mounted(&sources)?;
            }
            let request = quickthorn_ops::JobRequest::Move {
                sources,
                destination,
            };
            ws.submit_job(request)
        },
    )?;
    for id in [
        "file.clipboard_copy",
        "file.clipboard_cut",
        "file.copy_path",
        "file.copy_names",
    ] {
        registry.attach_handler::<ClipboardCaptureArgs, _>(
            CommandId::new(id),
            move |ws, args: ClipboardCaptureArgs| {
                ws.capture_clipboard_files(
                    matches!(id, "file.clipboard_copy" | "file.clipboard_cut"),
                    crate::workspace::clipboard_offer_for(id),
                    args.fallback_index,
                )?;
                Ok(())
            },
        )?;
    }
    registry.attach_handler::<Option<ClipboardOfferLostArgs>, _>(
        CommandId::new("file.clipboard_offer_lost"),
        |ws, args| {
            ws.forget_clipboard_offer_if(args.map(|args| args.offer));
            Ok(())
        },
    )?;
    // The frontend that owns the OS clipboard empties it first; core only holds
    // the Cut offer that was on it.
    registry.attach_handler::<NoArgs, _>(CommandId::new("clipboard.clear"), |ws, NoArgs| {
        ws.forget_clipboard_offer();
        Ok(())
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("file.clipboard_paste"), |_ws, NoArgs| {
        Err(CoreError::InvalidArguments {
            id: "file.clipboard_paste".into(),
            message: "Native file Paste requires the desktop clipboard adapter; headless clients can submit ImportFiles with explicit sources".into(),
        })
    })?;
    // Task 7.1/7.2 (phase-7-i-config-surface, os-trash spec "Permanent
    // delete requires explicit confirmation while configured"): resolve the
    // targets FIRST — same as every other file op, `NothingChosen` still
    // wins when nothing is chosen at all, confirmation or not — then, only
    // once there is a real target to name, check confirmation. An
    // unconfirmed call while the setting is on is refused with a typed
    // `ConfirmationRequired` naming every target, and nothing is submitted.
    // `args.confirmed` explicit, or the setting off, both fall through to
    // the SAME `submit_job` call every other file op uses — confirmation
    // gates whether the job is submitted, never how it runs.
    registry.attach_handler::<DeletePermanentArgs, _>(
        CommandId::new("file.delete_permanent"),
        |ws, args: DeletePermanentArgs| {
            if let Some(capture) = ws.active_trash_capture() {
                ws.trash_purge_job(quickthorn_api::TrashPurgeArgs {
                    capture,
                    confirmed: args.confirmed,
                })?;
                return Ok(());
            }
            ws.confirmable_delete(args.confirmed, args.capture, delete_permanent)
        },
    )?;
    // confirm-trash-delete task 1.4 (os-trash spec, "Independently of the
    // setting..."): resolve targets FIRST — `NothingChosen` still wins, same
    // as `file.delete_permanent` above — THEN classify which targets cannot
    // reach the OS trash at all (`to_os_path` answering `Unsupported`, the
    // same provider probe `file.open_system` uses, `workspace/open_system.rs`)
    // — the "permanent subset" ADR-0029 sends through permanent
    // `VfsProvider::delete` instead of the OS trash. That subset is refused
    // unconfirmed REGARDLESS of `[safety] confirm_trash`: turning the
    // setting off only restores unprompted trash for targets that can
    // actually reach the OS trash. Only once the permanent-subset refusal
    // does not fire does the ordinary setting-gated refusal
    // (`confirm_trash_required`) get a say — mirroring
    // `confirm_permanent_delete_required` above, and answering to its OWN
    // setting only ("Trash confirmation is governed separately" — a
    // `confirm_permanent_delete=on`/`confirm_trash=off` call over OS-path
    // targets proceeds unprompted).
    registry.attach_handler::<TrashArgs, _>(
        CommandId::new("file.trash"),
        |ws, args: TrashArgs| {
            if let Some(capture) = ws.active_trash_capture() {
                ws.trash_purge_job(quickthorn_api::TrashPurgeArgs {
                    capture,
                    confirmed: args.confirmed,
                })?;
                return Ok(());
            }
            ws.confirmable_delete(args.confirmed, args.capture, delete_to_trash)
        },
    )?;
    registry.attach_handler::<RenameArgs, _>(
        CommandId::new("file.rename"),
        |ws, args: RenameArgs| ws.rename_captured(&args),
    )?;
    registry.attach_handler::<NameArgs, _>(
        CommandId::new("file.mkdir"),
        |ws, args: NameArgs| {
            let segments = new_folder_segments(&args.name)?;
            let mut path = ws.active_tab_path()?;
            let levels = segments.len();
            for segment in segments {
                path.push(segment);
            }
            if levels == 1 {
                ws.submit_job(quickthorn_ops::JobRequest::Mkdir { path })
            } else {
                ws.submit_job(quickthorn_ops::JobRequest::MkdirAll {
                    path,
                    levels: u32::try_from(levels).unwrap_or(u32::MAX),
                })
            }
        },
    )?;
    super::archive_commands::attach_handlers(registry)?;
    registry.attach_handler::<ChangeAttributesArgs, _>(
        CommandId::new("file.change_attributes"),
        |ws, args: ChangeAttributesArgs| ws.change_attributes(&args),
    )?;
    registry.attach_handler::<SplitFileArgs, _>(
        CommandId::new("file.split"),
        |ws, args: SplitFileArgs| ws.split_file(&args),
    )?;
    registry.attach_handler::<CombineFilesArgs, _>(
        CommandId::new("file.combine"),
        |ws, args: CombineFilesArgs| ws.combine_files(&args),
    )?;
    registry.attach_handler::<quickthorn_api::CreateLinkArgs, _>(
        CommandId::new("file.create_link"),
        |ws, args: quickthorn_api::CreateLinkArgs| {
            let request = crate::links::request(ws.chosen_paths()?, ws.other_pane_path()?, &args)?;
            ws.submit_job_with_policy(
                request,
                args.on_conflict
                    .unwrap_or(quickthorn_ops::ConflictPolicy::Ask),
            )
        },
    )?;
    registry.attach_handler::<FileCreateArgs, _>(
        CommandId::new("file.create"),
        |ws, args: FileCreateArgs| ws.create_file(&args),
    )?;
    registry.attach_handler::<JobIdArgs, _>(
        CommandId::new("queue.resume_recovered"),
        |ws, args: JobIdArgs| ws.resume_recovered_job(args.job),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("queue.clear_history"), |ws, NoArgs| {
        ws.clear_history()
    })?;
    registry.attach_handler::<JobIdArgs, _>(
        CommandId::new("queue.retry_failed"),
        |ws, args: JobIdArgs| match ws.retry_failed(args.job, false)? {
            quickthorn_api::RetryOutcome::Refused(reason) => Err(CoreError::Ops(format!(
                "Cannot retry job {} ({reason:?})",
                args.job
            ))),
            _ => Ok(()),
        },
    )?;
    registry.attach_handler::<RevealJobArgs, _>(
        CommandId::new("queue.reveal"),
        |ws, args: RevealJobArgs| {
            ws.reveal_job_path(args.job, args.which, args.pane)
                .map(|_| ())
        },
    )?;
    registry.attach_handler::<MultiRenameArgs, _>(
        CommandId::new("file.multi_rename.preview"),
        |ws, args: MultiRenameArgs| {
            ws.run_multi_rename_preview(&args)?;
            Ok(())
        },
    )?;
    registry.attach_handler::<MultiRenameArgs, _>(
        CommandId::new("file.multi_rename.apply"),
        |ws, args: MultiRenameArgs| ws.apply_multi_rename(&args),
    )?;
    registry.attach_handler::<quickthorn_api::MultiRenamePreset, _>(
        CommandId::new("file.multi_rename.preset_save"),
        |ws, preset| ws.save_multi_rename_preset(preset),
    )?;
    registry.attach_handler::<NameArgs, _>(
        CommandId::new("file.multi_rename.preset_load"),
        |ws, args| ws.load_multi_rename_preset(&args.name),
    )?;
    registry.attach_handler::<NameArgs, _>(
        CommandId::new("file.multi_rename.preset_delete"),
        |ws, args| ws.delete_multi_rename_preset(&args.name),
    )?;
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("file.multi_rename.edit_names_begin"),
        |ws, NoArgs| ws.begin_edit_multi_rename_names(),
    )?;
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("file.multi_rename.edit_names_import"),
        |ws, NoArgs| ws.import_edited_multi_rename_names(),
    )?;
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("file.multi_rename.cancel"),
        |ws, NoArgs| {
            ws.cancel_multi_rename();
            Ok(())
        },
    )?;
    attach_global_undo_handlers(registry)?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("file.multi_rename.undo"), |ws, NoArgs| {
            ws.undo_multi_rename()
        })?;
    registry.attach_handler::<Option<quickthorn_api::TrashOpenArgs>, _>(
        CommandId::new("trash.open"),
        |ws, args| ws.open_trash(args.unwrap_or_default()),
    )?;
    registry.attach_handler::<quickthorn_api::TrashRestoreArgs, _>(
        CommandId::new("trash.restore"),
        |ws, args| ws.trash_restore_job(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::TrashRestoreToArgs, _>(
        CommandId::new("trash.restore_to"),
        |ws, args| ws.trash_restore_to_job(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::TrashPurgeArgs, _>(
        CommandId::new("trash.purge"),
        |ws, args| ws.trash_purge_job(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::TrashEmptyArgs, _>(
        CommandId::new("trash.empty"),
        |ws, args| ws.trash_empty_job(args).map(|_| ()),
    )?;
    Ok(())
}

/// `file.undo` and `file.redo`: one step of the engine-owned global stacks.
fn attach_global_undo_handlers(registry: &mut Registry<Workspace>) -> Result<()> {
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("file.undo"), |ws, NoArgs| ws.submit_undo())?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("file.redo"), |ws, NoArgs| ws.submit_redo())
}

fn attach_handlers(registry: &mut Registry<Workspace>) -> Result<()> {
    super::tree_commands::attach(registry)?;
    attach_file_handlers(registry)?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("panel.switch"), |ws, NoArgs| {
        ws.toggle_active_side();
        Ok(())
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("panel.swap"), |ws, NoArgs| ws.swap_panes())?;
    registry.attach_handler::<Option<crate::command::CompareDirsArgs>, _>(
        CommandId::new("panel.compare_dirs"),
        |ws, args| ws.compare_directories(args.unwrap_or_default().timestamp_tolerance_secs),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("panel.toggle_hidden"), |ws, NoArgs| {
        ws.toggle_hidden()
    })?;

    registry.attach_handler::<NoArgs, _>(CommandId::new("nav.enter"), |ws, NoArgs| ws.enter())?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("nav.parent"), |ws, NoArgs| ws.parent())?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("nav.root"), |ws, NoArgs| ws.root())?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("nav.refresh"), |ws, NoArgs| ws.refresh())?;
    registry.attach_handler::<PaneArgs, _>(
        CommandId::new("nav.open_in_other_pane"),
        |ws, args: PaneArgs| ws.open_in_other_pane(args.pane),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("nav.open_in_new_tab"), |ws, NoArgs| {
        ws.open_in_new_tab()
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("nav.match_other_pane"), |ws, NoArgs| {
            ws.match_other_pane()
        })?;
    registry.attach_handler::<PatternArgs, _>(
        CommandId::new("nav.quick_filter"),
        |ws, args: PatternArgs| ws.quick_filter(&args.pattern),
    )?;
    registry.attach_handler::<SortArgs, _>(CommandId::new("view.sort"), |ws, args: SortArgs| {
        ws.apply_sort(args.key, args.direction)
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("view.thumbnails_toggle"), |ws, NoArgs| {
            ws.toggle_thumbnails()
        })?;
    for (id, mode) in [
        ("view.details", quickthorn_api::PaneViewMode::Details),
        ("view.compact", quickthorn_api::PaneViewMode::Compact),
        ("view.tiles", quickthorn_api::PaneViewMode::Tiles),
        ("view.thumbnails", quickthorn_api::PaneViewMode::Thumbnails),
        ("view.timeline", quickthorn_api::PaneViewMode::Timeline),
        ("view.space_usage", quickthorn_api::PaneViewMode::SpaceUsage),
    ] {
        registry.attach_handler::<NoArgs, _>(CommandId::new(id), move |ws, NoArgs| {
            ws.set_pane_layout(mode)
        })?;
    }
    registry.attach_handler::<Option<crate::command::GroupedArgs>, _>(
        CommandId::new("view.grouped"),
        |ws, args| ws.group_by(args.map(|a| a.by)),
    )?;
    registry.attach_handler::<crate::command::FoldArgs, _>(
        CommandId::new("view.fold"),
        |ws, args| ws.fold_sections(args.group.as_deref(), args.collapsed),
    )?;
    // No argument (a palette or bare chord) steps to the next set.
    registry.attach_handler::<Option<crate::command::ColumnSetArgs>, _>(
        CommandId::new("view.column_set"),
        |ws, args: Option<crate::command::ColumnSetArgs>| match args {
            Some(args) => ws.set_column_set(args.set),
            None => ws.cycle_column_set(),
        },
    )?;
    registry.attach_handler::<crate::command::GridColumnsArgs, _>(
        CommandId::new("view.grid_columns"),
        |ws, args: crate::command::GridColumnsArgs| ws.set_grid_columns(args.columns, args.pane),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("cursor.left"), |ws, NoArgs| {
        ws.cursor_left()
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("cursor.right"), |ws, NoArgs| {
        ws.cursor_right()
    })?;

    for (id, direction) in [("cursor.up", -1), ("cursor.down", 1)] {
        registry.attach_handler::<Option<crate::command::CursorRowsArgs>, _>(
            CommandId::new(id),
            move |ws, args| {
                let rows = args.map_or(1, |args| i64::from(args.rows.get()));
                ws.move_vertical(direction * rows)
            },
        )?;
    }
    registry.attach_handler::<NoArgs, _>(CommandId::new("cursor.first"), |ws, NoArgs| {
        ws.cursor_first()
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("cursor.last"), |ws, NoArgs| {
        ws.cursor_last()
    })?;
    registry
        .attach_handler::<PageArgs, _>(CommandId::new("cursor.page_up"), |ws, args: PageArgs| {
            ws.cursor_page_up(args.rows)
        })?;
    registry.attach_handler::<PageArgs, _>(
        CommandId::new("cursor.page_down"),
        |ws, args: PageArgs| ws.cursor_page_down(args.rows),
    )?;
    registry.attach_handler::<CursorToArgs, _>(
        CommandId::new("cursor.to"),
        |ws, args: CursorToArgs| ws.cursor_to_with_generation(args.index, args.generation),
    )?;

    registry.attach_handler::<quickthorn_api::QuickSearchArgs, _>(
        CommandId::new("cursor.quick_search"),
        |ws, args| ws.quick_search(args),
    )?;

    registry.attach_handler::<NoArgs, _>(CommandId::new("tab.new"), |ws, NoArgs| {
        ws.new_tab(ws.active_side())
    })?;
    registry.attach_handler::<TabActivateArgs, _>(
        CommandId::new("tab.activate"),
        |ws, args: TabActivateArgs| ws.activate_tab_by_id(quickthorn_api::TabId::new(args.tab)),
    )?;
    registry.attach_handler::<TabCloseArgs, _>(
        CommandId::new("tab.close"),
        |ws, args: TabCloseArgs| match args.tab {
            // A chord (Ctrl+W) carries no target: the active pane's active tab.
            None => ws.close_active_tab(),
            // A tabstrip ✕ names its tab explicitly, active or not.
            Some(id) => ws.close_tab_by_id(quickthorn_api::TabId::new(id)),
        },
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("tab.close_others"), |ws, NoArgs| {
        ws.close_other_tabs()
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("tab.reopen_closed"), |ws, NoArgs| {
        ws.reopen_closed_tab()
    })?;
    registry.attach_handler::<TabLockArgs, _>(
        CommandId::new("tab.lock_toggle"),
        |ws, args: TabLockArgs| ws.toggle_tab_lock(args.tab.map(quickthorn_api::TabId::new)),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("tab.next"), |ws, NoArgs| {
        ws.next_tab(ws.active_side())
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("tab.prev"), |ws, NoArgs| {
        ws.prev_tab(ws.active_side())
    })?;

    registry.attach_handler::<NoArgs, _>(CommandId::new("nav.history_back"), |ws, NoArgs| {
        ws.history_back()
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("nav.history_forward"), |ws, NoArgs| {
        ws.history_forward()
    })?;
    // UI entry-point: frontend opens the history overlay after Ok.
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("nav.history_list"), |_ws, NoArgs| Ok(()))?;

    registry.attach_handler::<quickthorn_api::HotlistAddArgs, _>(
        CommandId::new("hotlist.add"),
        |ws, args| ws.hotlist_add_args(args),
    )?;
    registry.attach_handler::<quickthorn_api::HotlistGoCommandArgs, _>(
        CommandId::new("hotlist.go"),
        |ws, args| ws.hotlist_go_args(args.into_fields()),
    )?;
    registry.attach_handler::<quickthorn_api::FavoritesImportPreviewArgs, _>(
        CommandId::new("hotlist.import.preview"),
        |ws, args| {
            if let Some(error) =
                super::favorites_interchange_commands::source_unavailable(args.source)
            {
                return Err(error.into());
            }
            ws.begin_favorites_import_preview(args)
                .map(|_| ())
                .map_err(Into::into)
        },
    )?;
    registry.attach_handler::<quickthorn_api::FavoritesImportApplyArgs, _>(
        CommandId::new("hotlist.import.apply"),
        |ws, args| {
            let write = ws.prepare_favorites_import_apply(&args)?;
            ws.finish_favorites_import_apply(write.perform())
                .map(|_| ())
                .map_err(Into::into)
        },
    )?;
    registry.attach_handler::<quickthorn_api::FavoritesImportCancelArgs, _>(
        CommandId::new("hotlist.import.cancel"),
        |ws, args| {
            ws.cancel_favorites_import_preview(&args.preview)
                .map(|_| ())
                .map_err(Into::into)
        },
    )?;
    registry.attach_handler::<quickthorn_api::FavoritesExportArgs, _>(
        CommandId::new("hotlist.export"),
        |ws, args| {
            let write = ws.prepare_favorites_export(args)?;
            ws.finish_favorites_interchange_write(write.perform())
                .map(|_| ())
        },
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("hotlist.quick_menu"), |_ws, NoArgs| {
        Err(CoreError::CommandNotWired("hotlist.quick_menu".into()))
    })?;
    registry.attach_handler::<quickthorn_api::HotlistRelocateArgs, _>(
        CommandId::new("hotlist.relocate"),
        |ws, args| {
            let prepared = ws.prepare_favorite_relocation(args)?;
            ws.finish_favorite_relocation(prepared.perform())
                .map(|_| ())
        },
    )?;
    for id in [
        "hotlist.edit",
        "hotlist.remove",
        "hotlist.reorder",
        "hotlist.group_save",
        "hotlist.group_remove",
        "hotlist.group_reorder",
        "hotlist.undo",
    ] {
        registry.attach_handler::<quickthorn_api::FavoriteMutationArgs, _>(
            CommandId::new(id),
            move |ws, args| ws.hotlist_mutate_command(id, args),
        )?;
    }
    registry.attach_handler::<quickthorn_api::HotlistOpenGroupArgs, _>(
        CommandId::new("hotlist.open_group"),
        |ws, args| ws.open_group_tabs(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::HotlistFoldGroupsArgs, _>(
        CommandId::new("hotlist.fold_groups"),
        |ws, args| ws.fold_favorite_groups(args).map(|_| ()),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("hotlist.undo_open"), |ws, NoArgs| {
        ws.undo_place_open().map(|_| ())
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("hotlist.refresh"), |ws, NoArgs| {
        ws.hotlist_refresh()
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("hotlist.project_reload"), |ws, NoArgs| {
            ws.project_places_reload()
        })?;
    registry.attach_handler::<quickthorn_api::ProjectPlacesShowFileArgs, _>(
        CommandId::new("hotlist.project_show_file"),
        |ws, args| ws.project_places_show_file(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::ProjectPlaceAddFavoriteArgs, _>(
        CommandId::new("hotlist.project_add_favorite"),
        |ws, args| ws.project_places_add_favorite(args),
    )?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("hotlist.manage_open"), |_ws, NoArgs| Ok(()))?;
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("folders.recent_clear"),
        |ws, NoArgs| {
            let _ = ws.clear_recent_folders();
            Ok(())
        },
    )?;
    // Outcomes travel back from the dispatch arms. These handlers are the
    // registry path if a caller dispatches without that arm.
    registry.attach_handler::<quickthorn_api::ForgetSuggestionArgs, _>(
        CommandId::new("folders.forget_suggestion"),
        |ws, args| ws.execute_forget_suggestion(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::ClearSuggestionsArgs, _>(
        CommandId::new("folders.clear_suggestions"),
        |ws, _args| ws.execute_clear_suggestions().map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::FolderResolveArgs, _>(
        CommandId::new("folders.resolve"),
        |ws, args| ws.resolve_folder_destination(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::HotlistCreateMissingFolderArgs, _>(
        CommandId::new("hotlist.create_missing_folder"),
        |ws, args| ws.create_missing_folder(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::FolderOpenArgs, _>(
        CommandId::new("folders.open"),
        |ws, args| ws.begin_folder_open(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::FolderCompletionArgs, _>(
        CommandId::new("folders.complete"),
        |ws, args| ws.begin_folder_completion(args).map(|_| ()),
    )?;
    registry.attach_handler::<quickthorn_api::FolderCancelArgs, _>(
        CommandId::new("folders.cancel"),
        |ws, args| ws.cancel_folder_work(&args.intent),
    )?;

    registry.attach_handler::<NoArgs, _>(CommandId::new("select.toggle"), |ws, NoArgs| {
        ws.toggle_selection()
    })?;
    registry.attach_handler::<SelectToggleAtArgs, _>(
        CommandId::new("select.toggle_at"),
        |ws, args: SelectToggleAtArgs| ws.toggle_selection_at(args.index),
    )?;
    registry.attach_handler::<SelectRangeToArgs, _>(
        CommandId::new("select.range_to"),
        |ws, args: SelectRangeToArgs| {
            if args.deselect {
                ws.deselect_range_to(args.index)
            } else {
                ws.select_range_to(args.index, args.additive)
            }
        },
    )?;
    registry.attach_handler::<SelectRangeMoveArgs, _>(
        CommandId::new("select.range_left"),
        |ws, args: SelectRangeMoveArgs| ws.select_range_left(args.additive),
    )?;
    registry.attach_handler::<SelectRangeMoveArgs, _>(
        CommandId::new("select.range_right"),
        |ws, args: SelectRangeMoveArgs| ws.select_range_right(args.additive),
    )?;
    registry.attach_handler::<SelectRangeMoveArgs, _>(
        CommandId::new("select.range_up"),
        |ws, args: SelectRangeMoveArgs| ws.select_range_up(args.additive),
    )?;
    registry.attach_handler::<SelectRangeMoveArgs, _>(
        CommandId::new("select.range_down"),
        |ws, args: SelectRangeMoveArgs| ws.select_range_down(args.additive),
    )?;
    registry.attach_handler::<SelectRangeMoveArgs, _>(
        CommandId::new("select.range_first"),
        |ws, args: SelectRangeMoveArgs| ws.select_range_first(args.additive),
    )?;
    registry.attach_handler::<SelectRangeMoveArgs, _>(
        CommandId::new("select.range_last"),
        |ws, args: SelectRangeMoveArgs| ws.select_range_last(args.additive),
    )?;
    registry.attach_handler::<SelectRangePageArgs, _>(
        CommandId::new("select.range_page_up"),
        |ws, args: SelectRangePageArgs| ws.select_range_page_up(args.rows, args.additive),
    )?;
    registry.attach_handler::<SelectRangePageArgs, _>(
        CommandId::new("select.range_page_down"),
        |ws, args: SelectRangePageArgs| ws.select_range_page_down(args.rows, args.additive),
    )?;
    registry.attach_handler::<SelectContextPrepareArgs, _>(
        CommandId::new("select.context_prepare"),
        |ws, args: SelectContextPrepareArgs| ws.prepare_context_target(args).map(|_| ()),
    )?;
    registry.attach_handler::<SelectContextValidateArgs, _>(
        CommandId::new("select.context_validate"),
        |ws, args: SelectContextValidateArgs| ws.validate_context_scope(args.token),
    )?;
    registry.attach_handler::<SelectContextValidateArgs, _>(
        CommandId::new("select.context_release"),
        |ws, args: SelectContextValidateArgs| ws.release_context_scope(args.token),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("select.toggle_size"), |ws, NoArgs| {
        ws.toggle_selection_and_size()
    })?;
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("select.calculate_all_dir_sizes"),
        |ws, NoArgs| ws.calculate_all_dir_sizes(),
    )?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("select.clear_dir_sizes"), |ws, NoArgs| {
            ws.clear_dir_sizes()
        })?;
    registry.attach_handler::<PatternArgs, _>(
        CommandId::new("select.pattern"),
        |ws, args: PatternArgs| ws.select_by_pattern(&args.pattern),
    )?;
    registry.attach_handler::<PatternArgs, _>(
        CommandId::new("select.pattern_deselect"),
        |ws, args: PatternArgs| ws.deselect_by_pattern(&args.pattern),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("select.invert"), |ws, NoArgs| {
        ws.invert_selection()
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("select.all"), |ws, NoArgs| ws.select_all())?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("select.clear"), |ws, NoArgs| {
        ws.clear_selection()
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("select.same_extension"), |ws, NoArgs| {
            ws.select_same_extension()
        })?;
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("select.deselect_same_extension"),
        |ws, NoArgs| ws.deselect_same_extension(),
    )?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("select.restore_previous"), |ws, NoArgs| {
            ws.restore_previous_selection()
        })?;

    registry.attach_handler::<LocationsListArgs, _>(
        CommandId::new("locations.list"),
        |ws, args: LocationsListArgs| {
            let _ = ws.list_locations(args.refresh);
            Ok(())
        },
    )?;
    registry.attach_handler::<LocationsOpenArgs, _>(
        CommandId::new("locations.open"),
        |ws, args: LocationsOpenArgs| ws.open_location(&args.id, args.pane),
    )?;
    registry.attach_handler::<LocationsOpenSmbAssistArgs, _>(
        CommandId::new("locations.open_smb_assist"),
        |ws, args: LocationsOpenSmbAssistArgs| {
            ws.open_smb_assist(&args.host, &args.share, args.pane)
        },
    )?;
    registry.attach_handler::<LocationsConnectArgs, _>(
        CommandId::new("locations.connect"),
        |ws, args: LocationsConnectArgs| {
            // The parameterized legacy connect runs as a coordinator attempt:
            // the same registry `connections.attempt.*` addresses, the same
            // typed stages and the same terminal record — never a second
            // connect lifecycle. The captured pane opens with the attempt
            // result, and the attempt's `known_hosts_path` preserves the
            // provider's unknown-vs-changed host-key mapping.
            let attempt = ws.next_routed_attempt();
            ws.begin_routed_attempt(
                ConnectionAttemptBeginArgs {
                    transport: args.transport,
                    attempt,
                    action: None,
                    kind: args.kind,
                    host: args.host,
                    port: (args.port != 0).then_some(args.port),
                    username: Some(args.username),
                    password: Some(args.password),
                    auth: args.auth,
                    key_file: args.key_file,
                    remote_root: Some(args.remote_root),
                    share: None,
                    pane: args.pane,
                    store_secret: args.store_password,
                    accept_new_host_key: args.accept_new_host_key,
                    insecure_accept_any_host_key: args.insecure_accept_any_host_key,
                    save: None,
                    reuse_listed: false,
                    command_id: Some("locations.connect".to_owned()),
                    known_hosts_path: args.known_hosts_path.map(std::path::PathBuf::from),
                    report_open: false,
                    label: None,
                },
                false,
                true,
            )?;
            Ok(())
        },
    )?;
    registry
        .attach_handler::<PaneArgs, _>(CommandId::new("locations.browse_network"), |ws, args| {
            ws.browse_network(args.pane)
        })?;
    registry.attach_handler::<crate::command::LocationsBrowseSharesArgs, _>(
        CommandId::new("locations.browse_shares"),
        |ws, args| ws.browse_network_shares(args),
    )?;
    registry.attach_handler::<LocationsDisconnectArgs, _>(
        CommandId::new("locations.disconnect"),
        |ws, args: LocationsDisconnectArgs| ws.disconnect_location(&args.id),
    )?;
    registry.attach_handler::<LocationsDiscoverArgs, _>(
        CommandId::new("locations.discover"),
        |ws, args: LocationsDiscoverArgs| {
            ws.discover_services(args.timeout_ms);
            Ok(())
        },
    )?;
    // Explicit Refresh: one coalesced bounded round for this view. The
    // finished round is collected by `Query::DiscoveryStatus { subscriber }`
    // — the named host drain path, the same arrangement
    // `Query::NetworkShares` uses for finished share browses.
    registry.attach_handler::<crate::command::DiscoverySubscriberArgs, _>(
        CommandId::new("locations.refresh_discovery"),
        |ws, args: crate::command::DiscoverySubscriberArgs| {
            ws.request_discovery_refresh(crate::SubscriberId(args.subscriber))
        },
    )?;
    // Stop search: drops only this view's interest. Every other subscriber
    // still receives the round, and workspace discovery keeps running.
    registry.attach_handler::<crate::command::DiscoverySubscriberArgs, _>(
        CommandId::new("locations.stop_discovery"),
        |ws, args: crate::command::DiscoverySubscriberArgs| {
            ws.stop_discovery_interest(crate::SubscriberId(args.subscriber));
            Ok(())
        },
    )?;

    registry.attach_handler::<NoArgs, _>(CommandId::new("connections.list"), |ws, NoArgs| {
        let _ = ws.list_saved_connections()?;
        Ok(())
    })?;
    registry.attach_handler::<ConnectionsSaveArgs, _>(
        CommandId::new("connections.save"),
        |ws, args: ConnectionsSaveArgs| {
            let kind = ConnectionKind::with_fields(&args.kind, &args.transport)?;
            ws.save_connection(SavedConnection {
                id: String::new(),
                nickname: args.nickname,
                kind,
                host: args.host,
                port: if args.port == 0 && kind != ConnectionKind::Smb {
                    kind.default_port()
                } else {
                    args.port
                },
                username: args.username,
                remote_root: args.transport.base_path.or(args.remote_root),
                share: args.share,
                auto_reconnect: args.auto_reconnect,
                auth: SavedAuth::from_wire(args.auth, args.key_file)?,
            })
        },
    )?;
    registry.attach_handler::<ConnectionsDeleteArgs, _>(
        CommandId::new("connections.delete"),
        |ws, args: ConnectionsDeleteArgs| ws.delete_connection(&args.nickname),
    )?;
    registry.attach_handler::<ConnectionsConnectArgs, _>(
        CommandId::new("connections.connect"),
        |ws, args: ConnectionsConnectArgs| {
            let _id = ws.connect_saved_with_pane(
                &args.nickname,
                &AutoReconnectOptions {
                    insecure_accept_any_host_key: args.insecure_accept_any_host_key,
                    accept_new_host_key: args.accept_new_host_key,
                    known_hosts_path: args.known_hosts_path.map(std::path::PathBuf::from),
                },
                args.pane,
            )?;
            Ok(())
        },
    )?;
    registry.attach_handler::<ConnectionsCreateArgs, _>(
        CommandId::new("connections.create"),
        |ws, args: ConnectionsCreateArgs| {
            let kind = ConnectionKind::with_fields(&args.kind, &args.transport)?;
            let _created = ws.create_saved_connection(SavedConnection {
                id: String::new(),
                nickname: args.nickname,
                kind,
                host: args.host,
                port: if args.port == 0 && kind != ConnectionKind::Smb {
                    kind.default_port()
                } else {
                    args.port
                },
                username: args.username,
                remote_root: args.transport.base_path.or(args.remote_root),
                share: args.share,
                auto_reconnect: args.auto_reconnect,
                auth: SavedAuth::from_wire(args.auth, args.key_file)?,
            })?;
            Ok(())
        },
    )?;
    registry.attach_handler::<ConnectionsUpdateArgs, _>(
        CommandId::new("connections.update"),
        |ws, args: ConnectionsUpdateArgs| {
            // Read-modify-write against the stored record, so an omitted field
            // keeps its value instead of being reset to a default. The two
            // optional-on-record fields (`remote_root`, `share`) go through
            // `ConnectionFieldUpdate`, where an omitted field keeps, an
            // explicit `null` clears, and a value sets — otherwise "clear a
            // start folder" is not expressible at all (group-2 carry-over).
            let existing = ws
                .connection_store()
                .ok_or_else(|| CoreError::ConnectionsIo("no connection store configured".into()))?
                .get_by_id(&args.id)?;
            let raw = args
                .kind
                .as_deref()
                .unwrap_or_else(|| existing.kind.as_str());
            let mut fields = args.transport;
            if existing.kind.as_str() == raw {
                let old = existing.kind.fields(None);
                fields.tls_mode = fields.tls_mode.or(old.tls_mode);
                fields.unencrypted = fields.unencrypted.or(old.unencrypted);
                fields.bearer = fields.bearer.or(old.bearer);
            }
            let kind = ConnectionKind::with_fields(raw, &fields)?;
            let remote_root = fields
                .base_path
                .or_else(|| args.remote_root.apply(existing.remote_root));
            let share = args.share.apply(existing.share);
            let auth = SavedAuth::from_wire(
                args.auth.unwrap_or(existing.auth.method()),
                args.key_file
                    .or_else(|| existing.auth.key_file().map(str::to_owned)),
            )?;
            ws.update_saved_connection(
                &args.id,
                SavedConnection {
                    id: existing.id,
                    nickname: args.nickname.unwrap_or(existing.nickname),
                    kind,
                    host: args.host.unwrap_or(existing.host),
                    port: args.port.unwrap_or(existing.port),
                    username: args.username.unwrap_or(existing.username),
                    remote_root,
                    share,
                    auto_reconnect: args.auto_reconnect.unwrap_or(existing.auto_reconnect),
                    auth,
                },
            )
        },
    )?;
    registry.attach_handler::<ConnectionsRenameArgs, _>(
        CommandId::new("connections.rename"),
        |ws, args: ConnectionsRenameArgs| ws.rename_saved_connection(&args.id, &args.name),
    )?;
    registry.attach_handler::<ConnectionsForgetArgs, _>(
        CommandId::new("connections.forget"),
        |ws, args: ConnectionsForgetArgs| ws.forget_saved_connection(&args.id),
    )?;
    // Observable connection attempts (workspace-network-connections 3.1/3.2):
    // the caller names the attempt; core owns its typed stage, generation,
    // deadline and retained terminal outcome, and the provider/OS work runs
    // on a worker without this workspace (see `connection_attempts`).
    //
    // Every one of these publishes the attempt registry's invalidation after
    // it changes something, so a subscriber that is not also polling a query
    // still learns the attempt moved — the same arrangement
    // `locations.*` uses for the discovery snapshot. The event carries only a
    // generation; the query is authoritative.
    registry.attach_handler::<ConnectionAttemptBeginArgs, _>(
        CommandId::new("connections.attempt.begin"),
        |ws, args: ConnectionAttemptBeginArgs| {
            let generation = ws.begin_connection_attempt(args)?;
            ws.publish_attempts_changed();
            Ok(generation).map(|_generation| ())
        },
    )?;
    registry.attach_handler::<ConnectionAttemptCancelArgs, _>(
        CommandId::new("connections.attempt.cancel"),
        |ws, args: ConnectionAttemptCancelArgs| {
            ws.cancel_connection_attempt(args.attempt)?;
            ws.publish_attempts_changed();
            Ok(())
        },
    )?;
    registry.attach_handler::<ConnectionAttemptOpenArgs, _>(
        CommandId::new("connections.attempt.open"),
        |ws, args: ConnectionAttemptOpenArgs| {
            ws.open_connection_attempt(args.attempt)?;
            ws.publish_attempts_changed();
            Ok(())
        },
    )?;
    // Retry only the failed half (`connection-attempts` spec: "Retry
    // save/keychain/open SHALL retry only that failed operation"). Each id
    // performs its own step and nothing else: Retry save does no network
    // work, Retry keychain does not reconnect, Retry open does not remount.
    //
    // No production caller yet: neither the CLI automation surface nor any
    // frontend dispatches these. The desktop editor's "Connected but not
    // saved" / "Remember password" / "Open" actions (group 5) are the intended
    // callers; the task 3.5 deferral covering that stays open.
    registry.attach_handler::<ConnectionAttemptRetryArgs, _>(
        CommandId::new("connections.attempt.retry_save"),
        |ws, args: ConnectionAttemptRetryArgs| {
            ws.retry_connection_attempt_save(args.attempt)?;
            ws.publish_attempts_changed();
            Ok(())
        },
    )?;
    registry.attach_handler::<ConnectionAttemptKeychainArgs, _>(
        CommandId::new("connections.attempt.retry_keychain"),
        |ws, args: ConnectionAttemptKeychainArgs| {
            ws.retry_connection_attempt_keychain(args.attempt, args.store_secret)?;
            ws.publish_attempts_changed();
            Ok(())
        },
    )?;
    registry.attach_handler::<ConnectionAttemptRetryArgs, _>(
        CommandId::new("connections.attempt.retry_listing"),
        |ws, args: ConnectionAttemptRetryArgs| {
            ws.retry_connection_attempt_listing(args.attempt)?;
            ws.publish_attempts_changed();
            Ok(())
        },
    )?;
    registry.attach_handler::<ConnectionAttemptRetryArgs, _>(
        CommandId::new("connections.attempt.retry_open"),
        |ws, args: ConnectionAttemptRetryArgs| {
            ws.retry_connection_attempt_open(args.attempt)?;
            ws.publish_attempts_changed();
            Ok(())
        },
    )?;

    registry.attach_handler::<FindStartArgs, _>(
        CommandId::new("find.start"),
        |ws, args: FindStartArgs| ws.start_find(args),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("find.cancel"), |ws, NoArgs| {
        ws.cancel_find()
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("find.stop"), |ws, NoArgs| ws.stop_find())?;
    registry.attach_handler::<FindJumpArgs, _>(
        CommandId::new("find.jump"),
        |ws, args: FindJumpArgs| ws.jump_find(args),
    )?;
    // workspace-find-redesign 7.4: refined result view and result cursor by
    // hit id. Callers: `quickthorn-cli workspace exec find.refine` /
    // `exec find.set_cursor` (read back with `query find-results`), and
    // every frontend's `Command::Execute` gateway.
    registry.attach_handler::<crate::command::FindRefineArgs, _>(
        CommandId::new("find.refine"),
        |ws, args: crate::command::FindRefineArgs| ws.refine_find_results(args),
    )?;
    registry.attach_handler::<crate::command::FindSetCursorArgs, _>(
        CommandId::new("find.set_cursor"),
        |ws, args: crate::command::FindSetCursorArgs| {
            ws.set_find_result_cursor(args.session, args.hit)
        },
    )?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("find.feed_to_listbox"), |ws, NoArgs| {
            ws.feed_find_to_listbox()
        })?;
    // workspace-find-redesign 2.1: the fed pane's non-navigating exit.
    // Callers: the desktop pane's Close results control
    // (`paneChromeController.closeFindResults`), `quickthorn-cli exec`, and the
    // Commands palette in desktop and TUI (catalog enumeration).
    registry.attach_handler::<FindCloseResultsArgs, _>(
        CommandId::new("find.close_results"),
        |ws, args: FindCloseResultsArgs| {
            ws.close_find_results(args.tab.map(quickthorn_api::TabId::new))
        },
    )?;
    // workspace-find-redesign 7.1: the saved-search store. Callers:
    // `quickthorn-cli workspace exec find.saved.*`, and every frontend's
    // `Command::Execute` gateway. None of them touches the find session.
    registry.attach_handler::<crate::command::FindSavedSaveArgs, _>(
        CommandId::new("find.saved.save"),
        |ws, args: crate::command::FindSavedSaveArgs| {
            ws.save_search(&args.name, &args.criteria, args.overwrite)
        },
    )?;
    registry.attach_handler::<crate::command::FindSavedRenameArgs, _>(
        CommandId::new("find.saved.rename"),
        |ws, args: crate::command::FindSavedRenameArgs| {
            ws.rename_saved_search(&args.name, &args.new_name)
        },
    )?;
    registry.attach_handler::<crate::command::FindSavedDeleteArgs, _>(
        CommandId::new("find.saved.delete"),
        |ws, args: crate::command::FindSavedDeleteArgs| ws.delete_saved_search(&args.name),
    )?;
    // workspace-find-redesign 7.2: callers are `quickthorn-cli workspace exec
    // find.recent.clear` and every frontend's `Command::Execute` gateway.
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("find.recent.clear"), |ws, _: NoArgs| {
            ws.clear_recent_searches()
        })?;

    registry.attach_handler::<Option<quickthorn_api::CompareFilesArgs>, _>(
        CommandId::new("compare.files"),
        |ws, args: Option<quickthorn_api::CompareFilesArgs>| {
            ws.compare_files(args.unwrap_or_default())
        },
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("git.file_history"), |ws, _: NoArgs| {
        ws.open_git_file_history(None)
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("git.quick_view_diff"), |ws, _: NoArgs| {
            ws.cycle_quick_view_git_diff()
        })?;
    registry.attach_handler::<Option<quickthorn_api::OpenGitRevisionArgs>, _>(
        CommandId::new("git.open_revision"),
        |ws, args| match args {
            Some(args) => ws.open_git_revision(&args.rev, args.side),
            // No args: UI entry-point no-op (ADR-0051); shell opens the revision picker.
            None => Ok(()),
        },
    )?;
    registry.attach_handler::<Option<quickthorn_api::GitStageArgs>, _>(
        CommandId::new("git.stage"),
        |ws, args| {
            let args = args.unwrap_or_default();
            ws.stage_git_files(args.paths, args.confirmed).map(|_| ())
        },
    )?;
    registry.attach_handler::<Option<quickthorn_api::GitUnstageArgs>, _>(
        CommandId::new("git.unstage"),
        |ws, args| {
            let args = args.unwrap_or_default();
            ws.unstage_git_files(args.paths).map(|_| ())
        },
    )?;
    registry.attach_handler::<Option<quickthorn_api::OpenGitWorktreeArgs>, _>(
        CommandId::new("git.open_worktree"),
        |ws, args| match args {
            Some(args) => ws.open_git_worktree(&args.path, args.side).map(|_| ()),
            // No args: UI entry-point no-op (ADR-0051); shell opens the worktree picker.
            None => Ok(()),
        },
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("compare.cancel"), |ws, _: NoArgs| {
        ws.cancel_file_diff()
    })?;
    registry.attach_handler::<Option<quickthorn_api::SyncStartArgs>, _>(
        CommandId::new("sync.start"),
        |ws, args: Option<quickthorn_api::SyncStartArgs>| ws.start_sync(args.unwrap_or_default()),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("sync.cancel"), |ws, _: NoArgs| {
        ws.cancel_sync()
    })?;
    registry.attach_handler::<quickthorn_api::SyncSetActionArgs, _>(
        CommandId::new("sync.set_action"),
        |ws, args| ws.set_sync_action(args),
    )?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("sync.preview"), |ws, _: NoArgs| {
        ws.preview_sync()
    })?;
    registry.attach_handler::<quickthorn_api::SyncApplyArgs, _>(
        CommandId::new("sync.apply"),
        |ws, args| ws.apply_sync(args),
    )?;
    registry.attach_handler::<ViewOpenArgs, _>(
        CommandId::new("view.open"),
        |ws, args: ViewOpenArgs| {
            let hit = ws.find_hit_for_open(
                "view.open",
                args.path.is_some(),
                args.find_session,
                args.find_hit,
            )?;
            let path = match args.path {
                Some(raw) => Some(VPath::parse(&raw)?),
                None => None,
            };
            // `None` (no `mode` on the command) reaches `open_view` as
            // `None`, not a pre-collapsed `ViewerMode::Auto` — `open_view`
            // is what distinguishes "no mode supplied" (configured default
            // applies) from "explicit auto" (always wins), and collapsing
            // here would erase that distinction before it gets there.
            let mode = args.mode.map(view_mode_from_arg);
            ws.open_view_at(path, mode, args.line, hit)
        },
    )?;
    registry.attach_handler::<FileEditArgs, _>(
        CommandId::new("file.edit"),
        |ws, args: FileEditArgs| {
            let hit = ws.find_hit_for_open(
                "file.edit",
                args.path.is_some(),
                args.find_session,
                args.find_hit,
            )?;
            let path = match args.path {
                Some(raw) if !raw.is_empty() => Some(VPath::parse(&raw)?),
                _ => None,
            };
            ws.edit_file_at(path, args.editor.as_deref(), args.line, args.column, hit)
        },
    )?;
    registry.attach_handler::<FileOpenSystemArgs, _>(
        CommandId::new("file.open_system"),
        |ws, args: FileOpenSystemArgs| {
            let path = match args.path {
                Some(raw) if !raw.is_empty() => Some(VPath::parse(&raw)?),
                _ => None,
            };
            ws.open_system(path)
        },
    )?;
    registry.attach_handler::<FileActivateArgs, _>(
        CommandId::new("file.activate"),
        |ws, args: FileActivateArgs| ws.activate(args),
    )?;
    for id in crate::cmdline::UI_ENTRIES {
        registry.attach_handler::<NoArgs, _>(CommandId::new(id), |ws, NoArgs| {
            ws.column(ws.active_side()).active().file().map(|_| ())
        })?;
    }
    for (id, source) in crate::cmdline::INSERTS {
        registry.attach_handler::<NoArgs, _>(CommandId::new(id), move |ws, NoArgs| {
            ws.cmdline_insert_text(ws.active_side(), source).map(|_| ())
        })?;
    }
    registry.attach_handler::<crate::cmdline::SubmitArgs, _>(
        CommandId::new("cmdline.run"),
        |ws, args| {
            ws.submit_cmdline(args.pane, args.line, args.confirm)
                .map(|_| ())
        },
    )?;
    registry.attach_handler::<crate::cmdline::SubmitArgs, _>(
        CommandId::new("cmdline.run_in_terminal"),
        |ws, args| {
            ws.terminal_cmdline(args.pane, args.line, args.confirm)
                .map(|_| ())
        },
    )?;
    registry.attach_handler::<crate::cmdline::StopArgs, _>(
        CommandId::new("cmdline.stop"),
        |ws, args| ws.stop_cmdline(args.run),
    )?;
    registry.attach_handler::<crate::cmdline::ForgetArgs, _>(
        CommandId::new("cmdline.history_forget"),
        |ws, args| ws.forget_cmdline(&args.line),
    )?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("cmdline.history_clear"), |ws, NoArgs| {
            ws.clear_cmdline()
        })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("shell.open_terminal"), |ws, NoArgs| {
        ws.open_terminal()
    })?;
    for (id, provider, action) in [
        (
            "vcs.git.commit",
            quickthorn_api::VcsQuickActionProvider::Git,
            quickthorn_api::VcsQuickActionKind::Commit,
        ),
        (
            "vcs.git.pull",
            quickthorn_api::VcsQuickActionProvider::Git,
            quickthorn_api::VcsQuickActionKind::Pull,
        ),
        (
            "vcs.git.push",
            quickthorn_api::VcsQuickActionProvider::Git,
            quickthorn_api::VcsQuickActionKind::Push,
        ),
        (
            "vcs.git.log",
            quickthorn_api::VcsQuickActionProvider::Git,
            quickthorn_api::VcsQuickActionKind::Log,
        ),
        (
            "vcs.git.diff",
            quickthorn_api::VcsQuickActionProvider::Git,
            quickthorn_api::VcsQuickActionKind::Diff,
        ),
        (
            "vcs.git.revert",
            quickthorn_api::VcsQuickActionProvider::Git,
            quickthorn_api::VcsQuickActionKind::Revert,
        ),
        (
            "vcs.git.fetch",
            quickthorn_api::VcsQuickActionProvider::Git,
            quickthorn_api::VcsQuickActionKind::Fetch,
        ),
        (
            "vcs.git.add",
            quickthorn_api::VcsQuickActionProvider::Git,
            quickthorn_api::VcsQuickActionKind::Add,
        ),
        (
            "vcs.svn.commit",
            quickthorn_api::VcsQuickActionProvider::Svn,
            quickthorn_api::VcsQuickActionKind::Commit,
        ),
        (
            "vcs.svn.update",
            quickthorn_api::VcsQuickActionProvider::Svn,
            quickthorn_api::VcsQuickActionKind::Update,
        ),
        (
            "vcs.svn.log",
            quickthorn_api::VcsQuickActionProvider::Svn,
            quickthorn_api::VcsQuickActionKind::Log,
        ),
        (
            "vcs.svn.diff",
            quickthorn_api::VcsQuickActionProvider::Svn,
            quickthorn_api::VcsQuickActionKind::Diff,
        ),
        (
            "vcs.svn.revert",
            quickthorn_api::VcsQuickActionProvider::Svn,
            quickthorn_api::VcsQuickActionKind::Revert,
        ),
        (
            "vcs.svn.lock",
            quickthorn_api::VcsQuickActionProvider::Svn,
            quickthorn_api::VcsQuickActionKind::Lock,
        ),
        (
            "vcs.svn.unlock",
            quickthorn_api::VcsQuickActionProvider::Svn,
            quickthorn_api::VcsQuickActionKind::Unlock,
        ),
        (
            "vcs.svn.add",
            quickthorn_api::VcsQuickActionProvider::Svn,
            quickthorn_api::VcsQuickActionKind::Add,
        ),
    ] {
        registry.attach_handler::<crate::command::VcsQuickActionArgs, _>(
            CommandId::new(id),
            move |ws, args| {
                let _ = ws.run_vcs_quick_action(quickthorn_api::VcsQuickActionRequest {
                    provider,
                    action,
                    scope: args.scope,
                    paths: args.paths,
                    dry_run: args.dry_run,
                })?;
                Ok(())
            },
        )?;
    }
    registry.attach_handler::<crate::command::UserCommandRunArgs, _>(
        CommandId::new("user_command.run"),
        |ws, args| {
            let _ = ws.run_user_command(quickthorn_api::UserCommandRunRequest {
                id: args.id,
                scope: args.scope,
                dry_run: args.dry_run,
                confirmed: args.confirmed,
            })?;
            Ok(())
        },
    )?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("view.close"), |ws, NoArgs| ws.close_view())?;
    registry.attach_handler::<ViewSetModeArgs, _>(
        CommandId::new("view.set_mode"),
        |ws, args: ViewSetModeArgs| {
            let mode = view_mode_from_arg(args.mode);
            match args.target {
                ViewTarget::View => ws.set_view_mode(mode),
                ViewTarget::QuickView => ws.document_viewer_mut(args.target)?.set_mode(mode),
            }
        },
    )?;
    registry.attach_handler::<ViewGotoArgs, _>(
        CommandId::new("view.goto"),
        |ws, args: ViewGotoArgs| ws.goto_view(args.offset),
    )?;
    registry.attach_handler::<quickthorn_api::ViewPdfPageArgs, _>(
        CommandId::new("view.pdf_page"),
        |ws, args: quickthorn_api::ViewPdfPageArgs| {
            ws.document_viewer_mut(args.target)?
                .navigate_pdf(args.action);
            Ok(())
        },
    )?;
    registry.attach_handler::<ViewSearchArgs, _>(
        CommandId::new("view.search"),
        |ws, args: ViewSearchArgs| {
            let criteria = SearchCriteria {
                needle: args.needle,
                match_case: args.match_case,
                regex: args.regex,
            };
            match args.target {
                ViewTarget::View => ws.start_view_search(criteria, args.anchor_line),
                ViewTarget::QuickView => {
                    require_quick_view_session(ws)?;
                    ws.start_quick_view_search(criteria, args.anchor_line)
                }
            }
        },
    )?;
    registry.attach_handler::<ViewSearchNavigateArgs, _>(
        CommandId::new("view.search_next"),
        |ws, args: ViewSearchNavigateArgs| match args.target {
            ViewTarget::View => ws.search_view_next(args.wrap),
            ViewTarget::QuickView => {
                require_quick_view_session(ws)?;
                ws.search_quick_view_next(args.wrap)
            }
        },
    )?;
    registry.attach_handler::<ViewSearchNavigateArgs, _>(
        CommandId::new("view.search_previous"),
        |ws, args: ViewSearchNavigateArgs| match args.target {
            ViewTarget::View => ws.search_view_previous(args.wrap),
            ViewTarget::QuickView => {
                require_quick_view_session(ws)?;
                ws.search_quick_view_previous(args.wrap)
            }
        },
    )?;
    registry.attach_handler::<ViewTargetArgs, _>(
        CommandId::new("view.search_clear"),
        |ws, args: ViewTargetArgs| match args.target {
            ViewTarget::View => ws.clear_view_search(),
            ViewTarget::QuickView => {
                require_quick_view_session(ws)?;
                ws.clear_quick_view_search()
            }
        },
    )?;
    registry.attach_handler::<ViewGotoLineArgs, _>(
        CommandId::new("view.goto_line"),
        |ws, args: ViewGotoLineArgs| match args.target {
            ViewTarget::View => ws.goto_view_line(args.line).map(|_| ()),
            ViewTarget::QuickView => {
                require_quick_view_session(ws)?;
                ws.goto_quick_view_line(args.line).map(|_| ())
            }
        },
    )?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("view.quick_search_open"), |ws, NoArgs| {
            validate_quick_search_open(ws)
        })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("view.quick_toggle"), |ws, NoArgs| {
        ws.toggle_quick_view()
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("ui.theme_cycle"), |ws, NoArgs| {
        ws.cycle_theme()
    })?;
    registry.attach_handler::<NoArgs, _>(CommandId::new("ui.row_hover_toggle"), |ws, NoArgs| {
        ws.toggle_row_hover()
    })?;
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("transfer.verify_toggle"), |ws, NoArgs| {
            ws.toggle_transfer_verify()
        })?;
    // UI entry-point: frontend focuses the active pane's quick-filter editor after Ok.
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("ui.quick_filter_open"),
        |_ws, NoArgs| Ok(()),
    )?;
    // UI entry-point: frontend opens the active pane's path editor after Ok.
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("ui.path_edit_open"), |_ws, NoArgs| Ok(()))?;
    // UI entry-point: frontend opens the command palette after Ok.
    registry.attach_handler::<NoArgs, _>(CommandId::new("palette.open"), |_ws, NoArgs| Ok(()))?;
    // UI entry-point: frontend opens the locations overlay after Ok.
    // PaneArgs names the target pane for the shell; core ignores it here.
    registry.attach_handler::<PaneArgs, _>(
        CommandId::new("panel.drive_menu"),
        |_ws, _args: PaneArgs| Ok(()),
    )?;
    // UI entry-point: frontend opens the Config UI overlay after Ok
    // (ADR-0051, phase-7-ii-config-ui task 3.3).
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("ui.settings_open"), |_ws, NoArgs| Ok(()))?;
    // UI entry-point: frontend opens the Properties / Open With dialog after
    // Ok, then drives the bounded work with `Command::PrepareFileTool`
    // (desktop-file-tools task 5.1). The entry command mutates nothing — but
    // it is NOT a bare `Ok(())`. The command-registry spec requires that "UI
    // entry commands SHALL validate applicable core context before presenting
    // a handoff", and the context these two need is the very chosen set
    // `PrepareFileTool` will export. Resolving it here (through the same
    // `Workspace::capture_clipboard_files` the clipboard captures use, so both
    // resolve the chosen set the same way) turns an empty or superseded pane
    // into a typed `NothingChosen` refusal the frontend shows, instead of a
    // dialog opened
    // over nothing. `require_native` is false: needing a native path is
    // Open With's *handoff* precondition, refused as
    // `SystemOpenPathUnsupported` by `Workspace::prepare_file_tool`, and a
    // Properties dialog over a VFS-only entry is legitimate.
    // `file.copy_same_folder` opens the Copy dialog the same way.
    for id in [
        "file.properties",
        "file.open_with",
        "file.system_menu",
        "file.copy_same_folder",
    ] {
        registry.attach_handler::<NoArgs, _>(CommandId::new(id), |ws, NoArgs| {
            // `Unchanged`: these two open a dialog over the chosen set and
            // write no clipboard offer at all, so the owned Cut offer (if
            // any) is none of their business.
            ws.capture_clipboard_files(false, crate::workspace::ClipboardOffer::Unchanged, None)?;
            Ok(())
        })?;
    }
    // UI entry-point: frontend opens keyboard Help after Ok.
    registry.attach_handler::<NoArgs, _>(CommandId::new("ui.help_open"), |_ws, NoArgs| Ok(()))?;
    // UI entry-point: the frontend asks GitHub after Ok, away from the
    // workspace (`crate::updates`).
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("ui.check_updates"), |_ws, NoArgs| Ok(()))?;
    // Presentation intent: terminal opens bounded, read-only pane details.
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("ui.pane_details_open"),
        |_ws, NoArgs| Ok(()),
    )?;
    // UI entry-point: frontend opens its local job panel after Ok. Queue
    // submission and control remain separate commands.
    registry
        .attach_handler::<NoArgs, _>(CommandId::new("queue.panel_open"), |_ws, NoArgs| Ok(()))?;
    // UI entry-point: frontend opens the connection manager after Ok
    // (phase-7-iii-deferred-chrome task 6.3).
    registry.attach_handler::<NoArgs, _>(
        CommandId::new("connections.manager_open"),
        |_ws, NoArgs| Ok(()),
    )?;

    Ok(())
}

fn view_mode_from_arg(mode: ViewModeArg) -> ViewerMode {
    match mode {
        ViewModeArg::Text => ViewerMode::Text,
        ViewModeArg::Hex => ViewerMode::Hex,
        ViewModeArg::Image => ViewerMode::Image,
        ViewModeArg::Auto => ViewerMode::Auto,
    }
}

/// Validate a caller-supplied new basename for a rename. Returns the
/// [`VfsName`] the request should carry.
///
/// No such check exists anywhere else: [`VfsName`] is a pass-through
/// `OsString` wrapper by design, and `VPath::push` is a bare segment push, so
/// an empty name becomes the directory itself while `..` walks out of it.
/// Both would produce a "successful" job that mutated the wrong path, which
/// is why the refusal lives at the mutation boundary rather than in a
/// provider that only sees the damage.
///
/// Interior NUL bytes are refused with the same rule set: they are not a
/// legal component on any platform this ships on, and they survive
/// `OsString` round-trips to fail later and less clearly.
///
/// # The two cross-platform refusals (deliberate, and documented in
/// `docs/running-quickthorn.md`)
///
/// **`\` is refused on every platform**, including Unix where it is a legal
/// filename character. Quickthorn is one product with one name grammar: a name that
/// works in the Linux build and is refused by the Windows build (where `\` is
/// a path separator) is a portability trap, not a feature, and the refusal is
/// cheap to explain. The `entry_token`/captured-identity path does not change
/// this — the name is validated before any row is resolved.
///
/// **Whitespace-only is refused; leading/trailing whitespace is not.** `"  "`
/// names nothing a person can find again, while `" x "` is a legal,
/// intentionally-padded filename. The asymmetry is the point, not an
/// oversight, so it is pinned by a test rather than "fixed".
fn validate_rename_basename(name: &str) -> Result<VfsName> {
    if !crate::multi_rename::valid_rename_basename(name) {
        return Err(CoreError::InvalidName {
            name: name.to_owned(),
        });
    }
    Ok(VfsName::from(name))
}

/// `file.mkdir`'s name: one folder name, or a relative folder path whose
/// segments are separated by `/` or `\` (UX-12: `a/b/c` creates the missing
/// folders down to `c`). A trailing separator is ignored. Refused, with the
/// reason the New folder dialog shows: an absolute path (leading separator or
/// a drive such as `C:`), a `.`/`..` segment, an empty segment, a NUL byte.
fn new_folder_segments(name: &str) -> Result<Vec<VfsName>> {
    let refuse = |problem: &'static str| CoreError::InvalidFolderPath {
        path: name.to_owned(),
        problem,
    };
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(refuse("enter a folder name"));
    }
    if trimmed.contains('\0') {
        return Err(refuse("a folder name cannot contain a NUL character"));
    }
    let is_drive = |s: &str| {
        let bytes = s.as_bytes();
        bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic()
    };
    if trimmed.starts_with(['/', '\\']) || is_drive(trimmed) {
        return Err(refuse(
            "use a name or a path inside this folder, not an absolute path",
        ));
    }
    let body = trimmed.trim_end_matches(['/', '\\']);
    let mut segments = Vec::new();
    for segment in body.split(['/', '\\']) {
        match segment {
            "" => return Err(refuse("a folder path cannot contain an empty name")),
            "." | ".." => return Err(refuse("`.` and `..` cannot be used in a folder path")),
            _ if segment.trim().is_empty() => {
                return Err(refuse("a folder name cannot be only spaces"));
            }
            _ => segments.push(VfsName::from(segment)),
        }
    }
    Ok(segments)
}

fn require_quick_view_session(ws: &Workspace) -> Result<()> {
    if !ws.quick_view_enabled() {
        return Err(CoreError::QuickViewDisabled);
    }
    if ws.quick_view_session().is_none() {
        return Err(CoreError::NoViewerSession);
    }
    Ok(())
}

fn validate_quick_search_open(ws: &Workspace) -> Result<()> {
    require_quick_view_session(ws)?;
    let mode = ws
        .quick_view_session()
        .ok_or(CoreError::NoViewerSession)?
        .mode();
    match mode {
        ResolvedMode::Text => Ok(()),
        ResolvedMode::Hex => Err(CoreError::UnsupportedViewerSearchMode { mode: "hex" }),
        ResolvedMode::Image => Err(CoreError::UnsupportedViewerSearchMode { mode: "image" }),
    }
}

// ------------------------------------------ turning panes into file lists ---

impl Workspace {
    /// Run a delete that core may refuse for want of confirmation.
    ///
    /// A refusal names files and the answer comes back later, so what was
    /// chosen is captured BEFORE the names are read and remembered. A
    /// confirmation without a capture of its own then means exactly that:
    /// if the listing, the marks or the cursor's row changed since, it is
    /// refused instead of acting on whatever is chosen now (F118). With no
    /// refusal to answer, `confirmed` acts on the current choice.
    fn confirmable_delete(
        &mut self,
        confirmed: bool,
        capture: Option<quickthorn_api::ChosenScope>,
        delete: fn(&mut Self, bool, Option<&quickthorn_api::ChosenScope>) -> Result<()>,
    ) -> Result<()> {
        let refused = self.refused_delete.take();
        let capture = capture.or(refused.filter(|_| confirmed));
        let named = capture.clone().or_else(|| self.capture_chosen_scope().ok());
        let result = delete(self, confirmed, capture.as_ref());
        if matches!(result, Err(CoreError::ConfirmationRequired { .. })) {
            self.refused_delete = named;
        }
        result
    }

    /// The paths a file operation should act on: a live context row, the
    /// marked entries, or the entry under the cursor.
    ///
    /// Total Commander's rule, and the one users have in their hands. A
    /// command dispatched with neither is refused rather than treated as
    /// "everything", because "copy" with an empty selection meaning "copy the
    /// whole directory" is a mistake nobody recovers from.
    ///
    /// A tab whose ids belong to an enumeration a `Rescan` has superseded is
    /// refused the same way, with the same error — see
    /// [`super::Tab::rows_within_epoch`], which is where that ADR-0011 rule
    /// lives and which resolves the whole id set under one table lock.
    ///
    /// The selection and the cursor are resolved by two separate calls, but
    /// a result can only ever come from ONE of them (the cursor is consulted
    /// only when the selection produced nothing), so the two-enumeration mix
    /// that batching exists to prevent cannot re-enter through the fallback.
    pub(crate) fn chosen_paths(&self) -> Result<Vec<VPath>> {
        // Find-results mode (UX-10): the marked hits, else the hit under the
        // find cursor — full paths from any folder, no basename join against
        // the tab's directory.
        if let Some(view) = self.active_fed_view() {
            let chosen: Vec<VPath> = view.chosen_hits().into_iter().map(|hit| hit.path).collect();
            if chosen.is_empty() {
                return Err(CoreError::NothingChosen);
            }
            return Ok(chosen);
        }
        let tab = self.column(self.active_side()).active().file()?;
        let selection: Vec<crate::listing::EntryId> =
            tab.action_selection()?.iter().copied().collect();
        let mut rows = tab
            .rows_within_epoch(&selection)
            .ok_or(CoreError::NothingChosen)?;
        if rows.is_empty() {
            if let Some(cursor) = tab.cursor() {
                rows = tab
                    .rows_within_epoch(&[cursor])
                    .ok_or(CoreError::NothingChosen)?;
            }
        }
        if rows.is_empty() {
            return Err(CoreError::NothingChosen);
        }
        // Sorted so a job's item order does not depend on a `HashSet`'s
        // iteration order, which changes between runs.
        rows.sort_unstable_by(|a, b| {
            std::ffi::OsStr::new(&a.name).cmp(std::ffi::OsStr::new(&b.name))
        });
        // Sized once per path: cloning the folder and pushing onto it
        // reallocated every one of a 135k-file selection's paths.
        let folder = tab.path().segments();
        Ok(rows
            .into_iter()
            .map(|row| {
                let mut segments = Vec::with_capacity(folder.len() + 1);
                segments.extend_from_slice(folder);
                segments.push(VfsName::from(row.name));
                VPath::from_segments(segments)
            })
            .collect())
    }

    /// Capture only bounded ownership. Selection IDs remain inside the core.
    pub fn capture_chosen_scope(&self) -> Result<quickthorn_api::ChosenScope> {
        let pane = self.active_side();
        let tab = self.column(pane).active();
        let file = tab.file()?;
        let source = if self.active_tab_in_find_mode() {
            let view = self.active_fed_view().ok_or(CoreError::ContextScopeStale)?;
            if view.chosen_hits().is_empty() {
                return Err(CoreError::NothingChosen);
            }
            quickthorn_api::ChosenSource::Find {
                source_id: view.session.source_id(),
                hit: view.cursor_hit_id() as u64,
                selection_revision: view.state.selection_revision,
            }
        } else {
            let (generation, epoch, cursor_token) = file.session().capture_chosen_identity(
                file.enumeration_epoch(),
                file.cursor(),
                file.action_selection()?,
            )?;
            quickthorn_api::ChosenSource::Directory {
                source_id: file.session().source_id(),
                generation,
                epoch,
                selection_revision: file.selection_revision(),
                cursor_token,
            }
        };
        Ok(quickthorn_api::ChosenScope {
            pane,
            tab: tab.id(),
            source,
        })
    }

    pub(crate) fn chosen_targets_captured(
        &self,
        capture: Option<&quickthorn_api::ChosenScope>,
    ) -> Result<ChosenTargets> {
        let Some(capture) = capture else {
            if let Some(view) = self.active_fed_view() {
                let chosen: Vec<VPath> =
                    view.chosen_hits().into_iter().map(|hit| hit.path).collect();
                if chosen.is_empty() {
                    return Err(CoreError::NothingChosen);
                }
                return Ok(ChosenTargets::Paths(chosen));
            }
            let tab = self.column(self.active_side()).active().file()?;
            let selection: Vec<crate::listing::EntryId> =
                tab.action_selection()?.iter().copied().collect();
            let mut names = tab
                .session()
                .entry_names_within_epoch(tab.enumeration_epoch(), &selection)
                .ok_or(CoreError::NothingChosen)?;
            if names.is_empty() {
                if let Some(cursor) = tab.cursor() {
                    names = tab
                        .session()
                        .entry_names_within_epoch(tab.enumeration_epoch(), &[cursor])
                        .ok_or(CoreError::NothingChosen)?;
                }
            }
            if names.is_empty() {
                return Err(CoreError::NothingChosen);
            }
            names.sort_unstable();
            return Ok(ChosenTargets::Children {
                parent: tab.path().clone(),
                names: names.into(),
            });
        };
        let tab = self.column(self.active_side()).active();
        if capture.pane != self.active_side() || capture.tab != tab.id() {
            return Err(CoreError::ContextScopeStale);
        }
        let file = tab.file()?;
        match &capture.source {
            quickthorn_api::ChosenSource::Find {
                source_id,
                hit,
                selection_revision,
            } => {
                let view = self.active_fed_view().ok_or(CoreError::ContextScopeStale)?;
                if view.session.source_id() != *source_id
                    || view.state.selection_revision != *selection_revision
                    || (view.state.selected.is_empty() && view.cursor_hit_id() as u64 != *hit)
                {
                    return Err(CoreError::ContextScopeStale);
                }
                let chosen: Vec<VPath> =
                    view.chosen_hits().into_iter().map(|hit| hit.path).collect();
                if chosen.is_empty() {
                    return Err(CoreError::ContextScopeStale);
                }
                Ok(ChosenTargets::Paths(chosen))
            }
            quickthorn_api::ChosenSource::Directory {
                epoch,
                selection_revision,
                cursor_token,
                ..
            } => {
                if self.active_tab_in_find_mode()
                    || file.selection_revision() != *selection_revision
                    || file.enumeration_epoch() != *epoch
                {
                    return Err(CoreError::ContextScopeStale);
                }
                let ids = if cursor_token.is_some() {
                    Vec::new()
                } else {
                    file.selection().iter().copied().collect::<Vec<_>>()
                };
                let mut names =
                    file.session()
                        .resolve_captured_chosen(&capture.source, &ids, file.cursor())?;
                names.sort_unstable();
                Ok(ChosenTargets::Children {
                    parent: file.path().clone(),
                    names: names.into(),
                })
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn chosen_paths_captured(
        &self,
        capture: Option<&quickthorn_api::ChosenScope>,
    ) -> Result<Vec<VPath>> {
        let Some(capture) = capture else {
            return self.chosen_paths();
        };
        let tab = self.column(self.active_side()).active();
        if capture.pane != self.active_side() || capture.tab != tab.id() {
            return Err(CoreError::ContextScopeStale);
        }
        let file = tab.file()?;
        match &capture.source {
            quickthorn_api::ChosenSource::Find {
                source_id,
                hit,
                selection_revision,
            } => {
                let view = self.active_fed_view().ok_or(CoreError::ContextScopeStale)?;
                if view.session.source_id() != *source_id
                    || view.state.selection_revision != *selection_revision
                    || (view.state.selected.is_empty() && view.cursor_hit_id() as u64 != *hit)
                {
                    return Err(CoreError::ContextScopeStale);
                }
                let chosen: Vec<VPath> =
                    view.chosen_hits().into_iter().map(|hit| hit.path).collect();
                if chosen.is_empty() {
                    return Err(CoreError::ContextScopeStale);
                }
                Ok(chosen)
            }
            quickthorn_api::ChosenSource::Directory {
                epoch,
                selection_revision,
                cursor_token,
                ..
            } => {
                if self.active_tab_in_find_mode()
                    || file.selection_revision() != *selection_revision
                    || file.enumeration_epoch() != *epoch
                {
                    return Err(CoreError::ContextScopeStale);
                }
                let ids = if cursor_token.is_some() {
                    Vec::new()
                } else {
                    file.selection().iter().copied().collect::<Vec<_>>()
                };
                let mut names =
                    file.session()
                        .resolve_captured_chosen(&capture.source, &ids, file.cursor())?;
                names.sort_unstable();
                let folder = file.path().segments();
                Ok(names
                    .into_iter()
                    .map(|name| {
                        let mut segments = Vec::with_capacity(folder.len() + 1);
                        segments.extend_from_slice(folder);
                        segments.push(name);
                        VPath::from_segments(segments)
                    })
                    .collect())
            }
        }
    }

    /// The entry under the cursor, for the operations that act on exactly one.
    ///
    /// Refuses a superseded enumeration the same way [`Self::chosen_paths`]
    /// does, through the same [`super::Tab::cursor_row_within_epoch`] —
    /// including for `Query::CursorPath`, which resolves through here
    /// (`dispatch::cursor_path_snapshot`) and collapses the refusal to
    /// `None`. That shared computation is the reason a read and a command
    /// cannot disagree about which entry the cursor is on.
    pub(crate) fn cursor_path(&self) -> Result<VPath> {
        // Find-results mode: the hit under the find cursor, full path.
        if let Some(hit) = self.active_find_cursor_hit() {
            return hit.map(|hit| hit.path).ok_or(CoreError::NothingChosen);
        }
        let tab = self.column(self.active_side()).active().file()?;
        let row = tab
            .cursor_row_within_epoch()
            .ok_or(CoreError::NothingChosen)?;
        let mut path = tab.path().clone();
        path.push(VfsName::from(row.name.as_str()));
        Ok(path)
    }

    /// The active tab's directory.
    pub(crate) fn active_tab_path(&self) -> Result<VPath> {
        Ok(self
            .column(self.active_side())
            .active()
            .file()?
            .path()
            .clone())
    }

    /// Where the *other* pane is pointing — a copy's destination.
    pub(crate) fn other_pane_path(&self) -> Result<VPath> {
        Ok(self
            .column(self.active_side().other())
            .active()
            .file()?
            .path()
            .clone())
    }

    /// `file.change_attributes` — validate the tri-state attribute patch,
    /// resolve targets and optional `set_now`/`reference_path` timestamps, and
    /// submit [`quickthorn_ops::JobRequest::ChangeAttributes`].
    fn change_attributes(&mut self, args: &ChangeAttributesArgs) -> Result<()> {
        const CMD_ID: &str = "file.change_attributes";
        if args.set_now && args.reference_path.is_some() {
            return Err(CoreError::InvalidArguments {
                id: CMD_ID.into(),
                message: "cannot combine `set_now` with `reference_path`".into(),
            });
        }
        if args.set_now && (args.mtime.is_some() || args.atime.is_some()) {
            return Err(CoreError::InvalidArguments {
                id: CMD_ID.into(),
                message: "cannot combine `set_now` with explicit `mtime` or `atime`".into(),
            });
        }
        if args.reference_path.is_some() && (args.mtime.is_some() || args.atime.is_some()) {
            return Err(CoreError::InvalidArguments {
                id: CMD_ID.into(),
                message: "cannot combine `reference_path` with explicit `mtime` or `atime`".into(),
            });
        }
        if let Some(mode) = args.posix_mode {
            if mode > quickthorn_vfs::SetAttributesRequest::MAX_POSIX_MODE {
                return Err(CoreError::InvalidArguments {
                    id: CMD_ID.into(),
                    message: format!(
                        "POSIX mode {mode:#o} exceeds maximum allowed {:#o}",
                        quickthorn_vfs::SetAttributesRequest::MAX_POSIX_MODE
                    ),
                });
            }
        }
        let has_any_change = args.set_now
            || args.reference_path.is_some()
            || args.mtime.is_some()
            || args.atime.is_some()
            || args.read_only.is_some()
            || args.hidden.is_some()
            || args.archive.is_some()
            || args.posix_mode.is_some();
        if !has_any_change {
            return Err(CoreError::InvalidArguments {
                id: CMD_ID.into(),
                message: "at least one timestamp or attribute change must be specified".into(),
            });
        }

        let targets = if !args.targets.is_empty() {
            args.targets
                .iter()
                .map(|raw| parse_command_vpath(CMD_ID, raw))
                .collect::<Result<Vec<_>>>()?
        } else {
            self.chosen_paths()?
        };
        if self.active_tab_in_find_mode() {
            self.ensure_archive_chains_mounted(&targets)?;
        }

        let (mtime, atime) = if args.set_now {
            (Some(current_unix_epoch_secs()), None)
        } else if let Some(ref_raw) = &args.reference_path {
            let ref_path = parse_command_vpath(CMD_ID, ref_raw)?;
            let meta = self.vfs_provider().metadata(&ref_path)?;
            let Some(ref_mtime) = meta.mtime else {
                return Err(CoreError::InvalidArguments {
                    id: CMD_ID.into(),
                    message: format!(
                        "reference path {} has no modification timestamp",
                        ref_path.display()
                    ),
                });
            };
            (Some(ref_mtime), None)
        } else {
            (args.mtime, args.atime)
        };

        let attributes = quickthorn_vfs::SetAttributesRequest {
            mtime,
            atime,
            read_only: args.read_only,
            hidden: args.hidden,
            archive: args.archive,
            posix_mode: args.posix_mode,
        };
        self.submit_job(quickthorn_ops::JobRequest::ChangeAttributes {
            targets,
            recursive: args.recursive,
            attributes,
        })
    }

    /// `file.split` — resolve a single regular source file and destination
    /// directory, enforce the 64 KiB part-size floor, and submit
    /// [`quickthorn_ops::JobRequest::SplitFile`].
    fn split_file(&mut self, args: &SplitFileArgs) -> Result<()> {
        const CMD_ID: &str = "file.split";
        if args.part_size_bytes < quickthorn_ops::MIN_SPLIT_PART_SIZE {
            return Err(CoreError::InvalidArguments {
                id: CMD_ID.into(),
                message: format!(
                    "part_size_bytes ({}) must be at least {} bytes (64 KiB)",
                    args.part_size_bytes,
                    quickthorn_ops::MIN_SPLIT_PART_SIZE
                ),
            });
        }
        let source = match &args.source {
            Some(raw) => parse_command_vpath(CMD_ID, raw)?,
            None => {
                let chosen = self.chosen_paths()?;
                let count = chosen.len();
                let mut iter = chosen.into_iter();
                let (Some(single), None) = (iter.next(), iter.next()) else {
                    return Err(CoreError::InvalidArguments {
                        id: CMD_ID.into(),
                        message: format!(
                            "file.split requires exactly one source file (got {count})"
                        ),
                    });
                };
                if self.active_tab_in_find_mode() {
                    self.ensure_archive_chains_mounted(std::slice::from_ref(&single))?;
                }
                single
            }
        };
        let destination_dir = match &args.destination_dir {
            Some(raw) => parse_command_vpath(CMD_ID, raw)?,
            None => self.other_pane_path()?,
        };
        let manifest = match args.manifest {
            SplitManifestKind::None => quickthorn_ops::SplitManifestKind::None,
            SplitManifestKind::Crc => quickthorn_ops::SplitManifestKind::Crc,
            SplitManifestKind::Sha256 => quickthorn_ops::SplitManifestKind::Sha256,
        };
        self.submit_job(quickthorn_ops::JobRequest::SplitFile {
            source,
            destination_dir,
            part_size_bytes: args.part_size_bytes,
            manifest,
        })
    }

    /// `file.combine` — resolve either a `.001` starter part or an explicit
    /// ordered part list, derive a destination filename when omitted, and
    /// submit [`quickthorn_ops::JobRequest::CombineFiles`].
    fn combine_files(&mut self, args: &CombineFilesArgs) -> Result<()> {
        const CMD_ID: &str = "file.combine";
        if args.starter.is_some() && !args.parts.is_empty() {
            return Err(CoreError::InvalidArguments {
                id: CMD_ID.into(),
                message: "specify either `starter` or `parts`, not both".into(),
            });
        }
        let (source, first_part) = if let Some(raw) = &args.starter {
            let starter = parse_command_vpath(CMD_ID, raw)?;
            (
                quickthorn_ops::CombineSource::Starter(starter.clone()),
                starter,
            )
        } else if !args.parts.is_empty() {
            let parts = args
                .parts
                .iter()
                .map(|raw| parse_command_vpath(CMD_ID, raw))
                .collect::<Result<Vec<_>>>()?;
            let Some(first) = parts.first().cloned() else {
                return Err(CoreError::InvalidArguments {
                    id: CMD_ID.into(),
                    message: "combine requires at least one part".into(),
                });
            };
            (quickthorn_ops::CombineSource::Parts(parts), first)
        } else {
            let chosen = self.chosen_paths()?;
            if self.active_tab_in_find_mode() {
                self.ensure_archive_chains_mounted(&chosen)?;
            }
            if chosen.len() == 1 {
                let Some(starter) = chosen.into_iter().next() else {
                    return Err(CoreError::NothingChosen);
                };
                (
                    quickthorn_ops::CombineSource::Starter(starter.clone()),
                    starter,
                )
            } else {
                let mut chosen = chosen;
                order_chosen_combine_parts(&mut chosen);
                let Some(first) = chosen.first().cloned() else {
                    return Err(CoreError::NothingChosen);
                };
                (quickthorn_ops::CombineSource::Parts(chosen), first)
            }
        };

        let destination = match &args.destination {
            Some(raw) => parse_command_vpath(CMD_ID, raw)?,
            None => {
                let stem = derive_combine_stem(&first_part).ok_or_else(|| {
                    CoreError::InvalidArguments {
                        id: CMD_ID.into(),
                        message: format!(
                            "cannot derive destination filename from {}; specify `destination` explicitly",
                            first_part.display()
                        ),
                    }
                })?;
                let mut dest = self.other_pane_path()?;
                dest.push(VfsName::from(stem.as_str()));
                dest
            }
        };

        self.submit_job(quickthorn_ops::JobRequest::CombineFiles {
            source,
            destination,
            verify_manifest: args.verify_manifest,
        })
    }

    /// Hand a request to the attached queue under [`ConflictPolicy::Ask`].
    ///
    /// Ask is the default for keystroke file ops: a keystroke carries no
    /// policy and an interactive frontend is exactly the caller that can
    /// answer a parked job. Callers that need a different policy use
    /// [`Self::submit_job_with_policy`] (`file.create` → Fail). A caller that
    /// cannot answer uses `Command::SubmitJob` and states its own.
    ///
    /// Failures are mapped by [`crate::dispatch::from_ops`], the same function
    /// `Command::SubmitJob` uses, so a refused copy looks the same whether it
    /// arrived as a keystroke or as a wire command — in particular a VFS
    /// failure stays `ApiErrorKind::Vfs` with its path, rather than being
    /// flattened into a stringly `Ops`.
    pub(crate) fn submit_job(&mut self, request: quickthorn_ops::JobRequest) -> Result<()> {
        self.submit_job_with_policy(request, quickthorn_ops::ConflictPolicy::Ask)
    }

    /// Hand a request to the attached queue under an explicit conflict policy.
    ///
    /// Used by `file.create` (`ConflictPolicy::Fail`). Other keystroke file
    /// ops go through [`Self::submit_job`] (Ask).
    pub(crate) fn submit_job_with_policy(
        &mut self,
        request: quickthorn_ops::JobRequest,
        conflict: quickthorn_ops::ConflictPolicy,
    ) -> Result<()> {
        self.submit_job_returning_id(request, conflict).map(|_| ())
    }

    /// Like [`Self::submit_job_with_policy`], but returns the queued job id
    /// (multi-rename apply keeps it as bounded preview ownership metadata).
    pub(crate) fn submit_job_returning_id(
        &mut self,
        request: quickthorn_ops::JobRequest,
        conflict: quickthorn_ops::ConflictPolicy,
    ) -> Result<quickthorn_api::JobId> {
        self.submit_spec_returning_id(request, conflict, quickthorn_api::ReadOnlyPolicy::default())
    }

    /// [`Self::submit_job`] for a keystroke permanent delete: it asks about
    /// read-only items, because an interactive frontend can answer.
    pub(crate) fn submit_delete_job(&mut self, request: quickthorn_ops::JobRequest) -> Result<()> {
        self.submit_spec_returning_id(
            request,
            quickthorn_ops::ConflictPolicy::Ask,
            quickthorn_api::ReadOnlyPolicy::Ask,
        )
        .map(|_| ())
    }

    /// What the submit helpers share: `request` under both policies.
    fn submit_spec_returning_id(
        &mut self,
        request: quickthorn_ops::JobRequest,
        conflict: quickthorn_ops::ConflictPolicy,
        read_only: quickthorn_api::ReadOnlyPolicy,
    ) -> Result<quickthorn_api::JobId> {
        self.refuse_git_revision_job(&request)?;
        // Capture the marks this request was built from BEFORE submitting, so
        // a refused submission leaves nothing behind and the capture reflects
        // the view the user acted on — see `workspace::reconcile`.
        let capture = self.plan_operation_capture(&request);
        let engine = self.engine().ok_or(CoreError::NoEngine)?.clone();
        // Copy/move/delete walk the whole tree to plan (trash stats every
        // target); doing that here holds the workspace lock for as long as the
        // walk takes and the job does not exist yet, so the activity band shows
        // nothing. Defer the scan to the worker, as `Command::ImportFiles`
        // does — the job shows "Preparing files…" at once and scan failures
        // become job state.
        let deferred = matches!(
            &request,
            quickthorn_ops::JobRequest::Copy { sources, .. }
                | quickthorn_ops::JobRequest::Move { sources, .. }
                | quickthorn_ops::JobRequest::Delete { targets: sources, .. }
                | quickthorn_ops::JobRequest::Trash { targets: sources }
                if !sources.is_empty()
        ) || matches!(
            &request,
            quickthorn_ops::JobRequest::TransferChildren { names, .. }
                | quickthorn_ops::JobRequest::DeleteChildren { names, .. }
                | quickthorn_ops::JobRequest::TrashChildren { names, .. }
                if !names.is_empty()
        );
        let options = if request.transfer_destination().is_some() {
            self.resolve_transfer_options(&quickthorn_api::TransferOptions::default())
        } else if matches!(&request, quickthorn_ops::JobRequest::Unpack { .. }) {
            quickthorn_ops::TransferOptions {
                fast_write: self.resolve_fast_write(None),
                ..quickthorn_ops::TransferOptions::default()
            }
        } else {
            quickthorn_ops::TransferOptions::default()
        };
        let spec = quickthorn_ops::JobSpec::new(request, conflict)
            .with_read_only_policy(read_only)
            .with_transfer_options(options);
        let id = if deferred {
            let bulk_targets = Self::bulk_watch_targets(&spec.request);
            let id = engine
                .submit_deferred(spec)
                .map_err(crate::dispatch::from_ops)?;
            self.record_preparing_bulk_watch_targets(id, bulk_targets);
            id
        } else {
            engine.submit(spec).map_err(crate::dispatch::from_ops)?
        };
        self.record_operation_capture(id, capture);
        Ok(id)
    }

    /// `file.rename` — one validated edit intent, submitted through the
    /// existing operation engine and Ask conflict policy.
    ///
    /// The source is the **captured** row when the caller supplied any
    /// identity, resolved with [`Session::resolve_context_row`] under one
    /// table-lock hold so `index`/`generation`/`source_id` cannot disagree.
    /// Deliberately not `cursor_path()`: a rename the user opened on a row
    /// they clicked must not rename whatever the cursor moved to while the
    /// editor was open, which is the bug this intent exists to prevent.
    ///
    /// Omitted identity keeps the historical meaning — the cursor row —
    /// byte for byte the behavior `quickthorn-cli`, the TUI and the Shift+F6 chord
    /// rely on.
    /// `find_capture` is additive: it addresses the original hit in its live
    /// fed session and renames within that hit's native parent, independent
    /// of the current Find cursor. Legacy Find destination remains unchanged.
    ///
    /// Nothing about the target is mutated here: a rename of a non-cursor row
    /// must not move the cursor, change marks, or switch panes. When the
    /// target *is* the cursor, the existing cursor-continuity capture in
    /// [`Self::plan_operation_capture`] follows the renamed row afterwards,
    /// which is the one cursor change a rename is allowed to cause.
    ///
    /// [`Session::resolve_context_row`]: crate::session::ListingSession::resolve_context_row
    pub(crate) fn rename_captured(&mut self, args: &RenameArgs) -> Result<()> {
        self.rename_captured_job(args).map(|_| ())
    }

    /// [`Self::rename_captured`], answering the id of the job it queued.
    ///
    /// `None` is the one submission that queues nothing: `from == to`, the
    /// unchanged name that closes the editor without a job. Naming the id is
    /// what lets `Command::Execute "file.rename"` answer
    /// [`quickthorn_api::QueryResult::JobQueued`], the same shape
    /// `Command::SubmitJob` already returns, so a frontend can follow the
    /// rename it submitted to a real terminal outcome. The registry path
    /// keeps the `Result<()>` wrapper because it has nowhere to report an id.
    pub(crate) fn rename_captured_job(
        &mut self,
        args: &RenameArgs,
    ) -> Result<Option<quickthorn_api::JobId>> {
        if let Ok(active_path) = self.active_tab_path() {
            self.refuse_git_revision_write(&active_path, "file.rename")?;
        }
        let new_name = validate_rename_basename(&args.name)?;
        if let Some(pane) = args.pane {
            if pane != self.active_side() {
                return Err(CoreError::ContextScopeStale);
            }
        }
        if let Some(tab) = args.tab {
            if quickthorn_api::TabId::new(tab) != self.active_tab().id() {
                return Err(CoreError::ContextScopeStale);
            }
        }

        let has_identity =
            args.index.is_some() || args.generation.is_some() || args.source_id.is_some();
        let (from, to) = if let Some(capture) = &args.find_capture {
            if has_identity
                || args.entry_token.is_some()
                || !matches!(capture.source, quickthorn_api::ChosenSource::Find { .. })
            {
                return Err(CoreError::ContextScopeStale);
            }
            // Rename owns the original immutable hit even if the live cursor
            // moves; destructive chosen-set confirmation has different rules.
            if capture.pane != self.active_side() || capture.tab != self.active_tab().id() {
                return Err(CoreError::ContextScopeStale);
            }
            let quickthorn_api::ChosenSource::Find { source_id, hit, .. } = &capture.source else {
                return Err(CoreError::ContextScopeStale);
            };
            let session = self
                .active_fed_view()
                .ok_or(CoreError::ContextScopeStale)?
                .session;
            if session.source_id() != *source_id {
                return Err(CoreError::ContextScopeStale);
            }
            let hit = usize::try_from(*hit).map_err(|_| CoreError::ContextScopeStale)?;
            let from = session
                .hit_at(hit)
                .ok_or(CoreError::ContextScopeStale)?
                .path;
            let (_, parent) = from
                .segments()
                .split_last()
                .ok_or(CoreError::ContextScopeStale)?;
            let mut to = VPath::from_segments(parent.to_vec());
            to.push(new_name.clone());
            (from, to)
        } else if has_identity {
            if self.active_tab_in_find_mode() {
                return Err(CoreError::ContextScopeStale);
            }
            let shape = ViewShape {
                has_parent: self.active_tab().file()?.has_parent(),
            };
            let index = match args.index {
                Some(index) if shape.to_content(index).is_none() => {
                    return Err(CoreError::NothingChosen);
                }
                Some(index) => shape.to_content(index),
                None => None,
            };
            let (cursor, cursor_epoch) = self.active_tab().file()?.cursor_with_epoch();
            let row = self.active_tab().file()?.session().resolve_context_row(
                index,
                cursor,
                cursor_epoch,
                args.generation,
                args.source_id,
                // UX-08: the inline rename follows its captured object.
                args.entry_token
                    .as_deref()
                    .map_or(crate::session::CapturedToken::Absent, |token| {
                        crate::session::CapturedToken::Follow(token)
                    }),
            )?;
            let mut from = self.active_tab_path()?;
            from.push(row.raw_name);
            let mut to = self.active_tab_path()?;
            to.push(new_name.clone());
            (from, to)
        } else {
            let from = self.cursor_path()?;
            let mut to = self.active_tab_path()?;
            to.push(new_name.clone());
            (from, to)
        };

        // An unchanged name needs no job: the editor's "closed without an
        // edit" answer. Checked after identity validation so a stale scope
        // still refuses rather than closing silently.
        if from == to {
            return Ok(None);
        }
        self.submit_job_returning_id(
            quickthorn_ops::JobRequest::Rename { from, to },
            quickthorn_ops::ConflictPolicy::Ask,
        )
        .map(Some)
    }

    /// Start one recovered queued job — the registry path onto the same
    /// engine entry [`crate::dispatch`] uses for [`quickthorn_api::Command::ResumeRecovered`].
    pub(crate) fn resume_recovered_job(&mut self, job: quickthorn_api::JobId) -> Result<()> {
        let engine = self.engine().ok_or(CoreError::NoEngine)?;
        engine
            .resume_recovered_job(job)
            .map_err(crate::dispatch::from_ops)
    }

    /// Clear every finished job from History — the registry path onto the same
    /// engine entry [`crate::dispatch`] uses for [`quickthorn_api::Command::ClearHistory`].
    pub(crate) fn clear_history(&mut self) -> Result<()> {
        let engine = self.engine().ok_or(CoreError::NoEngine)?;
        engine
            .clear_history()
            .map(|_| ())
            .map_err(crate::dispatch::from_ops)
    }

    pub(crate) fn retry_failed(
        &self,
        job: quickthorn_api::JobId,
        dry_run: bool,
    ) -> Result<quickthorn_api::RetryOutcome> {
        self.engine()
            .ok_or(CoreError::NoEngine)?
            .retry_failed(job, dry_run)
            .map_err(crate::dispatch::from_ops)
    }

    /// Consume the engine-owned global undo slot and queue its reverse job.
    pub(crate) fn submit_undo(&mut self) -> Result<()> {
        let engine = self.engine().ok_or(CoreError::NoEngine)?.clone();
        let capture = self.plan_reversal_capture(engine.undo_departures());
        let id = engine.submit_undo().map_err(crate::dispatch::from_ops)?;
        self.record_operation_capture(id, capture);
        Ok(())
    }

    /// Pop the engine-owned global redo stack and queue its forward job.
    pub(crate) fn submit_redo(&mut self) -> Result<()> {
        let engine = self.engine().ok_or(CoreError::NoEngine)?.clone();
        let capture = self.plan_reversal_capture(engine.redo_departures());
        let id = engine.submit_redo().map_err(crate::dispatch::from_ops)?;
        self.record_operation_capture(id, capture);
        Ok(())
    }

    /// Whether an unconfirmed `file.delete_permanent` must be refused right
    /// now — the persisted `[safety] confirm_permanent_delete` value.
    ///
    /// Defaults to `true` (refuse) when no settings store is attached,
    /// mirroring [`crate::settings::SafetySettings::default`]'s own
    /// default: a workspace with no persistence at all must still get the
    /// SAFER of the two behaviors — the whole point of this change is that
    /// the default asks — not silently fall back to the pre-change
    /// behavior just because nothing has been configured yet. A store that
    /// exists but fails to load (I/O error, malformed TOML) is treated the
    /// same way, for the same reason: a read failure is not evidence the
    /// user turned the safety prompt off.
    fn confirm_permanent_delete_required(&self) -> bool {
        self.settings_store()
            .and_then(|store| store.load().ok())
            .map(|settings| settings.safety.confirm_permanent_delete)
            .unwrap_or(true)
    }

    /// Whether an unconfirmed `file.trash` must be refused right now — the
    /// persisted `[safety] confirm_trash` value. Mirrors
    /// [`Self::confirm_permanent_delete_required`] exactly, including the
    /// "no store / unreadable store defaults to the SAFER answer, `true`"
    /// reasoning: `file.trash`'s own setting governs it, independent of
    /// `confirm_permanent_delete` (os-trash spec: "Trash confirmation is
    /// governed separately").
    fn confirm_trash_required(&self) -> bool {
        self.settings_store()
            .and_then(|store| store.load().ok())
            .map(|settings| settings.safety.confirm_trash)
            .unwrap_or(true)
    }

    /// The validate-apply-save core of [`quickthorn_api::Command::UpdateSettings`],
    /// shared so `ui.theme_cycle` writes through the SAME path rather than
    /// duplicating it: the store refusal ([`CoreError::SettingsIo`] when none
    /// is configured, via [`crate::dispatch::settings_store`]), the load,
    /// per-field validation, and the atomic save are all this one function.
    /// The update is all-or-nothing — every named field is parsed/validated
    /// into the local `settings` copy, and any failure returns before the
    /// single [`crate::SettingsStore::save`] call at the end, so a refused
    /// update leaves the stored settings — every section — untouched.
    ///
    /// Task 1.3 threads the fields task 1.1 added to the schema: `preset`,
    /// `default_mode`, `sort_key`, `sort_direction` are validated the same
    /// way `theme` is (parse a `String`, refuse an out-of-set value with
    /// [`crate::SettingsError::InvalidChoice`] → [`CoreError::SettingsInvalidChoice`]);
    /// Freeform strings and booleans have no invalid values to refuse once
    /// they cross the typed command boundary.
    #[allow(clippy::too_many_arguments)]
    #[allow(
        clippy::box_collection,
        reason = "The boxed index setting passes through to the size-bounded UpdateSettings command"
    )]
    pub(crate) fn update_settings(
        &mut self,
        quick_search: Option<quickthorn_api::QuickSearchMode>,
        theme: Option<String>,
        first_run_seen: Option<bool>,
        pane_split_percent: Option<i64>,
        column_widths: Option<quickthorn_api::ColumnWidths>,
        fn_bar_hidden: Option<bool>,
        preset: Option<String>,
        editor: Option<String>,
        editor_rules: Option<Vec<quickthorn_api::EditorRuleSnapshot>>,
        open_created_file_in_editor: Option<bool>,
        default_mode: Option<String>,
        wrap_f3: Option<bool>,
        wrap_quick_view: Option<bool>,
        maximized_f3: Option<bool>,
        show_hidden: Option<bool>,
        sort_key: Option<String>,
        sort_direction: Option<String>,
        confirm_permanent_delete: Option<bool>,
        density: Option<String>,
        icon_size: Option<String>,
        cursor_style: Option<String>,
        selection_style: Option<String>,
        selection_opacity: Option<i64>,
        confirm_trash: Option<bool>,
        record_recent_searches: Option<bool>,
        use_system_index: Option<Box<String>>,
        record_recent_folders: Option<bool>,
        folder_suggestions: Option<bool>,
        suggest_network_folders: Option<bool>,
        suggest_removable_folders: Option<bool>,
        suggestion_exclusions: Option<Box<[String]>>,
        project_places: Option<bool>,
        dock: Box<quickthorn_api::SettingsUpdateExtras>,
    ) -> Result<Option<crate::suggestions::TransitionReport>> {
        let settings_gate = self.favorite_health.settings_gate.clone();
        let _settings_guard = settings_gate
            .try_lock()
            .map_err(|_| CoreError::SettingsIo("another settings update is in progress".into()))?;
        let store = crate::dispatch::settings_store(self)?;
        let mut settings = store.load().map_err(CoreError::from)?;
        let previous_navigation = settings.navigation.clone();
        let command = quickthorn_api::Command::UpdateSettings {
            quick_search,
            record_health: None,
            theme,
            first_run_seen,
            pane_split_percent,
            column_widths,
            fn_bar_hidden,
            preset,
            editor,
            editor_rules,
            open_created_file_in_editor,
            default_mode,
            wrap_f3,
            wrap_quick_view,
            maximized_f3,
            show_hidden,
            sort_key,
            sort_direction,
            confirm_permanent_delete,
            density,
            icon_size,
            cursor_style,
            selection_style,
            selection_opacity,
            confirm_trash,
            offer_elevated_retry: None,
            record_recent_searches,
            use_system_index,
            record_recent_folders,
            folder_suggestions,
            suggest_network_folders,
            suggest_removable_folders,
            suggestion_exclusions,
            project_places,
            history_keep_days: None,
            history_keep_jobs: None,
            dry_run: None,
            pinned_commands: None,
            dock,
        };
        super::health_settings::merge(&mut settings, command)?;
        if record_recent_searches == Some(false) {
            self.clear_recent_for_disable()?;
        }
        let changed = Self::suggestion_controls_changed(&previous_navigation, &settings.navigation);
        let default = crate::suggestions::DEFAULT_FOLDER_SUGGESTIONS;
        let enabling = !previous_navigation.suggestions_effective(default)
            && settings.navigation.suggestions_effective(default);
        // A failed fresh-store transition must not leave settings enabled
        // over the old learned data. Validate before any store mutation.
        let before_save = if enabling {
            crate::settings::validate_suggestion_exclusions(
                &settings.navigation.suggestion_exclusions,
            )
            .map_err(CoreError::from)?;
            Some(
                self.apply_suggestion_settings(&previous_navigation, &settings.navigation)
                    .map_err(crate::error::suggestion_failure)?,
            )
        } else {
            None
        };
        if let Err(error) = store.save(&settings) {
            if enabling {
                // Persisted settings are still off. Undo the fresh enable so
                // the writer stops recording and removes its new artifacts.
                let _ = self.apply_suggestion_settings(&settings.navigation, &previous_navigation);
            }
            return Err(CoreError::from(error));
        }
        self.favorite_health
            .settings_publications
            .publish(settings.clone());
        self.apply_published_settings();
        if !changed {
            return Ok(None);
        }
        if let Some(report) = before_save {
            return Ok(Some(report));
        }
        // Disable is saved even if deletion remains incomplete; exclusions
        // are saved before their purge, which can report Pending.
        self.apply_suggestion_settings(&previous_navigation, &settings.navigation)
            .map(Some)
            .map_err(crate::error::suggestion_failure)
    }

    pub(super) fn suggestion_controls_changed(
        old: &crate::NavigationSettings,
        new: &crate::NavigationSettings,
    ) -> bool {
        let default = crate::suggestions::DEFAULT_FOLDER_SUGGESTIONS;
        old.suggestions_effective(default) != new.suggestions_effective(default)
            || old.suggestion_exclusions != new.suggestion_exclusions
            || old.suggest_network_folders != new.suggest_network_folders
            || old.suggest_removable_folders != new.suggest_removable_folders
    }

    /// `ui.theme_cycle`: advance the persisted theme one step (system → dark
    /// → light → night-quickthorn → system, [`crate::ThemeChoice::next`]) and save
    /// it through [`Self::update_settings`]. A workspace with no settings
    /// store fails closed with [`CoreError::SettingsIo`], exactly as
    /// [`quickthorn_api::Command::UpdateSettings`] does.
    pub(crate) fn cycle_theme(&mut self) -> Result<()> {
        let current = crate::dispatch::settings_store(self)?
            .load()
            .map_err(CoreError::from)?
            .ui
            .theme;
        self.update_settings(
            None,
            Some(current.next().as_str().to_owned()),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Box::default(),
        )
        .map(|_| ())
    }

    /// `transfer.verify_toggle`: flip the saved "Verify copies" default
    /// (`transfer.verify`) through [`Self::update_settings`] — the palette's
    /// route to that toggle (`docs/settings-ux.md` rule 9). Transfers already
    /// built keep the choice they were submitted with.
    pub(crate) fn toggle_transfer_verify(&mut self) -> Result<()> {
        let current = crate::dispatch::settings_store(self)?
            .load()
            .map_err(CoreError::from)?
            .transfer
            .verify;
        self.update_settings(
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Box::new(quickthorn_api::SettingsUpdateExtras {
                transfer: Some(quickthorn_api::TransferSettingsUpdate {
                    verify: Some(!current),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        )
        .map(|_| ())
    }

    /// `ui.row_hover_toggle`: flip `[ui] row_hover` and persist it through
    /// [`Self::update_settings`] (`docs/settings-ux.md` rule 9).
    pub(crate) fn toggle_row_hover(&mut self) -> Result<()> {
        let current = crate::dispatch::settings_store(self)?
            .load()
            .map_err(CoreError::from)?
            .ui
            .row_hover;
        self.update_settings(
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Box::new(quickthorn_api::SettingsUpdateExtras {
                row_hover: Some(!current),
                ..Default::default()
            }),
        )
        .map(|_| ())
    }
}

#[cfg(test)]
#[path = "delete_read_only_tests.rs"]
mod delete_read_only_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::PaneSide;
    use crate::error::CoreError;
    use quickthorn_testkit::FakeVfs;
    use quickthorn_vfs::{MountTable, VPath, VfsProvider};
    use serde_json::json;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn confirmation_target_lists_few_and_summarizes_many() {
        let few: Vec<VPath> = (0..5).map(|i| vp(&format!("/S/Test/f{i}"))).collect();
        assert_eq!(
            confirmation_target(&few),
            "/S/Test/f0, /S/Test/f1, /S/Test/f2, /S/Test/f3, /S/Test/f4"
        );
        let many: Vec<VPath> = (0..22671).map(|i| vp(&format!("/S/Test/f{i}"))).collect();
        assert_eq!(confirmation_target(&many), "22671 items in /S/Test");
        let mut mixed = many;
        mixed.push(vp("/S/Other/x"));
        assert_eq!(
            confirmation_target(&mixed),
            "22672 items in several folders"
        );
    }

    #[test]
    fn trash_confirmation_asks_for_large_selections_even_with_the_setting_off() {
        let limit = LARGE_TRASH_TARGETS;
        assert_eq!(trash_confirmation(limit, &[], false), None);
        assert_eq!(
            trash_confirmation(limit + 1, &[], false),
            Some(ConfirmationSubject::TrashLarge(limit + 1))
        );
        assert_eq!(
            trash_confirmation(3, &[], true),
            Some(ConfirmationSubject::Trash)
        );
        // Targets the OS trash cannot take outrank the size rule.
        assert!(matches!(
            trash_confirmation(limit + 1, &[vp("/archive.zip/a")], false),
            Some(ConfirmationSubject::TrashPermanentFallback(_))
        ));
    }

    fn vp(s: &str) -> VPath {
        VPath::parse(s).expect("valid test path")
    }

    fn mounts(vfs: FakeVfs) -> MountTable {
        let mut table = MountTable::new();
        table.mount(VPath::from_segments(Vec::new()), Arc::new(vfs));
        table
    }

    fn wait_complete(session: &crate::session::ListingSession) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !session.is_complete() && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(session.is_complete(), "enumeration never completed");
    }

    fn workspace(vfs: FakeVfs, left: &str, right: &str) -> Workspace {
        let ws = Workspace::new(mounts(vfs), vp(left), vp(right)).expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        ws
    }

    fn attach_temp_hotlist_store(ws: &mut Workspace) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("temp hotlist dir");
        ws.attach_hotlist_store(crate::HotlistStore::at(dir.path().join("hotlist.toml")))
            .expect("attach empty hotlist store");
        dir
    }

    /// The left column's active tab's cursor, resolved to the entry name it
    /// names — `None` if absent.
    fn cursor_row_name(ws: &Workspace) -> Option<String> {
        let file = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture");
        if file.on_parent() {
            return Some("..".to_owned());
        }
        let id = file.cursor()?;
        file.session().entry(id).map(|r| r.name)
    }

    #[test]
    fn build_registry_registers_the_whole_catalog_without_duplicates() {
        let registry = build_registry().expect("registry must build");
        assert_eq!(registry.enumerate().len(), crate::phase2a_commands().len());
    }

    /// Dispatching `nav.parent` through the REGISTRY (not calling
    /// `Workspace::parent` directly) must really move the active tab — the
    /// "assert observable state, not that a function was called" rule from
    /// the group brief.
    #[test]
    fn dispatching_nav_parent_through_the_registry_navigates_the_active_tab() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(vfs, "/a/b", "/a");

        registry
            .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
            .expect("dispatch must succeed");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a")
        );
    }

    #[test]
    fn dispatching_panel_switch_toggles_the_active_side() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        assert_eq!(ws.active_side(), PaneSide::Left);

        registry
            .dispatch(&mut ws, "panel.switch", serde_json::Value::Null)
            .expect("dispatch must succeed");
        assert_eq!(ws.active_side(), PaneSide::Right);
    }

    /// Task 5.3 + runtime-integrity: dispatching `panel.toggle_hidden`
    /// through the REGISTRY must genuinely change what the active pane
    /// lists — the exact "not a stub-with-success" proof the brief calls
    /// for, since this command waited for the predicate to exist first.
    #[test]
    fn dispatching_panel_toggle_hidden_through_the_registry_changes_what_the_pane_lists() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/visible.txt", 1)
            .hidden_file("/a/.secret", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            1,
            "hidden entry must be excluded before dispatch"
        );

        registry
            .dispatch(&mut ws, "panel.toggle_hidden", serde_json::Value::Null)
            .expect("dispatch must succeed");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            2,
            "dispatching panel.toggle_hidden must reveal the hidden entry"
        );
    }

    /// command-registry spec: `panel.toggle_hidden` takes no arguments and
    /// MUST reject a call carrying them, with no side effect.
    #[test]
    fn dispatching_panel_toggle_hidden_with_arguments_is_rejected_without_side_effects() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/visible.txt", 1)
            .hidden_file("/a/.secret", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        let total_before = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .total;

        let err = registry
            .dispatch(
                &mut ws,
                "panel.toggle_hidden",
                json!({"unexpected": "field"}),
            )
            .expect_err("a call carrying arguments must be rejected");

        assert!(
            matches!(&err, CoreError::InvalidArguments { id, .. } if id == "panel.toggle_hidden"),
            "got {err:?}"
        );
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .query_window(0, 10)
                .total,
            total_before,
            "a rejected call must not toggle visibility"
        );
    }

    #[test]
    fn dispatching_tab_new_and_tab_close_through_the_registry_changes_tab_count() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");

        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("tab.new dispatch must succeed");
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 2);

        registry
            .dispatch(&mut ws, "tab.close", serde_json::Value::Null)
            .expect("tab.close dispatch must succeed");
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
    }

    /// `tab.next`/`tab.prev` through the registry must really change which
    /// tab is active, wrapping at the ends — asserted on the resulting
    /// active index, which a no-op handler returning `Ok(())` without
    /// touching the column would not move.
    #[test]
    fn dispatching_tab_next_and_tab_prev_through_the_registry_changes_the_active_tab() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Left).expect("tab 1"); // active: 1
        ws.set_active_tab(PaneSide::Left, 0).expect("back to tab 0");

        registry
            .dispatch(&mut ws, "tab.next", serde_json::Value::Null)
            .expect("tab.next dispatch must succeed");
        assert_eq!(ws.column(PaneSide::Left).active_index(), 1);

        registry
            .dispatch(&mut ws, "tab.next", serde_json::Value::Null)
            .expect("tab.next dispatch must succeed");
        assert_eq!(
            ws.column(PaneSide::Left).active_index(),
            0,
            "tab.next past the last tab must wrap to the first"
        );

        registry
            .dispatch(&mut ws, "tab.prev", serde_json::Value::Null)
            .expect("tab.prev dispatch must succeed");
        assert_eq!(
            ws.column(PaneSide::Left).active_index(),
            1,
            "tab.prev before the first tab must wrap to the last"
        );
    }

    /// `cursor.down`/`cursor.up`/`cursor.first`/`cursor.last` through the
    /// registry must really move the cursor — asserted on which entry it
    /// lands on, which a no-op handler wouldn't produce.
    #[test]
    fn dispatching_cursor_movement_through_the_registry_moves_the_cursor() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 1)
            .file("/a/bbb.txt", 1)
            .file("/a/ccc.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");

        registry
            .dispatch(&mut ws, "cursor.down", serde_json::Value::Null)
            .expect("cursor.down dispatch must succeed");
        assert_eq!(cursor_row_name(&ws), Some("aaa.txt".to_owned()));

        registry
            .dispatch(&mut ws, "cursor.down", serde_json::Value::Null)
            .expect("cursor.down dispatch must succeed");
        assert_eq!(cursor_row_name(&ws), Some("bbb.txt".to_owned()));

        registry
            .dispatch(&mut ws, "cursor.down", serde_json::Value::Null)
            .expect("cursor.down dispatch must succeed");
        assert_eq!(cursor_row_name(&ws), Some("ccc.txt".to_owned()));

        registry
            .dispatch(&mut ws, "cursor.last", serde_json::Value::Null)
            .expect("cursor.last dispatch must succeed");
        assert_eq!(cursor_row_name(&ws), Some("ccc.txt".to_owned()));

        registry
            .dispatch(&mut ws, "cursor.first", serde_json::Value::Null)
            .expect("cursor.first dispatch must succeed");
        assert_eq!(cursor_row_name(&ws), Some("..".to_owned()));

        registry
            .dispatch(&mut ws, "cursor.up", serde_json::Value::Null)
            .expect("cursor.up at the first row must not error");
        assert_eq!(
            cursor_row_name(&ws),
            Some("..".to_owned()),
            "cursor.up at the first row must stop, not wrap"
        );
    }

    /// `cursor.page_down` with NO `rows` field at all must dispatch
    /// successfully (`PageArgs::rows` defaults to 1) and move by that
    /// default.
    #[test]
    fn dispatching_cursor_page_down_with_no_args_defaults_to_one_row() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 1)
            .file("/a/bbb.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");

        registry
            .dispatch(&mut ws, "cursor.page_down", json!({}))
            .expect("cursor.page_down with an empty object must succeed");
        assert_eq!(cursor_row_name(&ws), Some("aaa.txt".to_owned()));

        registry
            .dispatch(&mut ws, "cursor.page_down", json!({"rows": 5}))
            .expect("cursor.page_down with an explicit row count must succeed");
        assert_eq!(
            cursor_row_name(&ws),
            Some("bbb.txt".to_owned()),
            "an explicit rows count past the end must clamp to the last row"
        );
    }

    /// The mutation-testing guard named directly in the group brief:
    /// `cursor.to` through the registry must REJECT an out-of-range index,
    /// not silently clamp it.
    #[test]
    fn dispatching_cursor_to_out_of_range_through_the_registry_is_rejected() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").file("/a/only.txt", 1).build();
        let mut ws = workspace(vfs, "/a", "/a");

        let err = registry
            .dispatch(&mut ws, "cursor.to", json!({"index": 99}))
            .expect_err("index 99 is out of range for a 2-row view");
        assert!(matches!(
            err,
            CoreError::CursorIndexOutOfRange {
                index: 99,
                total: 2
            }
        ));
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor(),
            None,
            "a rejected cursor.to must not move the cursor at all"
        );

        registry
            .dispatch(&mut ws, "cursor.to", json!({"index": 1}))
            .expect("index 1 is the only file");
        assert_eq!(cursor_row_name(&ws), Some("only.txt".to_owned()));
    }

    /// The last-remaining-tab guard, exercised through the registry: a
    /// no-op handler faking success would make this pass too, which is
    /// exactly why the assertion is on the typed error AND the tab count,
    /// not just "dispatch returned".
    #[test]
    fn dispatching_tab_close_on_the_last_tab_through_the_registry_is_refused() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");

        let err = registry
            .dispatch(&mut ws, "tab.close", serde_json::Value::Null)
            .expect_err("closing the only tab must be refused");
        assert!(matches!(err, CoreError::LastTabInColumn { side: "left" }));
        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
    }

    /// `tab.close` with an explicit `tab` arg — the tabstrip-✕ dispatch —
    /// must close THAT tab, not the active one, and without switching panes.
    #[test]
    fn dispatching_tab_close_with_an_explicit_tab_id_closes_that_tab() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("seed second tab"); // active: the new one
        let background = ws.column(PaneSide::Left).tab(0).expect("tab 0").id();
        let active = ws.column(PaneSide::Left).active().id();

        registry
            .dispatch(
                &mut ws,
                "tab.close",
                serde_json::json!({ "tab": background.get() }),
            )
            .expect("closing a background tab by id must succeed");

        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
        assert_eq!(
            ws.column(PaneSide::Left).active().id(),
            active,
            "the active tab must be the one that was NOT named"
        );
    }

    #[test]
    fn dispatching_tab_close_others_keeps_only_the_active_tab() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("tab 1");
        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("tab 2");
        let kept = ws.column(PaneSide::Left).active().id();

        registry
            .dispatch(&mut ws, "tab.close_others", serde_json::Value::Null)
            .expect("tab.close_others dispatch must succeed");

        assert_eq!(ws.column(PaneSide::Left).tabs().len(), 1);
        assert_eq!(ws.column(PaneSide::Left).active().id(), kept);
    }

    #[test]
    fn dispatching_hotlist_add_then_go_through_the_registry_round_trips() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(
            vfs.with_kind(quickthorn_vfs::ProviderKind::Local),
            "/a/b",
            "/a",
        );
        let _hotlist_dir = attach_temp_hotlist_store(&mut ws);

        registry
            .dispatch(&mut ws, "hotlist.add", serde_json::Value::Null)
            .expect("hotlist.add dispatch must succeed");
        registry
            .dispatch(&mut ws, "nav.root", serde_json::Value::Null)
            .expect("nav.root dispatch must succeed");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/")
        );

        registry
            .dispatch(&mut ws, "hotlist.go", json!({"name": "b"}))
            .expect("hotlist.go dispatch must succeed");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a/b")
        );
    }

    #[test]
    fn dispatching_ui_quick_filter_open_preserves_committed_listing_state() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/skip.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.quick_filter("keep").expect("commit filter");

        let before = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10);
        registry
            .dispatch(&mut ws, "ui.quick_filter_open", serde_json::Value::Null)
            .expect("UI entry dispatch must succeed");
        let tab = ws.column(PaneSide::Left).active();
        let after = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10);

        assert_eq!(
            tab.file()
                .expect("file fixture")
                .session()
                .filter()
                .as_deref(),
            Some("keep")
        );
        assert_eq!(after, before, "UI entry must preserve generation and rows");
    }

    #[test]
    fn dispatching_nav_quick_filter_through_the_registry_narrows_the_window() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/skip.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");

        registry
            .dispatch(&mut ws, "nav.quick_filter", json!({"pattern": "keep"}))
            .expect("dispatch must succeed");

        let window = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10);
        assert_eq!(window.total, 1);
        assert_eq!(window.rows[0].name, "keep.txt");
    }

    /// `view.sort` through the registry must really reorder the active
    /// tab's window — asserted on row order, not on the call returning
    /// `Ok`, per the group brief's explicit instruction for this guard.
    #[test]
    fn dispatching_view_sort_through_the_registry_reorders_the_window() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 5)
            .file("/a/zzz.txt", 500)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");

        registry
            .dispatch(
                &mut ws,
                "view.sort",
                json!({"key": "Size", "direction": "Desc"}),
            )
            .expect("dispatch must succeed");

        let names: Vec<String> = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, 10)
            .rows
            .into_iter()
            .map(|r| r.name)
            .collect();
        assert_eq!(
            names,
            vec!["zzz.txt".to_owned(), "aaa.txt".to_owned()],
            "view.sort must reorder the window by size descending, not merely report success"
        );
    }

    /// The `Ctrl+F6`-shaped chord: `{"key": "Size"}` alone (no `direction`)
    /// must dispatch successfully — `SortArgs::direction`'s
    /// `#[serde(default)]` is what makes that deserialize instead of an
    /// `InvalidArguments` — and default to ascending, since a fresh tab's
    /// active sort key is `Name` (the engine's own default), not `Size`,
    /// so this isn't a repeat.
    #[test]
    fn dispatching_view_sort_with_key_only_succeeds_and_defaults_ascending() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");

        registry
            .dispatch(&mut ws, "view.sort", json!({"key": "Size"}))
            .expect("key-only dispatch must succeed");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort(),
            (
                crate::listing::SortKey::Size,
                crate::listing::SortDirection::Asc
            )
        );
    }

    /// Documents a real, TC-consistent edge case: a fresh tab's active sort
    /// key is ALREADY `Name`/`Asc` (the engine's own default, not something
    /// `view.sort` set) — so a `Ctrl+F3`-shaped `{"key": "Name"}` on a
    /// never-yet-sorted tab is, correctly, a REPEAT of the current key, and
    /// toggles to descending rather than "defaulting" to the ascending it's
    /// already at. This is exactly what `Ctrl+F3` twice in a row on a real
    /// Total Commander panel does.
    #[test]
    fn dispatching_view_sort_key_only_on_the_engines_default_key_toggles_not_defaults() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort(),
            (
                crate::listing::SortKey::Name,
                crate::listing::SortDirection::Asc
            ),
            "test assumption: a fresh tab starts sorted Name/Asc"
        );

        registry
            .dispatch(&mut ws, "view.sort", json!({"key": "Name"}))
            .expect("dispatch must succeed");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .sort(),
            (
                crate::listing::SortKey::Name,
                crate::listing::SortDirection::Desc
            )
        );
    }

    /// `panel.drive_menu` is a UI entry-point: dispatch with `PaneArgs`
    /// succeeds and must not mutate pane paths, tabs, or locations
    /// (workspace-session overlay contract). `CommandNotWired` fail-closed
    /// remains covered by `command::registry`'s unit test — the catalog
    /// currently has no remaining registered-but-unattached ids.
    #[test]
    fn dispatching_panel_drive_menu_succeeds_without_mutating_paths_tabs_or_locations() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").dir("/c").build();
        let mut ws = workspace(vfs, "/a/b", "/c");

        // Discriminating fixture: left is nested, right differs, and a
        // second left tab exists so a buggy navigate/close/open would
        // change path or tab count.
        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("seed second left tab");

        let expected_left = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();
        let expected_right = ws
            .column(PaneSide::Right)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();
        let expected_left_tabs = ws.column(PaneSide::Left).tabs().len();
        let expected_right_tabs = ws.column(PaneSide::Right).tabs().len();
        let expected_locations = ws.list_locations(false);
        assert!(
            expected_left_tabs >= 2,
            "fixture assumption: at least two left tabs so a close is visible"
        );
        assert_ne!(
            expected_left, expected_right,
            "fixture assumption: panes differ so a cross-pane open is visible"
        );

        registry
            .dispatch(&mut ws, "panel.drive_menu", json!({"pane": "left"}))
            .expect("panel.drive_menu must succeed as a no-op");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &expected_left,
            "panel.drive_menu must not change the left path"
        );
        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &expected_right,
            "panel.drive_menu must not change the right path"
        );
        assert_eq!(
            ws.column(PaneSide::Left).tabs().len(),
            expected_left_tabs,
            "panel.drive_menu must not change left tab count"
        );
        assert_eq!(
            ws.column(PaneSide::Right).tabs().len(),
            expected_right_tabs,
            "panel.drive_menu must not change right tab count"
        );
        assert_eq!(
            ws.list_locations(false),
            expected_locations,
            "panel.drive_menu must not mutate the locations registry"
        );
    }

    /// `palette.open` is a UI entry-point: dispatch succeeds and must not
    /// mutate path, tabs, or hotlist (workspace-session overlay contract).
    #[test]
    fn dispatching_palette_open_succeeds_without_mutating_path_tabs_or_hotlist() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(
            vfs.with_kind(quickthorn_vfs::ProviderKind::Local),
            "/a/b",
            "/a",
        );
        let _hotlist_dir = attach_temp_hotlist_store(&mut ws);

        // Discriminating fixture: hotlist entry for /a/b, then navigate to
        // /a and open a second tab. A buggy handler that re-runs
        // `hotlist.add` would add a second entry ("a"); one that closes a
        // tab or navigates would change tab count / path.
        registry
            .dispatch(&mut ws, "hotlist.add", serde_json::Value::Null)
            .expect("seed hotlist at /a/b");
        registry
            .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
            .expect("move to /a so a second hotlist.add would differ");
        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("seed second tab");

        let expected_path = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();
        let expected_tab_count = ws.column(PaneSide::Left).tabs().len();
        let expected_hotlist: Vec<_> = ws.hotlist().entries().to_vec();
        assert_eq!(
            expected_hotlist.len(),
            1,
            "fixture assumption: one seeded hotlist entry"
        );
        assert!(
            expected_tab_count >= 2,
            "fixture assumption: at least two tabs so a close is visible"
        );

        registry
            .dispatch(&mut ws, "palette.open", serde_json::Value::Null)
            .expect("palette.open must succeed as a no-op");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &expected_path,
            "palette.open must not change the active path"
        );
        assert_eq!(
            ws.column(PaneSide::Left).tabs().len(),
            expected_tab_count,
            "palette.open must not change tab count"
        );
        assert_eq!(
            ws.hotlist().entries(),
            expected_hotlist.as_slice(),
            "palette.open must not mutate the hotlist"
        );
    }

    /// `ui.settings_open` is a UI entry-point (ADR-0051, task 3.3 of
    /// `phase-7-ii-config-ui`): dispatch succeeds and must not mutate path,
    /// tabs, or the hotlist — the Config UI overlay it opens has no
    /// domain effect of its own, same contract as `palette.open`.
    #[test]
    fn dispatching_ui_settings_open_succeeds_without_mutating_path_tabs_or_hotlist() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(
            vfs.with_kind(quickthorn_vfs::ProviderKind::Local),
            "/a/b",
            "/a",
        );
        let _hotlist_dir = attach_temp_hotlist_store(&mut ws);

        // Discriminating fixture: same shape as palette.open's own test —
        // a seeded hotlist entry, a move that would make a re-add differ,
        // and a second tab so a close would be visible.
        registry
            .dispatch(&mut ws, "hotlist.add", serde_json::Value::Null)
            .expect("seed hotlist at /a/b");
        registry
            .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
            .expect("move to /a so a second hotlist.add would differ");
        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("seed second tab");

        let expected_path = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();
        let expected_tab_count = ws.column(PaneSide::Left).tabs().len();
        let expected_hotlist: Vec<_> = ws.hotlist().entries().to_vec();
        assert_eq!(
            expected_hotlist.len(),
            1,
            "fixture assumption: one seeded hotlist entry"
        );
        assert!(
            expected_tab_count >= 2,
            "fixture assumption: at least two tabs so a close is visible"
        );

        registry
            .dispatch(&mut ws, "ui.settings_open", serde_json::Value::Null)
            .expect("ui.settings_open must succeed as a no-op");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &expected_path,
            "ui.settings_open must not change the active path"
        );
        assert_eq!(
            ws.column(PaneSide::Left).tabs().len(),
            expected_tab_count,
            "ui.settings_open must not change tab count"
        );
        assert_eq!(
            ws.hotlist().entries(),
            expected_hotlist.as_slice(),
            "ui.settings_open must not mutate the hotlist"
        );
    }

    /// desktop-file-tools task 5.1 + the command-registry spec's "UI entry
    /// commands SHALL validate applicable core context before presenting a
    /// handoff": `file.properties` and `file.open_with` are UI entry-points —
    /// they must not mutate path, tabs, or the hotlist, and the bounded
    /// metadata/application work belongs to `Command::PrepareFileTool`, never
    /// to the entry command itself.
    ///
    /// Domain-inert is NOT the same as decision-free, which is why the
    /// refusal below is asserted before the success: a handler that answered
    /// `Ok` over a pane with nothing chosen would open a dialog about no
    /// files, and would be indistinguishable from an unimplemented id. The
    /// context it validates is the same chosen set the handoff exports.
    #[test]
    fn dispatching_file_tool_entry_points_succeeds_without_mutating_path_tabs_or_hotlist() {
        for id in [
            "file.properties",
            "file.open_with",
            "file.system_menu",
            "file.copy_same_folder",
        ] {
            let registry = build_registry().expect("registry must build");
            let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
            let mut ws = workspace(
                vfs.with_kind(quickthorn_vfs::ProviderKind::Local),
                "/a/b",
                "/a",
            );
            let _hotlist_dir = attach_temp_hotlist_store(&mut ws);

            registry
                .dispatch(&mut ws, "hotlist.add", serde_json::Value::Null)
                .expect("seed hotlist at /a/b");
            registry
                .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
                .expect("move to /a so a second hotlist.add would differ");
            registry
                .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
                .expect("seed second tab");
            wait_complete(
                ws.column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file fixture")
                    .session(),
            );

            // Explicitly remove the initial cursor to retain coverage of
            // entry-command refusal when no item is chosen.
            ws.active_tab_mut()
                .file_mut()
                .expect("file")
                .set_cursor(None);
            assert_eq!(
                cursor_row_name(&ws),
                None,
                "fixture assumption: a fresh tab has no cursor entry yet"
            );
            let err = registry
                .dispatch(&mut ws, id, serde_json::Value::Null)
                .expect_err("a UI entry command with nothing chosen must be refused");
            assert!(
                matches!(err, CoreError::NothingChosen),
                "{id} over a pane with nothing chosen must refuse with \
                 CoreError::NothingChosen, got {err:?}"
            );

            // Now the precondition holds: the cursor names an entry.
            registry
                .dispatch(&mut ws, "cursor.down", serde_json::Value::Null)
                .expect("step onto the parent entry");
            registry
                .dispatch(&mut ws, "cursor.down", serde_json::Value::Null)
                .expect("position the cursor on the tab's first entry");
            assert!(
                cursor_row_name(&ws).is_some(),
                "fixture assumption: cursor.down lands on a real entry"
            );

            let expected_path = ws
                .column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path()
                .clone();
            let expected_tab_count = ws.column(PaneSide::Left).tabs().len();
            let expected_hotlist: Vec<_> = ws.hotlist().entries().to_vec();
            assert_eq!(
                expected_hotlist.len(),
                1,
                "fixture assumption: one seeded hotlist entry"
            );
            assert!(
                expected_tab_count >= 2,
                "fixture assumption: at least two tabs so a close is visible"
            );

            let expected_cursor = cursor_row_name(&ws);
            registry
                .dispatch(&mut ws, id, serde_json::Value::Null)
                .unwrap_or_else(|err| panic!("{id} must succeed with a chosen set: {err:?}"));

            assert_eq!(
                cursor_row_name(&ws),
                expected_cursor,
                "{id} must not move the cursor"
            );

            assert_eq!(
                ws.column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file fixture")
                    .path(),
                &expected_path,
                "{id} must not change the active path"
            );
            assert_eq!(
                ws.column(PaneSide::Left).tabs().len(),
                expected_tab_count,
                "{id} must not change tab count"
            );
            assert_eq!(
                ws.hotlist().entries(),
                expected_hotlist.as_slice(),
                "{id} must not mutate the hotlist"
            );
        }
    }

    /// `connections.manager_open` is a UI entry-point (phase-7-iii task 6.3):
    /// dispatch succeeds and must not mutate path, tabs, or the hotlist —
    /// same contract as `ui.settings_open` / `palette.open`.
    #[test]
    fn dispatching_connections_manager_open_succeeds_without_mutating_path_tabs_or_hotlist() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(
            vfs.with_kind(quickthorn_vfs::ProviderKind::Local),
            "/a/b",
            "/a",
        );
        let _hotlist_dir = attach_temp_hotlist_store(&mut ws);

        registry
            .dispatch(&mut ws, "hotlist.add", serde_json::Value::Null)
            .expect("seed hotlist at /a/b");
        registry
            .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
            .expect("move to /a so a second hotlist.add would differ");
        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("seed second tab");

        let expected_path = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();
        let expected_tab_count = ws.column(PaneSide::Left).tabs().len();
        let expected_hotlist: Vec<_> = ws.hotlist().entries().to_vec();
        assert_eq!(
            expected_hotlist.len(),
            1,
            "fixture assumption: one seeded hotlist entry"
        );
        assert!(
            expected_tab_count >= 2,
            "fixture assumption: at least two tabs so a close is visible"
        );

        registry
            .dispatch(&mut ws, "connections.manager_open", serde_json::Value::Null)
            .expect("connections.manager_open must succeed as a no-op");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &expected_path,
            "connections.manager_open must not change the active path"
        );
        assert_eq!(
            ws.column(PaneSide::Left).tabs().len(),
            expected_tab_count,
            "connections.manager_open must not change tab count"
        );
        assert_eq!(
            ws.hotlist().entries(),
            expected_hotlist.as_slice(),
            "connections.manager_open must not mutate the hotlist"
        );
    }

    #[test]
    fn dispatching_queue_panel_open_succeeds_and_rejects_args_without_mutation() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(
            vfs.with_kind(quickthorn_vfs::ProviderKind::Local),
            "/a/b",
            "/a",
        );
        let _hotlist_dir = attach_temp_hotlist_store(&mut ws);

        registry
            .dispatch(&mut ws, "hotlist.add", serde_json::Value::Null)
            .expect("seed hotlist at /a/b");
        registry
            .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
            .expect("move to /a so another hotlist entry would differ");
        registry
            .dispatch(&mut ws, "tab.new", serde_json::Value::Null)
            .expect("seed second tab");

        let engine = Arc::new(quickthorn_ops::Engine::new(
            ws.vfs_provider(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(Arc::clone(&engine));

        let expected_path = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();
        let expected_tab_count = ws.column(PaneSide::Left).tabs().len();
        let expected_hotlist: Vec<_> = ws.hotlist().entries().to_vec();
        let expected_job_count = engine.jobs().len();
        assert_eq!(
            expected_hotlist.len(),
            1,
            "fixture must seed one hotlist entry"
        );
        assert!(expected_tab_count >= 2, "fixture must seed a second tab");

        registry
            .dispatch(&mut ws, "queue.panel_open", serde_json::Value::Null)
            .expect("queue.panel_open must succeed as a UI entry-point no-op");

        let err = registry
            .dispatch(&mut ws, "queue.panel_open", json!({"job": 1}))
            .expect_err("queue.panel_open must reject a non-null payload");
        assert!(
            matches!(&err, CoreError::InvalidArguments { id, .. } if id == "queue.panel_open"),
            "non-null payload must fail typed validation, got {err:?}"
        );

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &expected_path,
            "queue.panel_open must not change the active path"
        );
        assert_eq!(
            ws.column(PaneSide::Left).tabs().len(),
            expected_tab_count,
            "queue.panel_open must not change tab count"
        );
        assert_eq!(
            ws.hotlist().entries(),
            expected_hotlist.as_slice(),
            "queue.panel_open must not mutate the hotlist"
        );
        assert_eq!(
            engine.jobs().len(),
            expected_job_count,
            "queue.panel_open must not submit or control a job"
        );
    }

    /// `nav.history_list` is a UI entry-point: dispatch succeeds and must
    /// not mutate history stacks or the current path.
    #[test]
    fn dispatching_nav_history_list_succeeds_without_mutating_history_or_path() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").dir("/a/b").build();
        let mut ws = workspace(vfs, "/a/b", "/a");

        // Discriminating fixture: push a back entry so empty-vs-non-empty
        // history mutation is detectable.
        registry
            .dispatch(&mut ws, "nav.parent", serde_json::Value::Null)
            .expect("seed history via parent navigation");

        let expected_path = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();
        let expected_back: Vec<_> = ws.column(PaneSide::Left).active().history().back().to_vec();
        let expected_forward: Vec<_> = ws
            .column(PaneSide::Left)
            .active()
            .history()
            .forward()
            .to_vec();

        registry
            .dispatch(&mut ws, "nav.history_list", serde_json::Value::Null)
            .expect("nav.history_list must succeed as a no-op");

        let tab = ws.column(PaneSide::Left).active();
        assert_eq!(
            tab.file().expect("file fixture").path(),
            &expected_path,
            "nav.history_list must not change the active path"
        );
        assert_eq!(
            tab.history().back(),
            expected_back.as_slice(),
            "nav.history_list must not mutate the back stack"
        );
        assert_eq!(
            tab.history().forward(),
            expected_forward.as_slice(),
            "nav.history_list must not mutate the forward stack"
        );
    }

    /// Drive selection product path must be wired — the Phase 5 contract
    /// that retires "drive menu is permanently CommandNotWired-only".
    #[test]
    fn locations_open_is_not_permanently_command_not_wired() {
        let registry = build_registry().expect("registry must build");
        assert!(
            registry
                .enumerate()
                .iter()
                .any(|m| m.id.as_str() == "locations.open"),
            "locations.open must be registered"
        );
        // A missing-id dispatch must be InvalidArguments (handler attached),
        // never CommandNotWired.
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        let err = registry
            .dispatch(&mut ws, "locations.open", json!({"pane": "left"}))
            .expect_err("missing id must fail args validation");
        assert!(
            matches!(&err, CoreError::InvalidArguments { id, .. } if id == "locations.open"),
            "locations.open must be wired (InvalidArguments), got {err:?}"
        );
    }

    /// `select.toggle` through the registry must really toggle the cursor
    /// entry's selection AND advance the cursor — asserted on the resulting
    /// selection set and cursor position, not on dispatch merely returning
    /// `Ok`.
    #[test]
    fn dispatching_select_toggle_through_the_registry_selects_and_advances() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/aaa.txt", 1)
            .file("/a/bbb.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");

        registry
            .dispatch(&mut ws, "cursor.down", serde_json::Value::Null)
            .expect("position the cursor on aaa.txt first");
        assert_eq!(cursor_row_name(&ws), Some("aaa.txt".to_owned()));

        registry
            .dispatch(&mut ws, "select.toggle", serde_json::Value::Null)
            .expect("select.toggle dispatch must succeed");

        let tab = ws.column(PaneSide::Left).active();
        let selected_id = tab
            .file()
            .expect("file fixture")
            .session()
            .id_at(0)
            .expect("aaa.txt at index 0");
        assert!(
            tab.file()
                .expect("file fixture")
                .selection()
                .contains(&selected_id),
            "aaa.txt must now be selected"
        );
        assert_eq!(
            cursor_row_name(&ws),
            Some("bbb.txt".to_owned()),
            "the cursor must have advanced to the next row"
        );
    }

    #[test]
    fn dispatching_select_range_to_through_registry_applies_replace_and_additive_outcomes() {
        let registry = build_registry().expect("registry must build");
        let names = [
            "alpha.txt",
            "bravo.txt",
            "charlie.txt",
            "delta.txt",
            "echo.txt",
        ];
        let mut ws = workspace(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/alpha.txt", 1)
                .file("/a/bravo.txt", 1)
                .file("/a/charlie.txt", 1)
                .file("/a/delta.txt", 1)
                .file("/a/echo.txt", 1)
                .build(),
            "/a",
            "/a",
        );
        let window = ws
            .active_tab()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, u32::MAX);
        let shape = ViewShape {
            has_parent: ws.active_tab().file().expect("file fixture").has_parent(),
        };
        let index_of = |name: &str| {
            let content = window
                .rows
                .iter()
                .position(|row| row.name == name)
                .unwrap_or_else(|| panic!("fixture row {name:?} must be visible"))
                as u64;
            shape.to_view(content)
        };
        registry
            .dispatch(&mut ws, "cursor.to", json!({"index": index_of(names[1])}))
            .expect("seed replace anchor");

        registry
            .dispatch(
                &mut ws,
                "select.range_to",
                json!({"index": index_of(names[3])}),
            )
            .expect("omitted additive must dispatch replace range");

        let selected_names = |ws: &Workspace| -> std::collections::BTreeSet<String> {
            let tab = ws.active_tab();
            tab.file()
                .expect("file fixture")
                .selection()
                .iter()
                .filter_map(|&id| {
                    tab.file()
                        .expect("file fixture")
                        .session()
                        .entry(id)
                        .map(|row| row.name)
                })
                .collect()
        };
        assert_eq!(
            selected_names(&ws),
            names[1..=3].iter().map(|name| (*name).to_owned()).collect(),
            "registry handler must perform the domain range mutation"
        );

        registry
            .dispatch(&mut ws, "cursor.to", json!({"index": index_of(names[0])}))
            .expect("move additive anchor");
        registry
            .dispatch(
                &mut ws,
                "select.range_to",
                json!({"index": index_of(names[0]), "additive": true}),
            )
            .expect("explicit additive range");
        assert_eq!(
            selected_names(&ws),
            names[..=3].iter().map(|name| (*name).to_owned()).collect(),
            "additive handler must preserve the replaced range and add its target"
        );
        assert_eq!(cursor_row_name(&ws), Some(names[0].to_owned()));
    }

    #[test]
    fn dispatching_select_toggle_at_through_registry_mutates_outcome_and_refuses_invalid_index() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/alpha.txt", 1)
            .file("/a/bravo.txt", 1)
            .file("/a/charlie.txt", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");
        registry
            .dispatch(&mut ws, "cursor.to", json!({"index": 1}))
            .expect("seed cursor on the first file");
        registry
            .dispatch(&mut ws, "select.toggle", serde_json::Value::Null)
            .expect("seed selection");
        let window = ws
            .active_tab()
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, u32::MAX);
        let shape = ViewShape {
            has_parent: ws.active_tab().file().expect("file fixture").has_parent(),
        };
        let target = shape.to_view(
            window
                .rows
                .iter()
                .position(|row| row.name == "charlie.txt")
                .expect("fixture target is visible") as u64,
        );

        registry
            .dispatch(&mut ws, "select.toggle_at", json!({"index": target}))
            .expect("select.toggle_at dispatch must succeed");

        let tab = ws.active_tab();
        let selected_names: std::collections::BTreeSet<_> = tab
            .file()
            .expect("file fixture")
            .selection()
            .iter()
            .filter_map(|&id| {
                tab.file()
                    .expect("file fixture")
                    .session()
                    .entry(id)
                    .map(|row| row.name)
            })
            .collect();
        assert_eq!(
            selected_names,
            ["alpha.txt", "charlie.txt"].map(str::to_owned).into(),
            "the handler must preserve the existing member and toggle the target"
        );
        assert_eq!(cursor_row_name(&ws), Some("charlie.txt".to_owned()));

        let before_cursor = ws.active_tab().file().expect("file fixture").cursor();
        let before_selection = ws
            .active_tab()
            .file()
            .expect("file fixture")
            .selection()
            .clone();
        let invalid = shape.view_len(window.total);
        let error = registry
            .dispatch(&mut ws, "select.toggle_at", json!({"index": invalid}))
            .expect_err("the first index outside the fixture view must be refused");
        assert_eq!(
            error,
            CoreError::CursorIndexOutOfRange {
                index: invalid,
                total: invalid,
            }
        );
        assert_eq!(
            ws.active_tab().file().expect("file fixture").cursor(),
            before_cursor
        );
        assert_eq!(
            ws.active_tab().file().expect("file fixture").selection(),
            &before_selection
        );
    }

    /// `select.pattern` through the registry must select matching entries
    /// in the active view, scoped by the pattern argument.
    #[test]
    fn dispatching_select_pattern_through_the_registry_selects_matching_entries() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/keep.txt", 1)
            .file("/a/skip.log", 1)
            .build();
        let mut ws = workspace(vfs, "/a", "/a");

        registry
            .dispatch(&mut ws, "select.pattern", json!({"pattern": "*.txt"}))
            .expect("select.pattern dispatch must succeed");

        let tab = ws.column(PaneSide::Left).active();
        let names: std::collections::BTreeSet<String> = tab
            .file()
            .expect("file fixture")
            .selection()
            .iter()
            .filter_map(|&id| {
                tab.file()
                    .expect("file fixture")
                    .session()
                    .entry(id)
                    .map(|r| r.name)
            })
            .collect();
        assert_eq!(names, ["keep.txt".to_owned()].into());
    }

    /// command-registry spec, "Dispatching it with a cursor entry succeeds":
    /// `file.copy_path` through the registry succeeds once the cursor is on
    /// an entry, and — the ADR-0051-shape guard — must not mutate anything.
    /// Discriminating fixture: differing left/right pane paths, so a buggy
    /// handler that navigated either pane would be caught.
    #[test]
    fn dispatching_file_copy_path_with_a_cursor_entry_succeeds_without_mutating_anything() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder()
            .dir("/a")
            .file("/a/one.txt", 1)
            .dir("/c")
            .build();
        let mut ws = workspace(vfs, "/a", "/c");
        registry
            .dispatch(&mut ws, "cursor.down", serde_json::Value::Null)
            .expect("step onto the parent entry");
        registry
            .dispatch(&mut ws, "cursor.down", serde_json::Value::Null)
            .expect("position the cursor on one.txt");
        assert_eq!(cursor_row_name(&ws), Some("one.txt".to_owned()));

        let expected_left = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();
        let expected_right = ws
            .column(PaneSide::Right)
            .active()
            .file()
            .expect("file fixture")
            .path()
            .clone();

        registry
            .dispatch(&mut ws, "file.copy_path", serde_json::Value::Null)
            .expect("file.copy_path must succeed with a cursor entry");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &expected_left,
            "file.copy_path must not change the left path"
        );
        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &expected_right,
            "file.copy_path must not change the right path"
        );
        assert_eq!(
            cursor_row_name(&ws),
            Some("one.txt".to_owned()),
            "file.copy_path must not move the cursor"
        );
    }

    /// command-registry spec, "An empty pane is refused, not guessed": a
    /// fresh tab's cursor starts absent even with entries present (nothing
    /// has moved it yet), and `file.copy_path` must refuse rather than
    /// guess — the same typed error `file.rename` already relies on for the
    /// identical "act on the cursor entry" shape. Asserted on the typed
    /// error AND that nothing changed, not merely that dispatch errored.
    #[test]
    fn dispatching_file_copy_path_without_a_cursor_entry_is_refused() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").file("/a/one.txt", 1).build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.active_tab_mut()
            .file_mut()
            .expect("file")
            .set_cursor(None);
        assert_eq!(
            cursor_row_name(&ws),
            None,
            "fixture assumption: a fresh tab has no cursor entry yet"
        );

        let err = registry
            .dispatch(&mut ws, "file.copy_path", serde_json::Value::Null)
            .expect_err("file.copy_path with no cursor entry must be refused");
        assert!(
            matches!(err, CoreError::NothingChosen),
            "expected CoreError::NothingChosen, got {err:?}"
        );
        assert_eq!(
            cursor_row_name(&ws),
            None,
            "a refused file.copy_path must not leave a cursor behind"
        );
    }

    // ------------------------------- F60: superseded enumeration ids ---

    #[test]
    fn safety_dialog_plain_confirmation_only_covers_what_the_refusal_named() {
        for replacement in [None, Some("a.txt"), Some("b.txt")] {
            safety_dialog_late_watch(false, replacement);
        }
    }

    /// A mark on a file that is already gone neither blocks a file command
    /// nor counts as chosen.
    #[test]
    fn safety_dialog_marks_on_vanished_files_do_not_block_or_redirect_a_delete() {
        for (marked, target) in [(&["a", "gone"][..], "/a/a"), (&["gone"][..], "/a/keep")] {
            for captured in [false, true] {
                let vfs = Arc::new(
                    FakeVfs::builder()
                        .dir("/a")
                        .file("/a/a", 1)
                        .file("/a/gone", 1)
                        .file("/a/keep", 1)
                        .build(),
                );
                let script = vfs.watch_script(&vp("/a"));
                let mut ws =
                    Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
                wait_complete(ws.active_tab().file().expect("file").session());
                let registry = build_registry().expect("registry");
                let engine = Arc::new(quickthorn_ops::Engine::new(
                    vfs.clone(),
                    ws.job_event_sink(),
                ));
                ws.attach_engine(engine.clone());
                for name in marked {
                    cursor_to_name(&mut ws, name);
                    registry
                        .dispatch(&mut ws, "select.toggle", serde_json::Value::Null)
                        .expect("mark");
                }
                cursor_to_name(&mut ws, "keep");
                vfs.delete(&vp("/a/gone"), quickthorn_vfs::DeleteMode::Single)
                    .expect("delete outside Quickthorn");
                script.emit(quickthorn_vfs::WatchEvent {
                    path: vp("/a/gone"),
                    kind: quickthorn_vfs::WatchEventKind::Deleted,
                });
                until("removal", || {
                    ws.active_tab()
                        .file()
                        .expect("file")
                        .session()
                        .view_ids()
                        .len()
                        == 2
                });

                ws.prepare_transfer(quickthorn_api::TransferOperation::Copy)
                    .expect("copy is not blocked either");
                let mut args = json!({});
                if captured {
                    args["capture"] = json!(safety_capture_query(&mut ws, &registry));
                }
                let error = registry
                    .dispatch(&mut ws, "file.delete_permanent", args.clone())
                    .expect_err("confirmation");
                assert!(
                    matches!(error, CoreError::ConfirmationRequired { target: ref named, .. } if named == target),
                    "{error:?}"
                );
                args["confirmed"] = json!(true);
                registry
                    .dispatch(&mut ws, "file.delete_permanent", args)
                    .expect("confirmed");
                until("delete completes", || {
                    engine.jobs().iter().all(|j| j.state.is_terminal())
                });
                for path in ["/a/a", "/a/keep"] {
                    assert_eq!(vfs.metadata(&vp(path)).is_err(), path == target, "{path}");
                }
            }
        }
    }

    #[test]
    fn safety_dialog_captured_refuses_late_watch_retarget() {
        safety_dialog_late_watch(true, Some("b.txt"));
    }

    #[test]
    fn safety_dialog_captured_same_name_equal_metadata_replacement_is_refused() {
        safety_dialog_late_watch(true, Some("a.txt"));
    }

    #[test]
    fn safety_dialog_captured_watch_deletion_never_falls_back_to_the_cursor() {
        safety_dialog_late_watch(true, None);
    }

    fn safety_dialog_late_watch(captured: bool, replacement: Option<&'static str>) {
        use quickthorn_vfs::{DeleteMode, RenameOptions, WatchEvent, WatchEventKind};
        use std::sync::atomic::{AtomicBool, Ordering};
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .file_with_content("/a/a.txt", b"old".to_vec())
                .file_with_content("/a/keep.txt", b"keep".to_vec())
                .file_with_content("/donor", b"new".to_vec())
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let mut ws = Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file")
                .session(),
        );
        let registry = build_registry().expect("registry");
        let engine = Arc::new(quickthorn_ops::Engine::new(
            vfs.clone(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine.clone());
        cursor_to_name(&mut ws, "a.txt");
        registry
            .dispatch(&mut ws, "select.toggle", serde_json::Value::Null)
            .expect("mark a");
        let error = registry
            .dispatch(&mut ws, "file.delete_permanent", serde_json::Value::Null)
            .expect_err("confirmation");
        assert!(
            matches!(error, CoreError::ConfirmationRequired { ref target, .. } if target == "/a/a.txt")
        );
        let session = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .session();
        let before = session.query_window_with_ids(0, 2, None).0;
        let (old_ids, epoch) = session.resolve_basenames(&["a.txt"]);
        let token = before
            .rows
            .iter()
            .find(|r| r.name == "a.txt")
            .expect("a")
            .entry_token
            .clone();
        let args = if captured {
            json!({"confirmed": true, "capture": {"pane": "left", "tab": ws.column(PaneSide::Left).active().id(),
                "source": {"kind": "directory", "source_id": before.source_id, "generation": before.generation,
                    "epoch": epoch, "selection_revision": ws.column(PaneSide::Left).active().file().expect("file").selection_revision(),
                    "cursor_token": null}}})
        } else {
            json!({"confirmed": true})
        };
        let fired = Arc::new(AtomicBool::new(false));
        let hook_fired = fired.clone();
        let hook_vfs = vfs.clone();
        crate::session::arm_view_resolve_interleave(move |session| {
            hook_fired.store(true, Ordering::SeqCst);
            hook_vfs
                .delete(&vp("/a/a.txt"), DeleteMode::Single)
                .expect("delete old");
            script.emit(WatchEvent {
                path: vp("/a/a.txt"),
                kind: WatchEventKind::Deleted,
            });
            until("delete batch", || session.query_window(0, 2).total == 1);
            assert_eq!(session.enumeration_epoch(), epoch);
            assert_ne!(session.generation(), before.generation);
            let Some(replacement) = replacement else {
                return;
            };
            let replacement_path = vp(&format!("/a/{replacement}"));
            hook_vfs
                .rename(&vp("/donor"), &replacement_path, RenameOptions::default())
                .expect("replace");
            script.emit(WatchEvent {
                path: replacement_path,
                kind: WatchEventKind::Created,
            });
            until("create batch", || session.query_window(0, 2).total == 2);
            let after = session.query_window_with_ids(0, 2, None).0;
            let (new_ids, new_epoch) = session.resolve_basenames(&[replacement]);
            assert_eq!(
                new_ids == old_ids,
                replacement == "a.txt",
                "only the same name takes the id back"
            );
            assert_eq!(new_epoch, epoch, "same enumeration");
            assert_ne!(after.generation, before.generation);
            assert_ne!(
                after
                    .rows
                    .iter()
                    .find(|r| r.name == replacement)
                    .expect("replacement")
                    .entry_token,
                token
            );
        });
        let result = registry.dispatch(&mut ws, "file.delete_permanent", args);
        assert!(
            matches!(
                result,
                Err(CoreError::CursorGenerationMismatch { .. }) | Err(CoreError::ContextScopeStale)
            ),
            "the confirmation must refuse at the table boundary: {result:?}"
        );
        assert!(fired.load(Ordering::SeqCst));
        assert!(engine.jobs().is_empty());
        assert_eq!(
            vfs.read(&vp("/a/keep.txt"))
                .expect("keep")
                .read_to_end()
                .expect("bytes"),
            b"keep"
        );
        if let Some(replacement) = replacement {
            assert_eq!(
                vfs.read(&vp(&format!("/a/{replacement}")))
                    .expect("replacement survives")
                    .read_to_end()
                    .expect("bytes"),
                b"new"
            );
        } else {
            assert_eq!(
                vfs.read(&vp("/donor"))
                    .expect("donor")
                    .read_to_end()
                    .expect("bytes"),
                b"new"
            );
        }
    }

    fn safety_capture_query(
        ws: &mut Workspace,
        registry: &Registry<Workspace>,
    ) -> quickthorn_api::ChosenScope {
        let result = crate::handle_query(
            Some(ws),
            registry,
            &crate::default_keymap().expect("keymap"),
            quickthorn_api::Query::ChosenScope,
        )
        .expect("read-only capture");
        match result {
            quickthorn_api::QueryResult::ChosenScope(capture) => capture,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn safety_dialog_malformed_capture_cannot_fall_back_to_legacy() {
        for value in [
            json!({"confirmed":true,"capture":null}),
            json!({"confirmed":true,"capture":{}}),
            json!({"confirmed":true,"capture":{"pane":"left","tab":1,"source":{"kind":"unsupported"}}}),
        ] {
            assert!(
                serde_json::from_value::<TrashArgs>(value.clone()).is_err(),
                "trash must reject invalid capture {value}"
            );
            assert!(
                serde_json::from_value::<DeletePermanentArgs>(value.clone()).is_err(),
                "delete must reject invalid capture {value}"
            );
        }
        for value in [json!(null), json!({}), json!({"confirmed":true})] {
            assert!(serde_json::from_value::<TrashArgs>(value.clone())
                .expect("legacy trash")
                .capture
                .is_none());
            assert!(serde_json::from_value::<DeletePermanentArgs>(value)
                .expect("legacy delete")
                .capture
                .is_none());
        }
    }

    #[test]
    fn safety_dialog_selection_capture_is_bounded_and_resolves_every_chosen_row() {
        let names = (0..6)
            .map(|i| format!("chosen-{i}.txt"))
            .collect::<Vec<_>>();
        let mut builder = FakeVfs::builder()
            .dir("/a")
            .file_with_content("/a/keep.bin", b"keep".to_vec());
        for name in &names {
            builder = builder.file_with_content(&format!("/a/{name}"), name.as_bytes().to_vec());
        }
        let vfs = Arc::new(builder.build());
        let mut ws = Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file")
                .session(),
        );
        let registry = build_registry().expect("registry");
        let engine = Arc::new(quickthorn_ops::Engine::new(
            vfs.clone(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine.clone());
        registry
            .dispatch(&mut ws, "select.pattern", json!({"pattern":"*.txt"}))
            .expect("chosen marks");
        let capture = safety_capture_query(&mut ws, &registry);
        let serialized = serde_json::to_string(&capture).expect("bounded capture");
        assert!(
            serialized.len() < 256,
            "capture contains only ownership: {serialized}"
        );
        for name in &names {
            assert!(!serialized.contains(name));
        }
        let args = json!({"capture":capture});
        let error = registry
            .dispatch(&mut ws, "file.delete_permanent", args.clone())
            .expect_err("confirm");
        assert!(
            matches!(error,CoreError::ConfirmationRequired { ref target,.. } if *target==format!("{} items in /a",names.len()))
        );
        cursor_to_name(&mut ws, "keep.bin");
        let mut args = args;
        args["confirmed"] = json!(true);
        registry
            .dispatch(&mut ws, "file.delete_permanent", args)
            .expect("marks win over cursor");
        until("whole chosen set", || {
            engine.jobs().iter().all(|j| j.state.is_terminal())
        });
        for name in &names {
            assert!(
                vfs.metadata(&vp(&format!("/a/{name}"))).is_err(),
                "chosen item removed"
            );
        }
        assert_eq!(
            vfs.read(&vp("/a/keep.bin"))
                .expect("cursor survives")
                .read_to_end()
                .expect("bytes"),
            b"keep"
        );
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn name_dialog_captured_rename_preserves_native_source_not_lossy_alias() {
        #[cfg(unix)]
        let native = {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(b"bad\xff.txt".to_vec())
        };
        #[cfg(windows)]
        let native = {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&[0x62, 0x61, 0x64, 0xd800, 0x2e, 0x74, 0x78, 0x74])
        };
        let raw_name = VfsName::from(native);
        let alias_name = VfsName::from(raw_name.display());
        assert_ne!(raw_name, alias_name);
        assert_eq!(raw_name.display(), alias_name.display());
        let mut raw_path = vp("/a");
        raw_path.push(raw_name.clone());
        let mut alias_path = vp("/a");
        alias_path.push(alias_name);
        let raw_size = 3;
        let alias_bytes = b"distinct alias";
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .file_named("/a", raw_name.clone(), raw_size)
                .file_with_content(&alias_path.display(), alias_bytes.to_vec())
                .file_with_content("/a/keep.txt", b"keeper".to_vec())
                .build(),
        );
        let mut ws = Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
        wait_complete(ws.active_tab().file().expect("file").session());
        let registry = build_registry().expect("registry");
        let engine = Arc::new(quickthorn_ops::Engine::new(
            vfs.clone(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine.clone());
        let window = ws.active_tab().file().expect("file").query_window(0, 3);
        let index = window
            .rows
            .iter()
            .position(|row| row.name == raw_name.display() && row.size == raw_size)
            .expect("raw row");
        let args = json!({"name":"renamed.txt","index":index,"generation":window.generation,"source_id":window.source_id,"entry_token":window.rows[index].entry_token,"pane":"left","tab":ws.active_tab().id()});
        registry
            .dispatch(&mut ws, "file.rename", args)
            .expect("registered captured rename");
        until("rename completes", || {
            engine.jobs().iter().all(|job| job.state.is_terminal())
        });
        assert_eq!(engine.jobs().len(), 1);
        assert_eq!(engine.jobs()[0].state, quickthorn_api::JobState::Completed);
        if vfs.metadata(&raw_path).is_ok() {
            assert!(
                vfs.metadata(&alias_path).is_err(),
                "the failed guard must identify the actually renamed alias"
            );
            assert_eq!(
                vfs.read(&vp("/a/renamed.txt"))
                    .expect("wrong alias destination")
                    .read_to_end()
                    .expect("bytes"),
                alias_bytes
            );
        }
        assert!(
            vfs.metadata(&raw_path).is_err(),
            "captured rename must remove the exact native source rather than its display alias"
        );
        assert_eq!(
            vfs.read(&alias_path)
                .expect("alias survives")
                .read_to_end()
                .expect("alias bytes"),
            alias_bytes
        );
        assert_eq!(
            vfs.read(&vp("/a/renamed.txt"))
                .expect("renamed native")
                .read_to_end()
                .expect("bytes"),
            vec![0; raw_size as usize]
        );
        assert_eq!(
            vfs.read(&vp("/a/keep.txt"))
                .expect("keeper")
                .read_to_end()
                .expect("bytes"),
            b"keeper"
        );
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn safety_dialog_captured_native_name_never_deletes_its_lossy_alias() {
        #[cfg(unix)]
        let native = {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(b"bad\xff.txt".to_vec())
        };
        #[cfg(windows)]
        let native = {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&[0x62, 0x61, 0x64, 0xd800, 0x2e, 0x74, 0x78, 0x74])
        };
        let raw_name = VfsName::from(native);
        let alias_name = VfsName::from(raw_name.display());
        assert_ne!(
            raw_name, alias_name,
            "native fixture must differ from display alias"
        );
        assert_eq!(raw_name.display(), alias_name.display());
        let mut raw_path = vp("/a");
        raw_path.push(raw_name.clone());
        let mut alias_path = vp("/a");
        alias_path.push(alias_name.clone());
        let raw_size = 3;
        let alias_bytes = b"alias";
        for command in ["file.trash", "file.delete_permanent"] {
            for marked in [false, true] {
                let vfs = Arc::new(
                    FakeVfs::builder()
                        .dir("/a")
                        .file_named("/a", raw_name.clone(), raw_size)
                        .file_with_content(&alias_path.display(), alias_bytes.to_vec())
                        .file_with_content("/a/keep.txt", b"keep".to_vec())
                        .build(),
                );
                let mut ws =
                    Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
                wait_complete(
                    ws.column(PaneSide::Left)
                        .active()
                        .file()
                        .expect("file")
                        .session(),
                );
                let registry = build_registry().expect("registry");
                let engine = Arc::new(quickthorn_ops::Engine::new(
                    vfs.clone(),
                    ws.job_event_sink(),
                ));
                ws.attach_engine(engine.clone());
                let window = ws
                    .column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file")
                    .session()
                    .query_window(0, 3);
                let content = window
                    .rows
                    .iter()
                    .position(|row| row.name == raw_name.display() && row.size == raw_size)
                    .expect("raw row") as u64;
                let index = ViewShape {
                    has_parent: ws
                        .column(PaneSide::Left)
                        .active()
                        .file()
                        .expect("file")
                        .has_parent(),
                }
                .to_view(content);
                registry
                    .dispatch(&mut ws, "cursor.to", json!({"index":index}))
                    .expect("raw cursor");
                if marked {
                    registry
                        .dispatch(&mut ws, "select.toggle_at", json!({"index":index}))
                        .expect("mark raw");
                }
                let capture = safety_capture_query(&mut ws, &registry);
                let mut args = json!({"capture":capture});
                assert!(matches!(
                    registry.dispatch(&mut ws, command, args.clone()),
                    Err(CoreError::ConfirmationRequired { .. })
                ));
                assert!(
                    engine.jobs().is_empty(),
                    "unconfirmed native action queues nothing"
                );
                assert_eq!(
                    vfs.read(&raw_path)
                        .expect("raw survives unconfirmed")
                        .read_to_end()
                        .expect("bytes"),
                    vec![0; raw_size as usize]
                );
                assert_eq!(
                    vfs.read(&alias_path)
                        .expect("alias survives unconfirmed")
                        .read_to_end()
                        .expect("bytes"),
                    alias_bytes
                );
                args["confirmed"] = json!(true);
                registry
                    .dispatch(&mut ws, command, args)
                    .expect("captured raw action");
                assert_eq!(engine.jobs().len(), 1);
                until("native operation", || {
                    engine.jobs().iter().all(|job| job.state.is_terminal())
                });
                assert!(vfs.metadata(&alias_path).is_ok(),"captured native operation must not remove distinct valid-UTF replacement-character alias");
                assert_eq!(
                    vfs.read(&alias_path)
                        .expect("alias remains")
                        .read_to_end()
                        .expect("bytes"),
                    alias_bytes
                );
                assert!(
                    vfs.metadata(&raw_path).is_err(),
                    "the exact native chosen path was removed"
                );
                assert_eq!(
                    vfs.read(&vp("/a/keep.txt"))
                        .expect("keep")
                        .read_to_end()
                        .expect("bytes"),
                    b"keep"
                );
            }
        }
    }

    #[test]
    fn safety_dialog_directory_context_changes_refuse_without_mutating_files() {
        for command in ["file.trash", "file.delete_permanent"] {
            for change in ["cursor", "selection", "pane", "tab", "source"] {
                let vfs = Arc::new(
                    FakeVfs::builder()
                        .dir("/a")
                        .file_with_content("/a/a.txt", b"a".to_vec())
                        .file_with_content("/a/keep.txt", b"keep".to_vec())
                        .build(),
                );
                let mut ws =
                    Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
                wait_complete(
                    ws.column(PaneSide::Left)
                        .active()
                        .file()
                        .expect("file")
                        .session(),
                );
                let registry = build_registry().expect("registry");
                let engine = Arc::new(quickthorn_ops::Engine::new(
                    vfs.clone(),
                    ws.job_event_sink(),
                ));
                ws.attach_engine(engine.clone());
                cursor_to_name(&mut ws, "a.txt");
                let capture = safety_capture_query(&mut ws, &registry);
                let args = json!({"capture": capture});
                assert!(matches!(
                    registry.dispatch(&mut ws, command, args.clone()),
                    Err(CoreError::ConfirmationRequired { .. })
                ));
                match change {
                    "cursor" => cursor_to_name(&mut ws, "keep.txt"),
                    "selection" => registry
                        .dispatch(&mut ws, "select.pattern", json!({"pattern":"keep.txt"}))
                        .expect("marks"),
                    "pane" => registry
                        .dispatch(&mut ws, "panel.switch", json!(null))
                        .expect("pane"),
                    "tab" => registry
                        .dispatch(&mut ws, "tab.new", json!(null))
                        .expect("tab"),
                    "source" => registry
                        .dispatch(&mut ws, "nav.refresh", json!(null))
                        .expect("source"),
                    _ => unreachable!(),
                }
                let mut args = args;
                args["confirmed"] = json!(true);
                assert!(
                    matches!(
                        registry.dispatch(&mut ws, command, args),
                        Err(CoreError::ContextScopeStale)
                            | Err(CoreError::CursorGenerationMismatch { .. })
                    ),
                    "{command} {change}"
                );
                assert!(engine.jobs().is_empty());
                assert_eq!(
                    vfs.read(&vp("/a/a.txt"))
                        .expect("a")
                        .read_to_end()
                        .expect("bytes"),
                    b"a"
                );
                assert_eq!(
                    vfs.read(&vp("/a/keep.txt"))
                        .expect("keep")
                        .read_to_end()
                        .expect("bytes"),
                    b"keep"
                );
            }
        }
    }

    #[test]
    fn name_dialog_find_capture_rejects_malformed_and_mixed_directory_identity() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .dir("/hits")
                .file_with_content("/a/keep.txt", b"keep".to_vec())
                .file_with_content("/hits/one.hit", b"hit".to_vec())
                .build(),
        );
        let mut ws = Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
        wait_complete(ws.active_tab().file().expect("file").session());
        let registry = build_registry().expect("registry");
        let engine = Arc::new(quickthorn_ops::Engine::new(
            vfs.clone(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine.clone());
        cursor_to_name(&mut ws, "keep.txt");
        let directory = safety_capture_query(&mut ws, &registry);
        registry
            .dispatch(
                &mut ws,
                "find.start",
                json!({"name":"*.hit","root":"/hits"}),
            )
            .expect("find");
        until("find", || ws.find_session().expect("find").is_complete());
        registry
            .dispatch(&mut ws, "find.feed_to_listbox", json!(null))
            .expect("feed");
        let capture = safety_capture_query(&mut ws, &registry);
        for value in [json!(null), json!({}), json!({"source":{"kind":"unknown"}})] {
            assert!(matches!(
                registry.dispatch(
                    &mut ws,
                    "file.rename",
                    json!({"name":"renamed.hit","find_capture":value})
                ),
                Err(CoreError::InvalidArguments { .. })
            ));
        }
        for args in [
            json!({"name":"renamed.hit","find_capture":directory}),
            json!({"name":"renamed.hit","find_capture":capture,"index":0}),
            json!({"name":"renamed.hit","index":0}),
        ] {
            assert!(matches!(
                registry.dispatch(&mut ws, "file.rename", args),
                Err(CoreError::ContextScopeStale)
            ));
        }
        assert!(engine.jobs().is_empty());
        assert_eq!(
            vfs.read(&vp("/hits/one.hit"))
                .expect("hit")
                .read_to_end()
                .expect("bytes"),
            b"hit"
        );
        assert_eq!(
            vfs.read(&vp("/a/keep.txt"))
                .expect("keep")
                .read_to_end()
                .expect("bytes"),
            b"keep"
        );
    }

    #[test]
    fn safety_dialog_find_capture_uses_exact_hit_preserves_marks_and_refuses_changed_owner() {
        for command in ["file.trash", "file.delete_permanent"] {
            for change in ["none", "hit", "session", "cancel", "close"] {
                let vfs = Arc::new(
                    FakeVfs::builder()
                        .dir("/a")
                        .dir("/hits")
                        .file_with_content("/a/keep.txt", b"keep".to_vec())
                        .file_with_content("/hits/a.txt", b"hit-a".to_vec())
                        .file_with_content("/hits/b.txt", b"hit-b".to_vec())
                        .build(),
                );
                let mut ws =
                    Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
                wait_complete(
                    ws.column(PaneSide::Left)
                        .active()
                        .file()
                        .expect("file")
                        .session(),
                );
                let registry = build_registry().expect("registry");
                let engine = Arc::new(quickthorn_ops::Engine::new(
                    vfs.clone(),
                    ws.job_event_sink(),
                ));
                ws.attach_engine(engine.clone());
                cursor_to_name(&mut ws, "keep.txt");
                registry
                    .dispatch(&mut ws, "select.toggle", json!(null))
                    .expect("mark underlying");
                let marks = ws
                    .column(PaneSide::Left)
                    .active()
                    .file()
                    .expect("file")
                    .selection()
                    .clone();
                registry
                    .dispatch(
                        &mut ws,
                        "find.start",
                        json!({"name":"*.txt", "root":"/hits"}),
                    )
                    .expect("find");
                until("find", || ws.find_session().expect("find").is_complete());
                registry
                    .dispatch(&mut ws, "find.feed_to_listbox", json!(null))
                    .expect("feed");
                let hit = ws.active_find_cursor_hit().expect("fed").expect("hit");
                let capture = safety_capture_query(&mut ws, &registry);
                assert!(matches!(
                    capture.source,
                    quickthorn_api::ChosenSource::Find { .. }
                ));
                let args = json!({"capture": capture});
                let error = registry
                    .dispatch(&mut ws, command, args.clone())
                    .expect_err("confirm exact hit");
                assert!(
                    matches!(error, CoreError::ConfirmationRequired { ref target, .. } if *target == hit.path.display())
                );
                if command == "file.trash" {
                    assert!(
                        matches!(error, CoreError::ConfirmationRequired { subject: ConfirmationSubject::TrashPermanentFallback(ref paths), .. } if *paths == hit.path.display())
                    );
                }
                match change {
                    "hit" => registry
                        .dispatch(&mut ws, "cursor.down", json!(null))
                        .expect("other hit"),
                    "session" => registry
                        .dispatch(
                            &mut ws,
                            "find.start",
                            json!({"name":"b.txt", "root":"/hits"}),
                        )
                        .expect("new find"),
                    "cancel" => registry
                        .dispatch(&mut ws, "find.cancel", json!(null))
                        .expect("cancel find"),
                    "close" => registry
                        .dispatch(&mut ws, "find.close_results", json!(null))
                        .expect("close overlay"),
                    _ => {}
                }
                let mut args = args;
                args["confirmed"] = json!(true);
                let result = registry.dispatch(&mut ws, command, args);
                if change == "none" {
                    result.expect("current stable hit succeeds");
                    assert_eq!(engine.jobs().len(), 1);
                    until("hit operation", || {
                        engine.jobs().iter().all(|j| j.state.is_terminal())
                    });
                    assert!(
                        vfs.metadata(&hit.path).is_err(),
                        "exact full hit path removed"
                    );
                    let other = if hit.path == vp("/hits/a.txt") {
                        ("/hits/b.txt", b"hit-b")
                    } else {
                        ("/hits/a.txt", b"hit-a")
                    };
                    assert_eq!(
                        vfs.read(&vp(other.0))
                            .expect("other hit")
                            .read_to_end()
                            .expect("bytes"),
                        other.1
                    );
                } else {
                    assert!(
                        matches!(result, Err(CoreError::ContextScopeStale)),
                        "{command} {change}: {result:?}"
                    );
                    assert!(engine.jobs().is_empty());
                    assert_eq!(
                        vfs.read(&vp("/hits/a.txt"))
                            .expect("a survives")
                            .read_to_end()
                            .expect("bytes"),
                        b"hit-a"
                    );
                    assert_eq!(
                        vfs.read(&vp("/hits/b.txt"))
                            .expect("b survives")
                            .read_to_end()
                            .expect("bytes"),
                        b"hit-b"
                    );
                }
                assert_eq!(
                    ws.column(PaneSide::Left)
                        .active()
                        .file()
                        .expect("file")
                        .selection(),
                    &marks
                );
                assert_eq!(
                    vfs.read(&vp("/a/keep.txt"))
                        .expect("underlying keep")
                        .read_to_end()
                        .expect("bytes"),
                    b"keep"
                );
            }
        }
    }

    /// Task 4.1: the watch replacement lands after frontend validation but
    /// before registered rename takes the table lock. Outer locking alone
    /// cannot protect the row; the complete RenameArgs identity must refuse.
    #[test]
    fn name_dialog_rename_refuses_late_watch_slot_replacement() {
        use quickthorn_api::{ApiErrorKind, Command, Query, QueryResult};
        use quickthorn_vfs::{DeleteMode, RenameOptions, WatchEvent, WatchEventKind};
        use std::sync::atomic::{AtomicBool, Ordering};

        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .file_with_content("/a/a.txt", b"old".to_vec())
                .file_with_content("/a/keep.txt", b"keep".to_vec())
                .file_with_content("/donor", b"new".to_vec())
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let mut ws = Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace");
        let tab = ws.column(PaneSide::Left).active().id();
        wait_complete(
            ws.find_tab(tab)
                .expect("tab")
                .file()
                .expect("file")
                .session(),
        );
        let registry = build_registry().expect("registry");
        let keymap = crate::default_keymap().expect("keymap");
        let engine = Arc::new(quickthorn_ops::Engine::new(
            vfs.clone(),
            ws.job_event_sink(),
        ));
        ws.attach_engine(engine);
        let session = ws
            .find_tab(tab)
            .expect("tab")
            .file()
            .expect("file")
            .session();
        let before = session.query_window_with_ids(0, 2, None).0;
        let content = before
            .rows
            .iter()
            .position(|row| row.name == "a.txt")
            .expect("a.txt") as u64;
        let token = before.rows[content as usize]
            .entry_token
            .clone()
            .expect("token");
        let index = ViewShape {
            has_parent: ws
                .find_tab(tab)
                .expect("tab")
                .file()
                .expect("file")
                .has_parent(),
        }
        .to_view(content);
        let (old_ids, epoch) = session.resolve_basenames(&["a.txt"]);
        let validation = crate::handle_query(
            Some(&mut ws),
            &registry,
            &keymap,
            Query::RenameTargetValidate {
                tab,
                index,
                generation: before.generation,
                source_id: before.source_id,
                entry_token: token.clone(),
            },
        )
        .expect("frontend validation");
        assert!(matches!(validation, QueryResult::RenameTarget(ref target) if target.same_object));

        let fired = Arc::new(AtomicBool::new(false));
        let hook_fired = fired.clone();
        let hook_vfs = vfs.clone();
        crate::session::arm_view_resolve_interleave(move |session| {
            hook_fired.store(true, Ordering::SeqCst);
            hook_vfs
                .delete(&vp("/a/a.txt"), DeleteMode::Single)
                .expect("delete old");
            script.emit(WatchEvent {
                path: vp("/a/a.txt"),
                kind: WatchEventKind::Deleted,
            });
            until("delete batch", || session.query_window(0, 2).total == 1);
            hook_vfs
                .rename(&vp("/donor"), &vp("/a/a.txt"), RenameOptions::default())
                .expect("replace");
            script.emit(WatchEvent {
                path: vp("/a/a.txt"),
                kind: WatchEventKind::Created,
            });
            until("replacement batch", || {
                session.query_window(0, 2).total == 2
            });
            let after = session.query_window_with_ids(0, 2, None).0;
            let (new_ids, new_epoch) = session.resolve_basenames(&["a.txt"]);
            assert_eq!(new_ids, old_ids, "the deleted slot was really recycled");
            assert_eq!(
                new_epoch, epoch,
                "ordinary watch batches keep enumeration epoch"
            );
            assert_ne!(after.generation, before.generation);
            let replacement = after
                .rows
                .iter()
                .find(|row| row.name == "a.txt")
                .expect("replacement");
            assert_ne!(replacement.entry_token.as_deref(), Some(token.as_str()));
        });
        let args = json!({"name": "renamed.txt", "pane": "left", "tab": tab, "index": index,
            "generation": before.generation, "source_id": before.source_id,
            "entry_token": before.rows[content as usize].entry_token});
        let error = crate::handle_command(
            &mut ws,
            &registry,
            Command::Execute {
                binding_chord: None,
                id: "file.rename".into(),
                args,
            },
        )
        .expect_err("late replacement must refuse");
        assert!(
            fired.load(Ordering::SeqCst),
            "actual rename resolution hook ran"
        );
        assert!(
            matches!(
                error.kind,
                ApiErrorKind::CursorGenerationMismatch { .. } | ApiErrorKind::ContextScopeStale
            ),
            "{error:?}"
        );
        assert!(
            ws.engine().expect("engine").jobs().is_empty(),
            "no rename queued"
        );
        assert_eq!(
            vfs.read(&vp("/a/a.txt"))
                .expect("replacement survives")
                .read_to_end()
                .expect("bytes"),
            b"new"
        );
        assert_eq!(
            vfs.read(&vp("/a/keep.txt"))
                .expect("keep")
                .read_to_end()
                .expect("bytes"),
            b"keep"
        );
        assert!(vfs.metadata(&vp("/a/renamed.txt")).is_err());
    }

    /// Mount `vfs` at the root, keeping the caller's handle on the concrete
    /// [`FakeVfs`] so a test can change the tree *behind the workspace's
    /// back* (the whole point of a `Rescan` fixture) and drive its watch
    /// script.
    fn mounts_shared(vfs: &Arc<FakeVfs>) -> MountTable {
        let mut table = MountTable::new();
        table.mount(
            VPath::from_segments(Vec::new()),
            Arc::clone(vfs) as Arc<dyn quickthorn_vfs::VfsProvider + Send + Sync>,
        );
        table
    }

    /// Poll `predicate` until it holds, failing (rather than hanging) at the
    /// deadline. Waits on WORK — the epoch actually advancing — not on a
    /// fixed sleep (`AGENTS.md`).
    fn until(what: &str, mut predicate: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !predicate() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::yield_now();
        }
    }

    /// F60 / ADR-0011, at the resolvers themselves: between a `Rescan`
    /// landing and the next cursor/selection command, the tab still holds
    /// ids from the superseded enumeration — and `EntryId` is a bare slot
    /// index, so those ids do not fail, they ALIAS.
    ///
    /// The fixture is built to discriminate: `aaa` is created directly
    /// through the provider so it sorts FIRST in enumeration order, which
    /// shifts every subsequent id by one. The id the cursor and the
    /// selection held (`c.txt`) therefore names `b.txt` after the rescan —
    /// asserted below, so a future edit that makes the aliased entry
    /// coincidentally the same file fails here instead of quietly turning
    /// the rest of this test into a tautology.
    #[test]
    fn target_resolution_refuses_ids_from_a_superseded_enumeration() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/b.txt", 1)
                .file("/a/c.txt", 1)
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let mut ws =
            Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        cursor_to_name(&mut ws, "c.txt");
        ws.toggle_selection().expect("select c.txt");
        let stale = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .cursor()
            .expect("the cursor must be on c.txt");
        assert_eq!(
            ws.chosen_paths().expect("c.txt resolves before the rescan"),
            vec![vp("/a/c.txt")],
            "fixture assumption: the chosen entry is c.txt before the rescan"
        );

        // Behind the workspace's back — the entry sorts before both files,
        // so the rebuilt table hands every later entry a lower-by-one id.
        vfs.mkdir(&vp("/a/aaa")).expect("mkdir must succeed");
        script.emit(quickthorn_vfs::WatchEvent {
            path: vp("/a"),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        until("the rescan to re-enumerate the tab", || {
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .enumeration_epoch()
                > 0
        });

        // The fixture discriminates: the id survives, and it now names a
        // DIFFERENT file. A resolver that reads it gets b.txt — a file the
        // user never chose.
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .entry(stale)
                .map(|row| row.name),
            Some("b.txt".to_owned()),
            "fixture must discriminate: the id the cursor held must name a \
             different file after the rescan, or this test would pass against \
             the aliasing bug"
        );

        let chosen = ws.chosen_paths();
        assert!(
            matches!(chosen, Err(CoreError::NothingChosen)),
            "chosen_paths must refuse ids from a superseded enumeration, got \
             {chosen:?} — resolving them names b.txt, which nobody chose"
        );
        let cursor = ws.cursor_path();
        assert!(
            matches!(cursor, Err(CoreError::NothingChosen)),
            "cursor_path must refuse ids from a superseded enumeration, got \
             {cursor:?}"
        );

        // The refusal is a read-only comparison: clearing stays lazy, on the
        // next command that takes the mutable path (`active_tab_mut`).
        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .cursor(),
            Some(stale),
            "the resolvers must refuse WITHOUT mutating — the lazy clear is \
             still what clears"
        );
    }

    /// Review finding: `nav.enter` resolves its target through
    /// `navigation.rs`'s `cursor_target`, which read the cursor id raw. The
    /// same aliasing, one command over: the user presses Enter on `zzz` and
    /// Quickthorn walks into a directory they never picked.
    ///
    /// Both directories exist in both enumerations, so "it did not navigate"
    /// cannot be an artifact of the target having vanished — the aliased
    /// target `mmm` is right there and reachable, which is precisely why
    /// resolving the stale id would succeed.
    #[test]
    fn nav_enter_refuses_a_cursor_id_from_a_superseded_enumeration() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .dir("/a/mmm")
                .dir("/a/zzz")
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let mut ws =
            Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        cursor_to_name(&mut ws, "zzz");
        let stale = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .cursor()
            .expect("the cursor must be on zzz");

        vfs.mkdir(&vp("/a/aaa")).expect("mkdir must succeed");
        script.emit(quickthorn_vfs::WatchEvent {
            path: vp("/a"),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        until("the rescan to re-enumerate the tab", || {
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .enumeration_epoch()
                > 0
        });
        let aliased = ws
            .column(PaneSide::Left)
            .active()
            .file()
            .expect("file fixture")
            .session()
            .entry(stale)
            .map(|row| row.name);
        assert_eq!(
            aliased.as_deref(),
            Some("mmm"),
            "fixture must discriminate: the stale cursor id must name a \
             different directory after the rescan"
        );

        ws.enter().expect("nav.enter must not error");

        assert_eq!(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/a"),
            "nav.enter must be a no-op on a superseded cursor id, not a walk \
             into `/a/mmm` — the directory the stale id now names"
        );
    }

    /// The shape the review flagged: `nav.open_in_other_pane` reads the
    /// **inactive** pane's cursor, so a guard scoped to
    /// `Workspace::active_side()` could not have covered it. This pins that
    /// the check lives on `Tab` — pass it by making the stale tab the one
    /// that is NOT active.
    #[test]
    fn nav_open_in_other_pane_refuses_a_superseded_cursor_in_the_inactive_pane() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .dir("/a/mmm")
                .dir("/a/zzz")
                .dir("/b")
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let mut ws =
            Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/b")).expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        // Cursor into the LEFT pane, then make RIGHT active: left is now the
        // source `open_in_other_pane` reads, and it is not the active side.
        cursor_to_name(&mut ws, "zzz");
        ws.set_active_side(PaneSide::Right);
        assert_eq!(ws.active_side(), PaneSide::Right);

        vfs.mkdir(&vp("/a/aaa")).expect("mkdir must succeed");
        script.emit(quickthorn_vfs::WatchEvent {
            path: vp("/a"),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        until("the rescan to re-enumerate the left tab", || {
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .enumeration_epoch()
                > 0
        });

        ws.open_in_other_pane(PaneSide::Right)
            .expect("nav.open_in_other_pane must not error");

        assert_eq!(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .path(),
            &vp("/b"),
            "the target pane must not be walked into a directory resolved \
             from the INACTIVE pane's superseded cursor id"
        );
    }

    /// The other half of the same rule: once a cursor command has run, the
    /// tab has reconciled and resolution works normally again. The refusal
    /// must be transient — a pane that stayed dead until navigation would be
    /// a worse bug than the one being fixed.
    #[test]
    fn resolution_recovers_once_a_cursor_command_reconciles_the_tab() {
        // Guards the epoch path a rescan no longer takes (2026-11-17 reconcile).
        crate::session::use_superseding_rescans_on_this_thread();
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/a")
                .file("/a/b.txt", 1)
                .file("/a/c.txt", 1)
                .build(),
        );
        let script = vfs.watch_script(&vp("/a"));
        let mut ws =
            Workspace::new(mounts_shared(&vfs), vp("/a"), vp("/a")).expect("workspace must open");
        wait_complete(
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );
        wait_complete(
            ws.column(PaneSide::Right)
                .active()
                .file()
                .expect("file fixture")
                .session(),
        );

        cursor_to_name(&mut ws, "c.txt");
        vfs.mkdir(&vp("/a/aaa")).expect("mkdir must succeed");
        script.emit(quickthorn_vfs::WatchEvent {
            path: vp("/a"),
            kind: quickthorn_vfs::WatchEventKind::Rescan,
        });
        until("the rescan to re-enumerate the tab", || {
            ws.column(PaneSide::Left)
                .active()
                .file()
                .expect("file fixture")
                .session()
                .enumeration_epoch()
                > 0
        });
        // Not a mere precondition — half the subject. "The refusal is
        // transient" is only a claim about anything if the refusal happened,
        // and with the guard removed this is the line that fails: recovery
        // itself passes trivially when nothing ever refused, so this test
        // cannot be tightened to fail later instead.
        assert!(
            ws.cursor_path().is_err(),
            "the guard must engage before recovery means anything — a passing \
             recovery with no refusal proves nothing"
        );

        cursor_to_name_through_commands(&mut ws, "c.txt");

        assert_eq!(
            ws.cursor_path()
                .expect("a landed cursor must resolve again"),
            vp("/a/c.txt"),
            "after a cursor command reconciles the tab, resolution must name \
             the entry the cursor is actually on"
        );
    }

    /// Put the cursor on `name` the way a keystroke does — through
    /// `Workspace::cursor_to`, which takes the mutable path and therefore
    /// reconciles the tab. Deliberately NOT `cursor_to_name` below, which
    /// writes the cursor field directly and would skip reconciliation.
    fn cursor_to_name_through_commands(ws: &mut Workspace, name: &str) {
        let tab = ws.column(PaneSide::Left).active();
        let total = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, u32::MAX)
            .total;
        let index = (0..total)
            .find(|i| {
                tab.file()
                    .expect("file fixture")
                    .session()
                    .id_at(*i)
                    .and_then(|id| tab.file().expect("file fixture").session().entry(id))
                    .map(|row| row.name)
                    .as_deref()
                    == Some(name)
            })
            .unwrap_or_else(|| panic!("`{name}` must be in the view"));
        let view = ViewShape {
            has_parent: tab.file().expect("file fixture").has_parent(),
        }
        .to_view(index);
        ws.cursor_to(view).expect("cursor.to must succeed");
    }

    /// Set the cursor onto the entry called `name` directly (no
    /// reconciliation) — the fixture step, so the state under test is
    /// "ids held across a rescan", not "ids a command just landed".
    fn cursor_to_name(ws: &mut Workspace, name: &str) {
        let tab = ws.column(PaneSide::Left).active();
        let total = tab
            .file()
            .expect("file fixture")
            .session()
            .query_window(0, u32::MAX)
            .total;
        for i in 0..total {
            if let Some(id) = tab.file().expect("file fixture").session().id_at(i) {
                if tab
                    .file()
                    .expect("file fixture")
                    .session()
                    .entry(id)
                    .map(|r| r.name)
                    .as_deref()
                    == Some(name)
                {
                    ws.column_mut(PaneSide::Left)
                        .active_mut()
                        .file_mut()
                        .expect("file fixture")
                        .set_cursor(Some(id));
                    return;
                }
            }
        }
        panic!("`{name}` must be in the view");
    }

    #[test]
    fn dispatching_tab_activate_selects_opaque_id_owner_and_rejects_unknown_ids() {
        let registry = build_registry().expect("registry must build");
        let vfs = FakeVfs::builder().dir("/a").build();
        let mut ws = workspace(vfs, "/a", "/a");
        ws.new_tab(PaneSide::Right).expect("seed right tab");
        let target = ws.column(PaneSide::Right).tab(0).expect("right tab 0").id();
        ws.set_active_side(PaneSide::Left);

        registry
            .dispatch(&mut ws, "tab.activate", json!({ "tab": target.get() }))
            .expect("tab.activate dispatch must succeed");
        assert_eq!(ws.active_side(), PaneSide::Right);
        assert_eq!(ws.column(PaneSide::Right).active().id(), target);

        let unknown_raw = [PaneSide::Left, PaneSide::Right]
            .into_iter()
            .flat_map(|side| ws.column(side).tabs().iter().map(|tab| tab.id().get()))
            .max()
            .expect("workspace has tabs")
            + 1;
        let side_before = ws.active_side();
        let indices_before = [
            ws.column(PaneSide::Left).active_index(),
            ws.column(PaneSide::Right).active_index(),
        ];
        let err = registry
            .dispatch(&mut ws, "tab.activate", json!({ "tab": unknown_raw }))
            .expect_err("unknown id must fail through the shipping registry");
        assert!(matches!(err, CoreError::UnknownTab(id) if id == unknown_raw));
        assert_eq!(ws.active_side(), side_before);
        assert_eq!(
            [
                ws.column(PaneSide::Left).active_index(),
                ws.column(PaneSide::Right).active_index(),
            ],
            indices_before
        );
    }
}
