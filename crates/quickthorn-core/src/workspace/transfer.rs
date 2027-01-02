//! Captured transfer preflight. Provider work owns its inputs and never borrows
//! a workspace, queue, listing lock, or frontend state.
use super::Workspace;
use crate::listing_deadline::{classify_listing_budget, ListingBudgetClass};
use crate::{CoreError, Location, Result};
use quickthorn_api::{
    ChosenScope, ChosenSource, RecordedTransferSource, TransferDraft,
    TransferInterpretation as Interpretation, TransferOperation, TransferRefusal as Refusal,
    TransferSourceOrigin, TransferSpeedPresets, TransferSpeedProfile, TransferValidation,
    VerifyAvailability, VerifyUnavailableReason,
};
use quickthorn_platform::drives::{DriveCache, StorageTier};
use quickthorn_vfs::{
    FileType, MountedProvider, TargetKind, VPath, VfsError, VfsName, VfsProvider,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};

static NEXT_CAPTURE: AtomicU64 = AtomicU64::new(1);
const MAX_PATH_BYTES: usize = 1024;

struct Source {
    path: VPath,
    facts: Option<SourceFacts>,
}

type SourceFacts = crate::listing::SelectionFacts;

#[derive(Clone)]
struct DirectorySources {
    parent: VPath,
    names: Arc<[VfsName]>,
    // Share the existing buffers without copying them into Arc slices.
    facts: Arc<Vec<SourceFacts>>,
    identities: Arc<Vec<(crate::listing::EntryId, u64)>>,
    total_bytes: Option<u64>,
    has_directory: bool,
}

#[derive(Clone)]
enum CapturedSources {
    Directory(DirectorySources),
    Paths(Arc<[Source]>),
}

enum SourceView<'a> {
    Child {
        parent: &'a VPath,
        name: &'a VfsName,
        facts: &'a SourceFacts,
    },
    Path(&'a Source),
}
impl SourceView<'_> {
    fn path(&self) -> std::borrow::Cow<'_, VPath> {
        match self {
            Self::Child { parent, name, .. } => {
                let mut path = (*parent).clone();
                path.push((*name).clone());
                std::borrow::Cow::Owned(path)
            }
            Self::Path(source) => std::borrow::Cow::Borrowed(&source.path),
        }
    }
    fn name(&self) -> Option<&VfsName> {
        match self {
            Self::Child { name, .. } => Some(name),
            Self::Path(source) => source.path.segments().last(),
        }
    }
    fn facts(&self) -> Option<&SourceFacts> {
        match self {
            Self::Child { facts, .. } => Some(facts),
            Self::Path(source) => source.facts.as_ref(),
        }
    }
}
impl CapturedSources {
    fn len(&self) -> usize {
        match self {
            Self::Directory(directory) => directory.names.len(),
            Self::Paths(paths) => paths.len(),
        }
    }
    fn views(&self) -> Box<dyn Iterator<Item = SourceView<'_>> + '_> {
        match self {
            Self::Directory(directory) => Box::new(
                directory
                    .names
                    .iter()
                    .zip(directory.facts.iter())
                    .map(|(name, facts)| SourceView::Child {
                        parent: &directory.parent,
                        name,
                        facts,
                    }),
            ),
            Self::Paths(paths) => Box::new(paths.iter().map(SourceView::Path)),
        }
    }
    fn total_bytes(&self) -> Option<u64> {
        if let Self::Directory(directory) = self {
            return directory.total_bytes;
        }
        self.views().try_fold(0_u64, |total, source| {
            let facts = source.facts()?;
            (!facts.directory && !facts.symlink)
                .then_some(facts.size)
                .and_then(|size| total.checked_add(size))
        })
    }
}

enum CaptureMode {
    Scoped(ChosenScope),
    Recorded,
}

struct Capture {
    draft: TransferDraft,
    mode: CaptureMode,
    sources: CapturedSources,
    recorded_prepared: bool,
    routing_revision: u64,
}

#[derive(Default)]
pub(super) struct TransferState {
    // Exactly one retained selection; replacing/releasing it drops its paths
    // once any already-running read completes. There is no persistent cache.
    capture: Option<Arc<Capture>>,
    gate: Arc<AtomicBool>,
    revision: u64,
    validation: Option<TransferValidationOutcome>,
}

struct Permit(Arc<AtomicBool>);
impl Permit {
    fn try_acquire(gate: &Arc<AtomicBool>) -> Option<Self> {
        gate.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(gate.clone()))
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Capture under a workspace lock, perform after releasing it, then finish
/// under the lock. At most one probe per workspace can own provider work.
pub struct PreparedTransferValidation {
    capture: Option<Arc<Capture>>,
    mounts: MountedProvider,
    locations: Vec<Location>,
    drives: DriveCache,
    result: TransferValidation,
    revision: u64,
    permit: Option<Permit>,
    destination: Option<(VPath, bool)>,
    alias_expectation: Option<quickthorn_api::AliasPathExpectation>,
    engine: Option<Arc<quickthorn_ops::Engine>>,
    options: quickthorn_ops::TransferOptions,
    cached: Option<TransferValidationOutcome>,
}

pub struct TransferValidationOutcome {
    capture: Option<Arc<Capture>>,
    result: TransferValidation,
    revision: u64,
    destination: Option<VPath>,
    alias_expectation: Option<quickthorn_api::AliasPathExpectation>,
    submission: Option<quickthorn_ops::Result<quickthorn_ops::PreparedDeferredSubmission>>,
    reconciliation: Option<super::reconcile::PendingCapture>,
    reusable: bool,
}

impl TransferValidationOutcome {
    pub fn capture(&self) -> u64 {
        self.result.capture
    }
    pub fn dynamic_resolution(&self) -> Option<Box<quickthorn_api::DynamicResolutionRef>> {
        self.result
            .alias
            .as_ref()
            .and_then(|a| a.dynamic_resolution.clone())
    }
    pub fn destination_text(&self) -> &str {
        &self.result.destination
    }
}
impl Workspace {
    pub(crate) fn resolve_fast_write(&self, override_fast: Option<bool>) -> bool {
        override_fast.unwrap_or_else(|| {
            self.favorite_health
                .settings_publications
                .latest()
                .is_some_and(|published| {
                    published.settings.performance.write_mode == quickthorn_api::WriteMode::Fast
                })
        })
    }

    pub(crate) fn resolve_transfer_options(
        &self,
        options: &quickthorn_api::TransferOptions,
    ) -> quickthorn_ops::TransferOptions {
        quickthorn_ops::TransferOptions {
            filter: options
                .filter
                .as_ref()
                .map(|filter| quickthorn_ops::TransferFilter {
                    include: filter.include.clone(),
                    exclude_files: filter.exclude_files.clone(),
                    exclude_folders: filter.exclude_folders.clone(),
                    match_case: filter.match_case,
                }),
            verify: options.verify.unwrap_or_else(|| {
                self.favorite_health
                    .settings_publications
                    .latest()
                    .is_some_and(|published| published.settings.transfer.verify)
            }),
            speed_limit: options.speed_limit,
            fast_write: self.resolve_fast_write(options.fast_write),
        }
    }

    /// Check the displayed identity before admitting the off-lock preflight.
    pub fn prepare_transfer_confirmation(
        &mut self,
        capture: u64,
        destination: String,
        expectation: Option<quickthorn_api::AliasPathExpectation>,
    ) -> Result<PreparedTransferValidation> {
        self.prepare_transfer_confirmation_with_options(
            capture,
            destination,
            expectation,
            &quickthorn_api::TransferOptions::default(),
        )
    }

