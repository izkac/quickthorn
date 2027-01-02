use quickthorn_api::{
    ArchiveTestFailure, ArchiveTestFailureKind, ArchiveTestSummary, Command, ConflictDecision,
    DecisionAvailability, JobInfo, JobState, ParkedDecisions, ReadOnlyDecision, ReadOnlyQuestion,
    UndoInfo, UndoState,
};

pub(crate) fn archive_test_lines(summary: &ArchiveTestSummary, state: JobState) -> Vec<String> {
    let mut lines = vec![format!(
        "{} of {} members verified",
        summary.ok, summary.checked
    )];
    if state == JobState::Cancelled {
        lines.push("Test cancelled".into());
    }
    if summary.failures.is_empty() && summary.overflow == 0 && state == JobState::Completed {
        lines.push("No errors".into());
    }
    lines.extend(summary.failures.iter().map(archive_failure_line));
    if summary.overflow > 0 {
        lines.push(format!("{} more failures omitted", summary.overflow));
    }
    lines
}

fn archive_failure_line(failure: &ArchiveTestFailure) -> String {
    let (kind, diagnostic) = match &failure.failure {
        ArchiveTestFailureKind::Corrupt(reason) => ("Corrupt", reason.as_str()),
        ArchiveTestFailureKind::Encrypted => ("Encrypted", ""),
        ArchiveTestFailureKind::Unsupported(reason) => ("Unsupported", reason.as_str()),
        ArchiveTestFailureKind::Unreadable(reason) => ("Unreadable", reason.as_str()),
    };
    let archive = crate::presentation::escape(&failure.archive);
    let location = failure.member.as_ref().map_or_else(
        || archive.clone(),
        |member| format!("{} ({archive})", crate::presentation::escape(member)),
    );
    if diagnostic.is_empty() {
        format!("{location}: {kind}")
    } else {
        format!(
            "{location}: {kind} — {}",
            crate::presentation::escape(diagnostic)
        )
    }
}

pub(crate) fn primary_job_command(job: &JobInfo) -> Option<Command> {
    if job.awaiting_resume && !job.state.is_terminal() {
        return Some(Command::ResumeRecovered { job: job.id });
    }
    match job.state {
        JobState::Running => Some(Command::PauseJob { job: job.id }),
        JobState::Paused => Some(Command::ResumeJob { job: job.id }),
        _ => None,
    }
}

pub(crate) fn can_cancel_job(job: &JobInfo) -> bool {
    !job.state.is_terminal()
}

/// Whether the Actions view has a collision, failure or read-only question to review.
pub(crate) fn has_parked_question(job: &JobInfo) -> bool {
    job.state == JobState::AwaitingDecision
        && (job.parked_on.is_some()
            || job.parked_failure.is_some()
            || read_only_question(job).is_some())
}

/// The read-only item a parked delete is asking about.
pub(crate) fn read_only_question(job: &JobInfo) -> Option<&ReadOnlyQuestion> {
    match &job.decisions {
        Some(ParkedDecisions::ReadOnly(question)) if job.state == JobState::AwaitingDecision => {
            Some(question)
        }
        _ => None,
    }
}

fn read_only_kind(question: &ReadOnlyQuestion) -> &'static str {
    if question.is_dir {
        "folder"
    } else {
        "file"
    }
}

const READ_ONLY_ANSWERS: [(char, &str, ReadOnlyDecision, bool); 4] = [
    ('d', "d Delete", ReadOnlyDecision::Delete, false),
    (
        'e',
        "e Delete all read-only",
        ReadOnlyDecision::Delete,
        true,
    ),
    ('s', "s Skip", ReadOnlyDecision::Skip, false),
    ('a', "a Skip all read-only", ReadOnlyDecision::Skip, true),
];

fn read_only_availability(
    question: &ReadOnlyQuestion,
    decision: ReadOnlyDecision,
) -> &DecisionAvailability {
    match decision {
        ReadOnlyDecision::Delete => &question.decisions.delete,
        ReadOnlyDecision::Skip => &question.decisions.skip,
    }
}

