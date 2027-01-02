//! The pre-scan: turning a request into an ordered list of items.
//!
//! Runs before a job starts, and answers two questions the runner should not
//! have to: **what** will this touch, in **what order**, and what is already
//! sitting where it would land.
//!
//! # What the scan is not
//!
//! It is not authority. Between the scan and the write, another process — or
//! another Quickthorn job — can create the destination the scan found free. So the
//! collisions recorded here are an *optimisation*: they let a frontend resolve
//! most decisions up front instead of parking once per file. The runner checks
//! again at write time regardless, and a design that trusted this snapshot
//! would be a time-of-check-to-time-of-use hole with a user's file on the far
//! side of it.
//!
//! # Symlinks are never walked through
//!
//! Recursion happens only into [`FileType::Dir`], never into a symlink that
//! points at one. For a delete that is not a nicety: walking a symlinked
//! directory would remove the contents of whatever it aimed at, somewhere
//! else entirely on the disk. It also makes symlink cycles a non-issue rather
//! than a depth limit.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;

use quickthorn_api::TransferOperation;
use quickthorn_vfs::name::BasenameExclusions;
use quickthorn_vfs::{FileType, ListOptions, VPath, VfsName, VfsProvider};

use crate::error::{OpsError, Result};
use crate::job::{
    Collision, FilterCounts, JobRequest, JobSpec, LocalFilePayload, MoveLeafKind, Plan, PlanItem,
    ScanError, TransferFilter, TrashRestoreDestination,
};

pub(crate) fn validate_transfer_children(
    provider: &dyn VfsProvider,
    parent: &VPath,
    names: &[VfsName],
) -> Result<()> {
    #[cfg(windows)]
    let mut native_syntax = false;
    if names.is_empty() {
        return Err(OpsError::InvalidRequest {
            message: "captured sources must not be empty".into(),
        });
    }
    for name in names {
        if !crate::job::valid_transfer_leaf(name.as_os_str()) {
            return Err(OpsError::InvalidRequest {
                message: "captured sources must be individual native entry names".into(),
            });
        }
        #[cfg(windows)]
        {
            let bytes = name.as_os_str().as_encoded_bytes();
            native_syntax |= bytes.contains(&b'\\') || bytes.contains(&b':');
        }
    }
    #[cfg(windows)]
    if native_syntax
        && !matches!(
            provider.project_os_path(parent),
            Err(quickthorn_vfs::VfsError::Unsupported { .. })
        )
    {
        return Err(OpsError::InvalidRequest {
            message: "native Windows child names cannot contain drive or path syntax".into(),
        });
    }
    #[cfg(not(windows))]
    let _ = (provider, parent);
    Ok(())
}

/// Build the plan for `spec` by walking the filesystem through `provider`.
///
/// # Errors
///
/// [`OpsError::InvalidRequest`] when the request cannot mean anything — an
/// empty source list, a destination that is not an existing directory, or a
/// pack destination whose extension is not a packable archive format.
/// Everything else that goes wrong on a *particular* path is recorded as a
/// [`ScanError`] and the scan carries on, because one unreadable subdirectory
/// must not stop a job from planning the other four hundred entries.
pub fn scan(provider: &dyn VfsProvider, spec: &JobSpec) -> Result<Plan> {
    scan_until(provider, spec, &|| false)
}

/// [`scan`], giving up early once `stop` answers true — the walk of a large
/// tree can take minutes, and a paused or cancelled job must not wait it out.
/// A stopped scan returns whatever it had; the caller discards it.
pub fn scan_until(
    provider: &dyn VfsProvider,
    spec: &JobSpec,
    stop: &dyn Fn() -> bool,
) -> Result<Plan> {
    scan_until_inner(provider, None, spec, stop, None)
}

/// [`scan_until`] for `Sync` providers (e.g. [`crate::Engine`]), enumerating
/// multi-directory copy and delete levels in parallel up to
/// `provider.parallel_items().min(8)` while producing bit-for-bit identical
/// output to [`scan_until`].
pub(crate) fn scan_until_sync(
    provider: &(dyn VfsProvider + Send + Sync),
    spec: &JobSpec,
    stop: &(dyn Fn() -> bool + Sync),
) -> Result<Plan> {
    scan_until_inner(provider, Some(provider), spec, stop, Some(stop))
}