    /// Confirm with the options chosen for this request. A missing Verify choice
    /// uses the saved default at the time of confirmation.
    pub fn prepare_transfer_confirmation_with_options(
        &mut self,
        capture: u64,
        destination: String,
        expectation: Option<quickthorn_api::AliasPathExpectation>,
        options: &quickthorn_api::TransferOptions,
    ) -> Result<PreparedTransferValidation> {
        if !self.has_prepared_picks()
            && expectation
                .as_ref()
                .is_some_and(|e| e.dynamic_resolution.is_some())
        {
            let prepared = self.prepare_transfer_picks(
                capture,
                &[(
                    destination.clone(),
                    expectation
                        .as_ref()
                        .and_then(|e| e.dynamic_resolution.clone()),
                )],
            )?;
            let outcome = prepared.map(|p| p.perform());
            return self.finish_pick(outcome, |ws| {
                ws.prepare_transfer_confirmation_with_options(
                    capture,
                    destination,
                    expectation,
                    options,
                )
            })?;
        }
        self.check_alias_commit(
            &destination,
            expectation.as_ref(),
            "alias_expectation",
            true,
        )?;
        let options = self.resolve_transfer_options(options);
        if self.transfer.validation.as_ref().is_some_and(|outcome| {
            outcome.result.capture == capture
                && outcome.result.destination == destination
                && outcome.revision == self.transfer.revision
                && outcome.result.refusal.is_none()
                && outcome.reusable
                && outcome.submission.is_some()
                && outcome
                    .capture
                    .as_ref()
                    .is_some_and(|owned| self.transfer_current(owned))
        }) {
            let needs_work = options != quickthorn_ops::TransferOptions::default();
            let permit = if needs_work {
                Permit::try_acquire(&self.transfer.gate)
            } else {
                None
            };
            if !needs_work || permit.is_some() {
                let cached = self.transfer.validation.take();
                return Ok(PreparedTransferValidation {
                    capture: None,
                    mounts: self.mounts.share(),
                    locations: Vec::new(),
                    drives: self.drives.clone(),
                    result: TransferValidation {
                        alias: None,
                        capture,
                        destination,
                        interpretation: None,
                        resolved_destination: None,
                        refusal: None,
                        verify: None,
                        destination_remote: None,
                        speed_limit_presets: None,
                    },
                    revision: self.transfer.revision,
                    permit,
                    destination: None,
                    alias_expectation: None,
                    engine: self.engine().cloned(),
                    options,
                    cached: cached.map(|mut outcome| {
                        outcome.alias_expectation = expectation;
                        outcome
                    }),
                });
            }
        }
        let mut prepared =
            self.prepare_transfer_preview(capture, destination, expectation.as_ref())?;
        prepared.alias_expectation = expectation;
        prepared.options = options;
        Ok(prepared)
    }
    /// Classify editable text through the shared alias snapshot before any
    /// provider work. The native target is retained separately from its display.
    pub fn prepare_transfer_preview(
        &mut self,
        capture: u64,
        destination: String,
        expectation: Option<&quickthorn_api::AliasPathExpectation>,
    ) -> Result<PreparedTransferValidation> {
        if !self.has_prepared_picks() && expectation.is_some_and(|e| e.dynamic_resolution.is_some())
        {
            let prepared = self.prepare_transfer_picks(
                capture,
                &[(
                    destination.clone(),
                    expectation.and_then(|e| e.dynamic_resolution.clone()),
                )],
            )?;
            let outcome = prepared.map(|p| p.perform());
            return self.finish_pick(outcome, |ws| {
                ws.prepare_transfer_preview(capture, destination, expectation)
            })?;
        }
        let alias = if expectation.is_some() {
            self.check_alias_commit(&destination, expectation, "alias_expectation", true)?
        } else {
            self.resolve_alias_entry(&destination)?
        };
        let concrete = alias
            .as_ref()
            .map(|alias| self.transfer_alias_destination(alias))
            .transpose()?;
        let mut prepared = self.prepare_transfer_validation(capture, destination);
        if let Some(path) = concrete {
            let directory = alias.as_ref().is_some_and(|a| a.bare || a.directory_intent);
            prepared.destination = Some((path, directory));
        }
        prepared.result.alias = alias;
        Ok(prepared)
    }

    fn transfer_alias_destination(
        &self,
        alias: &quickthorn_api::ResolvedAliasPath,
    ) -> Result<VPath> {
        use quickthorn_api::FolderDestinationAvailability as Availability;
        // Keep F1's cached endpoint, supported-provider and shadowed-route
        // checks. Alias spelling supplies no authority over mounted storage.
        match self.cached_transfer_destination(&alias.target).availability {
            Availability::Available | Availability::NotRepresentable => {}
            Availability::NotConnected {
                connection_id,
                label,
            } => {
                return Err(CoreError::AliasPath(Box::new(
                    quickthorn_api::AliasPathError::NotConnected {
                        text: alias.text.clone(),
                        alias: alias.alias.clone(),
                        connection_id,
                        connection_label: label,
                    },
                )));
            }
            Availability::NeedsRepair { reason } | Availability::Unsupported { reason } => {
                return Err(CoreError::AliasPath(Box::new(
                    quickthorn_api::AliasPathError::TargetNeedsRepair {
                        text: alias.text.clone(),
                        favorite_id: alias.favorite_id.clone(),
                        cause: reason,
                    },
                )));
            }
        }
        match &alias.target {
            quickthorn_api::FavoriteTarget::Template { .. }
            | quickthorn_api::FavoriteTarget::RemoteTemplate { .. } => Err(
                CoreError::CommandNotWired("dynamic favorite resolution".into()),
            ),
            quickthorn_api::FavoriteTarget::Local { .. } => {
                Ok(crate::favorites::favorite_local_path(&alias.target)?)
            }
            quickthorn_api::FavoriteTarget::SavedConnection {
                connection_id,
                relative_path,
            } => {
                let saved = self.cached_saved_folder_connection(connection_id)?;
                self.mounted_saved_folder(&saved, relative_path)?
                    .ok_or_else(|| {
                        CoreError::AliasPath(Box::new(
                            quickthorn_api::AliasPathError::NotConnected {
                                text: alias.text.clone(),
                                alias: alias.alias.clone(),
                                connection_id: saved.id,
                                connection_label: saved.nickname,
                            },
                        ))
                    })
            }
            quickthorn_api::FavoriteTarget::UnresolvedLegacy { .. } => {
                Err(crate::favorites::invalid(
                    "destination",
                    "Repair the alias target before transferring",
                )
                .into())
            }
        }
    }
    /// Borrow listed facts without taking ownership of an existing transfer.
    pub(super) fn retained_favorite_folder(&self, token: u64) -> Result<VPath> {
        let capture = self
            .transfer
            .capture
            .as_ref()
            .filter(|capture| {
                capture.draft.capture == token
                    && matches!(capture.mode, CaptureMode::Recorded)
                    && self.transfer_current(capture)
            })
            .ok_or(CoreError::ContextScopeStale)?;
        if capture.recorded_prepared {
            return Err(CoreError::TransferCaptureBusy);
        }
        let CapturedSources::Paths(sources) = &capture.sources else {
            return Err(CoreError::ContextScopeStale);
        };
        if sources.len() != 1
            || !sources[0]
                .facts
                .as_ref()
                .is_some_and(|facts| facts.directory && !facts.symlink)
        {
            return Err(crate::favorites::invalid(
                "source",
                "Drop a single folder to save it, or drop on a favorite to copy",
            )
            .into());
        }
        Ok(sources[0].path.clone())
    }

    /// Freeze the chosen set with the other pane's folder as the proposal.
    pub fn prepare_transfer(&mut self, operation: TransferOperation) -> Result<TransferDraft> {
        self.prepare_transfer_to(operation, false)
    }

    /// `same_folder` proposes the source itself instead (`Shift+F5`): one
    /// item's own path, ready for a new name, or the pane's folder for several.
    pub fn prepare_transfer_to(
        &mut self,
        operation: TransferOperation,
        same_folder: bool,
    ) -> Result<TransferDraft> {
        let routing_revision = self.mounts.routing_revision();
        let scope = self.capture_chosen_scope()?;
        let file = self.column(scope.pane).active().file()?;
        let sources = match &scope.source {
            ChosenSource::Directory { cursor_token, .. } => {
                let mut ids = if cursor_token.is_some() {
                    Vec::new()
                } else {
                    file.selection().iter().copied().collect::<Vec<_>>()
                };
                // Gather the columnar table in slot order instead of random
                // hash-set order; source intent is an unordered chosen set.
                ids.sort_unstable_by_key(|id| id.index());
                let mut names = Vec::with_capacity(ids.len().max(1));
                let mut identities = Vec::with_capacity(ids.len().max(1));
                let mut facts = Vec::with_capacity(ids.len().max(1));
                let mut total_bytes = Some(0_u64);
                let mut has_directory = false;
                file.session().resolve_captured_chosen_with(
                    &scope.source,
                    &ids,
                    file.cursor(),
                    |entry, id| {
                        names.push(entry.name.clone());
                        identities.push((id, entry.stamp));
                        let source = SourceFacts {
                            directory: entry.flags.is_dir(),
                            symlink: entry.flags.is_symlink(),
                            size: entry.size,
                            mtime: entry.mtime,
                            hidden: entry.flags.is_hidden(),
                        };
                        has_directory |= source.directory;
                        total_bytes = total_bytes.and_then(|total| {
                            (!source.directory && !source.symlink)
                                .then_some(source.size)
                                .and_then(|size| total.checked_add(size))
                        });
                        facts.push(source);
                    },
                )?;
                CapturedSources::Directory(DirectorySources {
                    parent: file.path().clone(),
                    names: names.into(),
                    facts: facts.into(),
                    identities: identities.into(),
                    total_bytes,
                    has_directory,
                })
            }
            ChosenSource::Find { hit, .. } => {
                let view = self.active_fed_view().ok_or(CoreError::ContextScopeStale)?;
                // UX-10: the marked hits, from any folder; with none marked,
                // the captured hit.
                let hits = if view.state.selected.is_empty() {
                    vec![view
                        .session
                        .hit_at(*hit as usize)
                        .ok_or(CoreError::ContextScopeStale)?]
                } else {
                    view.chosen_hits()
                };
                CapturedSources::Paths(
                    hits.into_iter()
                        .map(|hit| Source {
                            path: hit.path,
                            facts: Some(SourceFacts {
                                directory: hit.is_dir,
                                symlink: hit.is_symlink,
                                size: hit.size,
                                mtime: hit.mtime,
                                hidden: false,
                            }),
                        })
                        .collect::<Vec<_>>()
                        .into(),
                )
            }
        };
        if sources.len() == 0 {
            return Err(CoreError::NothingChosen);
        }
        let destination = if same_folder {
            let mut views = sources.views();
            match (views.next(), views.next()) {
                (Some(only), None) => only.path().into_owned(),
                _ => file.path().clone(),
            }
        } else {
            self.other_pane_path()?
        };
        if destination.display().len() > MAX_PATH_BYTES
            || destination
                .segments()
                .iter()
                .any(|s| s.as_os_str().to_str().is_none())
        {
            return Err(CoreError::InvalidArguments {
                id: "transfer.prepare".into(),
                message: "The destination folder cannot be represented as editable text".into(),
            });
        }
        let total_bytes = sources.total_bytes();
        if !same_transfer_scope(&self.capture_chosen_scope()?, &scope)
            || self.mounts.routing_revision() != routing_revision
        {
            return Err(CoreError::ContextScopeStale);
        }
        let draft = TransferDraft {
            capture: NEXT_CAPTURE.fetch_add(1, Ordering::Relaxed),
            operation,
            count: sources.len() as u64,
            total_bytes,
            destination: destination.display(),
            origin: TransferSourceOrigin::Pane { pane: scope.pane },
        };
        self.transfer.validation = None;
        self.transfer.capture = Some(Arc::new(Capture {
            draft: draft.clone(),
            mode: CaptureMode::Scoped(scope),
            sources,
            recorded_prepared: true,
            routing_revision,
        }));
        self.transfer.revision = self.transfer.revision.wrapping_add(1);
        Ok(draft)
    }

