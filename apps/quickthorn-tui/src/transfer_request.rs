//! The editable transfer owns input; the prepared provider probe owns no UI lock.
use super::*;
use quickthorn_api::{
    TransferDraft, TransferFilter, TransferInterpretation, TransferOperation, TransferOptions,
    TransferRefusal, TransferValidation, VerifyAvailability, VerifyUnavailableReason,
};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[cfg(test)]
#[path = "transfer_alias_tests.rs"]
mod alias_tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransferField {
    Destination,
    Filter,
    Verify,
    SpeedLimit,
}

impl TransferField {
    fn cycle(self, backwards: bool) -> Self {
        let fields = [
            Self::Destination,
            Self::Filter,
            Self::Verify,
            Self::SpeedLimit,
        ];
        fields[(self as usize + if backwards { fields.len() - 1 } else { 1 }) % fields.len()]
    }
}

pub(super) struct TransferDialog {
    owner: u64,
    return_to_picker: bool,
    suggestions: Option<quickthorn_api::FolderSearchWindow>,
    suggestion_index: Option<usize>,
    pub(super) draft: TransferDraft,
    destination: String,
    revision: u64,
    validation: Option<TransferValidation>,
    preview_alias: Option<quickthorn_api::ResolvedAliasPath>,
    error: Option<String>,
    dirty: bool,
    confirming: bool,
    cursor: usize,
    options_field: TransferField,
    filter_text: String,
    filter: Result<Option<TransferFilter>, String>,
    verify: bool,
    /// The user toggled Verify; otherwise the saved default applies at submission.
    verify_chosen: bool,
    speed_text: String,
    speed_limit: Result<Option<u64>, String>,
}

pub(super) struct TransferWorker {
    owner: u64,
    revision: u64,
    interpretation: Option<TransferInterpretation>,
    receiver: Receiver<quickthorn_core::TransferValidationOutcome>,
}
enum PickStage {
    Suggestion(quickthorn_api::FolderDestinationArgs),
    Prepare(Option<TransferInterpretation>),
    Finish {
        outcome: Box<quickthorn_core::TransferValidationOutcome>,
        interpretation: Option<TransferInterpretation>,
    },
}
pub(super) struct TransferPick {
    control: quickthorn_core::PickControl,
    owner: u64,
    revision: u64,
    stage: PickStage,
    receiver: Receiver<quickthorn_core::PickOutcome>,
}
pub(super) struct FavoriteTransferPick {
    control: quickthorn_core::PickControl,
    operation: TransferOperation,
    args: quickthorn_api::FolderDestinationArgs,
    context: quickthorn_api::FolderOpenContext,
    displayed_alias: Option<quickthorn_api::ResolvedAliasPath>,
    receiver: Receiver<quickthorn_core::PickOutcome>,
}
impl Drop for FavoriteTransferPick {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

impl TransferDialog {
    fn verify_available(&self) -> bool {
        self.validation.as_ref().and_then(|v| v.verify.as_ref())
            == Some(&VerifyAvailability::Available)
    }

    fn options(&self) -> TransferOptions {
        TransferOptions {
            filter: self.filter.as_ref().ok().and_then(Clone::clone),
            verify: verify_choice(
                self.verify_chosen.then_some(self.verify),
                self.validation.as_ref().and_then(|v| v.verify.as_ref()),
            ),
            speed_limit: self.speed_limit.as_ref().ok().copied().flatten(),
            fast_write: None,
        }
    }

    fn refuse(&mut self, error: ApiError) {
        self.error = Some(format_api_error(&error));
        self.confirming = false;
        if let quickthorn_api::ApiErrorKind::AliasPath { error } = error.kind {
            self.error = Some(crate::favorites::alias_error(&error));
            self.validation = None;
            self.preview_alias = None;
            if let quickthorn_api::AliasPathError::StaleResolution { current, .. } = *error {
                if let quickthorn_api::AliasPathOutcome::Resolved { resolution } = *current {
                    self.preview_alias = Some(resolution);
                }
                self.dirty = true;
            }
        }
    }
}

impl App {
    pub(super) fn transfer_alias_field(&self) -> Option<(u64, u64, String)> {
        let dialog = self.transfer_dialog.as_ref()?;
        Some((dialog.owner, dialog.revision, dialog.destination.clone()))
    }
    pub(super) fn supersede_transfer_preview(&mut self, owner: u64, revision: u64) -> Option<u64> {
        let has_work = self.transfer_worker.is_some() || self.transfer_pick.is_some();
        let dialog = self
            .transfer_dialog
            .as_mut()
            .filter(|dialog| dialog.owner == owner && dialog.revision == revision)?;
        if has_work {
            dialog.revision = dialog.revision.wrapping_add(1);
        }
        dialog.confirming = false;
        dialog.validation = None;
        dialog.preview_alias = None;
        dialog.error = None;
        dialog.dirty = false;
        let revision = dialog.revision;
        if let Some(pick) = self.transfer_pick.take() {
            pick.control.cancel();
        }
        // A provider call keeps its one slot until return; its old revision cannot publish.
        Some(revision)
    }
    pub(super) fn transfer_dynamic_suggestion(&self) -> Option<String> {
        let dialog = self.transfer_dialog.as_ref()?;
        let row = dialog
            .suggestions
            .as_ref()?
            .rows
            .get(dialog.suggestion_index?)?;
        row.dynamic.as_ref()?;
        row.favorite_id.clone()
    }
    pub(super) fn apply_transfer_target_error(
        &mut self,
        owner: u64,
        revision: u64,
        error: &ApiError,
    ) {
        if let Some(dialog) = self
            .transfer_dialog
            .as_mut()
            .filter(|d| d.owner == owner && d.revision == revision)
        {
            dialog.error = Some(format_folder_error(error));
            dialog.confirming = false;
        }
    }
    pub(super) fn apply_transfer_picked_target(
        &mut self,
        owner: u64,
        revision: u64,
        target: quickthorn_api::FavoriteTarget,
    ) {
        let query = Query::ResolveTransferDestination {
            query: quickthorn_api::FolderDestinationArgs {
                input: quickthorn_api::FolderDestinationInput::Target {
                    target,
                    source: quickthorn_api::FolderSearchSource::Favorites,
                },
                context: None,
                generation: revision,
            },
        };
        let resolved = self
            .shell
            .with_workspace(|ws, reg, km| handle_query(Some(ws), reg, km, query));
        if let Some(dialog) = self
            .transfer_dialog
            .as_mut()
            .filter(|d| d.owner == owner && d.revision == revision)
        {
            match resolved {
                Ok(QueryResult::TransferDestination(destination)) => {
                    match destination_text(&destination.destination) {
                        Ok(text) => {
                            dialog.destination = text;
                            dialog.cursor = dialog.destination.len();
                            dialog.revision = dialog.revision.wrapping_add(1);
                            dialog.validation = None;
                            dialog.preview_alias = None;
                            dialog.suggestions = None;
                            dialog.suggestion_index = None;
                            dialog.error = None;
                            dialog.dirty = true;
                        }
                        Err(error) => dialog.error = Some(error),
                    }
                }
                Err(error) => dialog.refuse(error),
                _ => {}
            }
        }
        self.start_transfer_probe(None);
    }
    pub(super) fn apply_transfer_alias(
        &mut self,
        owner: u64,
        revision: u64,
        alias: quickthorn_api::ResolvedAliasPath,
    ) {
        if let Some(dialog) = self
            .transfer_dialog
            .as_mut()
            .filter(|d| d.owner == owner && d.revision == revision)
        {
            dialog.preview_alias = Some(alias);
            dialog.validation = None;
            dialog.error = None;
            dialog.dirty = true;
        }
        self.start_transfer_probe(None);
    }
    fn default_verify(&self) -> bool {
        self.shell.with_workspace(|ws, reg, km| {
            match handle_query(Some(ws), reg, km, Query::Settings) {
                Ok(QueryResult::Settings(snapshot)) => {
                    snapshot.transfer.is_some_and(|transfer| transfer.verify)
                }
                _ => false,
            }
        })
    }