fn scan_until_inner(
    provider: &dyn VfsProvider,
    sync_provider: Option<&(dyn VfsProvider + Send + Sync)>,
    spec: &JobSpec,
    stop: &dyn Fn() -> bool,
    sync_stop: Option<&(dyn Fn() -> bool + Sync)>,
) -> Result<Plan> {
    if let Some(filter) = spec
        .transfer_options
        .filter
        .as_ref()
        .filter(|filter| filter.is_active())
    {
        if let Some(plan) = scan_filtered(provider, &spec.request, filter, stop)? {
            return Ok(plan);
        }
    }
    let mut items = Vec::new();
    let mut errors = Vec::new();

    match &spec.request {
        JobRequest::TransferChildren {
            operation,
            parent,
            names,
            destination,
        } => {
            validate_transfer_children(provider, parent, names)?;
            let sources = names
                .iter()
                .map(|name| {
                    let mut path = parent.clone();
                    path.push(name.clone());
                    path
                })
                .collect();
            let request = match operation {
                quickthorn_api::TransferOperation::Copy => JobRequest::Copy {
                    sources,
                    destination: destination.clone(),
                },
                quickthorn_api::TransferOperation::Move => JobRequest::Move {
                    sources,
                    destination: destination.clone(),
                },
            };
            return scan_until_inner(
                provider,
                sync_provider,
                &JobSpec {
                    request,
                    conflict_policy: spec.conflict_policy,
                    error_policy: spec.error_policy,
                    retry_of: spec.retry_of,
                    pack_encryption: None,
                    pack_no_compression: false,
                    transfer_options: spec.transfer_options.clone(),
                    read_only_policy: spec.read_only_policy,
                },
                stop,
                sync_stop,
            );
        }
        JobRequest::Copy {
            sources,
            destination,
        } => {
            require_sources(sources)?;
            require_directory(provider, destination)?;
            let mut known = KnownEntries::for_sources(provider, sources, destination);
            for group in planned_together(sources) {
                let mut roots = Vec::with_capacity(group.len());
                for source in group {
                    let Some(target) = child_of(destination, source) else {
                        errors.push(ScanError {
                            path: source.clone(),
                            error: quickthorn_vfs::VfsError::InvalidInput {
                                message: "a provider root cannot be copied by name".to_owned(),
                            },
                        });
                        continue;
                    };
                    let known = Known {
                        meta: known.source(provider, source),
                        occupant: known.destination(&target),
                    };
                    roots.push((source.clone(), target, known));
                }
                scan_copies(
                    provider,
                    sync_provider,
                    roots,
                    stop,
                    sync_stop,
                    &mut items,
                    &mut errors,
                );
            }
        }
        JobRequest::Move {
            sources,
            destination,
        } => {
            require_sources(sources)?;
            require_directory(provider, destination)?;
            let mut known = KnownEntries::for_sources(provider, sources, destination);
            // A rename between two drives always fails, and each item would
            // then become its own small copy and delete. Known beforehand, the
            // items share them. A verified move stays one by one: there each
            // file's removal answers to its own copy.
            let between_drives = !spec.transfer_options.verify
                && planned_together(sources).len() == 1
                && sources.len() > 1
                && provider.different_link_volumes(destination, &sources[0]);
            let first = items.len();
            for source in sources {
                if stop() {
                    break;
                }
                scan_move(
                    provider,
                    source,
                    destination,
                    &mut known,
                    &mut items,
                    &mut errors,
                );
            }
            if between_drives {
                let moves = items.split_off(first);
                let mut shared = MoveSteps::default();
                let mut removals = Vec::new();
                for group in moves.chunks(MOVED_FOLDERS_READ_TOGETHER) {
                    let folders: Vec<VPath> = group
                        .iter()
                        .filter(|item| item.is_directory_step() && item.collision().is_none())
                        .filter_map(|item| item.source().cloned())
                        .collect();
                    let listed =
                        read_children_level(provider, sync_provider, &folders, stop, sync_stop);
                    let mut listed: HashMap<VPath, ListedDir> =
                        folders.into_iter().zip(listed).collect();
                    for item in group {
                        // What meets something at the target, or cannot be
                        // read, stays a move: running it asks or reports.
                        let steps = item
                            .source()
                            .filter(|_| item.collision().is_none() && !stop())
                            .and_then(|source| {
                                move_steps(
                                    provider,
                                    sync_provider,
                                    source,
                                    item.target(),
                                    Some((item, listed.remove(source))),
                                    MoveBy::Copy,
                                    stop,
                                    sync_stop,
                                )
                                .ok()
                            });
                        let Some(steps) = steps else {
                            items.push(item.clone());
                            continue;
                        };
                        shared.append(steps);
                        if shared.is_full() {
                            std::mem::take(&mut shared).add_to(&mut items, &mut removals);
                        }
                    }
                }
                shared.add_to(&mut items, &mut removals);
                items.append(&mut removals);
            } else {
                // Folders that meet one of the same name are merged together, so
                // that their files share groups too.
                let mut merges = MoveSteps::default();
                items.retain(|item| {
                    let steps = item
                        .source()
                        .filter(|source| {
                            // One that stays where it is does not merge with itself.
                            item.merges_folder() && *source != item.target() && !stop()
                        })
                        .and_then(|source| {
                            merge_by_name(
                                provider,
                                sync_provider,
                                source,
                                item.target(),
                                stop,
                                sync_stop,
                            )
                        });
                    // One that cannot be read stays a move: running it reports.
                    match steps {
                        Some(Ok(steps)) => {
                            merges.append(steps);
                            false
                        }
                        _ => true,
                    }
                });
                items.append(&mut merges.into_items());
            }
        }
        JobRequest::CopyTo { source, target } => scan_exact_transfer(
            provider,
            sync_provider,
            TransferOperation::Copy,
            (source, target),
            stop,
            sync_stop,
            &mut items,
            &mut errors,
        )?,
        JobRequest::MoveTo { source, target } => scan_exact_transfer(
            provider,
            sync_provider,
            TransferOperation::Move,
            (source, target),
            stop,
            sync_stop,
            &mut items,
            &mut errors,
        )?,
        JobRequest::TransferPairs { op, pairs } => {
            require_sources(pairs)?;
            for (source, target) in pairs {
                if stop() {
                    break;
                }
                // Retry requests enter the engine directly, outside the transfer dialog.
                let source_segments = source.segments();
                let target_segments = target.segments();
                let insensitive = provider.case_insensitive_names(source);
                if target_segments.len() >= source_segments.len()
                    && source_segments
                        .iter()
                        .zip(target_segments)
                        .all(|(from, to)| {
                            from == to
                                || (insensitive
                                    && from.as_os_str().eq_ignore_ascii_case(to.as_os_str()))
                        })
                {
                    return Err(OpsError::InvalidRequest {
                        message: format!(
                            "exact target {} is the source or inside it",
                            target.display()
                        ),
                    });
                }
                scan_exact_transfer(
                    provider,
                    sync_provider,
                    *op,
                    (source, target),
                    stop,
                    sync_stop,
                    &mut items,
                    &mut errors,
                )?;
            }
        }
        JobRequest::Delete { targets, recursive } => {
            require_sources(targets)?;
            let mut known = KnownEntries::for_targets(targets);
            for group in planned_together(targets) {
                let roots = group
                    .iter()
                    .map(|target| (target.clone(), known.source(provider, target)))
                    .collect();
                scan_delete(
                    provider,
                    sync_provider,
                    roots,
                    *recursive,
                    stop,
                    sync_stop,
                    &mut items,
                    &mut errors,
                );
            }
        }
        JobRequest::DeleteChildren {
            parent,
            names,
            recursive,
        } => {
            validate_transfer_children(provider, parent, names)?;
            let known_entries = if names.len() >= LISTING_BATCH_MIN {
                list_by_name(provider, parent)
            } else {
                None
            };
            let parent_segs = parent.segments();
            let mut roots = Vec::with_capacity(names.len());
            for name in names.iter() {
                let mut segments = Vec::with_capacity(parent_segs.len() + 1);
                segments.extend_from_slice(parent_segs);
                segments.push(name.clone());
                let target = VPath::from_segments(segments);
                let known_meta = known_entries
                    .as_ref()
                    .and_then(|map| map.get(name.as_os_str()))
                    .cloned();
                roots.push((target, known_meta));
            }
            scan_delete(
                provider,
                sync_provider,
                roots,
                *recursive,
                stop,
                sync_stop,
                &mut items,
                &mut errors,
            );
        }
        JobRequest::Trash { targets } => {
            require_sources(targets)?;
            let mut known = KnownEntries::for_targets(targets);
            for target in targets {
                if stop() {
                    break;
                }
                let known_meta = known.source(provider, target);
                scan_trash(provider, target, known_meta, &mut items, &mut errors);
            }
        }
        JobRequest::TrashChildren { parent, names } => {
            validate_transfer_children(provider, parent, names)?;
            let known_entries = if names.len() >= LISTING_BATCH_MIN {
                list_by_name(provider, parent)
            } else {
                None
            };
            let parent_segs = parent.segments();
            for name in names.iter() {
                if stop() {
                    break;
                }
                let mut segments = Vec::with_capacity(parent_segs.len() + 1);
                segments.extend_from_slice(parent_segs);
                segments.push(name.clone());
                let target = VPath::from_segments(segments);
                let known_meta = known_entries
                    .as_ref()
                    .and_then(|map| map.get(name.as_os_str()))
                    .cloned();
                scan_trash(provider, &target, known_meta, &mut items, &mut errors);
            }
        }
        JobRequest::TrashRestore {
            items: refs,
            destination,
        } => {
            if refs.is_empty() {
                return Err(OpsError::InvalidRequest {
                    message: "a trash restore job needs at least one item".to_owned(),
                });
            }
            if matches!(
                spec.conflict_policy,
                quickthorn_api::ConflictPolicy::Overwrite
                    | quickthorn_api::ConflictPolicy::OverwriteOlder
            ) {
                return Err(OpsError::InvalidRequest {
                    message: "Restoring from Trash never overwrites an existing entry".to_owned(),
                });
            }
            let dest_dir = match destination {
                TrashRestoreDestination::OriginalPath => None,
                TrashRestoreDestination::Folder(dir) => {
                    require_directory(provider, dir)?;
                    provider.to_os_path(dir).map_err(|err| match err {
                        quickthorn_vfs::VfsError::Unsupported { .. } => OpsError::InvalidRequest {
                            message: "Restore destination must be a local folder".to_owned(),
                        },
                        other => OpsError::Vfs(other),
                    })?;
                    Some(dir)
                }
            };
            for item_ref in refs {
                if stop() {
                    break;
                }
                let target = match dest_dir {
                    Some(dir) => {
                        let mut target = dir.clone();
                        target.push(trash_item_leaf_name(item_ref));
                        target
                    }
                    None => trash_item_display_target(provider, item_ref),
                };
                items.push(PlanItem::trash_restore(
                    item_ref.clone(),
                    dest_dir.cloned(),
                    None,
                    target,
                ));
            }
        }
        JobRequest::ElevatedRetry(_) => {
            return Err(OpsError::InvalidRequest {
                message: "Use the reviewed elevated retry command.".into(),
            })
        }
        JobRequest::TrashPurge { items: refs } => {
            if refs.is_empty() {
                return Err(OpsError::InvalidRequest {
                    message: "a trash purge job needs at least one item".to_owned(),
                });
            }
            for item_ref in refs {
                if stop() {
                    break;
                }
                let target = trash_item_display_target(provider, item_ref);
                items.push(PlanItem::trash_purge(item_ref.clone(), target));
            }
        }
        JobRequest::Rename { from, to } => match provider.metadata(from) {
            Ok(meta) => {
                let mut item = PlanItem::move_entry(from.clone(), to.clone(), meta.size);
                if meta.is_dir() {
                    item = item.as_directory();
                }
                if let Some(collision) = look_for_collision(provider, to) {
                    item = item.with_collision(collision);
                }
                items.push(item);
            }
            Err(error) => errors.push(ScanError {
                path: from.clone(),
                error,
            }),
        },
        JobRequest::MultiRename { pairs } => {
            if pairs.is_empty() {
                return Err(OpsError::InvalidRequest {
                    message: "a job needs at least one source".to_owned(),
                });
            }
            scan_multi_rename(provider, pairs, &mut items, &mut errors);
        }
        JobRequest::MkdirAll { path, levels } => {
            // Typed ancestors first, top-down, as tolerant ensures: an
            // existing directory is kept (and never recorded for Undo); a
            // missing one is created. The last segment is the strict create.
            let segments = path.segments();
            let typed = (*levels as usize).clamp(1, segments.len().max(1));
            let first_typed = segments.len() - typed;
            for end in (first_typed + 1)..segments.len() {
                items.push(PlanItem::ensure_dir(VPath::from_segments(
                    segments[..end].to_vec(),
                )));
            }
            let mut item = PlanItem::create_dir(path.clone());
            if let Some(collision) = look_for_collision(provider, path) {
                item = item.with_collision(collision);
            }
            items.push(item);
        }
        JobRequest::CreateLinks {
            pairs,
            kind,
            relative,
        } => {
            for (source, target) in pairs {
                if stop() {
                    break;
                }
                if !valid_link_route(provider, target, source, *kind, *relative) {
                    return Err(quickthorn_vfs::VfsError::InvalidInput {
                        message:
                            "Choose a target and link folder on the same computer or connection."
                                .into(),
                    }
                    .into());
                }
                if !provider.capabilities_at(target)?.supports_link(*kind) {
                    return Err(quickthorn_vfs::VfsError::Unsupported { op: "create_link" }.into());
                }
                let mut item =
                    PlanItem::create_link(source.clone(), target.clone(), *kind, *relative);
                if let Some(collision) = look_for_collision(provider, target) {
                    item = item.with_collision(collision);
                }
                items.push(item);
            }
        }
        JobRequest::Mkdir { .. }
        | JobRequest::CreateFile { .. }
        | JobRequest::PublishLocalFile { .. } => items.push(plan_single_write(provider, spec)?),
        request @ JobRequest::Unpack { .. } => return crate::unpack::scan(provider, request, stop),
        JobRequest::TestArchive { sources } => return crate::archive_test::scan(sources),
        JobRequest::Pack {
            sources,
            destination,
        } => {
            // Extension gate first: unsupported formats must not build items
            // that could later mutate the destination.
            require_packable_extension(destination)?;
            require_sources(sources)?;
            require_pack_parent(provider, destination)?;
            let dest_collision = look_for_collision(provider, destination);
            for source in sources {
                scan_pack(provider, source, destination, &mut items, &mut errors);
            }
            if let Some(collision) = dest_collision {
                if let Some(first) = items.first().cloned() {
                    items[0] = first.with_collision(collision);
                }
            }
        }
        JobRequest::ChangeAttributes {
            targets,
            recursive,
            attributes,
        } => {
            require_sources(targets)?;
            for target in targets {
                if stop() {
                    break;
                }
                scan_change_attributes(
                    provider,
                    target,
                    *recursive,
                    *attributes,
                    stop,
                    &mut items,
                    &mut errors,
                );
            }
        }
        JobRequest::SplitFile {
            source,
            destination_dir,
            part_size_bytes,
            manifest,
        } => {
            let split_items = scan_split_file(
                provider,
                source,
                destination_dir,
                *part_size_bytes,
                *manifest,
                stop,
            )?;
            items.extend(split_items);
        }
        JobRequest::CombineFiles {
            source,
            destination,
            verify_manifest,
        } => {
            let item = scan_combine_files(provider, source, destination, *verify_manifest)?;
            items.push(item);
        }
        JobRequest::Undo { .. } | JobRequest::Redo { .. } => {
            return Err(OpsError::InvalidRequest {
                message: format!(
                    "{0} jobs may only be created by Engine::submit_{0}",
                    spec.request.verb()
                ),
            });
        }
    }

    Ok(Plan::new(items, errors))
}