    /// Freeze an addressed source once. No metadata or existence probes occur here.
    pub fn prepare_recorded_transfer(
        &mut self,
        operation: TransferOperation,
        source: RecordedTransferSource,
        destination: String,
    ) -> Result<TransferDraft> {
        self.capture_recorded_transfer(operation, source, destination, false, &mut None)
    }

    /// Freeze the native projection and retained facts from the same listing
    /// observation. The shell owns this unprepared capture until it hands it
    /// to a recorded request or releases it.
    pub fn capture_recorded_file_export(
        &mut self,
        source: quickthorn_api::FileSource,
        require_native: bool,
    ) -> Result<(TransferDraft, quickthorn_api::FileExport)> {
        let mut export = None;
        let draft = self.capture_recorded_transfer(
            TransferOperation::Copy,
            RecordedTransferSource::Pane { source },
            String::new(),
            require_native,
            &mut export,
        )?;
        match export {
            Some(export) => Ok((draft, export)),
            None => {
                self.release_transfer(draft.capture);
                Err(CoreError::ContextScopeStale)
            }
        }
    }

    fn capture_recorded_transfer(
        &mut self,
        mut operation: TransferOperation,
        source: RecordedTransferSource,
        destination: String,
        require_native: bool,
        export: &mut Option<quickthorn_api::FileExport>,
    ) -> Result<TransferDraft> {
        if destination.len() > MAX_PATH_BYTES || destination.chars().any(char::is_control) {
            return Err(CoreError::TransferSourceInvalid {
                reason: "The destination exceeds the text limit or contains control characters"
                    .into(),
            });
        }
        if let RecordedTransferSource::Retained { capture } = source {
            let owned = self
                .transfer
                .capture
                .as_ref()
                .filter(|owned| {
                    owned.draft.capture == capture
                        && matches!(owned.mode, CaptureMode::Recorded)
                        && self.transfer_current(owned)
                })
                .ok_or(CoreError::ContextScopeStale)?;
            if owned.recorded_prepared {
                return Err(CoreError::TransferCaptureBusy);
            }
            if destination.is_empty() {
                return Err(CoreError::TransferSourceInvalid {
                    reason: "A retained transfer needs a destination".into(),
                });
            }
            let mut draft = owned.draft.clone();
            draft.operation = if draft.origin == TransferSourceOrigin::Dropped {
                TransferOperation::Copy
            } else {
                operation
            };
            draft.destination = destination;
            self.transfer.capture = Some(Arc::new(Capture {
                draft: draft.clone(),
                mode: CaptureMode::Recorded,
                sources: owned.sources.clone(),
                recorded_prepared: true,
                routing_revision: owned.routing_revision,
            }));
            self.transfer.revision = self.transfer.revision.wrapping_add(1);
            return Ok(draft);
        }
        if self.transfer.capture.is_some() {
            return Err(CoreError::TransferCaptureBusy);
        }
        let routing_revision = self.mounts.routing_revision();
        let (sources, origin) = match source {
            RecordedTransferSource::Pane { source } => {
                let (files, rows) = self
                    .capture_file_export(
                        source.source_id,
                        source.pane,
                        source.tab,
                        source.generation,
                        source.fallback_index,
                        require_native,
                    )
                    .map_err(|error| match error {
                        CoreError::CursorGenerationMismatch { .. } => CoreError::ContextScopeStale,
                        CoreError::InvalidArguments { id, message }
                            if id == "file.export" || id == "file.handoff" =>
                        {
                            // Identity is checked explicitly below; remaining lexical refusals are invalid input.
                            let tab = self.column(source.pane).active();
                            if tab.id() != source.tab
                                || tab.file().is_ok_and(|file| {
                                    file.session().source_id() != source.source_id
                                })
                            {
                                CoreError::ContextScopeStale
                            } else {
                                CoreError::TransferSourceInvalid { reason: message }
                            }
                        }
                        CoreError::NotFileRoute | CoreError::UnavailableRoute { .. } => {
                            CoreError::NothingChosen
                        }
                        other => other,
                    })?;
                *export = Some(files);
                let sources = rows
                    .into_iter()
                    .map(|row| Source {
                        path: row.path,
                        facts: Some(SourceFacts {
                            directory: row.directory,
                            symlink: row.symlink,
                            size: row.size,
                            mtime: None,
                            hidden: false,
                        }),
                    })
                    .collect::<Vec<_>>();
                (sources, TransferSourceOrigin::Pane { pane: source.pane })
            }
            RecordedTransferSource::External { paths } => {
                super::interchange::capture_count(paths.len())?;
                let mut bytes = 256;
                let mut sources = Vec::with_capacity(paths.len());
                for text in paths {
                    super::interchange::capture_bytes(
                        &mut bytes,
                        super::interchange::text_bytes(&text).saturating_add(1),
                    )?;
                    let path = self.native_transfer_path(&text).map_err(|reason| {
                        CoreError::TransferSourceInvalid {
                            reason: reason.into(),
                        }
                    })?;
                    sources.push(Source { path, facts: None });
                }
                sources.sort_by(|a, b| a.path.segments().cmp(b.path.segments()));
                sources.dedup_by(|a, b| a.path == b.path);
                operation = TransferOperation::Copy;
                (sources, TransferSourceOrigin::Dropped)
            }
            RecordedTransferSource::Retained { .. } => return Err(CoreError::ContextScopeStale),
        };
        if self.mounts.routing_revision() != routing_revision {
            return Err(CoreError::ContextScopeStale);
        }
        let total_bytes = sources.iter().try_fold(0_u64, |total, source| {
            let facts = source.facts.as_ref()?;
            (!facts.directory && !facts.symlink)
                .then_some(facts.size)
                .and_then(|size| total.checked_add(size))
        });
        let draft = TransferDraft {
            capture: NEXT_CAPTURE.fetch_add(1, Ordering::Relaxed),
            operation,
            count: sources.len() as u64,
            total_bytes,
            destination,
            origin,
        };
        self.transfer.capture = Some(Arc::new(Capture {
            draft: draft.clone(),
            mode: CaptureMode::Recorded,
            sources: CapturedSources::Paths(sources.into()),
            recorded_prepared: !draft.destination.is_empty(),
            routing_revision,
        }));
        self.transfer.revision = self.transfer.revision.wrapping_add(1);
        Ok(draft)
    }

    pub fn release_transfer(&mut self, capture: u64) {
        if self
            .transfer
            .capture
            .as_ref()
            .is_some_and(|c| c.draft.capture == capture)
        {
            self.transfer.capture = None;
            self.transfer.validation = None;
            self.transfer.revision = self.transfer.revision.wrapping_add(1);
        }
    }