fn read_only_command(job: &JobInfo, key: char) -> Option<Command> {
    let question = read_only_question(job)?;
    let (_, _, decision, apply_to_all) = READ_ONLY_ANSWERS
        .into_iter()
        .find(|answer| answer.0 == key)?;
    (*read_only_availability(question, decision) == DecisionAvailability::Available).then_some(
        Command::ResolveReadOnly {
            job: job.id,
            decision,
            apply_to_all,
            expected_generation: Some(job.generation),
        },
    )
}

/// The footer of the read-only question: one available answer per line.
pub(crate) fn read_only_controls(job: &JobInfo) -> String {
    let mut lines: Vec<&str> = READ_ONLY_ANSWERS
        .into_iter()
        .filter(|answer| read_only_command(job, answer.0).is_some())
        .map(|answer| answer.1)
        .collect();
    lines.extend(["c Cancel", "v Review | Esc Back"]);
    lines.join("\n")
}

/// The Actions view text naming the item a read-only question is about.
pub(crate) fn read_only_facts(job: &JobInfo) -> String {
    let Some(question) = read_only_question(job) else {
        return String::new();
    };
    let mut facts = format!(
        "\nRead-only {}, generation {}\n{}",
        read_only_kind(question),
        job.generation,
        crate::presentation::escape(question.path.as_str())
    );
    for (label, choice) in [
        ("Delete", &question.decisions.delete),
        ("Skip", &question.decisions.skip),
    ] {
        if let DecisionAvailability::Unavailable { reason } = choice {
            let reason = crate::presentation::escape(reason);
            facts.push_str(&format!("\n{label} unavailable: {reason}"));
        }
    }
    facts
}