#[allow(clippy::too_many_arguments)]
fn scan_exact_transfer(
    provider: &dyn VfsProvider,
    sync_provider: Option<&(dyn VfsProvider + Send + Sync)>,
    op: TransferOperation,
    (source, target): (&VPath, &VPath),
    stop: &dyn Fn() -> bool,
    sync_stop: Option<&(dyn Fn() -> bool + Sync)>,
    items: &mut Vec<PlanItem>,
    errors: &mut Vec<ScanError>,
) -> Result<()> {
    require_pack_parent(provider, target)?;
    match op {
        TransferOperation::Copy => {
            let first = items.len();
            scan_copies(
                provider,
                sync_provider,
                vec![(source.clone(), target.clone(), Known::default())],
                stop,
                sync_stop,
                items,
                errors,
            );
            strict_targets(provider, &mut items[first..])?;
        }
        TransferOperation::Move => {
            validate_projection(provider, target)?;
            match provider.metadata(source) {
                Ok(meta) => {
                    let mut item = PlanItem::move_entry(source.clone(), target.clone(), meta.size);
                    if meta.is_dir() {
                        item = item.as_directory();
                    }
                    if let Some(collision) = look_for_collision(provider, target) {
                        item = item.with_collision(collision);
                    }
                    item.strict_target();
                    items.push(item);
                }
                Err(error) => errors.push(ScanError {
                    path: source.clone(),
                    error,
                }),
            }
        }
    }
    Ok(())
}

pub(crate) fn require_sources<T>(sources: &[T]) -> Result<()> {
    if sources.is_empty() {
        return Err(OpsError::InvalidRequest {
            message: "a job needs at least one source".to_owned(),
        });
    }
    Ok(())
}

fn trash_item_leaf_name(item: &quickthorn_platform::trash::TrashItemRef) -> VfsName {
    if let Some(native) = item.proof.native_name() {
        if crate::job::valid_transfer_leaf(native.as_os_str()) {
            return VfsName::from(native);
        }
    }
    let display = item.proof.display_name();
    if !display.is_empty() && !display.contains('/') && display != "." && display != ".." {
        VfsName::from(display)
    } else {
        VfsName::from("trash-item")
    }
}

fn trash_item_display_target(
    provider: &dyn VfsProvider,
    item: &quickthorn_platform::trash::TrashItemRef,
) -> VPath {
    if let Some(orig) = item.proof.original_path() {
        if let Ok(rel) = provider.native_path_to_relative(&orig) {
            if !rel.segments().is_empty() {
                return rel;
            }
        }
        if let Ok(vpath) = VPath::from_os_path(&orig) {
            if !vpath.segments().is_empty() {
                return vpath;
            }
        }
    }
    VPath::from_segments(vec![trash_item_leaf_name(item)])
}