    pub(super) fn validate_transfer_pick_capture(&self, capture: u64) -> Result<()> {
        if self
            .transfer
            .capture
            .as_ref()
            .is_some_and(|c| c.draft.capture == capture && self.transfer_current(c))
        {
            Ok(())
        } else {
            Err(CoreError::FolderTargetStale)
        }
    }
    fn transfer_current(&self, capture: &Capture) -> bool {
        self.transfer
            .capture
            .as_ref()
            .is_some_and(|c| c.draft.capture == capture.draft.capture)
            && self.mounts.routing_revision() == capture.routing_revision
            && match &capture.mode {
                CaptureMode::Recorded => true,
                CaptureMode::Scoped(expected) => self.capture_chosen_scope().is_ok_and(|scope| {
                    same_transfer_scope(&scope, expected)
                        && match (&scope.source, &expected.source) {
                            (
                                ChosenSource::Directory {
                                    generation: current,
                                    ..
                                },
                                ChosenSource::Directory {
                                    generation, epoch, ..
                                },
                            ) if current != generation => {
                                self.column(scope.pane).active().file().is_ok_and(|file| {
                                    file.session().transfer_entries_current(
                                        *epoch,
                                        match &capture.sources {
                                            CapturedSources::Directory(directory) => {
                                                directory.identities.iter().copied()
                                            }
                                            CapturedSources::Paths(_) => [].iter().copied(),
                                        },
                                    )
                                })
                            }
                            _ => true,
                        }
                }),
            }
    }

    pub fn prepare_transfer_validation(
        &mut self,
        capture: u64,
        destination: String,
    ) -> PreparedTransferValidation {
        self.transfer.validation = None;
        self.transfer.revision = self.transfer.revision.wrapping_add(1);
        let mut result = TransferValidation {
            alias: None,
            capture,
            destination,
            interpretation: None,
            resolved_destination: None,
            refusal: None,
            verify: None,
            destination_remote: None,
            speed_limit_presets: None,
        };
        let owned = self
            .transfer
            .capture
            .as_ref()
            .filter(|c| c.draft.capture == capture && self.transfer_current(c))
            .cloned();
        let permit = if result.destination.len() > MAX_PATH_BYTES
            || result.destination.chars().any(char::is_control)
        {
            result.refusal = Some(Refusal::InvalidPath);
            // Do not echo unbounded malicious input in a response.
            result.destination.clear();
            None
        } else if owned.as_ref().is_some_and(|c| !c.recorded_prepared) {
            result.refusal = Some(Refusal::InvalidPath);
            None
        } else if owned.is_none() {
            result.refusal = Some(Refusal::StaleCapture);
            None
        } else {
            let permit = Permit::try_acquire(&self.transfer.gate);
            if permit.is_none() {
                result.refusal = Some(Refusal::Busy);
            }
            permit
        };
        PreparedTransferValidation {
            capture: owned,
            mounts: self.mounts.share(),
            locations: if permit.is_some() {
                self.cached_drive_locations()
            } else {
                Vec::new()
            },
            drives: self.drives.clone(),
            result,
            revision: self.transfer.revision,
            permit,
            destination: None,
            alias_expectation: None,
            engine: self.engine().cloned(),
            options: quickthorn_ops::TransferOptions::default(),
            cached: None,
        }
    }

    fn check_transfer_alias(&self, outcome: &TransferValidationOutcome) -> Result<()> {
        if let Some(alias) = &outcome.result.alias {
            self.check_alias_commit(
                &outcome.result.destination,
                Some(&quickthorn_api::AliasPathExpectation {
                    dynamic_resolution: alias.dynamic_resolution.clone(),
                    text: alias.text.clone(),
                    store_revision: alias.store_revision.clone(),
                    target: alias.target.clone(),
                    directory_intent: alias.directory_intent,
                    bare: alias.bare,
                }),
                "alias_expectation",
                true,
            )?;
        }
        Ok(())
    }
    pub fn finish_transfer_validation_checked(
        &mut self,
        outcome: TransferValidationOutcome,
    ) -> Result<TransferValidation> {
        if !self.has_prepared_picks() && outcome.dynamic_resolution().is_some() {
            let prepared = self.prepare_transfer_picks(
                outcome.capture(),
                &[(
                    outcome.destination_text().to_owned(),
                    outcome.dynamic_resolution(),
                )],
            )?;
            let picked = prepared.map(|p| p.perform());
            return self
                .finish_pick(picked, |ws| ws.finish_transfer_validation_checked(outcome))?;
        }
        self.check_transfer_alias(&outcome)?;
        Ok(self.finish_transfer_validation_current(outcome))
    }
    pub fn finish_transfer_validation(
        &mut self,
        outcome: TransferValidationOutcome,
    ) -> TransferValidation {
        let mut refused = outcome.result.clone();
        self.finish_transfer_validation_checked(outcome)
            .unwrap_or_else(|_| {
                refused.refusal = Some(Refusal::StaleCapture);
                refused
            })
    }
    fn finish_transfer_validation_current(
        &mut self,
        mut outcome: TransferValidationOutcome,
    ) -> TransferValidation {
        self.check_transfer_validation_current(&mut outcome);
        let result = outcome.result.clone();
        if result.refusal.is_none() {
            outcome.reconciliation = outcome
                .submission
                .as_ref()
                .and_then(|submission| submission.as_ref().ok())
                .zip(outcome.capture.as_ref())
                .and_then(|(submission, capture)| {
                    self.plan_transfer_reconciliation(capture, submission.request())
                });
            self.transfer.validation = Some(outcome);
        }
        result
    }

    fn check_transfer_validation_current(&self, outcome: &mut TransferValidationOutcome) {
        if outcome
            .capture
            .as_ref()
            .is_some_and(|c| !self.transfer_current(c))
            || outcome.revision != self.transfer.revision
        {
            outcome.result.refusal = Some(Refusal::StaleCapture);
        }
    }

    fn plan_transfer_reconciliation(
        &self,
        capture: &Capture,
        request: &quickthorn_ops::JobRequest,
    ) -> Option<super::reconcile::PendingCapture> {
        match &capture.sources {
            CapturedSources::Directory(directory) => {
                let pending =
                    self.plan_transfer_operation_capture(request, &directory.identities)?;
                let CaptureMode::Scoped(scope) = &capture.mode else {
                    return Some(pending);
                };
                let ChosenSource::Directory {
                    source_id,
                    epoch,
                    selection_revision,
                    ..
                } = &scope.source
                else {
                    return Some(pending);
                };
                // These buffers were built from the complete chosen set under
                // its scope fence. Validate that fence and reuse the exact
                // names carried by the request; confirmation does no full walk.
                let whole_copy = matches!(request, quickthorn_ops::JobRequest::TransferChildren { operation: TransferOperation::Copy, parent, names, .. }
                    if parent == &directory.parent && Arc::ptr_eq(names, &directory.names))
                    && directory.identities.len() > super::reconcile::MAX_CAPTURED_SOURCES
                    && directory.facts.len() == directory.identities.len()
                    && self
                        .find_tab(scope.tab)
                        .and_then(|tab| tab.file().ok())
                        .is_some_and(|file| {
                            file.selection().len() == directory.identities.len()
                                && file.selection_revision() == *selection_revision
                                && file.enumeration_epoch() == *epoch
                                && file.session().enumeration_epoch() == *epoch
                                && file.session().source_id() == *source_id
                        });
                Some(if whole_copy {
                    pending.with_whole_selection(
                        scope.tab,
                        *epoch,
                        *selection_revision,
                        crate::session::SelectionProof {
                            identities: Arc::clone(&directory.identities),
                            facts: Arc::clone(&directory.facts),
                            #[cfg(test)]
                            checks: AtomicU64::new(0),
                        },
                    )
                } else {
                    pending
                })
            }
            CapturedSources::Paths(_) => self.plan_operation_capture(request),
        }
    }

