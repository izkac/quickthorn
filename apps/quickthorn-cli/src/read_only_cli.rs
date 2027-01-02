//! Read-only items of a permanent delete: `delete --delete-read-only`, and the
//! question a parked job asks, shown and answered from the shell.

use clap::{Args, ValueEnum};
use quickthorn_api::{
    Command, DecisionAvailability, JobId, JobInfo, ParkedDecisions, ReadOnlyDecision,
    ReadOnlyPolicy, ReadOnlyQuestion,
};

use super::{escape_cli_controls, transfer_cli, CliError, QueueLocation, QueueSession};

/// Answers to a read-only question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliReadOnlyDecision {
    Delete,
    Skip,
}

impl From<CliReadOnlyDecision> for ReadOnlyDecision {
    fn from(decision: CliReadOnlyDecision) -> Self {
        match decision {
            CliReadOnlyDecision::Delete => Self::Delete,
            CliReadOnlyDecision::Skip => Self::Skip,
        }
    }
}

/// What `delete` was told it may remove.
#[derive(Debug, Clone, Copy, Args)]
pub struct DeleteConsent {
    /// Confirm the permanent delete. Without this, the command is
    /// refused and nothing is deleted (task 7.3, os-trash spec) — the
    /// same safety default `Shift+Delete` asks for interactively, made
    /// explicit for a script.
    #[arg(long)]
    pub yes: bool,
    /// Remove read-only files and folders too. Without this, where the system
    /// refuses to delete them (Windows), they are left in place and reported.
    #[arg(long)]
    pub delete_read_only: bool,
}

/// `queue resolve-read-only`.
#[derive(Debug, Args)]
pub struct ResolveReadOnlyArgs {
    job: u64,
    #[arg(long, value_enum)]
    decision: CliReadOnlyDecision,
    /// Apply the decision to every later read-only item in this job too.
    #[arg(long)]
    all: bool,
    /// Fence an observation from this engine lifetime, not a restart token.
    #[arg(long)]
    generation: Option<u64>,
    /// Print the job, or the refusal, as JSON.
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    at: QueueLocation,
}

/// The policy `delete` submits.
pub(super) fn delete_policy(delete_read_only: bool) -> ReadOnlyPolicy {
    if delete_read_only {
        ReadOnlyPolicy::Delete
    } else {
        ReadOnlyPolicy::Fail
    }
}

/// `queue show`'s lines for the decisions a parked job offers.
pub(super) fn decision_lines(info: &JobInfo) -> String {
    match &info.decisions {
        Some(ParkedDecisions::ReadOnly(question)) => question_line(question),
        Some(decisions) => format!(
            "decisions={decisions:?} pending_failures={}\n",
            info.pending_failure_count
        ),
        None => String::new(),
    }
}

fn question_line(question: &ReadOnlyQuestion) -> String {
    let offered = [
        ("delete", &question.decisions.delete),
        ("skip", &question.decisions.skip),
    ]
    .into_iter()
    .filter(|(_, availability)| **availability == DecisionAvailability::Available)
    .map(|(name, _)| name)
    .collect::<Vec<_>>();
    format!(
        "read_only path={} kind={} decisions={}\n",
        escape_cli_controls(question.path.as_str()),
        if question.is_dir { "folder" } else { "file" },
        offered.join(",")
    )
}

/// Answer the question and keep this process alive until the job settles or
/// asks another one.
pub(super) fn resolve(args: ResolveReadOnlyArgs) -> Result<String, CliError> {
    let mut session = QueueSession::open_for_queue_work(&args.at.queue, None)?;
    session
        .resolve_read_only(&args)
        .map_err(|error| transfer_cli::error_output(error, args.json))
}

impl QueueSession {
    fn resolve_read_only(&mut self, args: &ResolveReadOnlyArgs) -> Result<String, CliError> {
        let id = JobId::new(args.job);
        let events = self.ws.subscribe();
        self.send(Command::ResolveReadOnly {
            job: id,
            decision: args.decision.into(),
            apply_to_all: args.all,
            expected_generation: args.generation,
        })?;
        let info = self.wait_for_settled(id, events, true)?;
        if !args.json {
            return self.show(id);
        }
        let encoded =
            serde_json::to_string(&info).map_err(|error| CliError::Msg(error.to_string()))?;
        Ok(format!("{encoded}\n"))
    }
}