pub(crate) fn validate_exact_projections(
    provider: &dyn VfsProvider,
    request: &JobRequest,
) -> Result<()> {
    match request {
        JobRequest::CopyTo { target, .. } | JobRequest::MoveTo { target, .. } => {
            validate_projection(provider, target)
        }
        JobRequest::TransferPairs { pairs, .. } => {
            require_sources(pairs)?;
            for (_, target) in pairs {
                validate_projection(provider, target)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn scan_filtered(
    provider: &dyn VfsProvider,
    request: &JobRequest,
    filter: &TransferFilter,
    stop: &dyn Fn() -> bool,
) -> Result<Option<Plan>> {
    let moving = matches!(request, JobRequest::Move { .. } | JobRequest::MoveTo { .. });
    let mut scan = FilteredScan {
        provider,
        stop,
        moving,
        includes: (!filter.include.is_empty())
            .then(|| BasenameExclusions::new(&filter.include, filter.match_case)),
        files: BasenameExclusions::new(&filter.exclude_files, filter.match_case),
        folders: BasenameExclusions::new(&filter.exclude_folders, filter.match_case),
        counts: FilterCounts::default(),
        items: Vec::new(),
        errors: Vec::new(),
    };
    match request {
        JobRequest::Copy {
            sources,
            destination,
        }
        | JobRequest::Move {
            sources,
            destination,
        } => {
            require_sources(sources)?;
            require_directory(provider, destination)?;
            let mut known = KnownEntries::for_sources(provider, sources, destination);
            for source in sources {
                if stop() {
                    break;
                }
                let Some(target) = child_of(destination, source) else {
                    scan.errors.push(ScanError {
                        path: source.clone(),
                        error: quickthorn_vfs::VfsError::InvalidInput {
                            message: "a provider root cannot be transferred by name".into(),
                        },
                    });
                    continue;
                };
                let input = Known {
                    meta: known.source(provider, source),
                    occupant: known.destination(&target),
                };
                scan.root(source, &target, input);
            }
        }
        JobRequest::CopyTo { source, target } | JobRequest::MoveTo { source, target } => {
            require_pack_parent(provider, target)?;
            scan.root(source, target, Known::default());
            strict_targets(provider, &mut scan.items)?;
        }
        // Captured children use the existing Copy/Move expansion below.
        _ => return Ok(None),
    }
    Ok(Some(
        Plan::new(scan.items, scan.errors).with_filter_counts(scan.counts),
    ))
}

struct FilteredScan<'a> {
    provider: &'a dyn VfsProvider,
    stop: &'a dyn Fn() -> bool,
    moving: bool,
    includes: Option<BasenameExclusions>,
    files: BasenameExclusions,
    folders: BasenameExclusions,
    counts: FilterCounts,
    items: Vec<PlanItem>,
    errors: Vec<ScanError>,
}

enum FilterVisit {
    Entry {
        source: VPath,
        target: VPath,
        meta: quickthorn_vfs::Metadata,
        root: bool,
    },
    Leave {
        source: VPath,
        item_index: usize,
    },
}

impl FilteredScan<'_> {
    fn root(&mut self, source: &VPath, target: &VPath, known: Known) {
        let meta = match known
            .meta
            .map_or_else(|| self.provider.metadata(source), Ok)
        {
            Ok(meta) => meta,
            Err(error) => {
                self.errors.push(ScanError {
                    path: source.clone(),
                    error,
                });
                return;
            }
        };
        if self.moving
            && meta.is_dir()
            && target != source
            && target.segments().starts_with(source.segments())
        {
            self.errors.push(ScanError {
                path: source.clone(),
                error: quickthorn_vfs::VfsError::InvalidInput {
                    message: "cannot move a directory into itself".into(),
                },
            });
            return;
        }
        let start = self.items.len();
        let mut cleanup = Vec::new();
        let mut pending = vec![FilterVisit::Entry {
            source: source.clone(),
            target: target.clone(),
            meta,
            root: true,
        }];
        while let Some(visit) = pending.pop() {
            if (self.stop)() {
                self.items.truncate(start);
                return;
            }
            match visit {
                FilterVisit::Leave { source, item_index } => {
                    if self.items.len() == item_index + 1 {
                        self.items.pop();
                        self.counts.folders_not_created += 1;
                    } else if self.moving {
                        cleanup.push(PlanItem::remove_empty_source_dir(source));
                    }
                }
                FilterVisit::Entry {
                    source,
                    target,
                    meta,
                    root,
                } if meta.is_dir() => {
                    if !root
                        && source
                            .segments()
                            .last()
                            .is_some_and(|name| self.folders.matches(&name.display()))
                    {
                        self.counts.folders_pruned += 1;
                        continue;
                    }
                    let entries = read_children(self.provider, &source, &mut self.errors);
                    pending.push(FilterVisit::Leave {
                        source: source.clone(),
                        item_index: self.items.len(),
                    });
                    self.items.push(
                        PlanItem::ensure_dir(target.clone())
                            .with_folder_mode(self.provider.folder_mode(&source)),
                    );
                    for entry in entries.into_iter().rev() {
                        let mut child_source = source.clone();
                        let mut child_target = target.clone();
                        child_source.push(entry.name.clone());
                        child_target.push(entry.name);
                        pending.push(FilterVisit::Entry {
                            source: child_source,
                            target: child_target,
                            meta: entry.metadata,
                            root: false,
                        });
                    }
                }
                FilterVisit::Entry {
                    source,
                    target,
                    meta,
                    root,
                } => {
                    let name = source
                        .segments()
                        .last()
                        .map(quickthorn_vfs::VfsName::display)
                        .unwrap_or_default();
                    if self.files.matches(&name)
                        || self
                            .includes
                            .as_mut()
                            .is_some_and(|includes| !includes.matches(&name))
                    {
                        self.counts.files_excluded += 1;
                    } else if self.moving {
                        self.items.push(
                            PlanItem::move_entry(source, target, meta.size)
                                .with_expected_source_kind(MoveLeafKind::from_file_type(
                                    meta.file_type,
                                )),
                        );
                    } else if !root
                        && matches!(
                            meta.file_type,
                            FileType::Symlink {
                                target: Some(quickthorn_vfs::TargetKind::Dir)
                            }
                        )
                    {
                        self.errors.push(ScanError {
                            path: source,
                            error: quickthorn_vfs::VfsError::Unsupported {
                                op: "copying a symlink to a directory",
                            },
                        });
                    } else {
                        self.items
                            .push(PlanItem::copy_file(source, target, meta.size));
                    }
                }
            }
        }
        // Probe only entries that made the plan. Pre-order keeps the
        // descendants of an absent directory contiguous.
        let mut absent_dir: Option<VPath> = None;
        for item in &mut self.items[start..] {
            if absent_dir
                .as_ref()
                .is_some_and(|dir| item.target().segments().starts_with(dir.segments()))
            {
                continue;
            }
            absent_dir = None;
            let occupant = if item.target() == target {
                known
                    .occupant
                    .clone()
                    .unwrap_or_else(|| look_for_collision(self.provider, target))
            } else {
                look_for_collision(self.provider, item.target())
            };
            if let Some(collision) = occupant {
                item.set_collision(collision);
            } else if item.action().makes_directory() {
                absent_dir = Some(item.target().clone());
            }
        }
        self.items.extend(cleanup);
    }
}

pub(crate) fn validate_projection(provider: &dyn VfsProvider, target: &VPath) -> Result<()> {
    match provider.project_os_path(target) {
        Ok(_) | Err(quickthorn_vfs::VfsError::Unsupported { .. }) => Ok(()),
        Err(error) => Err(OpsError::InvalidRequest {
            message: format!("invalid exact target {}: {error}", target.display()),
        }),
    }
}

pub(crate) fn strict_targets(provider: &dyn VfsProvider, items: &mut [PlanItem]) -> Result<()> {
    for item in items {
        if !matches!(
            item.action(),
            crate::ItemAction::Remove
                | crate::ItemAction::RemoveEmptySourceDir
                | crate::ItemAction::Trash
        ) {
            validate_projection(provider, item.target())?;
            item.strict_target();
        }
    }
    Ok(())
}

/// Destination filename must be a packable archive extension.
///
/// Checked before any plan items are built so an unsupported extension
/// such as `.rar` is refused before touching the destination.
pub(crate) fn require_packable_extension(destination: &VPath) -> Result<()> {
    let name = destination
        .segments()
        .last()
        .map(quickthorn_vfs::VfsName::display)
        .unwrap_or_default();
    if quickthorn_vfs::pack_kind_from_name(&name).is_some() {
        return Ok(());
    }
    Err(OpsError::InvalidRequest {
        message: format!(
            "destination {} has an unsupported pack extension — use .zip, .7z, .tar, .tar.gz, .tar.xz, .tar.zst, or .tar.bz2",
            destination.display()
        ),
    })
}

/// Pack writes a file into an existing parent directory (the other pane's cwd).
fn require_pack_parent(provider: &dyn VfsProvider, destination: &VPath) -> Result<()> {
    let segments = destination.segments();
    if segments.is_empty() {
        return Err(OpsError::InvalidRequest {
            message: "pack destination cannot be the provider root".to_owned(),
        });
    }
    let parent = VPath::from_segments(segments[..segments.len() - 1].to_vec());
    require_directory(provider, &parent)
}

/// A copy or move destination must be an existing directory.
///
/// Checked once, up front, rather than discovered per item: `write` never
/// creates a parent (that is `mkdir -p`, a decision the caller makes), so a
/// missing destination would otherwise fail every item in the job
/// individually and bury the one thing that was actually wrong.
pub(crate) fn require_directory(provider: &dyn VfsProvider, destination: &VPath) -> Result<()> {
    let meta = provider
        .metadata(destination)
        .map_err(|error| OpsError::InvalidRequest {
            message: format!(
                "destination {}: {error} — it must already exist",
                destination.display()
            ),
        })?;
    if !meta.is_dir() {
        return Err(OpsError::InvalidRequest {
            message: format!("destination {} is not a directory", destination.display()),
        });
    }
    Ok(())
}

/// `parent` with `source`'s last segment appended.
fn child_of(parent: &VPath, source: &VPath) -> Option<VPath> {
    let name = source.segments().last()?;
    let mut path = parent.clone();
    path.push(name.clone());
    Some(path)
}

/// What is already at `path`, if anything.
///
/// A failure to stat is read as "nothing there": the only thing this
/// influences is whether the plan warns about a collision up front, and the
/// runner re-checks anyway. Reporting a scan error for every non-existent
/// destination — which is the normal case — would fill the plan with noise.
pub(crate) fn look_for_collision(provider: &dyn VfsProvider, path: &VPath) -> Option<Collision> {
    let meta = provider.metadata(path).ok()?;
    Some(Collision {
        existing: meta.file_type,
        size: meta.size,
        incoming: None,
        observed: None,
    })
}

fn plan_single_write(provider: &dyn VfsProvider, spec: &JobSpec) -> Result<PlanItem> {
    let item = match &spec.request {
        JobRequest::Mkdir { path } => PlanItem::create_dir(path.clone()),
        JobRequest::CreateFile { path } => PlanItem::create_file(path.clone()),
        JobRequest::PublishLocalFile {
            source,
            target,
            expected_source_sha256,
            max_source_bytes,
        } => {
            let source = source.clone().ok_or_else(|| OpsError::InvalidRequest {
                message: "publishing an edit requires its staged file".into(),
            })?;
            return crate::publish_local::plan(
                LocalFilePayload {
                    source,
                    expected_source_sha256: expected_source_sha256.clone(),
                    max_source_bytes: *max_source_bytes,
                },
                target,
                spec.conflict_policy,
            );
        }
        _ => {
            return Err(OpsError::InvalidRequest {
                message: "expected a single-target write".into(),
            })
        }
    };
    match look_for_collision(provider, item.target()) {
        Some(collision) => Ok(item.with_collision(collision)),
        None => Ok(item),
    }
}

/// Multi-rename planning.
///
/// When any destination is still occupied by a participant source (`to` is
/// among the `from` set and `from ≠ to`), use a classic two-phase scheme:
///
/// 1. Park every non-noop source at a unique sibling temp `.quickthorn-mr-<n>`
///    (same parent as `from`, see [`multi_rename_temps`]).
/// 2. Move each temp to its final destination.
///
/// Otherwise emit one [`ItemAction::MoveEntry`] per pair. Participant
/// destinations are not flagged as collisions (they will be vacated); other
/// occupants fail closed via collision recording / runner policy.
fn scan_multi_rename(
    provider: &dyn VfsProvider,
    pairs: &[(VPath, VPath)],
    items: &mut Vec<PlanItem>,
    errors: &mut Vec<ScanError>,
) {
    let participants: HashSet<&VPath> = pairs.iter().map(|(from, _)| from).collect();
    // Only batch-list a parent directory when at least `LISTING_BATCH_MIN` (64)
    // nontrivial pairs touch that parent, counting each distinct parent once
    // per pair so small multi-renames never trigger full directory listings,
    // and key caches by native `VPath` (never lossy `display()`).
    let mut parent_density: HashMap<VPath, usize> = HashMap::new();
    for (from, to) in pairs {
        if from == to {
            continue;
        }
        let from_parent = from
            .segments()
            .split_last()
            .map(|(_, segs)| VPath::from_segments(segs.to_vec()));
        let to_parent = to
            .segments()
            .split_last()
            .map(|(_, segs)| VPath::from_segments(segs.to_vec()));
        if let Some(ref fp) = from_parent {
            *parent_density.entry(fp.clone()).or_insert(0) += 1;
        }
        if let Some(tp) = to_parent {
            if from_parent.as_ref() != Some(&tp) {
                *parent_density.entry(tp).or_insert(0) += 1;
            }
        }
    }
    type ParentListingCache = Option<(bool, HashMap<OsString, quickthorn_vfs::Metadata>)>;
    let mut parent_listings: HashMap<VPath, ParentListingCache> = HashMap::new();
    let mut lookup_batched = |path: &VPath| -> Option<Option<quickthorn_vfs::Metadata>> {
        let (name, parent_segs) = path.segments().split_last()?;
        let parent = VPath::from_segments(parent_segs.to_vec());
        if parent_density.get(&parent).copied().unwrap_or(0) < LISTING_BATCH_MIN {
            return None;
        }
        let entry = parent_listings.entry(parent.clone()).or_insert_with(|| {
            let listed = list_by_name(provider, &parent)?;
            let ci = provider.case_insensitive_names(&parent);
            let map = if ci {
                listed
                    .into_iter()
                    .map(|(k, v)| (normalize_collision_key(k.as_os_str(), true), v))
                    .collect()
            } else {
                listed
            };
            Some((ci, map))
        });
        let (ci, map) = entry.as_ref()?;
        let key = normalize_collision_key(name.as_os_str(), *ci);
        Some(map.get(&key).cloned())
    };
    let mut workable: Vec<(usize, VPath, VPath, u64)> = Vec::new();
    for (index, (from, to)) in pairs.iter().enumerate() {
        if from == to {
            continue;
        }
        let meta = match lookup_batched(from) {
            Some(Some(meta)) => Ok(meta),
            _ => provider.metadata(from),
        };
        match meta {
            Ok(meta) => workable.push((index, from.clone(), to.clone(), meta.size)),
            Err(error) => errors.push(ScanError {
                path: from.clone(),
                error,
            }),
        }
    }

    let mut probe_collision = |target: &VPath| -> Option<Collision> {
        if let Some(meta_opt) = lookup_batched(target) {
            return meta_opt.map(|meta| Collision {
                existing: meta.file_type,
                size: meta.size,
                incoming: None,
                observed: None,
            });
        }
        look_for_collision(provider, target)
    };

    let needs_temps = workable
        .iter()
        .any(|(_, from, to, _)| participants.contains(to) && from != to);

    if needs_temps {
        let temps = multi_rename_temps(pairs);
        let mut parked: Vec<(VPath, VPath, u64)> = Vec::new();
        for (index, from, to, size) in &workable {
            let Some(temp) = temps[*index].clone() else {
                errors.push(ScanError {
                    path: from.clone(),
                    error: quickthorn_vfs::VfsError::InvalidInput {
                        message: "a provider root cannot be multi-renamed".to_owned(),
                    },
                });
                continue;
            };
            let mut item = PlanItem::move_entry(from.clone(), temp.clone(), *size);
            if let Some(collision) = probe_collision(&temp) {
                item = item.with_collision(collision);
            }
            items.push(item);
            parked.push((temp, to.clone(), *size));
        }
        for (temp, to, size) in parked {
            let mut item = PlanItem::move_entry(temp, to.clone(), size);
            if !participants.contains(&to) {
                if let Some(collision) = probe_collision(&to) {
                    item = item.with_collision(collision);
                }
            }
            items.push(item);
        }
    } else {
        for (_, from, to, size) in workable {
            let mut item = PlanItem::move_entry(from, to.clone(), size);
            if let Some(collision) = probe_collision(&to) {
                item = item.with_collision(collision);
            }
            items.push(item);
        }
    }
}

/// The temp each pair of a multi-rename parks under: `.quickthorn-mr-<n>` beside its
/// `from`, the lowest `n` from the pair's index that names no pair's `from` or
/// `to` and no earlier pair's temp. `None` for a provider root.
///
/// A pure function of the request, so a retry can name the temps the failed
/// job used. A retry starts some pairs from a leftover `.quickthorn-mr-<n>`; skipping
/// those names keeps a park from landing on another file of the same request.
/// Any other occupant of a temp name is a collision, which multi-rename fails.
pub(crate) fn multi_rename_temps(pairs: &[(VPath, VPath)]) -> Vec<Option<VPath>> {
    let named: HashSet<&VPath> = pairs.iter().flat_map(|(from, to)| [from, to]).collect();
    let mut minted: HashSet<VPath> = HashSet::new();
    pairs
        .iter()
        .enumerate()
        .map(|(index, (from, _))| {
            let segments = from.segments();
            let parent = VPath::from_segments(segments[..segments.len().checked_sub(1)?].to_vec());
            let temp = (index..)
                .map(|n| {
                    let mut temp = parent.clone();
                    temp.push(VfsName::from(format!(".quickthorn-mr-{n}")));
                    temp
                })
                .find(|temp| !named.contains(temp) && !minted.contains(temp))?;
            minted.insert(temp.clone());
            Some(temp)
        })
        .collect()
}

/// How many of the marked folders a move between drives reads side by side
/// before it plans them.
const MOVED_FOLDERS_READ_TOGETHER: usize = 256;

type ListedDir = (Vec<quickthorn_vfs::DirEntry>, Vec<ScanError>);

/// Enumerate every directory in `dirs` in deterministic index order, using
/// scoped worker threads when `sync_provider` supports concurrency and there
/// are multiple directories at this level.
fn read_children_level(
    provider: &dyn VfsProvider,
    sync_provider: Option<&(dyn VfsProvider + Send + Sync)>,
    dirs: &[VPath],
    stop: &dyn Fn() -> bool,
    sync_stop: Option<&(dyn Fn() -> bool + Sync)>,
) -> Vec<ListedDir> {
    let workers = sync_provider
        .map_or(1, |p| p.parallel_items().min(8))
        .min(dirs.len());
    if workers <= 1 || sync_provider.is_none() || sync_stop.is_none() {
        let mut results = Vec::with_capacity(dirs.len());
        for dir in dirs {
            if stop() {
                break;
            }
            let mut errs = Vec::new();
            let entries = read_children(provider, dir, &mut errs);
            results.push((entries, errs));
        }
        return results;
    }

    let Some(sync_provider) = sync_provider else {
        return Vec::new();
    };
    let Some(sync_stop) = sync_stop else {
        return Vec::new();
    };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<ListedDir>>> = (0..dirs.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                if sync_stop() {
                    break;
                }
                let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(dir) = dirs.get(index) else {
                    break;
                };
                let mut errs = Vec::new();
                let entries = read_children(sync_provider, dir, &mut errs);
                if let Some(slot) = slots.get(index) {
                    *slot
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((entries, errs));
                }
            });
        }
    });
    slots
        .into_iter()
        .filter_map(|slot| slot.into_inner().ok().flatten())
        .collect()
}