    /// Finish a fresh, off-lock confirmation probe. The retained raw paths and
    /// chosen/mount fences are checked under the same lock as one submission.
    pub fn finish_transfer_confirmation(
        &mut self,
        mut outcome: TransferValidationOutcome,
        interpretation: Interpretation,
    ) -> Result<quickthorn_api::TransferConfirmation> {
        if !self.has_prepared_picks() && outcome.dynamic_resolution().is_some() {
            let prepared = self.prepare_transfer_picks(
                outcome.capture(),
                &[(
                    outcome.destination_text().to_owned(),
                    outcome.dynamic_resolution(),
                )],
            )?;
            let picked = prepared.map(|p| p.perform());
            return self.finish_pick(picked, |ws| {
                ws.finish_transfer_confirmation(outcome, interpretation)
            })?;
        }
        let capture = outcome.capture.clone();
        let destination = outcome.destination.clone();
        let alias = self.check_alias_commit(
            &outcome.result.destination,
            outcome.alias_expectation.as_ref(),
            "alias_expectation",
            true,
        )?;
        // A durable remote identity cannot reuse an old concrete mount path.
        let current_destination = alias
            .as_ref()
            .map(|alias| self.transfer_alias_destination(alias))
            .transpose()?;
        let submission = outcome.submission.take();
        let reconciliation = outcome.reconciliation.take();
        self.check_transfer_validation_current(&mut outcome);
        let mut validation = outcome.result;
        if current_destination.is_some() && current_destination != destination {
            validation.refusal = Some(Refusal::StaleCapture);
        }
        if validation.refusal.is_none() && validation.interpretation != Some(interpretation) {
            validation.refusal = Some(Refusal::InterpretationChanged);
        }
        let mut result = quickthorn_api::TransferConfirmation {
            validation,
            job: None,
        };
        if result.validation.refusal.is_some() {
            return Ok(result);
        }
        let capture = capture.ok_or(CoreError::ContextScopeStale)?;
        let engine = self.engine().ok_or(CoreError::NoEngine)?.clone();
        if !self.transfer_current(&capture) {
            result.validation.refusal = Some(Refusal::StaleCapture);
            return Ok(result);
        }
        let submission = submission
            .ok_or(CoreError::NoEngine)?
            .map_err(crate::dispatch::from_ops)?;
        let reconciliation = reconciliation
            .or_else(|| self.plan_transfer_reconciliation(&capture, submission.request()));
        let bulk_targets = Self::bulk_watch_targets(submission.request());
        let job = engine
            .submit_prepared_deferred(submission)
            .map_err(crate::dispatch::from_ops)?;
        self.record_preparing_bulk_watch_targets(job, bulk_targets);
        self.record_operation_capture(job, reconciliation);
        self.release_transfer(capture.draft.capture);
        result.job = Some(job);
        Ok(result)
    }
}

// Generation describes the view, not the chosen identities. ADR-0140 keeps
// surviving ids stable across refreshes; source/epoch and choice fences remain.
fn same_transfer_scope(current: &ChosenScope, expected: &ChosenScope) -> bool {
    if current.pane != expected.pane || current.tab != expected.tab {
        return false;
    }
    match (&current.source, &expected.source) {
        (
            ChosenSource::Directory {
                source_id: a,
                epoch: ae,
                selection_revision: ar,
                cursor_token: ac,
                ..
            },
            ChosenSource::Directory {
                source_id: b,
                epoch: be,
                selection_revision: br,
                cursor_token: bc,
                ..
            },
        ) => a == b && ae == be && ar == br && ac == bc,
        (a, b) => a == b,
    }
}

impl PreparedTransferValidation {
    /// Admission is acquired before a frontend schedules any blocking work.
    pub fn requires_provider_work(&self) -> bool {
        self.permit.is_some()
    }
    /// Read-only provider/native work. Dropping an unperformed preparation also
    /// returns its permit; cancelling a UI does not admit another blocked syscall.
    pub fn perform(mut self) -> TransferValidationOutcome {
        if let Some(mut cached) = self.cached.take() {
            if let Some(engine) = self.engine {
                cached.submission = cached.submission.map(|submission| {
                    engine.configure_prepared_transfer(submission?, self.options)
                });
            }
            return cached;
        }
        let destination = self
            .destination
            .take()
            .or_else(|| parse_destination(&self.result.destination).ok())
            .map(|(path, trailing)| (share_route(&self.mounts, path), trailing));
        let mut reusable = false;
        if self.result.refusal.is_none() {
            if let Some(capture) = &self.capture {
                if self.mounts.routing_revision() != capture.routing_revision {
                    self.result.refusal = Some(Refusal::StaleCapture);
                } else {
                    match destination.as_ref().ok_or(Refusal::InvalidPath).and_then(
                        |(path, trailing)| {
                            validate(
                                &self.mounts,
                                &self.locations,
                                &self.drives,
                                capture,
                                &mut self.result,
                                path,
                                *trailing,
                            )
                        },
                    ) {
                        Ok(shared_proof) => reusable = shared_proof,
                        Err(reason) => self.result.refusal = Some(reason),
                    }
                }
            }
        }
        let submission = if self.result.refusal.is_none() {
            self.engine
                .as_ref()
                .zip(self.capture.as_ref())
                .zip(destination.as_ref())
                .zip(self.result.interpretation)
                .map(|(((engine, capture), (destination, _)), interpretation)| {
                    transfer_request(capture, destination.clone(), interpretation).and_then(
                        |request| {
                            engine.prepare_deferred_submission(
                                quickthorn_ops::JobSpec::new(
                                    request,
                                    quickthorn_api::ConflictPolicy::Ask,
                                )
                                .with_error_policy(quickthorn_api::ErrorPolicy::Ask)
                                .with_transfer_options(self.options),
                            )
                        },
                    )
                })
        } else {
            None
        };
        drop(self.permit.take());
        TransferValidationOutcome {
            capture: self.capture,
            result: self.result,
            revision: self.revision,
            destination: destination.map(|(path, _)| path),
            alias_expectation: self.alias_expectation,
            submission,
            reconciliation: None,
            reusable,
        }
    }
}

fn transfer_request(
    capture: &Capture,
    destination: VPath,
    interpretation: Interpretation,
) -> quickthorn_ops::Result<quickthorn_ops::JobRequest> {
    if let CapturedSources::Directory(directory) = &capture.sources {
        if interpretation == Interpretation::Directory {
            return Ok(quickthorn_ops::JobRequest::TransferChildren {
                operation: capture.draft.operation,
                parent: directory.parent.clone(),
                names: directory.names.clone(),
                destination,
            });
        }
    }
    let mut sources = capture
        .sources
        .views()
        .map(|source| source.path().into_owned())
        .collect::<Vec<_>>();
    sources.sort_by(|a, b| a.segments().cmp(b.segments()));
    Ok(match (capture.draft.operation, interpretation) {
        (TransferOperation::Copy, Interpretation::Directory) => quickthorn_ops::JobRequest::Copy {
            sources,
            destination,
        },
        (TransferOperation::Move, Interpretation::Directory) => quickthorn_ops::JobRequest::Move {
            sources,
            destination,
        },
        (operation, Interpretation::ExactPath) => {
            let source = sources.into_iter().next().ok_or_else(|| {
                quickthorn_ops::OpsError::InvalidRequest {
                    message: "transfer has no sources".into(),
                }
            })?;
            match operation {
                TransferOperation::Copy => quickthorn_ops::JobRequest::CopyTo {
                    source,
                    target: destination,
                },
                TransferOperation::Move => quickthorn_ops::JobRequest::MoveTo {
                    source,
                    target: destination,
                },
            }
        }
    })
}

pub(super) fn parse_destination(text: &str) -> std::result::Result<(VPath, bool), Refusal> {
    if text.is_empty() || text.len() > MAX_PATH_BYTES || text.chars().any(char::is_control) {
        return Err(Refusal::InvalidPath);
    }
    let trailing = text.ends_with('/') || (cfg!(windows) && text.ends_with('\\'));
    if let Some(unc) = text.strip_prefix(r"\\").filter(|_| cfg!(windows)) {
        return parse_network_destination(unc)
            .map(|path| (path, trailing))
            .ok_or(Refusal::InvalidPath);
    }
    let (base, value) = if cfg!(windows) && text.as_bytes().get(1) == Some(&b':') {
        if !text.as_bytes()[0].is_ascii_alphabetic()
            || !text.get(2..).is_some_and(|s| s.starts_with(['/', '\\']))
        {
            return Err(Refusal::InvalidPath);
        }
        (
            vec![VfsName::from(text[..1].to_ascii_uppercase())],
            text[3..].to_owned(),
        )
    } else if text.starts_with('/') {
        (Vec::new(), text.trim_start_matches('/').to_owned())
    } else {
        return Err(Refusal::InvalidPath);
    };
    super::folder_navigation::normalize_folder_components(base, value)
        .map(|path| (path, trailing))
        .map_err(|_| Refusal::InvalidPath)
}

/// `host\share\folder`, as a share opened in Quickthorn is shown, to its mounted path.
fn parse_network_destination(unc: &str) -> Option<VPath> {
    let mut parts = unc.splitn(3, ['\\', '/']);
    let (host, share) = (parts.next()?, parts.next()?);
    // `\\?\` and `\\.\` name local devices, not computers.
    if matches!(host, "?" | ".") {
        return None;
    }
    let root = crate::Location::smb_unc(host, share)?.root;
    let base: Vec<_> = root
        .to_str()?
        .split('/')
        .filter(|part| !part.is_empty())
        .map(VfsName::from)
        .collect();
    let rest = parts.next().unwrap_or_default().to_owned();
    let path = super::folder_navigation::normalize_folder_components(base.clone(), rest).ok()?;
    path.segments().starts_with(&base).then_some(path)
}

/// The path that reaches a typed `\\host\share`: through the share as it was
/// opened in Quickthorn, whatever its letter case, or directly when it is not open.
fn share_route(mounts: &MountedProvider, path: VPath) -> VPath {
    const DEPTH: usize = 4; // remote, smb, host, share
    let Some((share, rest)) = path.segments().split_at_checked(DEPTH) else {
        return path;
    };
    if !VPath::from_segments(share.to_vec())
        .display()
        .starts_with("/remote/smb/")
    {
        return path;
    }
    let same = |a: &VPath| {
        a.segments().len() == DEPTH
            && a.segments()
                .iter()
                .zip(share)
                .all(|(a, b)| a.as_os_str().eq_ignore_ascii_case(b.as_os_str()))
    };
    let smb = VPath::from_segments(share[..2].to_vec());
    if let Some(open) = mounts.nested_mount_points(&smb).into_iter().find(same) {
        return VPath::from_segments([open.segments(), rest].concat());
    }
    #[cfg(windows)]
    {
        let mut native =
            std::path::PathBuf::from(format!(r"\\{}\{}\", share[2].display(), share[3].display()));
        native.extend(rest.iter().map(VfsName::as_os_str));
        if share_answers(&native, |root| std::fs::metadata(root).map(drop)) {
            if let Ok(direct) = VPath::from_windows_unc(&native) {
                return direct;
            }
        }
    }
    path
}

/// Whether the server of `path` may be asked. The destination is checked while
/// it is typed, so after a refused sign-in or no answer the server is left
/// alone for a while: many refused sign-ins in a row can lock an account.
#[cfg(windows)]
fn share_answers(
    path: &std::path::Path,
    ask: impl Fn(&std::ffi::OsStr) -> std::io::Result<()>,
) -> bool {
    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};
    static REFUSED: Mutex<Vec<(std::ffi::OsString, Instant)>> = Mutex::new(Vec::new());
    const WAIT: Duration = Duration::from_secs(30);
    // Wrong password and its relatives, account trouble, no such computer.
    const REFUSALS: [i32; 13] = [
        53, 86, 1219, 1326, 1327, 1328, 1329, 1330, 1331, 1385, 1396, 1907, 1909,
    ];

    let Some(std::path::Component::Prefix(share)) = path.components().next() else {
        return false;
    };
    let std::path::Prefix::UNC(host, _) = share.kind() else {
        return false;
    };
    let mut refused = REFUSED.lock().unwrap_or_else(PoisonError::into_inner);
    refused.retain(|(_, at)| at.elapsed() < WAIT);
    if refused.iter().any(|(known, _)| known == host) {
        return false;
    }
    drop(refused);
    let mut root = share.as_os_str().to_owned();
    root.push(r"\");
    match ask(&root) {
        Ok(()) => true,
        // Signed in, but not allowed to look at the top folder.
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => true,
        Err(error) => {
            if error
                .raw_os_error()
                .is_some_and(|code| REFUSALS.contains(&code))
            {
                REFUSED
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((host.to_owned(), Instant::now()));
            }
            false
        }
    }
}

fn parent(path: &VPath) -> Option<VPath> {
    path.segments()
        .split_last()
        .map(|(_, prefix)| VPath::from_segments(prefix.to_vec()))
}

fn metadata(
    provider: &dyn VfsProvider,
    path: &VPath,
) -> std::result::Result<Option<quickthorn_vfs::Metadata>, Refusal> {
    match provider.metadata(path) {
        Ok(value) => Ok(Some(value)),
        Err(VfsError::NotFound { .. }) => Ok(None),
        Err(_) => Err(Refusal::Unavailable),
    }
}

fn directory(metadata: Option<&quickthorn_vfs::Metadata>) -> std::result::Result<(), Refusal> {
    match metadata.map(|m| m.file_type) {
        Some(FileType::Dir) => Ok(()),
        Some(FileType::Symlink { .. }) => Err(Refusal::UnsupportedDirectoryAlias),
        Some(_) => Err(Refusal::NotDirectory),
        None => Err(Refusal::MissingDirectory),
    }
}

fn validate(
    mounts: &MountedProvider,
    locations: &[Location],
    drives: &DriveCache,
    capture: &Capture,
    result: &mut TransferValidation,
    destination: &VPath,
    trailing: bool,
) -> std::result::Result<bool, Refusal> {
    let (destination_provider, destination_relative) = mounts
        .resolve(destination)
        .map_err(|_| Refusal::Unavailable)?;
    // A selected provider validates its own native geometry; Unsupported denotes
    // a virtual namespace, whose names must not acquire host-only restrictions.
    let native_share = match destination_provider.project_os_path(&destination_relative) {
        Ok(native) => matches!(
            native.components().next(),
            Some(std::path::Component::Prefix(prefix))
                if matches!(prefix.kind(), std::path::Prefix::UNC(..) | std::path::Prefix::VerbatimUNC(..))
        ),
        Err(VfsError::Unsupported { .. }) => false,
        Err(_) => return Err(Refusal::InvalidPath),
    };
    let dest_meta = metadata(destination_provider.as_ref(), &destination_relative)?;
    if dest_meta
        .as_ref()
        .is_some_and(|m| matches!(m.file_type, FileType::Symlink { target: None }))
    {
        return Err(Refusal::UnsupportedDirectoryAlias);
    }
    let directory_intent = capture.sources.len() > 1
        || trailing
        || dest_meta.as_ref().is_some_and(|m| {
            m.is_dir()
                || matches!(
                    m.file_type,
                    FileType::Symlink {
                        target: Some(TargetKind::Dir)
                    }
                )
        });
    let interpretation = if directory_intent {
        Interpretation::Directory
    } else {
        Interpretation::ExactPath
    };
    result.interpretation = Some(interpretation);
    result.resolved_destination = Some(destination.display());
    let receiving = if directory_intent {
        directory(dest_meta.as_ref())?;
        destination.clone()
    } else {
        parent(destination).ok_or(Refusal::InvalidPath)?
    };
    let (receiving_provider, receiving_relative) = mounts
        .resolve(&receiving)
        .map_err(|_| Refusal::Unavailable)?;
    let mut folders = HashMap::new();
    let receiving_native = folder_evidence(&receiving_provider, &receiving_relative, &mut folders)?;
    let capabilities = receiving_provider
        .capabilities_at(&receiving_relative)
        .map_err(|_| Refusal::Unavailable)?;
    // Check the same path admission will use. An exact target can have
    // different capabilities from its receiving parent.
    let verify_caps = if directory_intent {
        Ok(capabilities)
    } else {
        destination_provider.capabilities_at(&destination_relative)
    };
    result.verify = Some(match verify_caps {
        Ok(caps) if caps.staged_readback => VerifyAvailability::Available,
        Ok(_) => VerifyAvailability::Unavailable {
            reason: VerifyUnavailableReason::StagedReadbackUnsupported,
        },
        Err(_) => VerifyAvailability::Unavailable {
            reason: VerifyUnavailableReason::DestinationUnavailable,
        },
    });
    let destination_remote = native_share
        || classify_listing_budget(destination_provider.kind(), destination, locations)
            == ListingBudgetClass::Network;
    result.destination_remote = Some(destination_remote);
    let destination_tier = if destination_remote {
        StorageTier::Network
    } else {
        receiving_native
            .as_deref()
            .map_or(StorageTier::Unknown, |native| drives.storage_tier(native))
    };
    let source_tier = representative_source_tier(mounts, locations, drives, capture);
    result.speed_limit_presets = Some(speed_limit_presets_for_tier(
        destination_tier.slower(source_tier),
    ));
    if directory_intent
        && matches!(capture.mode, CaptureMode::Scoped(_))
        && capture.sources.len() > 1
    {
        if let Some(result) = validate_shared_folder(
            mounts,
            capture,
            &receiving,
            &receiving_provider,
            &receiving_relative,
            receiving_native.as_deref(),
            capabilities,
            &mut folders,
        ) {
            return result.map(|()| true);
        }
    }
    let mut source_capabilities = HashMap::new();
    let mut namespaces = HashMap::new();
    for source in capture.sources.views() {
        let source_path = source.path();
        let mut target = destination.clone();
        if directory_intent {
            target.push(source.name().ok_or(Refusal::UnsupportedSource)?.clone());
        }
        let (target_provider, target_relative) =
            mounts.resolve(&target).map_err(|_| Refusal::Unavailable)?;
        match target_provider.project_os_path(&target_relative) {
            Ok(_) | Err(VfsError::Unsupported { .. }) => {}
            Err(_) => return Err(Refusal::InvalidPath),
        }
        let (source_provider, source_relative) = mounts
            .resolve(&source_path)
            .map_err(|_| Refusal::Unavailable)?;
        // External recording is lexical only. Acquire its kind here, on the
        // same off-lock path as destination and storage evidence.
        let mut observed = if source.facts().is_none() {
            metadata(source_provider.as_ref(), &source_relative)?
        } else {
            None
        };
        // A vanished external leaf has no listed kind. Keep directory-safe
        // capability checks; its typed absence is handled after parent proof.
        let source_directory = source.facts().map_or_else(
            || observed.as_ref().is_none_or(|m| m.is_dir()),
            |facts| facts.directory,
        );
        // Recorded paths survive listing changes, including a file becoming a
        // directory. Containment cannot use the frozen summary's file kind.
        let possible_directory = source_directory || matches!(capture.mode, CaptureMode::Recorded);
        let source_parent = parent(&source_relative).ok_or(Refusal::UnsupportedSource)?;
        let provider_key = Arc::as_ptr(&source_provider) as *const () as usize;
        let source_caps = match source_capabilities.get(&provider_key) {
            Some(caps) => *caps,
            None => {
                let caps = source_provider
                    .capabilities_at(&source_parent)
                    .map_err(|_| Refusal::Unavailable)?;
                source_capabilities.insert(provider_key, caps);
                caps
            }
        };
        let direct_rename = capture.draft.operation == TransferOperation::Move
            && Arc::ptr_eq(&source_provider, &target_provider)
            && source_caps.rename
            && capabilities.rename;
        if !direct_rename {
            if !source_caps.read
                || (capture.draft.operation == TransferOperation::Move && !source_caps.delete)
            {
                return Err(Refusal::UnsupportedSource);
            }
            if !capabilities.write || (source_directory && !capabilities.mkdir) {
                return Err(Refusal::ReadOnly);
            }
        }
        let source_parent_native = folder_evidence(&source_provider, &source_parent, &mut folders)?;
        let same_provider = Arc::ptr_eq(&source_provider, &target_provider);
        let same_namespace = same_provider
            || provider_namespace(&source_provider, &mut namespaces)
                .zip(provider_namespace(&target_provider, &mut namespaces))
                .is_some_and(|(source, target)| source == target);
        let uncertain_storage =
            !same_namespace && (source_parent_native.is_none() || receiving_native.is_none());
        let directory_needs_identity =
            if uncertain_storage && matches!(capture.mode, CaptureMode::Recorded) {
                // Only this unproven cross-namespace case needs fresh pane kinds.
                // Captured file facts cannot exempt a replacement directory, and
                // assuming every source is a directory would refuse valid files.
                if source.facts().is_some() {
                    observed = metadata(source_provider.as_ref(), &source_relative)?;
                }
                match observed.as_ref().map(|m| m.file_type) {
                    Some(FileType::Symlink {
                        target: Some(TargetKind::Dir),
                    }) => {
                        return Err(Refusal::UnsupportedSource);
                    }
                    Some(
                        FileType::File
                        | FileType::Symlink {
                            target: Some(TargetKind::File),
                        },
                    ) => false,
                    // Only a typed final-leaf NotFound becomes None. There is no
                    // present directory to compare; proven parents still apply,
                    // and the retained leaf reaches the engine's failure decision.
                    None => false,
                    _ => true,
                }
            } else {
                source_directory
            };
        if directory_needs_identity && uncertain_storage {
            // Distinct handles and missing/differing keys do not prove disjoint
            // storage. There is no remote canonical-path proof in this trait.
            return Err(Refusal::IdentityUnavailable);
        }
        if same_namespace {
            let insensitive = source_provider.case_insensitive_names(&source_relative);
            let prefix = path_prefix(&source_relative, &target_relative, insensitive);
            if prefix && source_relative.segments().len() == target_relative.segments().len() {
                return Err(Refusal::SameSource);
            }
            if prefix && possible_directory {
                return Err(Refusal::Descendant);
            }
            if same_provider && capture.sources.len() == 1 {
                let source_meta = if source.facts().is_none() {
                    observed
                } else {
                    metadata(source_provider.as_ref(), &source_relative)?
                };
                if source_meta.is_none() && matches!(capture.mode, CaptureMode::Scoped(_)) {
                    return Err(Refusal::UnsupportedSource);
                }
                if source_meta.as_ref().is_some_and(|m| {
                    matches!(
                        m.file_type,
                        FileType::Symlink {
                            target: Some(TargetKind::Dir)
                        }
                    )
                }) {
                    return Err(Refusal::UnsupportedSource);
                }
                let target_meta = metadata(target_provider.as_ref(), &target_relative)?;
                if source_meta.as_ref().is_some_and(|source_meta| {
                    source_meta.object_identity.is_some()
                        && target_meta
                            .as_ref()
                            .is_some_and(|m| m.object_identity == source_meta.object_identity)
                }) {
                    return Err(Refusal::SameSource);
                }
            }
        }
        if let (Some(mut source_native), Some(mut target_native)) =
            (source_parent_native, receiving_native.clone())
        {
            source_native.push(source.name().ok_or(Refusal::UnsupportedSource)?.as_os_str());
            target_native.push(
                target_relative
                    .segments()
                    .last()
                    .ok_or(Refusal::InvalidPath)?
                    .as_os_str(),
            );
            // A single link/file can alias an existing exact target. For a
            // marked directory selection, shared canonical parents plus raw
            // native leaves prove containment without N source stats per edit.
            if capture.sources.len() == 1 {
                match std::fs::canonicalize(&source_native) {
                    Ok(path) => source_native = path,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::NotFound
                            && matches!(capture.mode, CaptureMode::Recorded) => {}
                    Err(_) => return Err(Refusal::IdentityUnavailable),
                }
                match std::fs::canonicalize(&target_native) {
                    Ok(path) => target_native = path,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(_) => return Err(Refusal::IdentityUnavailable),
                }
            }
            if source_native == target_native {
                return Err(Refusal::SameSource);
            }
            if possible_directory && target_native.starts_with(source_native) {
                return Err(Refusal::Descendant);
            }
        }
    }
    // A single scoped source still takes all exact identity/link checks
    // above. Only a disjoint directory proof permits reusing that observation.
    Ok(directory_intent
        && matches!(capture.mode, CaptureMode::Scoped(_))
        && validate_shared_folder(
            mounts,
            capture,
            &receiving,
            &receiving_provider,
            &receiving_relative,
            receiving_native.as_deref(),
            capabilities,
            &mut folders,
        )
        .is_some_and(|result| result.is_ok()))
}

/// A disjoint, uniformly routed source folder proves geometry for all of its
/// native leaves. Exact targets and overlays retain the per-source path below.
#[allow(clippy::too_many_arguments)]
fn validate_shared_folder(
    mounts: &MountedProvider,
    capture: &Capture,
    receiving: &VPath,
    receiving_provider: &Arc<dyn VfsProvider + Send + Sync>,
    receiving_relative: &VPath,
    receiving_native: Option<&std::path::Path>,
    capabilities: quickthorn_vfs::Capabilities,
    folders: &mut FolderEvidence,
) -> Option<std::result::Result<(), Refusal>> {
    let CapturedSources::Directory(directory) = &capture.sources else {
        return None;
    };
    let folder = &directory.parent;
    if mounts.has_nested_mounts(folder) || mounts.has_nested_mounts(receiving) {
        return None;
    }
    let (provider, relative) = match mounts.resolve(folder) {
        Ok(resolved) => resolved,
        Err(_) => return Some(Err(Refusal::Unavailable)),
    };
    if !Arc::ptr_eq(&provider, receiving_provider) {
        return None;
    }
    let insensitive = provider.case_insensitive_names(&relative);
    if path_prefix(&relative, receiving_relative, insensitive) {
        // The target could be under one chosen directory, or could be the
        // source folder itself. Let the exact leaf checks decide.
        return None;
    }
    let native = match folder_evidence(&provider, &relative, folders) {
        Ok(native) => native,
        Err(error) => return Some(Err(error)),
    };
    if native
        .as_deref()
        .zip(receiving_native)
        .is_some_and(|(source, target)| target.starts_with(source))
    {
        return None;
    }
    let source_caps = match provider.capabilities_at(&relative) {
        Ok(caps) => caps,
        Err(_) => return Some(Err(Refusal::Unavailable)),
    };
    let direct_rename = capture.draft.operation == TransferOperation::Move
        && source_caps.rename
        && capabilities.rename;
    if !direct_rename {
        if !source_caps.read
            || (capture.draft.operation == TransferOperation::Move && !source_caps.delete)
        {
            return Some(Err(Refusal::UnsupportedSource));
        }
        if !capabilities.write || (directory.has_directory && !capabilities.mkdir) {
            return Some(Err(Refusal::ReadOnly));
        }
    }
    Some(Ok(()))
}

fn path_prefix(source: &VPath, target: &VPath, insensitive: bool) -> bool {
    source.segments().len() <= target.segments().len()
        && source
            .segments()
            .iter()
            .zip(target.segments())
            .all(|(a, b)| {
                a == b
                    || (insensitive
                        && a.as_os_str()
                            .to_str()
                            .zip(b.as_os_str().to_str())
                            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)))
            })
}

type FolderEvidence = HashMap<(usize, VPath), Option<PathBuf>>;

fn provider_namespace(
    provider: &Arc<dyn VfsProvider + Send + Sync>,
    cache: &mut HashMap<usize, Option<String>>,
) -> Option<String> {
    let key = Arc::as_ptr(provider) as *const () as usize;
    cache
        .entry(key)
        .or_insert_with(|| provider.stable_undo_identity())
        .clone()
}

fn folder_evidence(
    provider: &Arc<dyn VfsProvider + Send + Sync>,
    path: &VPath,
    cache: &mut FolderEvidence,
) -> std::result::Result<Option<PathBuf>, Refusal> {
    let key = (Arc::as_ptr(provider) as *const () as usize, path.clone());
    if let Some(cached) = cache.get(&key) {
        return Ok(cached.clone());
    }
    directory(metadata(provider.as_ref(), path)?.as_ref())?;
    let native = match provider.project_os_path(path) {
        Ok(native) => {
            Some(std::fs::canonicalize(native).map_err(|_| Refusal::IdentityUnavailable)?)
        }
        Err(VfsError::Unsupported { .. }) => {
            // A virtual provider has no canonical-path API. Reject observable
            // link ancestors rather than claiming their spelling proves safety.
            let mut ancestor = parent(path);
            while let Some(path) = ancestor {
                directory(metadata(provider.as_ref(), &path)?.as_ref())?;
                ancestor = parent(&path);
            }
            None
        }
        Err(_) => return Err(Refusal::InvalidPath),
    };
    cache.insert(key, native.clone());
    Ok(native)
}

fn representative_source_tier(
    mounts: &MountedProvider,
    locations: &[Location],
    drives: &DriveCache,
    capture: &Capture,
) -> StorageTier {
    let sample_path = match &capture.sources {
        CapturedSources::Directory(directory) => Some(directory.parent.clone()),
        CapturedSources::Paths(paths) => paths.first().map(|source| source.path.clone()),
    };
    let Some(path) = sample_path else {
        return StorageTier::Unknown;
    };
    let Ok((provider, relative)) = mounts.resolve(&path) else {
        return StorageTier::Unknown;
    };
    if classify_listing_budget(provider.kind(), &path, locations) == ListingBudgetClass::Network {
        return StorageTier::Network;
    }
    match provider.project_os_path(&relative) {
        Ok(native) => {
            if matches!(
                native.components().next(),
                Some(std::path::Component::Prefix(prefix))
                    if matches!(
                        prefix.kind(),
                        std::path::Prefix::UNC(..) | std::path::Prefix::VerbatimUNC(..)
                    )
            ) {
                StorageTier::Network
            } else {
                drives.storage_tier(&native)
            }
        }
        Err(_) => StorageTier::Unknown,
    }
}

pub(crate) fn speed_limit_presets_for_tier(tier: StorageTier) -> TransferSpeedPresets {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * 1024 * 1024;
    let (profile, rates_bytes_per_sec) = match tier {
        StorageTier::Nvme => (
            TransferSpeedProfile::Nvme,
            vec![
                10 * MIB,
                50 * MIB,
                100 * MIB,
                250 * MIB,
                500 * MIB,
                GIB,
                2 * GIB,
            ],
        ),
        StorageTier::Ssd => (
            TransferSpeedProfile::Ssd,
            vec![5 * MIB, 25 * MIB, 50 * MIB, 100 * MIB, 250 * MIB, 500 * MIB],
        ),
        StorageTier::Hdd => (
            TransferSpeedProfile::Hdd,
            vec![2 * MIB, 5 * MIB, 10 * MIB, 25 * MIB, 50 * MIB, 100 * MIB],
        ),
        StorageTier::Removable => (
            TransferSpeedProfile::Removable,
            vec![MIB, 5 * MIB, 10 * MIB, 25 * MIB, 50 * MIB, 100 * MIB],
        ),
        StorageTier::Network => (
            TransferSpeedProfile::Network,
            vec![
                512 * KIB,
                MIB,
                5 * MIB,
                10 * MIB,
                25 * MIB,
                50 * MIB,
                100 * MIB,
            ],
        ),
        StorageTier::Unknown => (
            TransferSpeedProfile::Local,
            vec![MIB, 10 * MIB, 50 * MIB, 100 * MIB, 250 * MIB, 500 * MIB],
        ),
    };
    TransferSpeedPresets {
        profile,
        rates_bytes_per_sec,
    }
}

#[cfg(test)]
mod speed_preset_tests {
    use super::*;

