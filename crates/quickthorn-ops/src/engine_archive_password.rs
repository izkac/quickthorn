use std::collections::HashSet;

use quickthorn_api::{
    ArchivePasswordDecision, ArchivePasswordMethod, ArchivePasswordPurpose, ArchivePasswordQuestion,
};
use quickthorn_vfs::{
    ArchiveAccess, ArchiveEncryptionMethod, ArchivePassword, ArchivePasswordSource, VPath,
};

use super::*;

#[derive(Clone, Debug)]
pub(crate) struct Question {
    pub(crate) path: VPath,
    pub(crate) method: ArchivePasswordMethod,
    pub(crate) purpose: ArchivePasswordPurpose,
    pub(crate) attempt: u64,
    // Live refusal, including the scope for header- versus member encryption.
    pub(crate) refusal: Option<VfsError>,
}

impl Question {
    pub(super) fn read(error: &VfsError) -> Option<Self> {
        let (archive, method) = match error {
            VfsError::ArchivePasswordRequired {
                archive, method, ..
            }
            | VfsError::ArchivePasswordRejected { archive, method } => (archive, method),
            _ => return None,
        };
        let method = match method {
            ArchiveEncryptionMethod::ZipCrypto => ArchivePasswordMethod::ZipCrypto,
            ArchiveEncryptionMethod::ZipAes => ArchivePasswordMethod::ZipAes,
            ArchiveEncryptionMethod::SevenZAes => ArchivePasswordMethod::SevenZAes,
        };
        Some(Self {
            path: archive.clone(),
            method,
            purpose: ArchivePasswordPurpose::Read,
            attempt: 1,
            refusal: Some(error.clone()),
        })
    }

    pub(super) fn create(path: VPath) -> Self {
        Self {
            path,
            method: ArchivePasswordMethod::ZipAes,
            purpose: ArchivePasswordPurpose::Create,
            attempt: 1,
            refusal: None,
        }
    }