/// What a caller already knows about one top-level copy: the source's
/// metadata (else it is stat'ed) and the target's occupant (`Some(None)` =
/// known free, `None` = probe).
#[derive(Default)]
struct Known {
    meta: Option<quickthorn_vfs::Metadata>,
    occupant: Option<Option<Collision>>,
}

/// Plan the copy of `roots`, all of them level by level as if they were one
/// tree. Planned one after the other, each folder's `EnsureDir` would end the
/// run of files before it, and a hundred marked folders would copy as a
/// hundred small batches.
fn scan_copies(
    provider: &dyn VfsProvider,
    sync_provider: Option<&(dyn VfsProvider + Send + Sync)>,
    roots: Vec<(VPath, VPath, Known)>,
    stop: &dyn Fn() -> bool,
    sync_stop: Option<&(dyn Fn() -> bool + Sync)>,
    items: &mut Vec<PlanItem>,
    errors: &mut Vec<ScanError>,
) {
    // Level-by-level pre-order (BFS): every directory precedes its children,
    // sibling directories at each depth are contiguous (enabling parallel
    // EnsureDir batches), and files at each depth are contiguous across
    // sibling directories (enabling full 256-item parallel copy batches).
    // Both width-1 and width>1 produce the exact same item order.
    let planned = items.len();
    let mut level = Vec::new();
    let mut root_files = Vec::new();
    for (source, target, known) in roots {
        if stop() {
            return;
        }
        let meta = match known.meta.map_or_else(|| provider.metadata(&source), Ok) {
            Ok(meta) => meta,
            Err(error) => {
                errors.push(ScanError {
                    path: source,
                    error,
                });
                continue;
            }
        };
        let occupant = known
            .occupant
            .unwrap_or_else(|| look_for_collision(provider, &target));
        if meta.is_dir() {
            let absent = occupant.is_none();
            items.push(collided(
                PlanItem::ensure_dir(target.clone())
                    .with_folder_mode(provider.folder_mode(&source)),
                occupant,
            ));
            level.push((source, target, absent));
        } else {
            root_files.push(collided(
                PlanItem::copy_file(source, target, meta.size),
                occupant,
            ));
        }
    }
    items.append(&mut root_files);
    while !level.is_empty() {
        if stop() {
            return;
        }
        let dir_paths: Vec<VPath> = level.iter().map(|(src, _, _)| src.clone()).collect();
        let listed = read_children_level(provider, sync_provider, &dir_paths, stop, sync_stop);
        let mut next_level = Vec::new();
        let mut level_dirs = Vec::new();
        let mut level_files = Vec::new();
        for ((dir_source, dir_target, absent), (entries, mut dir_errors)) in
            level.into_iter().zip(listed)
        {
            errors.append(&mut dir_errors);
            let case_insensitive = !absent
                && entries.len() >= LISTING_BATCH_MIN
                && provider.case_insensitive_names(&dir_target);
            let existing_dest = if !absent && entries.len() >= LISTING_BATCH_MIN {
                list_by_name(provider, &dir_target).map(|listed_dest| {
                    listed_dest
                        .into_iter()
                        .map(|(name, meta)| {
                            let key = normalize_collision_key(name.as_os_str(), case_insensitive);
                            (
                                key,
                                Collision {
                                    existing: meta.file_type,
                                    size: meta.size,
                                    incoming: None,
                                    observed: None,
                                },
                            )
                        })
                        .collect::<HashMap<OsString, Collision>>()
                })
            } else {
                None
            };
            let probe = |name: &std::ffi::OsStr, path: &VPath| {
                if absent {
                    None
                } else if let Some(ref listed_dest) = existing_dest {
                    let key = normalize_collision_key(name, case_insensitive);
                    listed_dest.get(&key).cloned()
                } else {
                    look_for_collision(provider, path)
                }
            };
            for entry in entries {
                let mut child_source = dir_source.clone();
                child_source.push(entry.name.clone());
                let mut child_target = dir_target.clone();
                child_target.push(entry.name.clone());

                match entry.metadata.file_type {
                    FileType::Dir => {
                        let occupant = probe(entry.name.as_os_str(), &child_target);
                        let child_absent = occupant.is_none();
                        level_dirs.push(collided(
                            PlanItem::ensure_dir(child_target.clone())
                                .with_folder_mode(provider.folder_mode(&child_source)),
                            occupant,
                        ));
                        next_level.push((child_source, child_target, child_absent));
                    }
                    FileType::Symlink { target: link } => {
                        // A symlink to a directory is refused rather than
                        // followed: this VFS has no way to reproduce the link
                        // itself, and copying *through* it would silently
                        // duplicate a tree that lives somewhere else. A link
                        // to a file is copied through, producing an ordinary
                        // file — which is what `cp` does by default and what a
                        // user dragging a file expects.
                        if matches!(link, Some(quickthorn_vfs::TargetKind::Dir)) {
                            errors.push(ScanError {
                                path: child_source,
                                error: quickthorn_vfs::VfsError::Unsupported {
                                    op: "copying a symlink to a directory",
                                },
                            });
                        } else {
                            let occupant = probe(entry.name.as_os_str(), &child_target);
                            level_files.push(collided(
                                PlanItem::copy_file(
                                    child_source,
                                    child_target,
                                    entry.metadata.size,
                                ),
                                occupant,
                            ));
                        }
                    }
                    FileType::File => {
                        let occupant = probe(entry.name.as_os_str(), &child_target);
                        level_files.push(collided(
                            PlanItem::copy_file(child_source, child_target, entry.metadata.size),
                            occupant,
                        ));
                    }
                }
            }
        }
        // Emit sibling directories at this depth before sibling files at this
        // depth: sibling EnsureDirs stay contiguous for parallel directory
        // batching, files at every depth stay contiguous across all sibling
        // folders for 256-item copy batches, and every directory precedes both
        // its sibling files and its next-level descendants.
        items.append(&mut level_dirs);
        items.append(&mut level_files);
        level = next_level;
    }
    pair_folders(items, planned);
}

/// Files of one folder that stand together in a large copy: half of what the
/// engine takes at once, so each batch has work in two folders.
const PAIRED_RUN: usize = crate::engine::MAX_COPY_BATCH_ITEMS / 2;

/// Reorder the copies in `items[from..]` so that two folders are filled side by
/// side, all folders being made first. Windows lets one thread at a time add to
/// a folder: planned one after the other, large folders keep the second worker
/// waiting for the first. Copies that fit one batch stay as they are, because a
/// batch spreads its workers over its folders itself.
fn pair_folders(items: &mut Vec<PlanItem>, from: usize) {
    fn folder(item: &PlanItem) -> Option<&[VfsName]> {
        item.target()
            .segments()
            .split_last()
            .map(|(_, folder)| folder)
    }
    if items.len() - from <= 2 * PAIRED_RUN {
        return;
    }
    let (folders, files): (Vec<_>, Vec<_>) = items
        .drain(from..)
        .partition(|item: &PlanItem| item.action().makes_directory());
    items.extend(folders);

    let mut runs: Vec<Vec<PlanItem>> = Vec::new();
    for file in files {
        match runs.last_mut() {
            Some(run) if run.last().and_then(folder) == folder(&file) => run.push(file),
            _ => runs.push(vec![file]),
        }
    }
    // The largest first, each to the side with less, so that both sides last
    // about equally long. Within a side the planned order stays.
    let mut by_size: Vec<usize> = (0..runs.len()).collect();
    by_size.sort_by_key(|&run| std::cmp::Reverse(runs[run].len()));
    let mut second = vec![false; runs.len()];
    let (mut on_first, mut on_second) = (0, 0);
    for run in by_size {
        second[run] = on_second < on_first;
        *(if second[run] {
            &mut on_second
        } else {
            &mut on_first
        }) += runs[run].len();
    }
    let mut sides = [Vec::with_capacity(on_first), Vec::with_capacity(on_second)];
    for (run, second) in runs.into_iter().zip(second) {
        sides[usize::from(second)].extend(run);
    }
    let [first, second] = sides;
    let (mut first, mut second) = (first.into_iter(), second.into_iter());
    while first.len() + second.len() > 0 {
        items.extend(first.by_ref().take(PAIRED_RUN));
        items.extend(second.by_ref().take(PAIRED_RUN));
    }
}