    pub(super) fn open_transfer(&mut self, operation: TransferOperation) -> FeedOutcome {
        self.open_transfer_to(operation, false)
    }

    /// `same_folder` starts from the source itself (Shift+F5).
    pub(super) fn open_transfer_to(
        &mut self,
        operation: TransferOperation,
        same_folder: bool,
    ) -> FeedOutcome {
        self.dismiss_transfer();
        match self
            .shell
            .with_workspace_mut(|ws, _| ws.prepare_transfer_to(operation, same_folder))
        {
            Ok(draft) => {
                self.transfer_owner = self.transfer_owner.wrapping_add(1);
                self.transfer_dialog = Some(TransferDialog {
                    owner: self.transfer_owner,
                    return_to_picker: false,
                    suggestions: None,
                    suggestion_index: None,
                    destination: draft.destination.clone(),
                    cursor: draft.destination.len(),
                    options_field: TransferField::Destination,
                    filter_text: String::new(),
                    filter: Ok(None),
                    verify: self.default_verify(),
                    verify_chosen: false,
                    speed_text: "off".into(),
                    speed_limit: Ok(None),
                    draft,
                    revision: 0,
                    validation: None,
                    preview_alias: None,
                    error: None,
                    dirty: true,
                    confirming: false,
                });
                self.mode = UiMode::TransferRequest;
                self.start_transfer_probe(None);
                self.record_outcome(FeedOutcome::NeedsConfirmation {
                    id: if operation == TransferOperation::Copy {
                        "file.copy"
                    } else {
                        "file.move"
                    }
                    .into(),
                })
            }
            Err(error) => self.record_outcome(FeedOutcome::Failed {
                message: error.to_string(),
            }),
        }
    }

    pub(super) fn open_favorite_transfer(&mut self, operation: TransferOperation) -> FeedOutcome {
        if self.transfer_dialog.is_some() {
            return FeedOutcome::Ignored;
        }
        let Some((args, context, displayed_alias)) = self.favorites.as_ref().and_then(|picker| {
            Some((
                picker.destination_args()?,
                picker.context().clone(),
                picker.displayed_alias().cloned(),
            ))
        }) else {
            return FeedOutcome::Ignored;
        };
        self.cancel_dynamic_detail(true);
        self.cancel_dynamic_command();
        let pick_query = Query::ResolveTransferDestination {
            query: args.clone(),
        };
        let prepared = self
            .shell
            .with_workspace_mut(|ws, _| ws.prepare_pick_query(&pick_query).map_err(ApiError::from));
        match prepared {
            Ok(Some(prepared)) => {
                let control = prepared.control();
                let (sender, receiver) = mpsc::sync_channel(1);
                self.favorite_transfer_pick = Some(FavoriteTransferPick {
                    control,
                    operation,
                    args,
                    context,
                    displayed_alias,
                    receiver,
                });
                std::thread::spawn(move || {
                    let _ = sender.send(prepared.perform());
                });
                FeedOutcome::Pending
            }
            Ok(None) => {
                self.finish_favorite_transfer(operation, args, context, displayed_alias, None)
            }
            Err(error) => self.record_outcome(FeedOutcome::Failed {
                message: format_api_error(&error),
            }),
        }
    }

    pub(super) fn cancel_favorite_transfer_pick(&mut self) {
        self.favorite_transfer_pick = None;
    }