    pub(super) fn dto(&self) -> ArchivePasswordQuestion {
        ArchivePasswordQuestion {
            archive: self.path.display().into(),
            method: self.method,
            attempt: self.attempt,
            purpose: self.purpose,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ArchiveDecisions {
    pub(crate) question: Option<Question>,
    previous: Option<Question>,
    pub(super) skipped: HashSet<VPath>,
}

impl ArchiveDecisions {
    pub(crate) fn apply(&mut self, question: Question, decision: Option<ArchivePasswordDecision>) {
        match decision {
            None => self.question = Some(question),
            Some(decision) => {
                if decision == ArchivePasswordDecision::SkipEncrypted {
                    self.skipped.insert(question.path.clone());
                }
                self.previous = Some(question);
                self.question = None;
            }
        }
    }
}

pub(super) fn access(shared: &Shared, id: u64, archive: &VPath) -> ArchiveAccess {
    ArchiveAccess {
        source: lock(&shared.archive_password_source).clone(),
        skip_encrypted: lock(&shared.jobs)
            .get(&id)
            .is_some_and(|job| job.archive_passwords.skipped.contains(archive)),
    }
}

pub(super) fn error_is_skipped(shared: &Shared, id: u64, error: &VfsError) -> bool {
    Question::read(error).is_some_and(|question| access(shared, id, &question.path).skip_encrypted)
}

pub(super) fn outcome_question(outcome: &Executed) -> Option<Question> {
    match outcome {
        Executed::Failed(error) | Executed::RetryableFailed { error, .. } => Question::read(error),
        Executed::ScanFailed(errors) | Executed::RetryableScanFailed(errors) => {
            errors.iter().find_map(|error| Question::read(&error.error))
        }
        _ => None,
    }
}

pub(super) fn skip_transfer_source(
    shared: &Shared,
    id: u64,
    item: &PlanItem,
) -> quickthorn_vfs::Result<bool> {
    if !matches!(
        item.action(),
        crate::ItemAction::CopyFile | crate::ItemAction::MoveEntry | crate::ItemAction::PackMember
    ) {
        return Ok(false);
    }
    let Some(source) = item.source() else {
        return Ok(false);
    };
    let archives: Vec<VPath> = lock(&shared.jobs).get(&id).map_or_else(Vec::new, |record| {
        if matches!(record.spec.request, JobRequest::Unpack { .. }) {
            return Vec::new();
        }
        record
            .archive_passwords
            .skipped
            .iter()
            .filter(|archive| source.segments().starts_with(archive.segments()))
            .cloned()
            .collect()
    });
    for archive in archives {
        match shared.provider.archive_member_encrypted(source, &archive) {
            Ok(true) => return Ok(true),
            Err(error)
                if Question::read(&error).is_some_and(|question| question.path == archive) =>
            {
                return Ok(true)
            }
            Err(error) => return Err(error),
            Ok(false) => {}
        }
    }
    Ok(false)
}

pub(super) struct FilteredPackMembers {
    pub(super) members: Vec<PlanItem>,
    pub(super) skipped: Vec<usize>,
}

pub(super) fn select_pack_members(
    shared: &Shared,
    id: u64,
    members: &[PlanItem],
) -> quickthorn_vfs::Result<Option<FilteredPackMembers>> {
    if lock(&shared.jobs)
        .get(&id)
        .is_none_or(|job| job.archive_passwords.skipped.is_empty())
    {
        return Ok(None);
    }
    let mut selected = FilteredPackMembers {
        members: Vec::new(),
        skipped: Vec::new(),
    };
    for (offset, member) in members.iter().enumerate() {
        if skip_transfer_source(shared, id, member)? {
            selected.skipped.push(offset);
        } else {
            selected.members.push(member.clone());
        }
    }
    Ok((!selected.skipped.is_empty()).then_some(selected))
}

/// Persist the unanswered question before making it visible, under the same
/// decision lock used by collision answers, ordinary failures and cancellation.
pub(super) fn park(
    shared: &Arc<Shared>,
    id: u64,
    mut question: Question,
    rolled_back_bytes: u64,
) -> Result<()> {
    let guard = lock(&shared.decision_lock);
    {
        let jobs = lock(&shared.jobs);
        let Some(record) = jobs.get(&id) else {
            return Ok(());
        };
        if record.state.is_terminal() {
            return Ok(());
        }
        if record.control.state() == ControlState::Cancelled {
            drop(jobs);
            drop(guard);
            finish(shared, id);
            return Ok(());
        }
        if let Some(previous) = &record.archive_passwords.previous {
            if previous.path == question.path && previous.purpose == question.purpose {
                question.attempt = previous.attempt.saturating_add(1);
            }
        }
    }
    journal_write(shared, |journal| {
        journal.archive_password(JobId::new(id), &question, None)
    })?;
    let event = {
        let mut jobs = lock(&shared.jobs);
        let Some(record) = jobs.get_mut(&id) else {
            return Ok(());
        };
        record.archive_passwords.apply(question, None);
        record.progress.bytes_done = record.progress.bytes_done.saturating_sub(rolled_back_bytes);
        if let Some(index) = record.current_index {
            settle_in_flight(record, index, shared.clock.now());
        }
        record.state = JobState::AwaitingDecision;
        record.running = false;
        shared.touch(&mut jobs, id)
    };
    drop(guard);
    announce_park(shared, event);
    Ok(())
}

pub(super) fn require_create_password(shared: &Shared, id: u64) -> Option<Question> {
    let jobs = lock(&shared.jobs);
    let record = jobs.get(&id)?;
    let JobRequest::Pack { destination, .. } = &record.spec.request else {
        return None;
    };
    (record.spec.pack_encryption.is_some() && record.pack_password.is_none())
        .then(|| Question::create(destination.clone()))
}

/// Restore the archive ancestors of transfer and bulk archive inputs. A mounted
/// 7z provider can ask for its header password when planning actually reads it.
pub(super) fn restore_mounts(shared: &Shared, id: u64) -> quickthorn_vfs::Result<()> {
    let Some(mounts) = lock(&shared.archive_mounts)
        .as_ref()
        .map(quickthorn_vfs::MountedProvider::share)
    else {
        return Ok(());
    };
    let Some(spec) = lock(&shared.jobs)
        .get(&id)
        .map(|record| record.spec.clone())
    else {
        return Ok(());
    };
    let transfer_paths: Vec<(&VPath, bool)> = match &spec.request {
        JobRequest::Copy {
            sources,
            destination,
        }
        | JobRequest::Move {
            sources,
            destination,
        }
        | JobRequest::Pack {
            sources,
            destination,
        }
        | JobRequest::Unpack {
            sources,
            destination,
            ..
        } => sources
            .iter()
            .chain(Some(destination))
            .map(|path| (path, false))
            .collect(),
        JobRequest::TestArchive { sources } => sources.iter().map(|path| (path, false)).collect(),
        JobRequest::CopyTo { source, target } | JobRequest::MoveTo { source, target } => {
            vec![(source, false), (target, false)]
        }
        JobRequest::TransferPairs { pairs, .. } => pairs
            .iter()
            .flat_map(|(source, target)| [(source, false), (target, false)])
            .collect(),
        JobRequest::TransferChildren {
            parent,
            destination,
            ..
        } => vec![(parent, true), (destination, false)],
        _ => return Ok(()),
    };
    let source = lock(&shared.archive_password_source).clone();
    for (path, include_leaf) in transfer_paths {
        let segments = path.segments();
        let candidates = if include_leaf {
            segments.len()
        } else {
            segments.len().saturating_sub(1)
        };
        for end in 1..=candidates {
            if !quickthorn_vfs::is_archive_extension(&segments[end - 1].display()) {
                continue;
            }
            let prefix = VPath::from_segments(segments[..end].to_vec());
            let Ok((parent, relative)) = mounts.resolve(&prefix) else {
                continue;
            };
            if relative.segments().is_empty() {
                continue;
            }
            let metadata = match parent.metadata(&relative) {
                Ok(metadata) => metadata,
                Err(error) => {
                    if let Some(question) = Question::read(&error) {
                        if !access(shared, id, &question.path).skip_encrypted {
                            return Err(error);
                        }
                    }
                    break;
                }
            };
            if metadata.is_dir() {
                continue;
            }
            let kind = match quickthorn_vfs::sniff_archive(parent.as_ref(), &relative) {
                Ok(kind) => kind,
                Err(error) if error_is_skipped(shared, id, &error) => break,
                Err(error) => return Err(error),
            };
            let provider = match &source {
                Some(source) => quickthorn_vfs::open_archive_provider_with_password_source(
                    parent,
                    relative,
                    kind,
                    prefix.clone(),
                    source.clone(),
                )?,
                None => quickthorn_vfs::open_archive_provider(parent, relative, kind)?,
            };
            mounts.mount_temporary_archive(prefix, provider);
        }
    }
    Ok(())
}

impl Engine {
    /// Use the workspace mount table to reopen archive ancestors after a restart.
    pub fn set_archive_mounts(&self, mounts: quickthorn_vfs::MountedProvider) {
        *lock(&self.shared.archive_mounts) = Some(mounts);
    }

    /// Share the workspace credential source with archive workers.
    pub fn set_archive_password_source(&self, source: Arc<dyn ArchivePasswordSource>) {
        *lock(&self.shared.archive_password_source) = Some(source);
    }

    /// Supply the password for a pending AES-256 pack intent.
    pub fn supply_pack_password(&self, id: JobId, password: ArchivePassword) -> Result<()> {
        if password.expose_secret().is_empty() {
            return Err(OpsError::InvalidRequest {
                message: "enter an archive password".into(),
            });
        }
        let _decision = lock(&self.shared.decision_lock);
        let mut jobs = lock(&self.shared.jobs);
        let record = jobs
            .get_mut(&id.get())
            .ok_or_else(|| Self::unknown_job(id))?;
        if !record
            .archive_passwords
            .question
            .as_ref()
            .is_some_and(|q| q.purpose == ArchivePasswordPurpose::Create)
        {
            return Err(OpsError::InvalidRequest {
                message: "job is not waiting for a creation password".into(),
            });
        }
        record.pack_password = Some(Arc::new(password));
        Ok(())
    }

    /// The typed error that parked a live read job. Recovered questions carry
    /// only the path and method until a retry produces a fresh refusal.
    pub fn archive_password_refusal(&self, id: JobId) -> Option<VfsError> {
        lock(&self.shared.jobs)
            .get(&id.get())?
            .archive_passwords
            .question
            .as_ref()?
            .refusal
            .clone()
    }

    /// Resolve the current archive question after unlocking or supplying a
    /// creation password. The generation guards against answering a newer ask.
    pub fn resolve_archive_password(
        &self,
        id: JobId,
        decision: ArchivePasswordDecision,
        expected_generation: Option<u64>,
    ) -> Result<()> {
        self.resolve_archive_password_with_input(id, decision, expected_generation, None)
    }

    /// Answer a question and install a creation password in the same decision.
    pub fn resolve_archive_password_with_input(
        &self,
        id: JobId,
        decision: ArchivePasswordDecision,
        expected_generation: Option<u64>,
        password: Option<ArchivePassword>,
    ) -> Result<()> {
        let guard = lock(&self.shared.decision_lock);
        let question = {
            let jobs = lock(&self.shared.jobs);
            let record = jobs.get(&id.get()).ok_or_else(|| Self::unknown_job(id))?;
            let question = record
                .archive_passwords
                .question
                .as_ref()
                .filter(|_| {
                    record.state == JobState::AwaitingDecision
                        && expected_generation
                            .is_none_or(|generation| generation == record.generation)
                })
                .ok_or_else(|| OpsError::InvalidRequest {
                    message: "archive password question has changed".into(),
                })?;
            if decision == ArchivePasswordDecision::SkipEncrypted
                && question.purpose == ArchivePasswordPurpose::Create
            {
                return Err(OpsError::InvalidRequest {
                    message: "encrypted archive creation requires a password".into(),
                });
            }
            if let Some(password) = &password {
                if decision != ArchivePasswordDecision::Retry
                    || question.purpose != ArchivePasswordPurpose::Create
                    || password.expose_secret().is_empty()
                {
                    return Err(OpsError::InvalidRequest {
                        message: "only a creation retry can supply a nonempty password".into(),
                    });
                }
            }
            question.clone()
        };
        if decision == ArchivePasswordDecision::Cancel {
            return self.cancel_under_decision_lock(id, guard);
        }
        journal_write(&self.shared, |journal| {
            journal.archive_password(id, &question, Some(decision))
        })?;
        {
            let mut jobs = lock(&self.shared.jobs);
            let record = jobs
                .get_mut(&id.get())
                .ok_or_else(|| Self::unknown_job(id))?;
            if let Some(password) = password {
                record.pack_password = Some(Arc::new(password));
            }
            record.archive_passwords.apply(question, Some(decision));
            record.requeue(&self.shared);
        }
        drop(guard);
        self.start_ready();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quickthorn_testkit::{FakeVfs, OpKind};

    #[test]
    fn recovered_pack_still_packs_without_compression() {
        let content = b"sample line\n".repeat(500);
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/dest")
                .file_with_content("/source.txt", content.clone())
                .build(),
        );
        let target = VPath::parse("/dest/record.zip").unwrap();
        let mut spec = JobSpec::new(
            JobRequest::Pack {
                sources: vec![VPath::parse("/source.txt").unwrap()],
                destination: target.clone(),
            },
            ConflictPolicy::Fail,
        );
        spec.pack_no_compression = true;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("jobs.jsonl");
        let id = JobId::new(1);
        {
            // Simulate exit just after durable admission, before a worker can run.
            let mut journal = Journal::open(&file).unwrap();
            journal
                .submitted_plan(id, &spec, &crate::scan(vfs.as_ref(), &spec).unwrap())
                .unwrap();
        }
        let engine = Engine::open(vfs.clone(), Journal::open(file).unwrap(), |_| {}).unwrap();
        engine.resume_recovered_job(id).unwrap();
        assert_eq!(engine.wait(id), Some(JobState::Completed));
        // Compressed, this text would take a few dozen bytes.
        assert!(vfs.metadata(&target).unwrap().size > content.len() as u64);
    }

    #[test]
    fn a_finished_pack_is_journaled_in_groups_not_per_member() {
        let mut builder = FakeVfs::builder().dir("/src").dir("/dest");
        for index in 0..500 {
            builder = builder.file_with_content(&format!("/src/{index:03}"), b"x".to_vec());
        }
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(dir.path().join("jobs.jsonl")).unwrap();
        let engine = Engine::open(Arc::new(builder.build()), journal, |_| {}).unwrap();
        let id = engine
            .submit(JobSpec::new(
                JobRequest::Pack {
                    sources: vec![VPath::parse("/src").unwrap()],
                    destination: VPath::parse("/dest/all.zip").unwrap(),
                },
                ConflictPolicy::Fail,
            ))
            .unwrap();
        assert_eq!(engine.wait(id), Some(JobState::Completed));
        assert_eq!(engine.job(id).unwrap().progress.items_done, 500);
        let writes = lock(&engine.shared.journal).as_ref().unwrap().writes;
        assert!(writes < 50, "500 members took {writes} journal writes");
    }

    #[test]
    fn encrypted_pack_admission_recovers_before_its_first_password_question() {
        let vfs = Arc::new(
            FakeVfs::builder()
                .dir("/dest")
                .file_with_content("/source.txt", b"secret member")
                .build(),
        );
        let target = VPath::parse("/dest/record.zip").unwrap();
        let mut spec = JobSpec::new(
            JobRequest::Pack {
                sources: vec![VPath::parse("/source.txt").unwrap()],
                destination: target.clone(),
            },
            ConflictPolicy::Fail,
        );
        spec.pack_encryption = Some(false);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("jobs.jsonl");
        let id = JobId::new(1);
        {
            // Simulate exit just after durable admission, before a worker can run.
            let mut journal = Journal::open(&file).unwrap();
            journal
                .submitted_plan(id, &spec, &crate::scan(vfs.as_ref(), &spec).unwrap())
                .unwrap();
        }
        let engine = Engine::open(vfs.clone(), Journal::open(file).unwrap(), |_| {}).unwrap();
        assert!(engine.job(id).unwrap().awaiting_resume);
        engine.resume_recovered_job(id).unwrap();
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        assert!(
            matches!(engine.job(id).unwrap().decisions, Some(ParkedDecisions::ArchivePassword(question))
            if question.purpose == ArchivePasswordPurpose::Create)
        );
        assert!(vfs.metadata(&target).is_err());
        assert_eq!(vfs.call_count(OpKind::Write), 0);

        let generation = engine.job(id).unwrap().generation;
        let password = || ArchivePassword::new("recovered-pack-secret".into());
        assert!(engine
            .resolve_archive_password_with_input(
                id,
                ArchivePasswordDecision::Retry,
                Some(generation - 1),
                Some(password()),
            )
            .is_err());
        assert_eq!(engine.wait(id), Some(JobState::AwaitingDecision));
        assert_eq!(vfs.call_count(OpKind::Write), 0);
        engine
            .resolve_archive_password_with_input(
                id,
                ArchivePasswordDecision::Retry,
                Some(generation),
                Some(password()),
            )
            .unwrap();
        assert_eq!(engine.wait(id), Some(JobState::Completed));
        assert!(vfs.metadata(&target).unwrap().size > 0);
    }
}