/// Groups of `paths` to plan as one tree. Items marked in one folder have
/// different names and none lies inside another, so they form one group. Any
/// others are planned one after the other, as listed. So are names that differ
/// only in case: on Windows they are the same item twice.
fn planned_together(paths: &[VPath]) -> std::slice::Chunks<'_, VPath> {
    let parent = |path: &VPath| {
        path.segments()
            .split_last()
            .map(|(_, parent)| parent.to_vec())
    };
    let first = paths.first().and_then(parent);
    let mut names = HashSet::new();
    let together = first.is_some()
        && paths.iter().all(|path| {
            path.segments().split_last().is_some_and(|(name, parent)| {
                Some(parent) == first.as_deref()
                    && names.insert(normalize_collision_key(name.as_os_str(), true))
            })
        });
    paths.chunks(if together { paths.len() } else { 1 })
}

/// Selections at least this large answer source metadata and destination
/// occupancy from one listing per directory instead of one stat per path.
/// Below it, a stat each is cheaper than listing a possibly huge directory.
const LISTING_BATCH_MIN: usize = 64;

/// What a copy's top-level loop learns from directory listings.
///
/// A flat selection of 100k files cost 200k stats (source metadata plus a
/// collision probe per target); two listings answer the same questions. A
/// name missing from a listing falls back to a stat, so an entry created or
/// removed since still gets an exact answer or its real error.
struct KnownEntries {
    batched: bool,
    destination_case_insensitive: bool,
    destination: Option<HashMap<OsString, Collision>>,
    source_parents: HashMap<VPath, Option<HashMap<OsString, quickthorn_vfs::Metadata>>>,
}

impl KnownEntries {
    fn for_targets(targets: &[VPath]) -> Self {
        Self {
            batched: targets.len() >= LISTING_BATCH_MIN,
            destination_case_insensitive: false,
            destination: None,
            source_parents: HashMap::new(),
        }
    }

    fn for_sources(provider: &dyn VfsProvider, sources: &[VPath], destination: &VPath) -> Self {
        let batched = sources.len() >= LISTING_BATCH_MIN;
        let destination_case_insensitive = batched && provider.case_insensitive_names(destination);
        let destination = if batched {
            list_by_name(provider, destination).map(|entries| {
                entries
                    .into_iter()
                    .map(|(name, meta)| {
                        let key =
                            normalize_collision_key(name.as_os_str(), destination_case_insensitive);
                        let collision = Collision {
                            existing: meta.file_type,
                            size: meta.size,
                            incoming: None,
                            observed: None,
                        };
                        (key, collision)
                    })
                    .collect()
            })
        } else {
            None
        };
        Self {
            batched,
            destination_case_insensitive,
            destination,
            source_parents: HashMap::new(),
        }
    }

    /// `Some(occupant)` when the destination listing answers for `target`.
    fn destination(&self, target: &VPath) -> Option<Option<Collision>> {
        let listing = self.destination.as_ref()?;
        let name = target.segments().last()?;
        let key = normalize_collision_key(name.as_os_str(), self.destination_case_insensitive);
        Some(listing.get(&key).cloned())
    }

    /// The source's metadata from its parent's listing, when batched.
    fn source(
        &mut self,
        provider: &dyn VfsProvider,
        source: &VPath,
    ) -> Option<quickthorn_vfs::Metadata> {
        if !self.batched {
            return None;
        }
        let (name, parent) = source.segments().split_last()?;
        let parent = VPath::from_segments(parent.to_vec());
        self.source_parents
            .entry(parent.clone())
            .or_insert_with(|| list_by_name(provider, &parent))
            .as_ref()?
            .get(name.as_os_str())
            .cloned()
    }
}

fn normalize_collision_key(name: &std::ffi::OsStr, case_insensitive: bool) -> OsString {
    if !case_insensitive {
        return name.to_os_string();
    }
    match name.to_str() {
        Some(text) => OsString::from(text.to_lowercase()),
        None => name.to_os_string(),
    }
}

/// One listing of `dir`, keyed by entry name; `None` if it cannot be listed or
/// any entry in the stream failed (callers then fall back to per-path stats,
/// which report the exact error and never miss occupants on partial listings).
fn list_by_name(
    provider: &dyn VfsProvider,
    dir: &VPath,
) -> Option<HashMap<OsString, quickthorn_vfs::Metadata>> {
    let stream = provider.list(dir, ListOptions::default()).ok()?;
    let mut out = HashMap::new();
    for item in stream {
        let entry = item.ok()?;
        out.insert(entry.name.as_os_str().to_os_string(), entry.metadata);
    }
    Some(out)
}

fn collided(item: PlanItem, occupant: Option<Collision>) -> PlanItem {
    match occupant {
        Some(collision) => item.with_collision(collision),
        None => item,
    }
}

/// A move is planned **shallowly**: one item per top-level source.
///
/// It may well be a rename, in which case the whole tree moves in one
/// operation — and walking a hundred thousand entries to discover that they
/// are about to move three bytes sideways would cost more than the move
/// itself. A move that has to fall back to copy-then-delete expands into a
/// sub-plan at the moment it finds out, which is also the first moment anyone
/// could have known.
fn same_but_for_case(a: &VPath, b: &VPath) -> bool {
    let (a, b) = (a.segments(), b.segments());
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a == b
                || a.as_os_str().to_string_lossy().to_lowercase()
                    == b.as_os_str().to_string_lossy().to_lowercase()
        })
}

fn scan_move(
    provider: &dyn VfsProvider,
    source: &VPath,
    destination: &VPath,
    known: &mut KnownEntries,
    items: &mut Vec<PlanItem>,
    errors: &mut Vec<ScanError>,
) {
    let Some(mut target) = child_of(destination, source) else {
        errors.push(ScanError {
            path: source.clone(),
            error: quickthorn_vfs::VfsError::InvalidInput {
                message: "a provider root cannot be moved by name".to_owned(),
            },
        });
        return;
    };
    // Already there, only spelled another way: nothing to do, as below.
    if target != *source
        && same_but_for_case(&target, source)
        && provider.case_insensitive_names(source)
    {
        target = source.clone();
    }
    let meta = known
        .source(provider, source)
        .map_or_else(|| provider.metadata(source), Ok);
    match meta {
        Ok(meta) => {
            let mut item = PlanItem::move_entry(source.clone(), target.clone(), meta.size);
            if meta.is_dir() {
                item = item.as_directory();
            }
            let occupant = known
                .destination(&target)
                .unwrap_or_else(|| look_for_collision(provider, &target));
            items.push(collided(item, occupant));
        }
        Err(error) => errors.push(ScanError {
            path: source.clone(),
            error,
        }),
    }
}

/// Post-order: everything beneath a directory is removed before the directory
/// itself, so no step ever asks a provider to remove something that still has
/// entries.
///
/// Built by walking pre-order and reversing. The reverse of a pre-order visit
/// puts every child before its parent, which is exactly the property required
/// — and it costs one `Vec::reverse` instead of a second traversal with a
/// visited-marker stack.
#[allow(clippy::too_many_arguments)]
fn scan_delete(
    provider: &dyn VfsProvider,
    sync_provider: Option<&(dyn VfsProvider + Send + Sync)>,
    roots: Vec<(VPath, Option<quickthorn_vfs::Metadata>)>,
    recursive: bool,
    stop: &dyn Fn() -> bool,
    sync_stop: Option<&(dyn Fn() -> bool + Sync)>,
    items: &mut Vec<PlanItem>,
    errors: &mut Vec<ScanError>,
) {
    // Level-by-level pre-order reversed into bottom-up post-order: every file
    // and child directory precedes its parent directory, sibling files are
    // contiguous for 256-item delete batches, and sibling directories at each
    // depth are contiguous for parallel RemoveDir batches.
    let mut pre_order = Vec::new();
    let mut level = Vec::new();
    for (target, known) in roots {
        if stop() {
            return;
        }
        let meta = match known.map_or_else(|| provider.metadata(&target), Ok) {
            Ok(meta) => meta,
            Err(error) => {
                errors.push(ScanError {
                    path: target,
                    error,
                });
                continue;
            }
        };
        let item = PlanItem::remove(target.clone(), meta.size);
        // A non-recursive delete plans exactly one item. If the directory turns
        // out to be populated the provider refuses it, the item is recorded as
        // failed, and nothing was removed — which is the same outcome a scan-time
        // check would produce, without a second way to decide the same question.
        if !meta.is_dir() {
            items.push(item);
        } else if recursive {
            pre_order.push(item.as_directory());
            level.push(target);
        } else {
            items.push(item.as_directory());
        }
    }
    while !level.is_empty() {
        if stop() {
            return;
        }
        let listed = read_children_level(provider, sync_provider, &level, stop, sync_stop);
        let mut next_level = Vec::new();
        let mut level_dirs = Vec::new();
        let mut level_files = Vec::new();
        for (dir, (entries, mut dir_errors)) in level.into_iter().zip(listed) {
            errors.append(&mut dir_errors);
            for entry in entries {
                if stop() {
                    return;
                }
                let mut child = dir.clone();
                child.push(entry.name.clone());
                // Only a real directory is descended into. A symlink pointing
                // at one is removed as the link it is; following it would
                // delete somebody else's files.
                let child_is_dir = matches!(entry.metadata.file_type, FileType::Dir);
                let mut child_item = PlanItem::remove(child.clone(), entry.metadata.size);
                if child_is_dir {
                    child_item = child_item.as_directory();
                    next_level.push(child);
                    level_dirs.push(child_item);
                } else {
                    level_files.push(child_item);
                }
            }
        }
        // Push dirs before files in pre-order so reversing puts files before
        // their directories and keeps sibling dirs contiguous.
        pre_order.append(&mut level_dirs);
        pre_order.append(&mut level_files);
        level = next_level;
    }
    pre_order.reverse();
    items.append(&mut pre_order);
}

/// One trash item per listed target. No recursion — the OS trash takes a
/// directory as a unit. Missing paths become scan errors (same as delete).
fn scan_trash(
    provider: &dyn VfsProvider,
    target: &VPath,
    known_meta: Option<quickthorn_vfs::Metadata>,
    items: &mut Vec<PlanItem>,
    errors: &mut Vec<ScanError>,
) {
    match known_meta.map_or_else(|| provider.metadata(target), Ok) {
        Ok(_) => items.push(PlanItem::trash(target.clone())),
        Err(error) => errors.push(ScanError {
            path: target.clone(),
            error,
        }),
    }
}