    #[test]
    fn every_storage_tier_produces_ascending_valid_presets() {
        for tier in [
            StorageTier::Nvme,
            StorageTier::Ssd,
            StorageTier::Hdd,
            StorageTier::Removable,
            StorageTier::Network,
            StorageTier::Unknown,
        ] {
            let presets = speed_limit_presets_for_tier(tier);
            assert!(
                !presets.rates_bytes_per_sec.is_empty(),
                "tier {tier:?} must expose at least one preset"
            );
            for window in presets.rates_bytes_per_sec.windows(2) {
                assert!(
                    window[0] < window[1],
                    "tier {tier:?} presets must be strictly ascending: {:?}",
                    presets.rates_bytes_per_sec
                );
            }
            for &rate in &presets.rates_bytes_per_sec {
                assert!(
                    (quickthorn_ops::MIN_TRANSFER_SPEED_LIMIT
                        ..=quickthorn_ops::MAX_TRANSFER_SPEED_LIMIT)
                        .contains(&rate),
                    "preset {rate} for {tier:?} must stay within ops bounds"
                );
            }
        }
        let nvme = speed_limit_presets_for_tier(StorageTier::Nvme);
        let net = speed_limit_presets_for_tier(StorageTier::Network);
        assert!(nvme.rates_bytes_per_sec.last() > net.rates_bytes_per_sec.last());
        assert!(net.rates_bytes_per_sec.first() < nvme.rates_bytes_per_sec.first());
    }