    fn poll_favorite_transfer_pick(&mut self) {
        let Some(pending) = self.favorite_transfer_pick.as_ref() else {
            return;
        };
        let current = matches!(self.mode, UiMode::Favorites)
            && self.favorites.as_ref().is_some_and(|p| {
                p.context() == &pending.context
                    && p.destination_args().as_ref() == Some(&pending.args)
            });
        if !current {
            self.cancel_favorite_transfer_pick();
            return;
        }
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                self.place_notice = Some(format!(
                    "Resolving destination: {:?} · Esc Cancel",
                    pending.control.progress()
                ));
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.cancel_favorite_transfer_pick();
                self.last_error = Some("Destination worker stopped".into());
                return;
            }
        };
        let Some(pending) = self.favorite_transfer_pick.take() else {
            return;
        };
        self.finish_favorite_transfer(
            pending.operation,
            pending.args.clone(),
            pending.context.clone(),
            pending.displayed_alias.clone(),
            Some(result),
        );
    }

    fn finish_favorite_transfer(
        &mut self,
        operation: TransferOperation,
        args: quickthorn_api::FolderDestinationArgs,
        context: quickthorn_api::FolderOpenContext,
        displayed_alias: Option<quickthorn_api::ResolvedAliasPath>,
        outcome: Option<quickthorn_core::PickOutcome>,
    ) -> FeedOutcome {
        let result = self.shell.with_workspace(|ws, reg, km| {
            ws.finish_pick(outcome, |ws| {
                let QueryResult::FolderContext(current) = handle_query(
                    Some(ws),
                    reg,
                    km,
                    Query::FolderContext {
                        pane: Some(context.source.pane),
                    },
                )?
                else {
                    return Err(api_internal("expected folder context".into()));
                };
                if current.source != context.source {
                    return Err(api_internal(
                        "The source location changed. Reopen Favorites to choose it again.".into(),
                    ));
                }
                let QueryResult::TransferDestination(resolved) = handle_query(
                    Some(ws),
                    reg,
                    km,
                    Query::ResolveTransferDestination { query: args },
                )?
                else {
                    return Err(api_internal("expected destination".into()));
                };
                let destination = match &displayed_alias {
                    Some(alias) => alias.text.clone(),
                    None => destination_text(&resolved.destination).map_err(api_internal)?,
                };
                // Read last: a folder that changes while the destination resolves
                // would make an earlier reading out of date and refuse the copy.
                let window = query_list_window(
                    ws,
                    reg,
                    km,
                    context.source.tab,
                    &WindowRequest { offset: 0, len: 0 },
                )?;
                let source = quickthorn_api::FileSource {
                    source_id: window.source_id,
                    pane: context.source.pane,
                    tab: context.source.tab,
                    generation: window.generation,
                    fallback_index: window.cursor_index,
                };
                ws.prepare_recorded_transfer(
                    operation,
                    quickthorn_api::RecordedTransferSource::Pane { source },
                    destination,
                )
                .map_err(ApiError::from)
            })
            .map_err(ApiError::from)?
        });
        match result {
            Ok(draft) => {
                self.transfer_owner = self.transfer_owner.wrapping_add(1);
                self.transfer_dialog = Some(TransferDialog {
                    owner: self.transfer_owner,
                    return_to_picker: true,
                    suggestions: None,
                    suggestion_index: None,
                    destination: draft.destination.clone(),
                    cursor: draft.destination.len(),
                    options_field: TransferField::Destination,
                    filter_text: String::new(),
                    filter: Ok(None),
                    verify: self.default_verify(),
                    verify_chosen: false,
                    speed_text: "off".into(),
                    speed_limit: Ok(None),
                    draft,
                    revision: 0,
                    validation: None,
                    preview_alias: displayed_alias,
                    error: None,
                    dirty: true,
                    confirming: false,
                });
                self.mode = UiMode::TransferRequest;
                self.start_transfer_probe(None);
                FeedOutcome::NeedsConfirmation {
                    id: if operation == TransferOperation::Copy {
                        "file.copy"
                    } else {
                        "file.move"
                    }
                    .into(),
                }
            }
            Err(error) => self.record_outcome(FeedOutcome::Failed {
                message: format_api_error(&error),
            }),
        }
    }

    pub(super) fn dismiss_transfer(&mut self) {
        self.cancel_transfer_field_target();
        if let Some(pick) = &self.transfer_pick {
            pick.control.cancel();
        }
        if let Some(dialog) = self.transfer_dialog.take() {
            self.shell
                .with_workspace_mut(|ws, _| ws.release_transfer(dialog.draft.capture));
            self.mode = if dialog.return_to_picker && self.favorites.is_some() {
                UiMode::Favorites
            } else {
                UiMode::Normal
            };
        }
        // Retain the one worker slot until its actual provider call has returned.
    }

    fn start_transfer_probe(&mut self, interpretation: Option<TransferInterpretation>) {
        if self.transfer_worker.is_some() || self.transfer_pick.is_some() {
            return;
        }
        let Some(dialog) = self.transfer_dialog.as_mut() else {
            return;
        };
        if interpretation.is_none() && !dialog.dirty {
            return;
        }
        dialog.dirty = false;
        dialog.confirming = interpretation.is_some();
        let alias = dialog
            .validation
            .as_ref()
            .and_then(|v| v.alias.as_ref())
            .or(dialog.preview_alias.as_ref());
        {
            let reference = alias.and_then(|a| a.dynamic_resolution.clone());
            let result = self.shell.with_workspace_mut(|ws, _| {
                ws.prepare_transfer_picks(
                    dialog.draft.capture,
                    &[(dialog.destination.clone(), reference)],
                )
                .map_err(ApiError::from)
            });
            match result {
                Ok(Some(prepared)) => {
                    let control = prepared.control();
                    let (sender, receiver) = mpsc::sync_channel(1);
                    self.transfer_pick = Some(TransferPick {
                        control,
                        owner: dialog.owner,
                        revision: dialog.revision,
                        stage: PickStage::Prepare(interpretation),
                        receiver,
                    });
                    std::thread::spawn(move || {
                        let _ = sender.send(prepared.perform());
                    });
                    return;
                }
                Err(error) => {
                    dialog.refuse(error);
                    return;
                }
                Ok(None) => {}
            }
        }
        let prepared = self.shell.with_pick_paths(
            dialog.draft.capture,
            &[(
                dialog.destination.clone(),
                dialog
                    .validation
                    .as_ref()
                    .and_then(|v| v.alias.as_ref())
                    .or(dialog.preview_alias.as_ref())
                    .and_then(|a| a.dynamic_resolution.clone()),
            )],
            |ws, _, _| {
                let expectation = dialog
                    .validation
                    .as_ref()
                    .and_then(|v| v.alias.as_ref())
                    .or(dialog.preview_alias.as_ref())
                    .map(alias_expectation);
                if interpretation.is_some() {
                    ws.prepare_transfer_confirmation_with_options(
                        dialog.draft.capture,
                        dialog.destination.clone(),
                        expectation,
                        &dialog.options(),
                    )
                } else {
                    ws.prepare_transfer_preview(
                        dialog.draft.capture,
                        dialog.destination.clone(),
                        expectation.as_ref(),
                    )
                }
                .map_err(ApiError::from)
            },
        );
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                dialog.refuse(error);
                return;
            }
        };
        let (sender, receiver) = mpsc::sync_channel(1);
        self.transfer_worker = Some(TransferWorker {
            owner: dialog.owner,
            revision: dialog.revision,
            interpretation,
            receiver,
        });
        if prepared.requires_provider_work() {
            std::thread::spawn(move || {
                let _ = sender.send(prepared.perform());
            });
        } else {
            let _ = sender.send(prepared.perform());
        }
    }

    pub(super) fn poll_transfer(&mut self) {
        self.poll_favorite_transfer_pick();
        self.poll_transfer_pick();
        let result = self
            .transfer_worker
            .as_ref()
            .map(|worker| worker.receiver.try_recv());
        match result {
            Some(Ok(outcome)) => {
                let Some(worker) = self.transfer_worker.take() else {
                    return;
                };
                let current = self
                    .transfer_dialog
                    .as_ref()
                    .is_some_and(|d| d.owner == worker.owner && d.revision == worker.revision);
                if current {
                    {
                        let picked = self.shell.with_workspace_mut(|ws, _| {
                            ws.prepare_transfer_picks(
                                outcome.capture(),
                                &[(
                                    outcome.destination_text().to_owned(),
                                    outcome.dynamic_resolution(),
                                )],
                            )
                            .map_err(ApiError::from)
                        });
                        match picked {
                            Ok(Some(prepared)) => {
                                let control = prepared.control();
                                let (sender, receiver) = mpsc::sync_channel(1);
                                self.transfer_pick = Some(TransferPick {
                                    control,
                                    owner: worker.owner,
                                    revision: worker.revision,
                                    stage: PickStage::Finish {
                                        outcome: Box::new(outcome),
                                        interpretation: worker.interpretation,
                                    },
                                    receiver,
                                });
                                std::thread::spawn(move || {
                                    let _ = sender.send(prepared.perform());
                                });
                                return;
                            }
                            Err(error) => {
                                if let Some(dialog) = self.transfer_dialog.as_mut() {
                                    dialog.refuse(error);
                                }
                                return;
                            }
                            Ok(None) => {}
                        }
                    }
                    if let Some(interpretation) = worker.interpretation {
                        match self.shell.with_pick_paths(
                            outcome.capture(),
                            &[(
                                outcome.destination_text().to_owned(),
                                outcome.dynamic_resolution(),
                            )],
                            |ws, _, _| {
                                ws.finish_transfer_confirmation(outcome, interpretation)
                                    .map_err(ApiError::from)
                            },
                        ) {
                            Ok(confirmation) if confirmation.job.is_some() => {
                                if let Some(dialog) = &self.transfer_dialog {
                                    if let quickthorn_api::TransferSourceOrigin::Pane { pane } =
                                        dialog.draft.origin
                                    {
                                        self.shell
                                            .with_workspace_mut(|ws, _| ws.set_active_side(pane));
                                    }
                                }
                                self.favorites = None;
                                self.dismiss_transfer()
                            }
                            Ok(confirmation) => {
                                if let Some(dialog) = &mut self.transfer_dialog {
                                    dialog.dirty = confirmation.validation.refusal
                                        == Some(TransferRefusal::Busy);
                                    dialog.validation = Some(confirmation.validation);
                                    dialog.confirming = false;
                                }
                            }
                            Err(error) => {
                                if let Some(dialog) = &mut self.transfer_dialog {
                                    dialog.refuse(error);
                                }
                            }
                        }
                    } else {
                        let validation = self.shell.with_pick_paths(
                            outcome.capture(),
                            &[(
                                outcome.destination_text().to_owned(),
                                outcome.dynamic_resolution(),
                            )],
                            |ws, _, _| {
                                ws.finish_transfer_validation_checked(outcome)
                                    .map_err(ApiError::from)
                            },
                        );
                        if let Some(dialog) = &mut self.transfer_dialog {
                            match validation {
                                Ok(validation) => {
                                    dialog.dirty =
                                        validation.refusal == Some(TransferRefusal::Busy);
                                    dialog.preview_alias = validation.alias.clone();
                                    dialog.validation = Some(validation);
                                }
                                Err(error) => dialog.refuse(error),
                            }
                        }
                    }
                }
            }
            Some(Err(TryRecvError::Disconnected)) => {
                let worker = self.transfer_worker.take();
                if let Some(dialog) = self.transfer_dialog.as_mut().filter(|dialog| {
                    worker.as_ref().is_some_and(|worker| {
                        worker.owner == dialog.owner && worker.revision == dialog.revision
                    })
                }) {
                    dialog.error = Some(
                        "Destination check worker stopped. Edit the destination to retry.".into(),
                    );
                    dialog.confirming = false;
                }
            }
            _ => {}
        }
        self.start_transfer_probe(None);
    }

    fn poll_transfer_pick(&mut self) {
        let Some(pending) = self.transfer_pick.as_ref() else {
            return;
        };
        if !self
            .transfer_dialog
            .as_ref()
            .is_some_and(|d| d.owner == pending.owner && d.revision == pending.revision)
        {
            pending.control.cancel();
        }
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.transfer_pick = None;
                return;
            }
        };
        let Some(pending) = self.transfer_pick.take() else {
            return;
        };
        if !self
            .transfer_dialog
            .as_ref()
            .is_some_and(|d| d.owner == pending.owner && d.revision == pending.revision)
        {
            return;
        }
        match pending.stage {
            PickStage::Suggestion(query) => {
                self.finish_transfer_suggestion(
                    pending.owner,
                    pending.revision,
                    query,
                    Some(result),
                );
            }
            PickStage::Prepare(interpretation) => {
                let Some(dialog) = self.transfer_dialog.as_ref() else {
                    return;
                };
                let expectation = dialog
                    .validation
                    .as_ref()
                    .and_then(|v| v.alias.as_ref())
                    .or(dialog.preview_alias.as_ref())
                    .map(alias_expectation);
                let prepared = self.shell.with_workspace_mut(|ws, _| {
                    ws.finish_pick(Some(result), |ws| {
                        if interpretation.is_some() {
                            ws.prepare_transfer_confirmation_with_options(
                                dialog.draft.capture,
                                dialog.destination.clone(),
                                expectation,
                                &dialog.options(),
                            )
                        } else {
                            ws.prepare_transfer_preview(
                                dialog.draft.capture,
                                dialog.destination.clone(),
                                expectation.as_ref(),
                            )
                        }
                    })
                    .map_err(ApiError::from)
                    .and_then(|r| r.map_err(ApiError::from))
                });
                match prepared {
                    Ok(prepared) => {
                        let (sender, receiver) = mpsc::sync_channel(1);
                        self.transfer_worker = Some(TransferWorker {
                            owner: pending.owner,
                            revision: pending.revision,
                            interpretation,
                            receiver,
                        });
                        std::thread::spawn(move || {
                            let _ = sender.send(prepared.perform());
                        });
                    }
                    Err(error) => {
                        if let Some(dialog) = self.transfer_dialog.as_mut() {
                            dialog.refuse(error);
                        }
                    }
                }
            }
            PickStage::Finish {
                outcome,
                interpretation,
            } => {
                let finished = self.shell.with_workspace_mut(|ws, _| {
                    ws.finish_pick(Some(result), |ws| match interpretation {
                        Some(interpretation) => ws
                            .finish_transfer_confirmation(*outcome, interpretation)
                            .map(|r| (r.job.is_some(), r.validation)),
                        None => ws
                            .finish_transfer_validation_checked(*outcome)
                            .map(|v| (false, v)),
                    })
                    .map_err(ApiError::from)
                    .and_then(|r| r.map_err(ApiError::from))
                });
                match finished {
                    Ok((true, _)) => {
                        self.favorites = None;
                        self.dismiss_transfer();
                    }
                    Ok((false, validation)) => {
                        if let Some(dialog) = self.transfer_dialog.as_mut() {
                            dialog.dirty = validation.refusal == Some(TransferRefusal::Busy);
                            dialog.preview_alias = validation.alias.clone();
                            dialog.validation = Some(validation);
                            dialog.confirming = false;
                        }
                    }
                    Err(error) => {
                        if let Some(dialog) = self.transfer_dialog.as_mut() {
                            dialog.refuse(error);
                        }
                    }
                }
            }
        }
    }

    fn refresh_transfer_suggestions(&mut self) {
        let Some(dialog) = &self.transfer_dialog else {
            return;
        };
        let (owner, generation, text) = (dialog.owner, dialog.revision, dialog.destination.clone());
        let query = quickthorn_api::FolderSearchArgs {
            context: None,
            alias_len: 20,
            mode: quickthorn_api::FolderSearchMode::Destination,
            generation,
            text: text.clone(),
            source: quickthorn_api::FolderSearchSource::Favorites,
            offset: 0,
            len: 20,
            expected_revision: None,
            outline: false,
        };
        let reply = if text.trim().is_empty() {
            None
        } else {
            Some(self.query_folder_search(query))
        };
        let Some(dialog) = &mut self.transfer_dialog else {
            return;
        };
        if dialog.owner != owner || dialog.revision != generation || dialog.destination != text {
            return;
        }
        dialog.suggestion_index = None;
        dialog.suggestions = None;
        match reply {
            Some(Ok(window))
                if window.generation == generation
                    && window.text == text
                    && window.mode == quickthorn_api::FolderSearchMode::Destination
                    && suggestion_count(&window) > 0 =>
            {
                dialog.suggestions = Some(window);
            }
            Some(Err(error)) => {
                dialog.error = Some(format_api_error(&error));
            }
            _ => {}
        }
    }

    pub(super) fn cancel_transfer_suggestion_pick(&mut self) {
        if self
            .transfer_pick
            .as_ref()
            .is_some_and(|pick| matches!(&pick.stage, PickStage::Suggestion(_)))
        {
            if let Some(pick) = self.transfer_pick.take() {
                pick.control.cancel();
            }
        }
    }

    fn choose_transfer_suggestion(&mut self) {
        self.cancel_transfer_field_target();
        self.cancel_transfer_suggestion_pick();
        if let Some(text) = self.transfer_dialog.as_ref().and_then(|dialog| {
            let window = dialog.suggestions.as_ref()?;
            alias_completions(window)?
                .get(dialog.suggestion_index.unwrap_or(0))
                .map(|row| row.insert_text.clone())
        }) {
            if let Some(dialog) = &mut self.transfer_dialog {
                dialog.destination = text;
                dialog.cursor = dialog.destination.len();
                dialog.revision = dialog.revision.wrapping_add(1);
                dialog.validation = None;
                dialog.preview_alias = None;
                dialog.error = None;
                dialog.dirty = true;
                dialog.suggestions = None;
                dialog.suggestion_index = None;
            }
            self.start_transfer_probe(None);
            return;
        }
        let Some((owner, revision, query)) = self.transfer_dialog.as_ref().and_then(|dialog| {
            let window = dialog.suggestions.as_ref()?;
            let row = window.rows.get(dialog.suggestion_index?)?;
            Some((
                dialog.owner,
                dialog.revision,
                quickthorn_api::FolderDestinationArgs {
                    input: quickthorn_api::FolderDestinationInput::SearchResult {
                        id: row.id.clone(),
                        query: quickthorn_api::FolderSearchArgs {
                            context: None,
                            alias_len: 20,
                            mode: quickthorn_api::FolderSearchMode::Destination,
                            generation: dialog.revision,
                            text: dialog.destination.clone(),
                            source: quickthorn_api::FolderSearchSource::Favorites,
                            offset: 0,
                            len: 20,
                            expected_revision: None,
                            outline: false,
                        },
                        revision: window.revision.clone(),
                    },
                    context: None,
                    generation: dialog.revision,
                },
            ))
        }) else {
            return;
        };
        let pick_query = Query::ResolveTransferDestination {
            query: query.clone(),
        };
        match self
            .shell
            .with_workspace_mut(|ws, _| ws.prepare_pick_query(&pick_query).map_err(ApiError::from))
        {
            Ok(Some(prepared)) => {
                if let Some(previous) = self.transfer_pick.take() {
                    previous.control.cancel();
                }
                let control = prepared.control();
                let (sender, receiver) = mpsc::sync_channel(1);
                self.transfer_pick = Some(TransferPick {
                    control,
                    owner,
                    revision,
                    stage: PickStage::Suggestion(query),
                    receiver,
                });
                std::thread::spawn(move || {
                    let _ = sender.send(prepared.perform());
                });
            }
            Ok(None) => self.finish_transfer_suggestion(owner, revision, query, None),
            Err(error) => {
                if let Some(dialog) = self.transfer_dialog.as_mut() {
                    dialog.refuse(error);
                }
            }
        }
    }

    fn finish_transfer_suggestion(
        &mut self,
        owner: u64,
        revision: u64,
        query: quickthorn_api::FolderDestinationArgs,
        outcome: Option<quickthorn_core::PickOutcome>,
    ) {
        let result = self.shell.with_workspace(|ws, reg, km| {
            ws.finish_pick(outcome, |ws| {
                match handle_query(
                    Some(ws),
                    reg,
                    km,
                    Query::ResolveTransferDestination { query },
                )? {
                    QueryResult::TransferDestination(resolved)
                        if resolved.generation == revision =>
                    {
                        destination_text(&resolved.destination).map_err(api_internal)
                    }
                    _ => Err(api_internal(
                        "The destination changed. Choose it again.".into(),
                    )),
                }
            })
            .map_err(ApiError::from)?
        });
        let Some(dialog) = &mut self.transfer_dialog else {
            return;
        };
        if dialog.owner != owner || dialog.revision != revision {
            return;
        }
        match result {
            Ok(text) => {
                dialog.destination = text;
                dialog.cursor = dialog.destination.len();
                dialog.revision = dialog.revision.wrapping_add(1);
                dialog.validation = None;
                dialog.preview_alias = None;
                dialog.error = None;
                dialog.dirty = true;
                dialog.suggestions = None;
                dialog.suggestion_index = None;
                self.start_transfer_probe(None);
            }
            Err(error) => dialog.error = Some(format_api_error(&error)),
        }
    }

    pub(super) fn handle_transfer_key(&mut self, event: crossterm::event::KeyEvent) -> FeedOutcome {
        use crossterm::event::{KeyCode, KeyModifiers};
        if event.kind != crossterm::event::KeyEventKind::Press {
            return FeedOutcome::Ignored;
        }
        if self
            .transfer_dialog
            .as_ref()
            .is_some_and(|d| d.options_field == TransferField::Destination)
            && self.is_field_show_target(event)
        {
            if let Some((owner, revision, text)) = self.transfer_alias_field() {
                return self.begin_field_target(
                    text,
                    super::dynamic_targets::FieldOwner::Transfer { owner, revision },
                );
            }
        }
        if !self.dynamic_chords.is_empty() {
            return FeedOutcome::Pending;
        }
        match event.code {
            KeyCode::Esc => {
                if self.transfer_pick.is_some() || self.transfer_field_pending() {
                    self.dismiss_transfer();
                    return FeedOutcome::Ignored;
                }
                if let Some(dialog) = self
                    .transfer_dialog
                    .as_mut()
                    .filter(|dialog| dialog.suggestions.is_some())
                {
                    dialog.suggestions = None;
                    dialog.suggestion_index = None;
                } else {
                    self.dismiss_transfer();
                }
            }
            KeyCode::Down | KeyCode::Up => {
                let mut changed = false;
                if let Some(dialog) = &mut self.transfer_dialog {
                    if let Some(window) = &dialog.suggestions {
                        let previous = dialog.suggestion_index;
                        dialog.suggestion_index =
                            if event.code == KeyCode::Down {
                                Some(dialog.suggestion_index.map_or(0, |index| {
                                    (index + 1).min(suggestion_count(window) - 1)
                                }))
                            } else {
                                dialog
                                    .suggestion_index
                                    .and_then(|index| index.checked_sub(1))
                            };
                        changed = previous != dialog.suggestion_index;
                    }
                }
                if changed {
                    self.cancel_transfer_field_target();
                    self.cancel_transfer_suggestion_pick();
                }
            }
            KeyCode::Enter => {
                if self.transfer_dialog.as_ref().is_some_and(|dialog| {
                    dialog.options_field == TransferField::Destination
                        && dialog.suggestion_index.is_some()
                }) {
                    self.choose_transfer_suggestion();
                    return FeedOutcome::Ignored;
                }
                let interpretation = self
                    .transfer_dialog
                    .as_ref()
                    .filter(|d| !d.confirming && d.filter.is_ok() && d.speed_limit.is_ok())
                    .and_then(|d| d.validation.as_ref())
                    // Enter acknowledges the new displayed meaning; core still checks it fresh.
                    .filter(|v| {
                        v.refusal.is_none()
                            || v.refusal == Some(TransferRefusal::InterpretationChanged)
                    })
                    .and_then(|v| v.interpretation);
                if interpretation.is_some() {
                    self.start_transfer_probe(interpretation);
                }
            }
            KeyCode::Tab
                if !event.modifiers.contains(KeyModifiers::SHIFT)
                    && self
                        .transfer_dialog
                        .as_ref()
                        .filter(|dialog| {
                            dialog.options_field == TransferField::Destination && !dialog.confirming
                        })
                        .and_then(|dialog| dialog.suggestions.as_ref())
                        .and_then(alias_completions)
                        .is_some() =>
            {
                self.choose_transfer_suggestion();
            }
            KeyCode::Tab | KeyCode::BackTab => {
                if let Some(dialog) = &mut self.transfer_dialog {
                    if !dialog.confirming {
                        let backwards = event.code == KeyCode::BackTab
                            || event.modifiers.contains(KeyModifiers::SHIFT);
                        dialog.options_field = dialog.options_field.cycle(backwards);
                        dialog.suggestions = None;
                        dialog.suggestion_index = None;
                    }
                }
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End => {
                if let Some(dialog) = self.transfer_dialog.as_mut().filter(|dialog| {
                    dialog.options_field == TransferField::Destination && !dialog.confirming
                }) {
                    dialog.cursor = match event.code {
                        KeyCode::Left => previous_boundary(&dialog.destination, dialog.cursor),
                        KeyCode::Right => next_boundary(&dialog.destination, dialog.cursor),
                        KeyCode::Home => 0,
                        _ => dialog.destination.len(),
                    };
                }
            }
            KeyCode::Backspace | KeyCode::Delete | KeyCode::Char(_) => {
                if let Some(dialog) = &mut self.transfer_dialog {
                    if dialog.confirming {
                        return FeedOutcome::Ignored;
                    }
                    match dialog.options_field {
                        TransferField::Filter => {
                            if !crate::transfer::edit_option_text(&mut dialog.filter_text, event) {
                                return FeedOutcome::Ignored;
                            }
                            dialog.filter = if dialog.filter_text.trim().is_empty() {
                                Ok(None)
                            } else {
                                let query = Query::ParseTransferFilter {
                                    text: dialog.filter_text.clone(),
                                    match_case: false,
                                };
                                self.shell.with_workspace(|ws, reg, km| {
                                    match handle_query(Some(ws), reg, km, query) {
                                        Ok(QueryResult::TransferFilter(filter)) => Ok(Some(filter)),
                                        Err(error) => Err(format_api_error(&error)),
                                        Ok(_) => Err("Could not check the filter.".into()),
                                    }
                                })
                            };
                            return FeedOutcome::Ignored;
                        }
                        TransferField::Verify => {
                            if event.code == KeyCode::Char(' ') && dialog.verify_available() {
                                dialog.verify = !dialog.verify;
                                dialog.verify_chosen = true;
                            }
                            return FeedOutcome::Ignored;
                        }
                        TransferField::SpeedLimit => {
                            if crate::transfer::edit_option_text(&mut dialog.speed_text, event) {
                                dialog.speed_limit =
                                    crate::transfer::parse_limit(&dialog.speed_text);
                            }
                            return FeedOutcome::Ignored;
                        }
                        TransferField::Destination => {}
                    }
                    {
                        match event.code {
                            KeyCode::Char('u') if event.modifiers == KeyModifiers::CONTROL => {
                                dialog.destination.clear();
                                dialog.cursor = 0;
                            }
                            KeyCode::Backspace => {
                                let before = previous_boundary(&dialog.destination, dialog.cursor);
                                dialog.destination.drain(before..dialog.cursor);
                                dialog.cursor = before;
                            }
                            KeyCode::Delete => {
                                dialog.destination.drain(
                                    dialog.cursor
                                        ..next_boundary(&dialog.destination, dialog.cursor),
                                );
                            }
                            KeyCode::Char(c)
                                if !c.is_control()
                                    && (!event
                                        .modifiers
                                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                                        || event.modifiers.contains(
                                            KeyModifiers::CONTROL | KeyModifiers::ALT,
                                        )) =>
                            {
                                dialog.destination.insert(dialog.cursor, c);
                                dialog.cursor += c.len_utf8();
                            }
                            _ => return FeedOutcome::Ignored,
                        }
                        dialog.revision = dialog.revision.wrapping_add(1);
                        dialog.validation = None;
                        dialog.preview_alias = None;
                        dialog.error = None;
                        dialog.dirty = true;
                    }
                }
                self.refresh_transfer_suggestions();
                self.start_transfer_probe(None);
            }
            _ => {}
        }
        FeedOutcome::Ignored
    }

    pub(super) fn draw_transfer_dialog(&mut self, frame: &mut Frame, area: Rect, theme: &TuiTheme) {
        let Some(dialog) = &self.transfer_dialog else {
            return;
        };
        let width = area.width.min(78);
        let height = area
            .height
            .min(if dialog.suggestions.is_some() { 25 } else { 20 });
        let outer = Rect::new(
            area.x + area.width.saturating_sub(width) / 2,
            area.y + area.height.saturating_sub(height) / 2,
            width,
            height,
        );
        let title = if dialog.draft.operation == TransferOperation::Copy {
            "Copy"
        } else {
            "Move"
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .title(title)
            .style(theme.surface);
        let inner = block.inner(outer);
        frame.render_widget(Clear, outer);
        frame.render_widget(block, outer);
        let meaning = match dialog.validation.as_ref().and_then(|v| v.interpretation) {
            Some(TransferInterpretation::Directory) => {
                "Directory: items keep their original names."
            }
            Some(TransferInterpretation::ExactPath) => {
                "Exact path: the last part is the item's new name."
            }
            None => "Checking destination…",
        };
        let total = dialog
            .draft
            .total_bytes
            .map(|n| format!("{n} bytes"))
            .unwrap_or_else(|| "Unknown".into());
        let count = dialog.draft.count;
        let refusal = dialog
            .validation
            .as_ref()
            .and_then(|v| v.refusal)
            .map(transfer_refusal)
            .unwrap_or_default();
        let prefix = presentation::escape(&dialog.destination[..dialog.cursor]);
        let suffix = presentation::escape(&dialog.destination[dialog.cursor..]);
        let field_width = usize::from(inner.width.saturating_sub(13));
        let start = presentation::width(&prefix).saturating_sub(field_width.saturating_sub(1));
        let field = presentation::clip(
            &presentation::pan(&format!("{prefix}▏{suffix}"), start),
            field_width,
            "",
        );
        let origin = match dialog.draft.origin {
            quickthorn_api::TransferSourceOrigin::Pane {
                pane: PaneSide::Left,
            } => "Left pane",
            quickthorn_api::TransferSourceOrigin::Pane {
                pane: PaneSide::Right,
            } => "Right pane",
            quickthorn_api::TransferSourceOrigin::Dropped => "Dropped items",
        };
        let mut text = format!(
            "{origin} | {count} {} | Total: {total}\nDestination: {field}\n{}",
            if count == 1 { "item" } else { "items" },
            meaning,
        );
        if let Some(pick) = &self.transfer_pick {
            text.push_str(&format!(
                "\nResolving target: {:?} · Esc Cancel",
                pick.control.progress()
            ));
        }
        if let Some(progress) = self.transfer_field_progress() {
            text.push_str(&format!("\n{progress}"));
        }
        if let Some(alias) = dialog
            .validation
            .as_ref()
            .and_then(|v| v.alias.as_ref())
            .or(dialog.preview_alias.as_ref())
        {
            text.push_str(&format!(
                "\n{} | {} → {}{}",
                presentation::escape(&alias.label),
                presentation::escape(&alias.text),
                presentation::escape(&alias.display),
                alias
                    .connection_label
                    .as_ref()
                    .map(|label| format!(" | {}", presentation::escape(label)))
                    .unwrap_or_default()
            ));
        }
        text.push_str(&format!(
            "\n{refusal}\n{}",
            dialog
                .error
                .as_deref()
                .map(presentation::escape)
                .unwrap_or_default()
        ));
        if inner.height < 14 && dialog.options_field != TransferField::Destination {
            text.clear();
        }
        let marker = |field| {
            if dialog.options_field == field {
                ">"
            } else {
                " "
            }
        };
        let verify = dialog.verify && dialog.verify_available();
        // Option text echoes on one line, keeping its end (where typing happens), so
        // a long filter cannot push its parse error out of the fixed-height dialog.
        // ponytail: counts chars, not display width; wide glyphs may still wrap.
        let room = usize::from(inner.width).saturating_sub("> Speed limit: ".len());
        let one_line = |value: &str| {
            let value = presentation::escape(value);
            let count = value.chars().count();
            if count <= room {
                value
            } else {
                let tail: String = value.chars().skip(count - room.saturating_sub(1)).collect();
                format!("…{tail}")
            }
        };
        text.push_str(&format!(
            "\nOptions\n{} Filter: {}\n{} Verify: {}\n{} Speed limit: {}",
            marker(TransferField::Filter),
            one_line(&dialog.filter_text),
            marker(TransferField::Verify),
            if verify { "On" } else { "Off" },
            marker(TransferField::SpeedLimit),
            one_line(&dialog.speed_text)
        ));
        if let Some(validation) = &dialog.validation {
            match &validation.verify {
                Some(VerifyAvailability::Unavailable { reason: VerifyUnavailableReason::StagedReadbackUnsupported }) =>
                    text.push_str("\nThis destination cannot read a staged copy back."),
                Some(VerifyAvailability::Unavailable { reason: VerifyUnavailableReason::DestinationUnavailable }) =>
                    text.push_str("\nVerification is unavailable until the destination is ready."),
                _ if dialog.options_field == TransferField::Verify =>
                    text.push_str("\nSpace toggles Verify. Copies take about twice as long. Local reads may come from memory."),
                _ => {}
            }
            if validation.destination_remote == Some(true) {
                text.push_str("\nVerification reads the copy back over the connection.");
            }
        }
        match &dialog.filter {
            Ok(Some(filter)) => {
                // One line per list, clipped, so a long interpretation cannot
                // push a later error out of the dialog.
                for line in crate::transfer::filter_text(filter).lines() {
                    text.push('\n');
                    text.push_str(&presentation::clip(line, usize::from(inner.width), "…"));
                }
                text.push_str("\nTotals before filtering. Transferred totals follow the scan.");
            }
            Err(error) => {
                text.push('\n');
                text.push_str(&presentation::escape(error));
            }
            Ok(None) => {}
        }
        if verify {
            text.push_str("\nCopies will be verified.");
        }
        match &dialog.speed_limit {
            Ok(Some(rate)) => text.push_str(&format!(
                " Limit: {}.",
                crate::transfer::limit_text(Some(*rate))
            )),
            Err(error) => {
                text.push('\n');
                text.push_str(&presentation::escape(error));
            }
            Ok(None) => {}
        }
        if let Some(window) = &dialog.suggestions {
            text.push_str(if alias_completions(window).is_some() {
                "\nAlias names (Tab fills):"
            } else {
                "\nFavorites suggestions (Down to choose):"
            });
            let start = dialog.suggestion_index.unwrap_or(0).saturating_sub(4);
            if let Some(rows) = alias_completions(window) {
                for (index, row) in rows.iter().enumerate().skip(start).take(5) {
                    text.push_str(&format!(
                        "\n{} {} | {} | {}",
                        if dialog.suggestion_index == Some(index) {
                            ">"
                        } else {
                            " "
                        },
                        presentation::escape(&row.insert_text),
                        presentation::escape(&row.label),
                        presentation::escape(&row.display)
                    ));
                }
            }
            for (index, row) in window.rows.iter().enumerate().skip(start).take(5) {
                let reason = row
                    .destination
                    .as_ref()
                    .and_then(|destination| destination_text(destination).err())
                    .unwrap_or_default();
                let width = usize::from(inner.width);
                let name_width = if reason.is_empty() {
                    width.saturating_sub(3)
                } else {
                    width / 2
                };
                let name = presentation::clip(&presentation::escape(&row.name), name_width, "…");
                let line = format!(
                    "{} {name} {}",
                    if dialog.suggestion_index == Some(index) {
                        ">"
                    } else {
                        " "
                    },
                    presentation::escape(&reason)
                );
                text.push('\n');
                text.push_str(&presentation::clip(&line, width, "…"));
            }
        }
        let body = Rect::new(
            inner.x,
            inner.y,
            inner.width,
            inner.height.saturating_sub(1),
        );
        frame.render_widget(
            Paragraph::new(text)
                .style(theme.primary)
                .wrap(ratatui::widgets::Wrap { trim: false }),
            body,
        );
        if inner.height > 0 {
            let footer = Rect::new(inner.x, inner.bottom().saturating_sub(1), inner.width, 1);
            frame.render_widget(
                Paragraph::new(format!("Tab Fields   Enter {title}   Esc Cancel"))
                    .style(theme.muted),
                footer,
            );
        }
    }
}

/// The Verify value a confirmed dialog submits. `chosen` is the user's own
/// toggle, if any.
pub(super) fn verify_choice(
    chosen: Option<bool>,
    availability: Option<&VerifyAvailability>,
) -> Option<bool> {
    match chosen {
        // Core refuses an explicit on where the destination cannot read back.
        Some(on) => Some(on),
        None if matches!(availability, Some(VerifyAvailability::Unavailable { .. })) => Some(false),
        None => None,
    }
}

fn alias_expectation(
    alias: &quickthorn_api::ResolvedAliasPath,
) -> quickthorn_api::AliasPathExpectation {
    quickthorn_api::AliasPathExpectation {
        dynamic_resolution: alias.dynamic_resolution.clone(),
        text: alias.text.clone(),
        store_revision: alias.store_revision.clone(),
        target: alias.target.clone(),
        directory_intent: alias.directory_intent,
        bare: alias.bare,
    }
}
fn alias_completions(
    window: &quickthorn_api::FolderSearchWindow,
) -> Option<&[quickthorn_api::AliasCompletion]> {
    match &window.entry {
        Some(quickthorn_api::FolderEntryObservation::Alias {
            completions: Some(window),
            ..
        }) => Some(&window.rows),
        _ => None,
    }
}
fn suggestion_count(window: &quickthorn_api::FolderSearchWindow) -> usize {
    alias_completions(window).map_or(window.rows.len(), <[_]>::len)
}

fn previous_boundary(text: &str, cursor: usize) -> usize {
    text[..cursor]
        .char_indices()
        .last()
        .map(|(i, _)| i)
        .unwrap_or(0)
}
fn next_boundary(text: &str, cursor: usize) -> usize {
    text[cursor..]
        .chars()
        .next()
        .map(|c| cursor + c.len_utf8())
        .unwrap_or(cursor)
}

fn transfer_refusal(reason: TransferRefusal) -> &'static str {
    match reason {
        TransferRefusal::InterpretationChanged => {
            "The destination meaning changed. Check it and confirm again."
        }
        TransferRefusal::StaleCapture => {
            "Selection or location changed. Esc, then reopen Copy or Move."
        }
        TransferRefusal::Busy => "Waiting for the previous destination check.",
        TransferRefusal::InvalidPath => {
            "Enter a full path, at most 1024 bytes, without control characters."
        }
        TransferRefusal::Unavailable => {
            "Cannot reach the source or destination. Check the drive or network folder."
        }
        TransferRefusal::MissingDirectory => {
            "The destination folder does not exist. Choose an existing folder."
        }
        TransferRefusal::NotDirectory => "The destination must be a folder for these items.",
        TransferRefusal::UnsupportedDirectoryAlias => {
            "Quickthorn cannot safely use this folder link as a destination."
        }
        TransferRefusal::ReadOnly => "Quickthorn cannot write to this destination.",
        TransferRefusal::UnsupportedSource => "Quickthorn cannot copy or move from this location.",
        TransferRefusal::SameSource => "The destination is the source itself. Choose another path.",
        TransferRefusal::Descendant => "A folder cannot be copied or moved into itself.",
        TransferRefusal::IdentityUnavailable => {
            "Quickthorn cannot tell whether these two folders are the same one."
        }
    }
}