/// Expand one pack source into [`ItemAction::PackMember`] items.
///
/// Mirrors copy's recursion into real directories (never symlink-to-dir). Each
/// file becomes a member whose `target` is the destination archive path;
/// member path layout inside the archive is decided at encode time.
fn scan_pack(
    provider: &dyn VfsProvider,
    source: &VPath,
    destination: &VPath,
    items: &mut Vec<PlanItem>,
    errors: &mut Vec<ScanError>,
) {
    let meta = match provider.metadata(source) {
        Ok(meta) => meta,
        Err(error) => {
            errors.push(ScanError {
                path: source.clone(),
                error,
            });
            return;
        }
    };

    if !meta.is_dir() {
        items.push(PlanItem::pack_member(
            source.clone(),
            destination.clone(),
            meta.size,
        ));
        return;
    }

    let mut pending = vec![source.clone()];
    while let Some(dir) = pending.pop() {
        for entry in read_children(provider, &dir, errors) {
            let mut child = dir.clone();
            child.push(entry.name.clone());

            match entry.metadata.file_type {
                FileType::Dir => pending.push(child),
                FileType::Symlink { target: link } => {
                    if matches!(link, Some(quickthorn_vfs::TargetKind::Dir)) {
                        errors.push(ScanError {
                            path: child,
                            error: quickthorn_vfs::VfsError::Unsupported {
                                op: "packing a symlink to a directory",
                            },
                        });
                    } else {
                        items.push(PlanItem::pack_member(
                            child,
                            destination.clone(),
                            entry.metadata.size,
                        ));
                    }
                }
                FileType::File => items.push(PlanItem::pack_member(
                    child,
                    destination.clone(),
                    entry.metadata.size,
                )),
            }
        }
    }
}

/// Plan attribute updates for one target, optionally recursing into real
/// directories in deterministic pre-order. Symlinks are never descended into.
fn scan_change_attributes(
    provider: &dyn VfsProvider,
    target: &VPath,
    recursive: bool,
    attributes: quickthorn_vfs::SetAttributesRequest,
    stop: &dyn Fn() -> bool,
    items: &mut Vec<PlanItem>,
    errors: &mut Vec<ScanError>,
) {
    let meta = match provider.metadata(target) {
        Ok(meta) => meta,
        Err(error) => {
            errors.push(ScanError {
                path: target.clone(),
                error,
            });
            return;
        }
    };

    let mut root_item = PlanItem::set_attributes(target.clone(), attributes);
    if meta.is_dir() {
        root_item = root_item.as_directory();
    }
    items.push(root_item);

    if !recursive || !meta.is_dir() {
        return;
    }

    let mut pending = vec![target.clone()];
    while let Some(dir) = pending.pop() {
        if stop() {
            return;
        }
        let mut child_dirs = Vec::new();
        for entry in read_children(provider, &dir, errors) {
            if stop() {
                return;
            }
            let mut child = dir.clone();
            child.push(entry.name.clone());
            // Only descend into real directories; symlinks are never followed.
            match entry.metadata.file_type {
                FileType::Dir => {
                    items.push(PlanItem::set_attributes(child.clone(), attributes).as_directory());
                    child_dirs.push(child);
                }
                FileType::File | FileType::Symlink { .. } => {
                    items.push(PlanItem::set_attributes(child, attributes));
                }
            }
        }
        // Push in reverse so LIFO pop visits subdirectories in sorted order.
        for child_dir in child_dirs.into_iter().rev() {
            pending.push(child_dir);
        }
    }
}