    #[test]
    fn validate_transfer_populates_presets_from_workspace_drive_tier() {
        use quickthorn_platform::drives::{DriveProbe, DriveSnapshot};
        use quickthorn_vfs::{LocalProvider, MountTable};

        struct NvmeProbe;
        impl DriveProbe for NvmeProbe {
            fn probe(&self) -> DriveSnapshot {
                DriveSnapshot::default()
            }
            fn probe_storage_tier(&self, _root: &std::path::Path) -> StorageTier {
                StorageTier::Nvme
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let src = dir.path().join("src");
        let dst = dir.path().join("dst");
        std::fs::create_dir_all(&src).expect("mkdir src");
        std::fs::create_dir_all(&dst).expect("mkdir dst");
        std::fs::write(src.join("sample.txt"), b"hello").expect("write");

        let mut mounts = MountTable::new();
        mounts.mount(
            VPath::root(),
            Arc::new(LocalProvider::new(dir.path().to_path_buf())),
        );
        let mut ws = Workspace::new_with_drives(
            mounts,
            VPath::parse("/src").expect("src vpath"),
            VPath::parse("/dst").expect("dst vpath"),
            DriveCache::new(Box::new(NvmeProbe)),
        )
        .expect("workspace");
        while !ws
            .column(quickthorn_api::PaneSide::Left)
            .active()
            .file()
            .expect("left file tab")
            .session()
            .is_complete()
        {
            std::thread::yield_now();
        }
        ws.select_all().expect("select all");

        let draft = ws
            .prepare_transfer(TransferOperation::Copy)
            .expect("prepare copy");
        let prepared = ws.prepare_transfer_validation(draft.capture, draft.destination);
        let outcome = prepared.perform();
        let validation = ws.finish_transfer_validation(outcome);
        assert_eq!(
            validation.speed_limit_presets,
            Some(speed_limit_presets_for_tier(StorageTier::Nvme))
        );
    }
}

#[cfg(all(test, windows))]
mod share_answers_tests {
    use super::*;
    use std::cell::Cell;
    use std::path::Path;

    #[test]
    fn a_server_that_refused_the_sign_in_is_not_asked_again_while_typing() {
        let asked = Cell::new(0);
        let answers = |path: &str, code: Option<i32>| {
            share_answers(Path::new(path), |root| {
                asked.set(asked.get() + 1);
                assert!(root.to_string_lossy().ends_with('\\'));
                code.map_or(Ok(()), |code| Err(std::io::Error::from_raw_os_error(code)))
            })
        };
        assert!(answers(r"\\open.example\media\a", None));
        // No such share, or no right to look at its top folder: keep asking.
        assert!(!answers(r"\\open.example\med", Some(67)));
        assert!(answers(r"\\open.example\media", Some(5)));
        assert_eq!(asked.get(), 3);
        assert!(!answers(r"\\closed.example\m", Some(1326)));
        for typed in [r"\\closed.example\me", r"\\closed.example\media\a"] {
            assert!(!answers(typed, Some(1326)));
        }
        assert_eq!(asked.get(), 4);
    }
}