fn destination_text(
    destination: &quickthorn_api::FolderTransferDestination,
) -> Result<String, String> {
    use quickthorn_api::FolderDestinationAvailability as Availability;
    match &destination.availability {
        Availability::Available => destination
            .editable_text
            .clone()
            .ok_or_else(|| "This destination cannot be represented as editable text.".into()),
        Availability::NotConnected { .. } => Err("Not connected. Open this favorite first.".into()),
        Availability::NeedsRepair { reason } | Availability::Unsupported { reason } => {
            Err(reason.clone())
        }
        Availability::NotRepresentable => {
            Err("This destination cannot be represented as editable text.".into())
        }
    }
}
#[cfg(test)]
mod owner_tests {
    use super::*;
    #[test]
    fn group8_field_obsolete_disconnected_worker_cannot_error_new_dialog() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("chosen"), b"source").unwrap();
        let mut app = crate::test_support::open_isolated_app(root.path());
        app.shell.with_workspace_mut(|ws, _| {
            while !ws
                .column(PaneSide::Left)
                .active()
                .file()
                .unwrap()
                .session()
                .is_complete()
            {
                std::thread::yield_now();
            }
            ws.select_all().unwrap();
        });
        app.open_transfer(TransferOperation::Copy);
        let old_owner = app.transfer_dialog.as_ref().unwrap().owner;
        let (sender, receiver) = mpsc::sync_channel(1);
        drop(sender);
        app.transfer_worker = Some(TransferWorker {
            owner: old_owner,
            revision: 0,
            interpretation: None,
            receiver,
        });
        app.dismiss_transfer();
        app.open_transfer(TransferOperation::Copy);
        app.poll_transfer();
        assert!(
            app.transfer_dialog.as_ref().unwrap().error.is_none(),
            "obsolete owner's disconnected reply must be ignored"
        );
    }
}