/// Validate and plan one [`JobRequest::SplitFile`] into per-output
/// [`ItemAction::SplitPart`] items plus an optional trailing
/// [`ItemAction::SplitManifest`] item before any output is written.
fn scan_split_file(
    provider: &dyn VfsProvider,
    source: &VPath,
    destination_dir: &VPath,
    part_size_bytes: u64,
    manifest: crate::SplitManifestKind,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<PlanItem>> {
    // Part-size minimum is independent of storage; check it first.
    if part_size_bytes < crate::MIN_SPLIT_PART_SIZE {
        return Err(OpsError::InvalidRequest {
            message: format!(
                "split part size {part_size_bytes} bytes is below the minimum of {} bytes (64 KiB)",
                crate::MIN_SPLIT_PART_SIZE
            ),
        });
    }
    let Some(basename) = source.segments().last().map(VfsName::display) else {
        return Err(OpsError::InvalidRequest {
            message: "split source cannot be a provider root".to_owned(),
        });
    };
    let meta = provider
        .metadata(source)
        .map_err(|error| OpsError::InvalidRequest {
            message: format!("split source {}: {error}", source.display()),
        })?;
    if !matches!(meta.file_type, FileType::File) {
        return Err(OpsError::InvalidRequest {
            message: format!("split source {} is not a regular file", source.display()),
        });
    }
    require_directory(provider, destination_dir)?;
    let part_count = crate::split_combine::compute_part_count(meta.size, part_size_bytes)?;

    let mut planned = Vec::with_capacity(
        (part_count as usize)
            .saturating_add(usize::from(manifest != crate::SplitManifestKind::None)),
    );
    for idx in 0..part_count {
        if stop() {
            return Ok(planned);
        }
        let offset = idx.saturating_mul(part_size_bytes);
        let length = meta.size.saturating_sub(offset).min(part_size_bytes);
        let part_path = crate::split_combine::child_named(
            destination_dir,
            &crate::split_combine::format_part_name(&basename, idx + 1),
        );
        if part_path == *source {
            return Err(OpsError::InvalidRequest {
                message: format!(
                    "split output path {} cannot equal source {}",
                    part_path.display(),
                    source.display()
                ),
            });
        }
        let mut item =
            PlanItem::split_part(source.clone(), part_path.clone(), offset, length, manifest);
        if let Some(collision) = look_for_collision(provider, &part_path) {
            item = item.with_collision(collision);
        }
        planned.push(item);
    }

    if let Some(manifest_name) = crate::split_combine::format_manifest_name(&basename, manifest) {
        if !stop() {
            let manifest_path = crate::split_combine::child_named(destination_dir, &manifest_name);
            if manifest_path == *source {
                return Err(OpsError::InvalidRequest {
                    message: format!(
                        "split manifest path {} cannot equal source {}",
                        manifest_path.display(),
                        source.display()
                    ),
                });
            }
            let source_proof = provider.capture_mutation_proof(source).ok();
            let mut item = PlanItem::split_manifest(
                source.clone(),
                manifest_path.clone(),
                manifest,
                basename,
                meta.size,
                source_proof,
            );
            if let Some(collision) = look_for_collision(provider, &manifest_path) {
                item = item.with_collision(collision);
            }
            planned.push(item);
        }
    }

    Ok(planned)
}

/// Validate and plan one [`JobRequest::CombineFiles`] before any output is written.
fn scan_combine_files(
    provider: &dyn VfsProvider,
    source: &crate::CombineSource,
    destination: &VPath,
    verify_manifest: bool,
) -> Result<PlanItem> {
    let segments = destination.segments();
    if segments.is_empty() {
        return Err(OpsError::InvalidRequest {
            message: "combine destination cannot be the provider root".to_owned(),
        });
    }
    let parent = VPath::from_segments(segments[..segments.len() - 1].to_vec());
    require_directory(provider, &parent)?;

    let (parts, total_bytes) = match source {
        crate::CombineSource::Starter(starter) => {
            crate::split_combine::discover_starter_parts(provider, starter)?
        }
        crate::CombineSource::Parts(explicit) => {
            if explicit.is_empty() {
                return Err(OpsError::InvalidRequest {
                    message: "combine requires at least one part".to_owned(),
                });
            }
            let mut total: u64 = 0;
            for part in explicit {
                let meta = provider
                    .metadata(part)
                    .map_err(|error| OpsError::InvalidRequest {
                        message: format!("combine part {}: {error}", part.display()),
                    })?;
                if !matches!(meta.file_type, FileType::File) {
                    return Err(OpsError::InvalidRequest {
                        message: format!("combine part {} is not a regular file", part.display()),
                    });
                }
                total = total.saturating_add(meta.size);
            }
            (explicit.clone(), total)
        }
    };

    if let Some(conflict) = crate::split_combine::combine_input_collision(destination, &parts) {
        return Err(OpsError::InvalidRequest {
            message: format!(
                "combine destination {} cannot equal input path {}",
                destination.display(),
                conflict.display()
            ),
        });
    }

    let mut item =
        PlanItem::combine_files(parts, destination.clone(), verify_manifest, total_bytes);
    if let Some(collision) = look_for_collision(provider, destination) {
        item = item.with_collision(collision);
    }
    Ok(item)
}

/// Children of `dir`, with per-entry failures recorded rather than raised.
fn read_children(
    provider: &dyn VfsProvider,
    dir: &VPath,
    errors: &mut Vec<ScanError>,
) -> Vec<quickthorn_vfs::DirEntry> {
    let stream = match provider.list(dir, ListOptions::default()) {
        Ok(stream) => stream,
        Err(error) => {
            errors.push(ScanError {
                path: dir.clone(),
                error,
            });
            return Vec::new();
        }
    };
    let mut entries = Vec::new();
    for item in stream {
        match item {
            Ok(entry) => entries.push(entry),
            Err(error) => errors.push(ScanError {
                path: dir.clone(),
                error,
            }),
        }
    }
    // Sorted so a plan is reproducible: `read_dir` order is not stable across
    // filesystems or runs, and a plan that permutes between runs makes every
    // downstream assertion about item order untestable.
    entries.sort_by(|a, b| a.name.as_os_str().cmp(b.name.as_os_str()));
    entries
}

/// Everything a cross-device move has to do instead of renaming.
///
/// The copy items come first and the removes after, so the source is only
/// unlinked once its replacement has published. An interruption anywhere in
/// between therefore leaves the source intact — the safe direction, and the
/// only guarantee a move across a boundary can offer, since no filesystem
/// makes the pair atomic.
///
/// # Errors
///
/// Any path the walk could not read fails the whole expansion. That is
/// stricter than the scan is elsewhere, and deliberately so: a partial
/// expansion would copy what it could and then remove only what it copied,
/// which reads as a successful move of a tree that quietly lost a
/// subdirectory. Refusing leaves the source untouched and says why.
pub(crate) fn expand_move(
    provider: &dyn VfsProvider,
    source: &VPath,
    target: &VPath,
) -> std::result::Result<Vec<PlanItem>, Vec<ScanError>> {
    move_steps(
        provider,
        None,
        source,
        target,
        None,
        MoveBy::Copy,
        &|| false,
        None,
    )
    .map(MoveSteps::into_items)
}

/// Merge a folder into the one that has its name already.
pub(crate) fn expand_merge(
    provider: &dyn VfsProvider,
    source: &VPath,
    target: &VPath,
) -> std::result::Result<Vec<PlanItem>, Vec<ScanError>> {
    match merge_by_name(provider, None, source, target, &|| false, None) {
        Some(steps) => steps.map(MoveSteps::into_items),
        None => expand_move(provider, source, target),
    }
}

/// On one drive a merge copies nothing: files move by name, and so does a whole
/// folder that the target does not have. The folders this empties go last; one
/// that still holds something, because it was skipped, stays. `None` when the
/// two are not on one drive.
fn merge_by_name(
    provider: &dyn VfsProvider,
    sync_provider: Option<&(dyn VfsProvider + Send + Sync)>,
    source: &VPath,
    target: &VPath,
    stop: &dyn Fn() -> bool,
    sync_stop: Option<&(dyn Fn() -> bool + Sync)>,
) -> Option<std::result::Result<MoveSteps, Vec<ScanError>>> {
    provider.may_move_by_name(source, target).then(|| {
        move_steps(
            provider,
            sync_provider,
            source,
            target,
            None,
            MoveBy::Name,
            stop,
            sync_stop,
        )
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MoveBy {
    /// Copy, then delete the original.
    Copy,
    /// Give each file, and each folder the target lacks, its new path.
    Name,
}

/// The steps of one or more moves that need more than one rename, kept apart by depth and
/// kind so that each kind runs as few, large batches.
#[derive(Default)]
struct MoveSteps {
    levels: Vec<MoveLevel>,
    files: usize,
    bytes: u64,
}

#[derive(Default)]
struct MoveLevel {
    folders: Vec<PlanItem>,
    copies: Vec<PlanItem>,
    file_removals: Vec<PlanItem>,
    folder_removals: Vec<PlanItem>,
}

impl MoveSteps {
    /// Moves share their steps up to this much. Nothing is removed before all
    /// copies of its group are done, and the removals of one group run beside
    /// the copies of the next: a smaller group makes more batches, a bigger one
    /// waits longer before both drives work.
    const MAX_FILES: usize = 1024;
    const MAX_BYTES: u64 = 1024 * 1024 * 1024;

    fn append(&mut self, other: Self) {
        for (depth, mut more) in other.levels.into_iter().enumerate() {
            let level = self.level(depth);
            level.folders.append(&mut more.folders);
            level.copies.append(&mut more.copies);
            level.file_removals.append(&mut more.file_removals);
            level.folder_removals.append(&mut more.folder_removals);
        }
        self.files += other.files;
        self.bytes = self.bytes.saturating_add(other.bytes);
    }

    fn is_full(&self) -> bool {
        self.files >= Self::MAX_FILES || self.bytes >= Self::MAX_BYTES
    }

    fn level(&mut self, depth: usize) -> &mut MoveLevel {
        if self.levels.len() <= depth {
            self.levels.resize_with(depth + 1, MoveLevel::default);
        }
        &mut self.levels[depth]
    }

    fn folder(&mut self, depth: usize, copy: PlanItem, source: VPath, size: u64) {
        let removal = PlanItem::remove(source, size)
            .as_directory()
            .with_move_destination(copy.target().clone())
            .guarded();
        let level = self.level(depth);
        level.folders.push(copy);
        level.folder_removals.push(removal);
    }

    fn file(&mut self, depth: usize, copy: PlanItem, source: VPath, size: u64) {
        let removal = PlanItem::remove(source, size)
            .with_move_destination(copy.target().clone())
            .guarded();
        self.files += 1;
        self.bytes = self.bytes.saturating_add(size);
        let level = self.level(depth);
        level.copies.push(copy);
        level.file_removals.push(removal);
    }

    /// Folders from the top down, all copies, then the guarded removals: they
    /// run only if the copies were clean.
    fn into_items(self) -> Vec<PlanItem> {
        let (mut items, mut removals) = (Vec::new(), Vec::new());
        self.add_to(&mut items, &mut removals);
        items.append(&mut removals);
        items
    }

    /// Add this group to a plan: its folders, the `removals` that the group
    /// before it left, its copies. Its own removals take their place, from the
    /// deepest level up.
    fn add_to(mut self, items: &mut Vec<PlanItem>, removals: &mut Vec<PlanItem>) {
        for level in &mut self.levels {
            items.append(&mut level.folders);
        }
        items.append(removals);
        for level in &mut self.levels {
            items.append(&mut level.copies);
        }
        for level in self.levels.iter_mut().rev() {
            // Empty by now: their contents are one level deeper.
            removals.append(&mut level.folder_removals);
            removals.append(&mut level.file_removals);
        }
    }
}

/// `planned` is the move already planned for `source`, when its size, kind and
/// free target are known from there, with its children if they were read.
#[allow(clippy::too_many_arguments)]
fn move_steps(
    provider: &dyn VfsProvider,
    sync_provider: Option<&(dyn VfsProvider + Send + Sync)>,
    source: &VPath,
    target: &VPath,
    planned: Option<(&PlanItem, Option<ListedDir>)>,
    by: MoveBy,
    stop: &dyn Fn() -> bool,
    sync_stop: Option<&(dyn Fn() -> bool + Sync)>,
) -> std::result::Result<MoveSteps, Vec<ScanError>> {
    let mut steps = MoveSteps::default();
    let mut errors = Vec::new();
    let mut listed = None;
    let (is_dir, size, occupant) = match planned {
        Some((item, children)) => {
            listed = children.map(|children| vec![children]);
            (item.is_directory_step(), item.bytes(), None)
        }
        None => match provider.metadata(source) {
            Ok(meta) => (
                meta.is_dir(),
                meta.size,
                look_for_collision(provider, target),
            ),
            Err(error) => {
                return Err(vec![ScanError {
                    path: source.clone(),
                    error,
                }]);
            }
        },
    };
    if !is_dir {
        let copy = PlanItem::copy_file(source.clone(), target.clone(), size);
        steps.file(0, collided(copy, occupant), source.clone(), size);
        return Ok(steps);
    }

    let target_absent = occupant.is_none();
    let emptied = |source: &VPath, target: &VPath| {
        PlanItem::remove_empty_source_dir(source.clone()).with_move_destination(target.clone())
    };
    if by == MoveBy::Name {
        steps.level(0).folder_removals.push(emptied(source, target));
    } else {
        let folder =
            PlanItem::ensure_dir(target.clone()).with_folder_mode(provider.folder_mode(source));
        steps.folder(0, collided(folder, occupant), source.clone(), size);
    }

    let mut level = vec![(source.clone(), target.clone(), target_absent)];
    let mut depth = 1;
    while !level.is_empty() && !stop() {
        let listed = listed.take().unwrap_or_else(|| {
            let folders: Vec<VPath> = level.iter().map(|(source, _, _)| source.clone()).collect();
            read_children_level(provider, sync_provider, &folders, stop, sync_stop)
        });
        let mut next_level = Vec::new();
        for ((dir_source, dir_target, absent), (entries, mut unread)) in
            level.into_iter().zip(listed)
        {
            errors.append(&mut unread);
            for entry in entries {
                let mut child_source = dir_source.clone();
                child_source.push(entry.name.clone());
                let mut child_target = dir_target.clone();
                child_target.push(entry.name);
                let occupant = if absent {
                    None
                } else {
                    look_for_collision(provider, &child_target)
                };
                let size = entry.metadata.size;
                let is_dir = matches!(entry.metadata.file_type, FileType::Dir);
                let merges = is_dir
                    && occupant
                        .as_ref()
                        .is_some_and(|found| matches!(found.existing, FileType::Dir));
                if by == MoveBy::Name && !merges {
                    let mut step = PlanItem::move_entry(child_source, child_target, size);
                    if is_dir {
                        step = step.as_directory();
                    }
                    steps.level(depth).copies.push(collided(step, occupant));
                    continue;
                }
                if by == MoveBy::Name {
                    let removal = emptied(&child_source, &child_target);
                    steps.level(depth).folder_removals.push(removal);
                    next_level.push((child_source, child_target, false));
                    continue;
                }
                match entry.metadata.file_type {
                    FileType::Dir => {
                        let child_absent = absent || occupant.is_none();
                        let folder = PlanItem::ensure_dir(child_target.clone())
                            .with_folder_mode(provider.folder_mode(&child_source));
                        steps.folder(
                            depth,
                            collided(folder, occupant),
                            child_source.clone(),
                            size,
                        );
                        next_level.push((child_source, child_target, child_absent));
                    }
                    FileType::File | FileType::Symlink { .. } => {
                        let copy = PlanItem::copy_file(child_source.clone(), child_target, size);
                        steps.file(depth, collided(copy, occupant), child_source, size);
                    }
                }
            }
        }
        level = next_level;
        depth += 1;
    }
    if errors.is_empty() {
        Ok(steps)
    } else {
        Err(errors)
    }
}

/// Expand only the selected leaf. The caller has just checked the source kind.
pub(crate) fn expand_move_leaf(
    provider: &dyn VfsProvider,
    source: &VPath,
    target: &VPath,
    bytes: u64,
    kind: MoveLeafKind,
) -> Vec<PlanItem> {
    let copy = collided(
        PlanItem::copy_file(source.clone(), target.clone(), bytes)
            .with_expected_source_kind(Some(kind)),
        look_for_collision(provider, target),
    );
    let remove = PlanItem::remove(source.clone(), bytes)
        .with_expected_source_kind(Some(kind))
        .guarded()
        .with_move_destination(target.clone());
    vec![copy, remove]
}

/// Known cross-volume failures belong to the individual item. All other
/// cross-provider requests are refused before any item can run.
pub(crate) fn valid_link_route(
    provider: &dyn VfsProvider,
    link: &VPath,
    source: &VPath,
    kind: quickthorn_vfs::LinkKind,
    relative: bool,
) -> bool {
    provider.same_link_provider(link, source)
        || ((kind == quickthorn_vfs::LinkKind::Hardlink || (cfg!(windows) && relative))
            && provider.different_link_volumes(link, source))
}