pub(crate) fn conflict_job_command(job: &JobInfo, key: char) -> Option<Command> {
    if read_only_question(job).is_some() {
        return read_only_command(job, key);
    }
    if job.state == JobState::AwaitingDecision && job.parked_failure.is_some() {
        let Some(quickthorn_api::ParkedDecisions::Failure(choices)) = &job.decisions else {
            return None;
        };
        let (decision, available) = match key {
            'r' => (quickthorn_api::FailureDecision::Retry, &choices.retry),
            's' => (quickthorn_api::FailureDecision::Skip, &choices.skip),
            'a' => (quickthorn_api::FailureDecision::SkipAll, &choices.skip_all),
            'x' => (quickthorn_api::FailureDecision::Abort, &choices.abort),
            _ => return None,
        };
        return (*available == quickthorn_api::DecisionAvailability::Available).then_some(
            Command::ResolveFailure {
                job: job.id,
                decision,
                expected_generation: Some(job.generation),
            },
        );
    }
    if job.state != JobState::AwaitingDecision || job.parked_on.is_none() {
        return None;
    }
    let decision = match key {
        'o' | '1' => ConflictDecision::Overwrite,
        'u' | '5' => ConflictDecision::OverwriteOlder,
        's' | '2' => ConflictDecision::Skip,
        'r' | '3' => ConflictDecision::Rename,
        'f' | '4' => ConflictDecision::Fail,
        _ => return None,
    };
    if let Some(quickthorn_api::ParkedDecisions::Collision(choices)) = &job.decisions {
        let available = match decision {
            ConflictDecision::Overwrite => &choices.overwrite,
            ConflictDecision::OverwriteOlder => choices.overwrite_older.as_ref()?,
            ConflictDecision::Skip => &choices.skip,
            ConflictDecision::Rename => &choices.rename,
            ConflictDecision::Fail => &choices.fail,
        };
        if *available != quickthorn_api::DecisionAvailability::Available {
            return None;
        }
    } else if decision == ConflictDecision::OverwriteOlder {
        return None;
    }
    Some(Command::ResolveConflict {
        job: job.id,
        decision,
        apply_to_all: false,
        expected_generation: Some(job.generation),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueueKind {
    Unavailable,
    Waiting,
    Failure,
    Active,
    Idle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueueSummary {
    pub kind: QueueKind,
    pub text: String,
}

pub(crate) fn activity_rows(queue: Option<&quickthorn_api::QueueSummary>, height: u16) -> u16 {
    if height >= 28
        && queue.is_some_and(|queue| queue.active_total == 2 && queue.unreviewed_issue_total == 0)
    {
        2
    } else {
        1
    }
}

/// Queue-wide counts come only from the fixed engine summary. Featured rows
/// describe individual jobs, never a sampled queue-wide percentage.
pub(crate) fn activity_queue(
    writes_available: bool,
    queue_error: Option<&str>,
    queue: &quickthorn_api::QueueSummary,
    jobs: &[(JobInfo, Option<quickthorn_api::Observation>)],
    rows: usize,
) -> Vec<QueueSummary> {
    if !writes_available {
        let reason = queue_error.unwrap_or("writes unavailable");
        return vec![summary(
            QueueKind::Unavailable,
            format!("[UNAVAILABLE] writes unavailable: {reason}"),
        )];
    }
    let mut bands: Vec<_> = jobs
        .iter()
        .take(rows)
        .map(|(job, observation)| {
            let kind = if job.state == JobState::AwaitingDecision {
                QueueKind::Waiting
            } else if job.state.is_terminal() && job.failure_count > 0 {
                QueueKind::Failure
            } else {
                QueueKind::Active
            };
            let state = if job.state.is_terminal() {
                crate::transfer::state_label(job)
            } else if job.awaiting_resume {
                "Recovered: resume required".into()
            } else if matches!(
                job.decisions,
                Some(quickthorn_api::ParkedDecisions::ArchivePassword(_))
            ) {
                "WAITING: archive password (F2, then v)".into()
            } else if let Some(question) = read_only_question(job) {
                format!("WAITING: read-only {}", read_only_kind(question))
            } else if job.state == JobState::AwaitingDecision {
                "WAITING: decision".into()
            } else {
                format!("{:?}", job.state)
            };
            let progress = if job.state.is_terminal() {
                String::new()
            } else {
                observation
                    .as_ref()
                    .filter(|observation| observation.generation == job.generation)
                    .map_or_else(
                        || "Progress unavailable".into(),
                        |observation| match observation.total {
                            quickthorn_api::WorkTotal::Unknown => "Calculating".into(),
                            quickthorn_api::WorkTotal::Known(total) => {
                                let (unit, done, total) = match observation.unit {
                                    quickthorn_api::WorkUnit::Bytes => {
                                        match crate::transfer::processed_bytes(job) {
                                            Some(done) => ("bytes", done, total),
                                            None => (
                                                "items",
                                                job.progress.items_done,
                                                job.progress.items_total,
                                            ),
                                        }
                                    }
                                    quickthorn_api::WorkUnit::Items => {
                                        ("items", job.progress.items_done, total)
                                    }
                                };
                                let amount = if total == 0 {
                                    format!("0 {unit}")
                                } else {
                                    format!(
                                        "{}% ({}/{total} {unit})",
                                        u128::from(done.min(total)) * 100 / u128::from(total),
                                        done.min(total)
                                    )
                                };
                                if observation.phase == quickthorn_api::Phase::Finalizing {
                                    format!("Finalizing {amount}")
                                } else {
                                    amount
                                }
                            }
                        },
                    )
            };
            summary(
                kind,
                format!(
                    "#{} {} [{state}] {progress}",
                    job.id,
                    crate::presentation::escape(&job.verb)
                ),
            )
        })
        .collect();
    if bands.is_empty() {
        bands.push(
            if queue.active_total == 0 && queue.unreviewed_issue_total == 0 {
                summary(QueueKind::Idle, "[IDLE] Queue is clear".into())
            } else {
                summary(QueueKind::Active, "[ACTIVE] Progress unavailable".into())
            },
        );
    }
    let displayed_active = jobs
        .iter()
        .take(rows)
        .filter(|(job, _)| !job.state.is_terminal())
        .count() as u64;
    let remaining = queue.active_total.saturating_sub(displayed_active);
    if remaining > 0 {
        bands[0]
            .text
            .push_str(&format!(" | +{remaining} unfinished"));
    }
    if queue.counts.awaiting_decision > 0 {
        bands[0].text.push_str(&format!(
            " | {} need decision",
            queue.counts.awaiting_decision
        ));
    }
    if queue.unreviewed_issue_total > 0 {
        bands[0].text.push_str(&format!(
            " | {} unreviewed issues",
            queue.unreviewed_issue_total
        ));
    }
    bands
}

/// Add the authoritative global undo query to the existing queue strip.
///
/// The TUI keeps no undo slot of its own. Each rendered strip projects the
/// current bounded [`UndoInfo`] returned by core.
pub(crate) fn with_undo_status(
    mut summary: QueueSummary,
    undo: &UndoInfo,
    binding: Option<&str>,
) -> QueueSummary {
    let text = match undo.state {
        UndoState::Ready => ready_text("Undo", undo.operation_label.as_deref(), binding),
        UndoState::Unavailable => {
            if summary.kind == QueueKind::Idle {
                summary.kind = QueueKind::Waiting;
            }
            unavailable_text(
                "Undo",
                undo.operation_label.as_deref(),
                undo.disabled_reason.as_deref(),
            )
        }
        UndoState::Busy | UndoState::Empty => undo.disabled_reason.as_deref().map_or_else(
            || "Undo unavailable".to_string(),
            |reason| format!("Undo: {reason}"),
        ),
    };
    summary.text.push_str(" — ");
    summary.text.push_str(&text);
    summary
}

/// Add the undo step count and the next redo action to a strip that
/// [`with_undo_status`] already extended: "· 3 steps · Redo mkdir (Ctrl+Y)".
///
/// A redo that cannot run shows its reason only when there is nothing to
/// undo, so it never crowds out a ready or blocked undo. When the line is
/// wider than `width` cells, the step count is left out first so both
/// actions stay whole.
pub(crate) fn with_redo_status(
    mut summary: QueueSummary,
    undo: &UndoInfo,
    redo_binding: Option<&str>,
    width: usize,
) -> QueueSummary {
    let label = undo.redo_operation_label.as_deref();
    let redo = match undo.redo_state {
        UndoState::Ready => Some(ready_text("Redo", label, redo_binding)),
        UndoState::Unavailable if undo.state == UndoState::Empty => Some(unavailable_text(
            "Redo",
            label,
            undo.redo_disabled_reason.as_deref(),
        )),
        _ => None,
    }
    .map_or_else(String::new, |text| format!(" · {text}"));
    let count = match undo.undo_depth {
        0 => String::new(),
        1 => " · 1 step".to_string(),
        steps => format!(" · {steps} steps"),
    };
    let full = [summary.text.as_str(), &count, &redo]
        .iter()
        .map(|part| crate::presentation::width(part))
        .sum::<usize>();
    if full <= width {
        summary.text.push_str(&count);
    }
    summary.text.push_str(&redo);
    summary
}

/// "Undo copy (Ctrl+Z)": a step that can run, with the key that runs it, or
/// Commands when no key is bound.
fn ready_text(action: &str, label: Option<&str>, binding: Option<&str>) -> String {
    let label = label.unwrap_or("file operation");
    format!("{action} {label} ({})", binding.unwrap_or("Commands"))
}

fn unavailable_text(action: &str, label: Option<&str>, reason: Option<&str>) -> String {
    match (label, reason) {
        (Some(label), Some(reason)) => format!("{action} unavailable for {label}: {reason}"),
        (_, Some(reason)) => format!("{action} unavailable: {reason}"),
        _ => format!("{action} unavailable"),
    }
}

fn summary(kind: QueueKind, text: String) -> QueueSummary {
    QueueSummary { kind, text }
}

#[cfg(test)]
mod tests {
    use quickthorn_api::{
        Command, ConflictDecision, JobConflict, JobId, JobInfo, JobProgress, JobState, UndoInfo,
        UndoState, VPathRepr,
    };

    use super::{
        can_cancel_job, conflict_job_command, primary_job_command, QueueKind, QueueSummary,
    };

    fn aggregate_queue(available: bool, error: Option<&str>, jobs: &[JobInfo]) -> QueueSummary {
        let queue = quickthorn_api::QueueSummary {
            counts: quickthorn_api::QueueStateCounts {
                awaiting_decision: jobs
                    .iter()
                    .filter(|job| job.state == JobState::AwaitingDecision)
                    .count() as u64,
                ..Default::default()
            },
            active_total: jobs.iter().filter(|job| !job.state.is_terminal()).count() as u64,
            history_total: jobs.iter().filter(|job| job.state.is_terminal()).count() as u64,
            featured: Vec::new(),
            unreviewed_issue_total: jobs
                .iter()
                .filter(|job| job.state.is_terminal() && job.failure_count > 0)
                .count() as u64,
            order_generation: 0,
        };
        let mut displayed: Vec<_> = jobs
            .iter()
            .filter(|job| !job.state.is_terminal() || job.failure_count > 0)
            .cloned()
            .map(|job| {
                let observation = quickthorn_api::Observation {
                    archive_test: None,
                    transfer: None,
                    job_speed_limit: None,
                    global_speed_limit: None,
                    effective_speed_limit: None,
                    waiting_for_speed_limit: None,
                    route: quickthorn_api::RouteSummary::Create {
                        path: "/fixture".into(),
                    },
                    phase: quickthorn_api::Phase::Transferring,
                    unit: quickthorn_api::WorkUnit::Bytes,
                    total: if job.progress.bytes_total > 0 {
                        quickthorn_api::WorkTotal::Known(job.progress.bytes_total)
                    } else {
                        quickthorn_api::WorkTotal::Unknown
                    },
                    current_item: None,
                    file_outcomes: Default::default(),
                    timing: quickthorn_api::Timing {
                        elapsed: quickthorn_api::ElapsedTime::Unavailable,
                        rate_bytes_per_sec: None,
                        rate_files_per_sec: None,
                        eta_ms: None,
                    },
                    waiting: None,
                    generation: job.generation,
                };
                (job, Some(observation))
            })
            .collect();
        displayed.sort_by_key(|(job, _)| {
            if job.state == JobState::AwaitingDecision {
                0
            } else if job.state.is_terminal() {
                1
            } else {
                2
            }
        });
        super::activity_queue(available, error, &queue, &displayed, 1).remove(0)
    }

    fn with_undo_status(summary: QueueSummary, undo: &UndoInfo) -> QueueSummary {
        super::with_undo_status(summary, undo, Some("Ctrl+Z"))
    }

    #[test]
    fn phase3_small_file_details_use_file_counts_and_engine_rate() {
        let job = job(
            5,
            JobState::Running,
            JobProgress {
                items_done: 4,
                items_total: 102,
                bytes_done: 10000,
                bytes_total: 500000,
                bytes_skipped: Some(0),
            },
            0,
        );
        let mut observation = quickthorn_api::Observation {
            archive_test: None,
            transfer: None,
            job_speed_limit: None,
            global_speed_limit: None,
            effective_speed_limit: None,
            waiting_for_speed_limit: None,
            route: quickthorn_api::RouteSummary::Transfer {
                sources: quickthorn_api::SourceSummary {
                    count: 100,
                    representative: "/src".into(),
                },
                destination: "/dst".into(),
            },
            phase: quickthorn_api::Phase::Transferring,
            unit: quickthorn_api::WorkUnit::Bytes,
            total: quickthorn_api::WorkTotal::Known(500000),
            current_item: Some(quickthorn_api::CurrentItem {
                verification: None,
                path: "/dst/file".into(),
                total: quickthorn_api::WorkTotal::Known(5000),
                transferred: quickthorn_api::WorkTotal::Known(0),
            }),
            file_outcomes: quickthorn_api::FileOutcomes {
                succeeded: 2,
                skipped: 0,
                failed: 0,
                pending: 98,
                split_known: true,
            },
            timing: quickthorn_api::Timing {
                elapsed: quickthorn_api::ElapsedTime::KnownMs(500),
                rate_bytes_per_sec: Some(200000),
                rate_files_per_sec: Some(40),
                eta_ms: Some(2500),
            },
            waiting: None,
            generation: job.generation,
        };
        let text = crate::transfer::overview(&job, &observation).join("\n");
        assert!(text.contains("Processed: 2 / 100 files"), "{text}");
        assert!(text.contains("Files: 40/s"), "{text}");
        assert!(!text.contains("0 / 5000 bytes"), "{text}");
        observation
            .current_item
            .as_mut()
            .expect("current item")
            .transferred = quickthorn_api::WorkTotal::Known(2500);
        let partial = crate::transfer::overview(&job, &observation).join("\n");
        assert!(
            partial.contains("Current file: 2500 / 5000 bytes (50%)"),
            "{partial}"
        );
    }

    #[test]
    fn phase3_skipped_work_is_processed_without_a_failure_label() {
        let mut skipped = job(
            5,
            JobState::CompletedWithErrors,
            JobProgress {
                items_done: 10,
                items_total: 10,
                bytes_done: 0,
                bytes_total: 5000,
                bytes_skipped: Some(5000),
            },
            0,
        );
        skipped.skipped = 10;
        assert_eq!(crate::transfer::processed_bytes(&skipped), Some(5000));
        assert_eq!(
            crate::transfer::state_label(&skipped),
            "Finished (10 skipped)"
        );
        skipped.progress.bytes_skipped = None;
        assert_eq!(crate::transfer::processed_bytes(&skipped), None);
        skipped.failure_count = 1;
        assert_eq!(
            crate::transfer::state_label(&skipped),
            "CompletedWithErrors"
        );
    }

    #[test]
    fn activity_observation_distinguishes_zero_unknown_finalizing_paused_and_recovered() {
        let queue = quickthorn_api::QueueSummary {
            counts: quickthorn_api::QueueStateCounts {
                running: 1,
                ..Default::default()
            },
            active_total: 1,
            history_total: 0,
            featured: vec![JobId::new(5)],
            unreviewed_issue_total: 0,
            order_generation: 1,
        };
        let mut job = job(5, JobState::Running, JobProgress::default(), 0);
        let mut observation = quickthorn_api::Observation {
            archive_test: None,
            transfer: None,
            job_speed_limit: None,
            global_speed_limit: None,
            effective_speed_limit: None,
            waiting_for_speed_limit: None,
            route: quickthorn_api::RouteSummary::Create {
                path: "/zero".into(),
            },
            phase: quickthorn_api::Phase::Transferring,
            unit: quickthorn_api::WorkUnit::Bytes,
            total: quickthorn_api::WorkTotal::Known(0),
            current_item: None,
            file_outcomes: Default::default(),
            timing: quickthorn_api::Timing {
                elapsed: quickthorn_api::ElapsedTime::Unavailable,
                rate_bytes_per_sec: None,
                rate_files_per_sec: None,
                eta_ms: None,
            },
            waiting: None,
            generation: job.generation,
        };
        let render = |job: &JobInfo, observation: &quickthorn_api::Observation| {
            super::activity_queue(
                true,
                None,
                &queue,
                &[(job.clone(), Some(observation.clone()))],
                1,
            )
            .remove(0)
        };
        let zero = render(&job, &observation);
        assert!(zero.text.contains("0 bytes"));
        assert!(!zero.text.contains("Calculating"));
        observation.total = quickthorn_api::WorkTotal::Unknown;
        let unknown = render(&job, &observation);
        assert!(unknown.text.contains("Calculating"));
        assert!(!unknown.text.contains("0%"));
        job.progress.bytes_done = 100;
        job.progress.bytes_total = 100;
        observation.total = quickthorn_api::WorkTotal::Known(100);
        observation.phase = quickthorn_api::Phase::Finalizing;
        let finalizing = render(&job, &observation);
        assert!(finalizing.text.contains("Finalizing 100%"));
        assert!(!finalizing.text.contains("Completed"));
        job.state = JobState::Paused;
        assert!(render(&job, &observation).text.contains("Paused"));
        job.state = JobState::Queued;
        job.awaiting_resume = true;
        assert!(render(&job, &observation)
            .text
            .contains("Recovered: resume required"));
        observation.generation = job.generation + 1;
        assert!(
            render(&job, &observation)
                .text
                .contains("Progress unavailable"),
            "mixed observation generations are not progress"
        );
        let ready = UndoInfo {
            state: UndoState::Ready,
            source_job_id: Some(job.id),
            operation_label: Some("copy".into()),
            disabled_reason: None,
            ..UndoInfo::default()
        };
        assert!(super::with_undo_status(zero.clone(), &ready, Some("Alt+U"))
            .text
            .contains("Undo copy (Alt+U)"));
        let masked = super::with_undo_status(zero, &ready, None);
        assert!(masked.text.contains("Undo copy (Commands)"));
        assert!(!masked.text.contains("Ctrl+Z"));
    }

    fn job(id: u64, state: JobState, progress: JobProgress, failures: u64) -> JobInfo {
        JobInfo {
            elevation: None,
            transfer: None,
            id: JobId::new(id),
            verb: "copy".to_string(),
            state,
            progress,
            generation: 1,
            failure_count: failures,
            skipped: 0,
            parked_on: None,
            parked_failure: None,
            decisions: None,
            pending_failure_count: 0,
            awaiting_resume: false,
            // Fixtures for jobs that never settled in this process, or
            // whose finish time is not what the test is about.
            finish_time: None,
            recreated_parents: Vec::new(),
            kind: None,
            source: None,
            destination: None,
            retry_of: None,
            retried_as: None,
            retry: None,
        }
    }

    #[test]
    fn queue_aggregate_obeys_priority_and_reports_honest_progress() {
        let running = job(
            1,
            JobState::Running,
            JobProgress {
                bytes_done: 25,
                bytes_total: 100,
                ..JobProgress::default()
            },
            0,
        );
        let waiting = job(2, JobState::AwaitingDecision, JobProgress::default(), 0);
        let failed = job(3, JobState::Failed, JobProgress::default(), 2);

        let unavailable = aggregate_queue(
            false,
            Some("queue journal denied"),
            std::slice::from_ref(&running),
        );
        assert_eq!(unavailable.kind, QueueKind::Unavailable);
        assert!(unavailable.text.contains("UNAVAILABLE"));
        assert!(unavailable.text.contains("queue journal denied"));

        let decision = aggregate_queue(true, None, &[running.clone(), waiting]);
        assert_eq!(decision.kind, QueueKind::Waiting);
        assert!(decision.text.contains("WAITING"));
        assert!(decision.text.contains('1'));

        let failure = aggregate_queue(true, None, &[running.clone(), failed]);
        assert_eq!(failure.kind, QueueKind::Failure);
        assert!(failure.text.contains("Failed"));

        let active = aggregate_queue(true, None, &[running]);
        assert_eq!(active.kind, QueueKind::Active);
        assert!(active.text.contains("Running"));
        assert!(active.text.contains("25%"));

        let indeterminate = aggregate_queue(
            true,
            None,
            &[job(4, JobState::Running, JobProgress::default(), 0)],
        );
        assert_eq!(indeterminate.kind, QueueKind::Active);
        assert!(indeterminate.text.contains("Calculating"));
        assert!(!indeterminate.text.contains("0%"));

        let terminal = job(
            5,
            JobState::Completed,
            JobProgress {
                bytes_done: 100,
                bytes_total: 100,
                ..JobProgress::default()
            },
            0,
        );
        let idle = aggregate_queue(true, None, &[terminal]);
        assert_eq!(idle.kind, QueueKind::Idle);
        assert!(idle.text.contains("IDLE"));
        assert!(!idle.text.contains("100%"));
    }

    #[test]
    fn undo_query_projects_all_states_without_frontend_owned_slot_logic() {
        let base = || aggregate_queue(true, None, &[]);
        let info = |state, label: Option<&str>, reason: Option<&str>| UndoInfo {
            state,
            source_job_id: None,
            operation_label: label.map(str::to_owned),
            disabled_reason: reason.map(str::to_owned),
            ..UndoInfo::default()
        };

        let ready = with_undo_status(base(), &info(UndoState::Ready, Some("copy"), None));
        assert!(ready.text.contains("Undo copy (Ctrl+Z)"));

        let empty = with_undo_status(
            base(),
            &info(UndoState::Empty, None, Some("Nothing to undo")),
        );
        assert!(empty.text.contains("Undo: Nothing to undo"));

        let busy = with_undo_status(
            base(),
            &info(
                UndoState::Busy,
                None,
                Some("Wait for active file operations"),
            ),
        );
        assert!(busy.text.contains("Wait for active file operations"));

        let unavailable = with_undo_status(
            base(),
            &info(
                UndoState::Unavailable,
                Some("delete"),
                Some("Permanent delete cannot be undone"),
            ),
        );
        assert_eq!(unavailable.kind, QueueKind::Waiting);
        assert!(unavailable
            .text
            .contains("Undo unavailable for delete: Permanent delete cannot be undone"));
    }

    #[test]
    fn failed_reverse_job_uses_the_existing_queue_failure_surface() {
        let mut reverse = job(30, JobState::Failed, JobProgress::default(), 1);
        reverse.verb = "undo".to_string();

        let summary = aggregate_queue(true, None, &[reverse]);

        assert_eq!(summary.kind, QueueKind::Failure);
        assert!(summary.text.contains("Failed"));
        assert!(summary.text.contains("1 unreviewed issues"));
    }

    #[test]
    fn job_panel_controls_choose_exact_valid_command_variants() {
        let running = job(10, JobState::Running, JobProgress::default(), 0);
        assert_eq!(
            primary_job_command(&running),
            Some(Command::PauseJob { job: running.id })
        );
        assert!(can_cancel_job(&running));

        let paused = job(11, JobState::Paused, JobProgress::default(), 0);
        assert_eq!(
            primary_job_command(&paused),
            Some(Command::ResumeJob { job: paused.id })
        );

        let mut recovered = job(12, JobState::Paused, JobProgress::default(), 0);
        recovered.awaiting_resume = true;
        assert_eq!(
            primary_job_command(&recovered),
            Some(Command::ResumeRecovered { job: recovered.id })
        );
        assert_ne!(
            primary_job_command(&recovered),
            Some(Command::ResumeJob { job: recovered.id })
        );

        let done = job(13, JobState::Completed, JobProgress::default(), 0);
        assert_eq!(primary_job_command(&done), None);
        assert!(!can_cancel_job(&done));
    }

    #[test]
    fn job_panel_terminal_recovery_flag_never_advertises_resume() {
        let mut terminal = job(91, JobState::Cancelled, JobProgress::default(), 0);
        terminal.awaiting_resume = true;
        assert_eq!(primary_job_command(&terminal), None);
    }

    #[test]
    fn job_panel_conflicts_map_all_decisions_and_esc_dispatches_nothing() {
        let mut waiting = job(20, JobState::AwaitingDecision, JobProgress::default(), 0);
        waiting.parked_on = Some(JobConflict {
            source: Some(VPathRepr::from("/source.txt")),
            target: VPathRepr::from("/target.txt"),
            existing_is_dir: false,
            existing_size: 5,
            incoming: None,
            existing: None,
        });
        for (key, decision) in [
            ('o', ConflictDecision::Overwrite),
            ('s', ConflictDecision::Skip),
            ('r', ConflictDecision::Rename),
            ('f', ConflictDecision::Fail),
        ] {
            assert_eq!(
                conflict_job_command(&waiting, key),
                Some(Command::ResolveConflict {
                    job: waiting.id,
                    decision,
                    apply_to_all: false,
                    expected_generation: Some(waiting.generation),
                })
            );
        }
        assert_eq!(conflict_job_command(&waiting, '\u{1b}'), None);

        let running = job(21, JobState::Running, JobProgress::default(), 0);
        assert_eq!(conflict_job_command(&running, 's'), None);
    }

    #[test]
    fn read_only_unavailable_answers_have_no_key() {
        use quickthorn_api::DecisionAvailability::{Available, Unavailable};
        let mut waiting = job(22, JobState::AwaitingDecision, JobProgress::default(), 0);
        waiting.decisions = Some(quickthorn_api::ParkedDecisions::ReadOnly(
            quickthorn_api::ReadOnlyQuestion {
                path: VPathRepr::from("/plan.txt"),
                is_dir: false,
                decisions: quickthorn_api::ReadOnlyDecisions {
                    delete: Unavailable {
                        reason: "no".into(),
                    },
                    skip: Available,
                },
            },
        ));
        for key in ['d', 'e'] {
            assert_eq!(conflict_job_command(&waiting, key), None);
        }
        for (key, apply_to_all) in [('s', false), ('a', true)] {
            assert_eq!(
                conflict_job_command(&waiting, key),
                Some(Command::ResolveReadOnly {
                    job: waiting.id,
                    decision: quickthorn_api::ReadOnlyDecision::Skip,
                    apply_to_all,
                    expected_generation: Some(waiting.generation),
                })
            );
        }
    }
}
