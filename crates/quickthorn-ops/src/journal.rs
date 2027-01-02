//! The queue's durable record.
//!
//! # Why this module touches a real file
//!
//! Every other module in this crate reaches the filesystem only through
//! [`quickthorn_vfs::VfsProvider`], and `tests/independence.rs` enforces it. This one
//! does not, and the exception is narrow and argued rather than convenient.
//!
//! The journal is not an *operation path* — it is the engine's own state, and
//! it needs two things the VFS contract deliberately does not offer: appending
//! to an existing file, and forcing a write to the medium before continuing.
//! `VfsProvider::write` is create-or-replace with atomic publish (ADR-0012),
//! which is exactly the wrong shape: rewriting the whole journal on every
//! checkpoint would turn a crash into a truncated document that might still
//! parse, and there is no way to ask it to fsync.
//!
//! So the exception is: this module may use `std::fs`, and **must not** name
//! `VfsProvider`. The independence test asserts both halves, so the boundary
//! is a fact rather than a comment.
//!
//! # Why append-only, one record per line
//!
//! A crash can only ever truncate the final record. Recovery reads until a
//! line fails to parse and discards the remainder — the standard recovery, and
//! the reason the format is line-oriented rather than a single re-serialised
//! document that a crash could cut into something still valid and wrong.
//!
//! JSON rather than a compact binary encoding: a queue journal is something a
//! user will be asked to send us when a copy goes wrong, and a format that
//! `cat` explains is worth more here than the bytes it costs.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use managed_receipt_proofs::{Checkpoint as ManagedReceiptCheckpoint, ProofStore};
pub(crate) use outcome_store::{OutcomeStore, PersistedOutcomeRow};

pub(crate) mod outcome_store {
    //! On-demand per-job persisted file outcomes stored beside the queue journal.
    //!
    //! `queue.jsonl` is read in full at startup, so storing hundreds of file rows
    //! per finished job inline would bloat startup latency and memory. Instead,
    //! each finished job writes its retained file outcomes atomically to
    //! `<journal_path>.outcomes/<job_id>.jsonl` once at terminal time and
    //! [`crate::Engine::file_outcomes`] streams only the requested page on demand.

    use std::collections::BTreeSet;
    use std::ffi::OsString;
    use std::fs::{self, File};
    use std::io::{BufRead, BufReader, BufWriter, Write};
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Serialize};

    use crate::engine::{FileOutcomeResult, FileOutcomeRow, WorkTotal};

    const OUTCOME_FILE_VERSION: u16 = 1;

    /// Total disk budget for persisted per-job outcome files beside one journal.
    /// When a newly written file pushes the directory past this cap, the oldest
    /// jobs' outcome files (lowest job IDs) are removed first.
    pub const MAX_PERSISTED_OUTCOME_BYTES: u64 = 50 * 1024 * 1024;

    #[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
    enum OutcomeResultRecord {
        Succeeded,
        Skipped,
        SkippedEncrypted,
        Failed,
        Verified,
        VerifyFailed,
    }

    impl From<FileOutcomeResult> for OutcomeResultRecord {
        fn from(value: FileOutcomeResult) -> Self {
            match value {
                FileOutcomeResult::Succeeded => Self::Succeeded,
                FileOutcomeResult::Skipped => Self::Skipped,
                FileOutcomeResult::SkippedEncrypted => Self::SkippedEncrypted,
                FileOutcomeResult::Failed => Self::Failed,
                FileOutcomeResult::Verified => Self::Verified,
                FileOutcomeResult::VerifyFailed => Self::VerifyFailed,
            }
        }
    }

    impl From<OutcomeResultRecord> for FileOutcomeResult {
        fn from(value: OutcomeResultRecord) -> Self {
            match value {
                OutcomeResultRecord::Succeeded => Self::Succeeded,
                OutcomeResultRecord::Skipped => Self::Skipped,
                OutcomeResultRecord::SkippedEncrypted => Self::SkippedEncrypted,
                OutcomeResultRecord::Failed => Self::Failed,
                OutcomeResultRecord::Verified => Self::Verified,
                OutcomeResultRecord::VerifyFailed => Self::VerifyFailed,
            }
        }
    }

    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
    struct OutcomeHeader {
        version: u16,
        job: u64,
        retained_from: u64,
        total: u64,
        rows: u64,
    }

    #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
    struct OutcomeLine {
        path: String,
        result: OutcomeResultRecord,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transferred: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
    }

    /// One settled file row handed to [`OutcomeStore::write_job`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct PersistedOutcomeRow {
        pub path: String,
        pub result: FileOutcomeResult,
        pub transferred: WorkTotal,
        pub total: WorkTotal,
    }

    /// Bounded page read back from a persisted job outcome file.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct PersistedOutcomePage {
        pub retained_from: u64,
        pub rows: Vec<FileOutcomeRow>,
    }

    /// Sibling directory for per-job persisted file outcomes beside `journal_path`.
    pub(crate) fn dir_for_journal(journal_path: &Path) -> PathBuf {
        let mut os = OsString::from(journal_path.as_os_str());
        os.push(".outcomes");
        PathBuf::from(os)
    }

    #[derive(Debug, Clone)]
    pub(crate) struct OutcomeStore {
        dir: PathBuf,
        max_bytes: u64,
    }

    impl OutcomeStore {
        pub(crate) fn for_journal(journal_path: &Path) -> Self {
            Self {
                dir: dir_for_journal(journal_path),
                max_bytes: MAX_PERSISTED_OUTCOME_BYTES,
            }
        }

        #[cfg(test)]
        fn with_max_bytes(dir: PathBuf, max_bytes: u64) -> Self {
            Self { dir, max_bytes }
        }

        fn job_path(&self, job_id: u64) -> PathBuf {
            self.dir.join(format!("{job_id}.jsonl"))
        }

        fn temp_path(&self, job_id: u64) -> PathBuf {
            self.dir.join(format!("{job_id}.jsonl.tmp"))
        }

        /// Atomically persist one finished job's retained file outcomes and prune
        /// oldest outcome files if the directory exceeds `max_bytes`.
        pub(crate) fn write_job(
            &self,
            job_id: u64,
            retained_from: u64,
            total: u64,
            rows: &[PersistedOutcomeRow],
        ) -> std::io::Result<()> {
            if rows.is_empty() {
                self.remove_job(job_id);
                return Ok(());
            }
            fs::create_dir_all(&self.dir)?;
            let temp = self.temp_path(job_id);
            let target = self.job_path(job_id);
            let write_result = (|| -> std::io::Result<()> {
                let file = File::create(&temp)?;
                let mut writer = BufWriter::new(file);
                let header = OutcomeHeader {
                    version: OUTCOME_FILE_VERSION,
                    job: job_id,
                    retained_from,
                    total,
                    rows: rows.len() as u64,
                };
                serde_json::to_writer(&mut writer, &header)
                    .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
                writer.write_all(b"\n")?;
                for row in rows {
                    let line = OutcomeLine {
                        path: row.path.clone(),
                        result: row.result.into(),
                        transferred: match row.transferred {
                            WorkTotal::Known(bytes) => Some(bytes),
                            WorkTotal::Unknown => None,
                        },
                        total: match row.total {
                            WorkTotal::Known(bytes) => Some(bytes),
                            WorkTotal::Unknown => None,
                        },
                    };
                    serde_json::to_writer(&mut writer, &line)
                        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
                    writer.write_all(b"\n")?;
                }
                writer.flush()?;
                drop(writer);
                fs::rename(&temp, &target)?;
                Ok(())
            })();
            if write_result.is_err() {
                let _ = fs::remove_file(&temp);
                return write_result;
            }
            self.prune_to_budget(job_id);
            Ok(())
        }

        /// Stream only the requested `[start, end)` slice of `job_id`'s persisted
        /// outcomes. Returns `None` when no valid outcome file matches `job_id`
        /// and `expected_total`.
        pub(crate) fn read_window(
            &self,
            job_id: u64,
            expected_total: u64,
            start: u64,
            end: u64,
        ) -> Option<PersistedOutcomePage> {
            let file = File::open(self.job_path(job_id)).ok()?;
            let mut reader = BufReader::new(file);
            let mut line = String::new();
            if reader.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let header: OutcomeHeader = serde_json::from_str(line.trim_end()).ok()?;
            if header.version != OUTCOME_FILE_VERSION
                || header.job != job_id
                || header.total != expected_total
            {
                return None;
            }
            let retained_end = header.retained_from.saturating_add(header.rows);
            let count = end.saturating_sub(start) as usize;
            let mut rows = Vec::with_capacity(count);
            let mut file_cursor = 0u64;

            for index in start..end {
                if index < header.retained_from || index >= retained_end {
                    rows.push(FileOutcomeRow::Expired);
                    continue;
                }
                let target_line = index - header.retained_from;
                while file_cursor < target_line {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => {
                            rows.push(FileOutcomeRow::Expired);
                            file_cursor = target_line.saturating_add(1);
                            break;
                        }
                        Ok(_) => {
                            file_cursor = file_cursor.saturating_add(1);
                        }
                    }
                }
                if file_cursor != target_line {
                    continue;
                }
                line.clear();
                let row = match reader.read_line(&mut line) {
                    Ok(n) if n > 0 => {
                        file_cursor = file_cursor.saturating_add(1);
                        match serde_json::from_str::<OutcomeLine>(line.trim_end()) {
                            Ok(parsed) => FileOutcomeRow::Settled {
                                path: parsed.path,
                                result: parsed.result.into(),
                                transferred: parsed
                                    .transferred
                                    .map_or(WorkTotal::Unknown, WorkTotal::Known),
                                total: parsed.total.map_or(WorkTotal::Unknown, WorkTotal::Known),
                            },
                            Err(_) => FileOutcomeRow::Expired,
                        }
                    }
                    _ => {
                        file_cursor = target_line.saturating_add(1);
                        FileOutcomeRow::Expired
                    }
                };
                rows.push(row);
            }

            Some(PersistedOutcomePage {
                retained_from: header.retained_from,
                rows,
            })
        }

        pub(crate) fn remove_job(&self, job_id: u64) {
            let _ = fs::remove_file(self.job_path(job_id));
            let _ = fs::remove_file(self.temp_path(job_id));
            // Best-effort cleanup: removes the directory only once empty.
            let _ = fs::remove_dir(&self.dir);
        }

        pub(crate) fn remove_jobs(&self, job_ids: &[u64]) {
            for &job_id in job_ids {
                let _ = fs::remove_file(self.job_path(job_id));
                let _ = fs::remove_file(self.temp_path(job_id));
            }
            if !job_ids.is_empty() {
                let _ = fs::remove_dir(&self.dir);
            }
        }

        /// Delete any outcome file whose job id is not in `kept`, plus any
        /// unfinished `.tmp` files left by an interrupted write.
        pub(crate) fn retain_only(&self, kept: &BTreeSet<u64>) {
            let Ok(entries) = fs::read_dir(&self.dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                    continue;
                };
                if name.ends_with(".jsonl.tmp") {
                    let _ = fs::remove_file(&path);
                    continue;
                }
                if let Some(job_id) = parse_job_filename(name) {
                    if !kept.contains(&job_id) {
                        let _ = fs::remove_file(&path);
                    }
                }
            }
            let _ = fs::remove_dir(&self.dir);
        }

        fn prune_to_budget(&self, keep_job: u64) {
            let Ok(entries) = fs::read_dir(&self.dir) else {
                return;
            };
            let mut files: Vec<(u64, u64, PathBuf)> = Vec::new();
            let mut total_bytes = 0u64;
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                    continue;
                };
                let Some(job_id) = parse_job_filename(name) else {
                    continue;
                };
                let len = entry.metadata().map_or(0, |meta| meta.len());
                total_bytes = total_bytes.saturating_add(len);
                files.push((job_id, len, path));
            }
            if total_bytes <= self.max_bytes {
                return;
            }
            files.sort_by_key(|(job_id, _, _)| *job_id);
            for (job_id, len, path) in files {
                if total_bytes <= self.max_bytes {
                    break;
                }
                if job_id == keep_job {
                    continue;
                }
                if fs::remove_file(&path).is_ok() {
                    total_bytes = total_bytes.saturating_sub(len);
                }
            }
        }
    }

    fn parse_job_filename(name: &str) -> Option<u64> {
        name.strip_suffix(".jsonl")?.parse::<u64>().ok()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn row(index: u64) -> PersistedOutcomeRow {
            PersistedOutcomeRow {
                path: format!("/S/vc-test-tmp/file-{index:04}.txt"),
                result: FileOutcomeResult::Succeeded,
                transferred: WorkTotal::Unknown,
                total: WorkTotal::Known(index * 10),
            }
        }

        #[test]
        fn write_and_read_bounded_slices_with_retained_offset() {
            let dir = tempfile::tempdir().expect("tempdir");
            let store = OutcomeStore::with_max_bytes(dir.path().to_path_buf(), 1024 * 1024);
            let rows: Vec<PersistedOutcomeRow> = (10..20).map(row).collect();
            store.write_job(7, 10, 20, &rows).expect("write");

            let page = store.read_window(7, 20, 8, 12).expect("read");
            assert_eq!(page.retained_from, 10);
            assert_eq!(page.rows.len(), 4);
            assert_eq!(page.rows[0], FileOutcomeRow::Expired);
            assert_eq!(page.rows[1], FileOutcomeRow::Expired);
            assert_eq!(
                page.rows[2],
                FileOutcomeRow::Settled {
                    path: "/S/vc-test-tmp/file-0010.txt".into(),
                    result: FileOutcomeResult::Succeeded,
                    transferred: WorkTotal::Unknown,
                    total: WorkTotal::Known(100),
                }
            );
            assert_eq!(
                page.rows[3],
                FileOutcomeRow::Settled {
                    path: "/S/vc-test-tmp/file-0011.txt".into(),
                    result: FileOutcomeResult::Succeeded,
                    transferred: WorkTotal::Unknown,
                    total: WorkTotal::Known(110),
                }
            );

            let tail = store.read_window(7, 20, 18, 20).expect("tail");
            assert_eq!(tail.rows.len(), 2);
            assert!(matches!(
                &tail.rows[1],
                FileOutcomeRow::Settled { path, .. } if path.ends_with("file-0019.txt")
            ));
        }

        #[test]
        fn disk_budget_prunes_oldest_jobs_first_and_keeps_newest() {
            let dir = tempfile::tempdir().expect("tempdir");
            let store = OutcomeStore::with_max_bytes(dir.path().to_path_buf(), 400);
            let rows: Vec<PersistedOutcomeRow> = (0..5).map(row).collect();
            store.write_job(1, 0, 5, &rows).expect("write 1");
            store.write_job(2, 0, 5, &rows).expect("write 2");
            store.write_job(3, 0, 5, &rows).expect("write 3");

            assert!(store.read_window(1, 5, 0, 5).is_none());
            assert!(store.read_window(2, 5, 0, 5).is_none());
            assert!(store.read_window(3, 5, 0, 5).is_some());
        }

        #[test]
        fn corrupt_or_mismatched_file_degrades_safely() {
            let dir = tempfile::tempdir().expect("tempdir");
            let store = OutcomeStore::with_max_bytes(dir.path().to_path_buf(), 1024 * 1024);
            fs::write(store.job_path(9), "not json\n").expect("corrupt");
            assert!(store.read_window(9, 1, 0, 1).is_none());

            let rows = vec![row(0)];
            store.write_job(10, 0, 1, &rows).expect("write 10");
            assert!(store.read_window(10, 2, 0, 2).is_none());
        }

        #[test]
        fn retain_only_removes_orphans_and_temp_files() {
            let dir = tempfile::tempdir().expect("tempdir");
            let store = OutcomeStore::with_max_bytes(dir.path().to_path_buf(), 1024 * 1024);
            let rows = vec![row(0)];
            store.write_job(1, 0, 1, &rows).expect("write 1");
            store.write_job(2, 0, 1, &rows).expect("write 2");
            fs::write(store.temp_path(3), "partial").expect("temp");

            store.retain_only(&BTreeSet::from([2]));
            assert!(store.read_window(1, 1, 0, 1).is_none());
            assert!(store.read_window(2, 1, 0, 1).is_some());
            assert!(!store.temp_path(3).exists());
        }
    }
}

mod managed_receipt_proofs {
    use std::collections::{BTreeMap, HashSet};
    #[cfg(unix)]
    use std::fs::File;
    use std::fs::{self, OpenOptions};
    use std::io::{self, Read, Write};
    use std::path::{Path, PathBuf};

    use quickthorn_api::JobId;
    use quickthorn_vfs::VPath;
    use serde::{Deserialize, Serialize};
    use sha2::{Digest, Sha256};

    use crate::{ManagedReceiptObligation, ManagedRelocation, ReversePlanItem};

    use super::{ItemOutcome, Journal, PathRecord, Record, RequestRecord};

    const DIRECTORY: &str = ".quickthorn-managed-receipt-proofs";
    const PROOF_BYTES: u64 = 256 * 1024;
    const MAX_PROOF_ENTRIES: usize = 200_000;

    #[derive(Clone, Debug, Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Proof {
        incarnation: [u8; 16],
        from: PathRecord,
        to: PathRecord,
        job: JobId,
        receipt: ManagedRelocation,
        returned: bool,
        #[serde(default)]
        retired: bool,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub(super) struct ReceiptRoute {
        pub from: VPath,
        pub to: VPath,
        pub digest: [u8; 32],
    }

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    pub(super) struct Checkpoint {
        pub route: ReceiptRoute,
        pub job: JobId,
        generation: Option<[u8; 16]>,
    }

    impl Checkpoint {
        pub(super) fn from_record(record: &Record) -> Option<Self> {
            let Record::Finished {
                job,
                outcome: ItemOutcome::Done,
                effects,
                managed_receipt: Some(receipt),
                ..
            } = record
            else {
                return None;
            };
            let [crate::UndoEffect::Relocated { from, to, .. }] = effects.as_slice() else {
                return None;
            };
            Some(Self::new(JobId::new(*job), from.path(), to.path(), receipt))
        }

        fn new(job: JobId, from: &VPath, to: &VPath, receipt: &ManagedRelocation) -> Self {
            Self {
                route: ReceiptRoute {
                    from: from.clone(),
                    to: to.clone(),
                    digest: receipt.digest,
                },
                job,
                generation: receipt.restore_generation,
            }
        }

        fn receipt(&self) -> ManagedRelocation {
            ManagedRelocation {
                digest: self.route.digest,
                restore_generation: self.generation,
            }
        }
    }

    impl Proof {
        fn checkpoint(&self) -> Checkpoint {
            Checkpoint::new(
                self.job,
                &self.from.to_vpath(),
                &self.to.to_vpath(),
                &self.receipt,
            )
        }
    }

    pub(crate) struct ProofStore {
        directory: PathBuf,
        incarnation: [u8; 16],
    }

    impl ProofStore {
        pub(super) fn new(journal: &Path, incarnation: [u8; 16]) -> Self {
            let mut name = JOURNAL_PREFIX.to_owned();
            name.push_str(&hex(&incarnation));
            Self {
                directory: journal.with_file_name(DIRECTORY).join(name),
                incarnation,
            }
        }

        fn file(&self, from: &VPath, to: &VPath) -> io::Result<PathBuf> {
            let key = serde_json::to_vec(&(PathRecord::of(from), PathRecord::of(to)))?;
            Ok(self.directory.join(hex(&Sha256::digest(key))))
        }

        fn check_directory(&self, create: bool) -> io::Result<()> {
            let base = self
                .directory
                .parent()
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
            for path in [base, self.directory.as_path()] {
                if create {
                    match fs::create_dir(path) {
                        Ok(()) => {
                            if let Some(parent) = path.parent() {
                                sync_directory(parent)?;
                            }
                        }
                        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(error) => return Err(error),
                    }
                }
                let (metadata, link) = quickthorn_platform::fs_no_follow::metadata(path)?;
                if link || !metadata.is_dir() {
                    return Err(io::Error::other(
                        "Managed receipt proof directory is not a plain folder.",
                    ));
                }
            }
            Ok(())
        }

        fn read(path: &Path) -> io::Result<Proof> {
            let file = quickthorn_platform::fs_no_follow::open_regular_file(path)
                .map_err(io::Error::other)?;
            let mut bytes = Vec::new();
            file.take(PROOF_BYTES + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > PROOF_BYTES {
                return Err(io::Error::other(
                    "Managed receipt proof exceeds its size limit.",
                ));
            }
            Ok(serde_json::from_slice(&bytes)?)
        }

        fn get(&self, from: &VPath, to: &VPath) -> Option<Proof> {
            self.get_verified(from, to).ok().flatten()
        }

        fn get_verified(&self, from: &VPath, to: &VPath) -> io::Result<Option<Proof>> {
            let path = self.file(from, to)?;
            match self
                .check_directory(false)
                .and_then(|()| fs::symlink_metadata(&path))
            {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error),
            }
            let actual = Self::read(&path)?;
            if actual.incarnation == self.incarnation
                && actual.from.exact
                && actual.to.exact
                && actual.from.to_vpath() == *from
                && actual.to.to_vpath() == *to
            {
                Ok(Some(actual))
            } else {
                Err(io::Error::other(
                    "Managed receipt proof does not match its verified route.",
                ))
            }
        }

        fn write(&self, proof: &Proof) -> io::Result<()> {
            self.check_directory(true)?;
            let path = self.file(&proof.from.to_vpath(), &proof.to.to_vpath())?;
            let temp = path.with_extension("tmp");
            match fs::remove_file(&temp) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let mut output = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temp)?;
            serde_json::to_writer(&mut output, proof)?;
            output.write_all(b"\n")?;
            output.sync_all()?;
            drop(output);
            fs::rename(&temp, &path)?;
            sync_directory(&self.directory)
        }

        pub(super) fn completed(&self, checkpoint: &Checkpoint) -> io::Result<()> {
            let ReceiptRoute { from, to, .. } = &checkpoint.route;
            if let Some(previous) = self.get_verified(from, to)? {
                // A later restore of the same receipt replaces the earlier
                // generation. Replay never overwrites it or its acknowledgement.
                if previous.job.get() > checkpoint.job.get() || previous.checkpoint() == *checkpoint
                {
                    return Ok(());
                }
                if previous.job == checkpoint.job {
                    return Err(io::Error::other("Conflicting proofs for one managed move."));
                }
            }
            self.write(&Proof {
                incarnation: self.incarnation,
                from: PathRecord::of(from),
                to: PathRecord::of(to),
                job: checkpoint.job,
                receipt: checkpoint.receipt(),
                returned: false,
                retired: false,
            })
        }

        pub(crate) fn reverse_completed(
            &self,
            job: JobId,
            item: &ReversePlanItem,
        ) -> io::Result<()> {
            let ReversePlanItem::Relocate {
                source,
                destination,
                ..
            } = item
            else {
                return Ok(());
            };
            let Some(mut proof) = self
                .get_verified(destination.path(), source.path())?
                .filter(|proof| proof.job == job)
            else {
                return Ok(());
            };
            if !proof.returned && !proof.retired {
                proof.returned = true;
                self.write(&proof)?;
            }
            Ok(())
        }

        pub(crate) fn restored(
            &self,
            job: JobId,
            from: &VPath,
            to: &VPath,
            receipt: &ManagedRelocation,
        ) -> bool {
            self.get(from, to).is_some_and(|proof| {
                proof.job == job && !proof.retired && !proof.returned && proof.receipt == *receipt
            })
        }

        /// Whether `job` holds the managed proof for the move `from` → `to`.
        pub(crate) fn proves_job(&self, job: JobId, from: &VPath, to: &VPath) -> bool {
            self.get(from, to).is_some_and(|proof| proof.job == job)
        }

        pub(crate) fn returned(
            &self,
            from: &VPath,
            to: &VPath,
            receipt: &ManagedRelocation,
        ) -> bool {
            self.get(from, to)
                .is_some_and(|proof| !proof.retired && proof.returned && proof.receipt == *receipt)
        }

        pub(crate) fn forget(&self, from: &VPath, to: &VPath, digest: &[u8; 32]) -> io::Result<()> {
            for (from, to) in [(from, to), (to, from)] {
                if let Some(mut proof) = self
                    .get_verified(from, to)?
                    .filter(|proof| !proof.retired && &proof.receipt.digest == digest)
                {
                    proof.retired = true;
                    self.write(&proof)?;
                }
            }
            Ok(())
        }

        fn indexed(&self) -> impl Iterator<Item = Proof> + '_ {
            let entries = self
                .check_directory(false)
                .and_then(|()| fs::read_dir(&self.directory))
                .ok();
            entries
                .into_iter()
                .flatten()
                .take(MAX_PROOF_ENTRIES)
                .filter_map(|entry| {
                    let path = entry.ok()?.path();
                    let proof = Self::read(&path).ok()?;
                    (proof.incarnation == self.incarnation
                        && proof.from.exact
                        && proof.to.exact
                        && self
                            .file(&proof.from.to_vpath(), &proof.to.to_vpath())
                            .ok()?
                            == path)
                        .then_some(proof)
                })
        }

        pub(crate) fn obligations(&self) -> Vec<ManagedReceiptObligation> {
            self.indexed()
                .filter(|proof| !proof.retired)
                .map(|proof| ManagedReceiptObligation {
                    from: proof.from.to_vpath(),
                    to: proof.to.to_vpath(),
                    receipt: proof.receipt,
                    owner: (!proof.returned).then_some((proof.incarnation, proof.job)),
                })
                .collect()
        }

        pub(super) fn acknowledged(&self) -> HashSet<Checkpoint> {
            self.indexed()
                .filter(|proof| proof.retired)
                .map(|proof| proof.checkpoint())
                .collect()
        }

        /// Remove only the same acknowledgements after the journal that no
        /// longer references them has been published.
        pub(super) fn prune(&self, acknowledged: HashSet<Checkpoint>) {
            if acknowledged.is_empty() {
                return;
            }
            for checkpoint in acknowledged {
                let ReceiptRoute { from, to, .. } = &checkpoint.route;
                if self
                    .get(from, to)
                    .is_some_and(|proof| proof.retired && proof.checkpoint() == checkpoint)
                {
                    if let Ok(path) = self.file(from, to) {
                        let _ = fs::remove_file(path);
                    }
                }
            }
            let _ = sync_directory(&self.directory);
        }

        pub(super) fn recover(&self, records: &[Record]) -> io::Result<()> {
            for checkpoint in records.iter().filter_map(Checkpoint::from_record) {
                self.completed(&checkpoint)?;
            }
            self.recover_reverses(records)
        }

        /// An admitted reverse relocation can report Done only after the actual
        /// move succeeds. Recreate any missing returned flag from its synced
        /// checkpoint, but never recreate a forward proof already retired.
        fn recover_reverses(&self, records: &[Record]) -> io::Result<()> {
            match self.check_directory(false) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            }
            let mut sources = BTreeMap::new();
            let mut items = BTreeMap::new();
            for record in records {
                match record {
                    Record::Submitted {
                        job,
                        request: RequestRecord::Undo { source_job },
                        ..
                    } => {
                        sources.insert(*job, JobId::new(*source_job));
                    }
                    Record::ReverseItem { job, item, .. } => {
                        items.entry(*job).or_insert_with(Vec::new).push(item)
                    }
                    Record::Finished {
                        job,
                        index,
                        outcome: ItemOutcome::Done,
                        ..
                    } => {
                        if let Some(source) = sources.get(job) {
                            if let Some(item) = items.get(job).and_then(|items| items.get(*index)) {
                                self.reverse_completed(*source, item)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Ok(())
        }
    }

    const JOURNAL_PREFIX: &str = "queue-";

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn sync_directory(path: &Path) -> io::Result<()> {
        #[cfg(unix)]
        File::open(path)?.sync_all()?;
        #[cfg(not(unix))]
        let _ = path;
        Ok(())
    }

    impl Journal {
        pub(crate) fn managed_proofs(&self) -> Option<ProofStore> {
            self.incarnation()
                .map(|incarnation| ProofStore::new(&self.path, incarnation))
        }
    }
}

#[cfg(all(test, windows))]
#[path = "../tests/support/reviewed_view_unit.rs"]
mod reviewed_view_tests;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use quickthorn_api::JobId;
use serde::{Deserialize, Serialize};

use crate::error::{OpsError, Result, RetentionError};
use quickthorn_api::{
    ConflictDecision, ConflictPolicy, ErrorPolicy, JobState, ReadOnlyDecision, ReadOnlyPolicy,
};

use crate::job::{
    FilterCounts, ItemAction, JobRequest, JobSpec, MoveLeafKind, Plan, PlanItem, TransferOptions,
};
use crate::reverse::ReversePlanItem;
use crate::undo::{BackupOwnership, UndoReceipt, UndoUnavailable};

#[path = "journal_undo.rs"]
mod journal_undo;
use journal_undo::{DurableUndo, ReplayedUndo, UndoReplay};
#[path = "journal_redo.rs"]
mod journal_redo;
use journal_redo::RedoChange;
#[path = "journal_read_only.rs"]
mod read_only_journal;

/// The highest journal format this build reads.
///
/// A journal whose version this build does not understand is refused rather
/// than guessed at: acting on a half-understood record is how a recovery
/// deletes the wrong file.
const FORMAT_VERSION: u32 = READ_ONLY_FORMAT_VERSION;
/// Format 20: a permanent delete's read-only policy, when it is not the
/// default, and [`Record::ReadOnly`]. Declared lazily before the first.
const READ_ONLY_FORMAT_VERSION: u32 = 20;
const DELETE_CHILDREN_FORMAT_VERSION: u32 = 19;
const ELEVATION_FORMAT_VERSION: u32 = 18;
const ARCHIVE_PASSWORD_FORMAT_VERSION: u32 = 17;
const ARCHIVE_JOBS_FORMAT_VERSION: u32 = 16;
/// Format 15: undo records have stack semantics, plus [`Record::UndoEvicted`].
/// Declared lazily before the first record whose meaning differs from the
/// single-slot rule older formats replay with (see `journal_undo.rs`).
const UNDO_STACK_FORMAT_VERSION: u32 = 15;
/// Format 14: trash-restore and trash-purge requests, item records, and
/// recreated-parent / typed trash failure outcomes.
const TRASH_INVENTORY_FORMAT_VERSION: u32 = 14;
/// Format 13: terminal and retired execution summaries (`elapsed_ms` and the
/// settled file split `files_succeeded`/`files_skipped`/`files_failed`).
/// Declared lazily at the first record carrying any summary field.
const OUTCOME_SUMMARY_FORMAT_VERSION: u32 = 13;
/// Format 12: terminal failed-item details and links to the original job.
const RETRY_HISTORY_FORMAT_VERSION: u32 = 12;

/// Optional execution summary persisted on terminal and retired records (format 13).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TerminalSummary {
    pub elapsed_ms: Option<u64>,
    pub files_succeeded: Option<u64>,
    pub files_skipped: Option<u64>,
    pub files_failed: Option<u64>,
}

impl TerminalSummary {
    pub(crate) fn has_any(self) -> bool {
        self.elapsed_ms.is_some()
            || self.files_succeeded.is_some()
            || self.files_skipped.is_some()
            || self.files_failed.is_some()
    }
}
const FAILED_ITEMS_RECORD_VERSION: u16 = 2;
pub(crate) const FAILED_ITEMS_RECORDED_MAX: usize = 1_000;
/// Format 11: transfer options, filter counts, limit changes and verified copies.
/// Declared lazily in the same synced write as the first such record.
const TRANSFER_FORMAT_VERSION: u32 = 11;
/// Format 10: durable issue acknowledgement and explicit history dismissal.
/// Declared lazily before the first such record.
const HISTORY_LIFECYCLE_FORMAT_VERSION: u32 = 10;
/// Format 9: attribute edits, split, and combine requests and item payloads.
/// Declared lazily before the first such record.
const ATTRIBUTES_SPLIT_FORMAT_VERSION: u32 = 9;
/// Format 8: incomplete sync jobs require fresh approval after restart.
const REVIEWED_FORMAT_VERSION: u32 = 8;
/// Format 7: one source parent plus exact native child names.
/// Declared lazily before the first compact request, in the same durable write.
const CHILDREN_FORMAT_VERSION: u32 = 7;
/// Format 6: indexed pending collisions and supplied destination decisions.
/// Declared lazily in the same synced write as the first decision record.
const DECISION_FORMAT_VERSION: u32 = 6;
/// Format 5: [`Record::Retired`]. Only a compacted journal declares it — as
/// its first record, since compaction rewrites the whole file ([`compacted`]).
const RETIRED_FORMAT_VERSION: u32 = 5;
/// Format 4: [`Record::StartedBatch`]. Declared lazily — durably, in the same
/// write as the first batch record — so a journal that never holds a batch
/// stays readable by a format-3 build, while one that does is refused by it
/// at the transition (`3 -> 4` is beyond what it knows) instead of being cut
/// short at the first record it cannot parse, as if that were a torn tail.
const BATCH_FORMAT_VERSION: u32 = 4;
/// Format 3: deferred preparation. What [`Journal::open`] creates and upgrades
/// older journals to.
const DEFERRED_FORMAT_VERSION: u32 = 3;
const UNDO_FORMAT_VERSION: u32 = 2;
const LEGACY_FORMAT_VERSION: u32 = 1;
const UNDO_RECORD_VERSION: u16 = 1;
const BACKUP_RECORD_VERSION: u16 = 1;
const REVERSE_RECORD_VERSION: u16 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FailedItemRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) evidence: Option<crate::FailureEvidence>,
    source: Option<PathRecord>,
    target: Option<PathRecord>,
    reason: String,
}

impl FailedItemRecord {
    pub(crate) fn with_evidence(mut self, evidence: Option<crate::FailureEvidence>) -> Self {
        self.evidence = evidence;
        self
    }
    pub(crate) fn new(
        source: Option<&quickthorn_vfs::VPath>,
        target: Option<&quickthorn_vfs::VPath>,
        reason: String,
    ) -> Self {
        Self {
            evidence: None,
            source: source.map(PathRecord::of),
            target: target.map(PathRecord::of),
            reason,
        }
    }

    pub(crate) fn into_parts(
        self,
    ) -> (
        Option<quickthorn_vfs::VPath>,
        Option<quickthorn_vfs::VPath>,
        String,
    ) {
        (
            self.source.map(|path| path.to_vpath()),
            self.target.map(|path| path.to_vpath()),
            self.reason,
        )
    }
}

/// A path as the journal stores it.
///
/// Segments rather than one joined string, so no separator can be ambiguous,
/// and `exact` records whether the text is a faithful rendering of the name on
/// disk.
///
/// Format 6 adds optional native-name overlays using quickthorn-platform's codec.
/// Unicode records keep their old shape. The decoded component is authoritative;
/// malformed/foreign overlays refuse opening rather than using display text.
/// Historical `exact: false` records remain inexact and cannot be resumed.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(crate) struct PathRecord {
    segments: Vec<String>,
    #[serde(default = "yes")]
    exact: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    native_segments: Vec<crate::native_path::NativeSegment>,
    #[serde(skip)]
    decoded: Vec<quickthorn_vfs::VfsName>,
}

impl<'de> Deserialize<'de> for PathRecord {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            segments: Vec<String>,
            #[serde(default = "yes")]
            exact: bool,
            #[serde(default)]
            native_segments: Vec<crate::native_path::NativeSegment>,
        }
        let wire = Wire::deserialize(deserializer)?;
        let decoded = if wire.native_segments.is_empty() {
            Vec::new()
        } else {
            crate::native_path::decode(&wire.segments, &wire.native_segments)
                .map_err(serde::de::Error::custom)?
        };
        Ok(Self {
            segments: wire.segments,
            exact: wire.exact,
            native_segments: wire.native_segments,
            decoded,
        })
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

fn yes() -> bool {
    true
}

impl PathRecord {
    pub(crate) fn of(path: &quickthorn_vfs::VPath) -> Self {
        Self::of_names(path.segments())
    }

    fn of_names(names: &[quickthorn_vfs::VfsName]) -> Self {
        let segments = names
            .iter()
            // A name that is valid Unicode is its own faithful text; only
            // the rest go through the lossy display. Converting every name
            // both ways cost a 135k-path request ~0.2 s to journal.
            .map(|name| match name.as_os_str().to_str() {
                Some(text) => text.to_owned(),
                None => name.display(),
            })
            .collect();
        let native_segments = crate::native_path::encode(names);
        let decoded = if native_segments.is_empty() {
            Vec::new()
        } else {
            names.to_vec()
        };
        Self {
            segments,
            exact: true,
            native_segments,
            decoded,
        }
    }

    pub(crate) fn to_vpath(&self) -> quickthorn_vfs::VPath {
        let names = if self.native_segments.is_empty() {
            self.segments
                .iter()
                .map(|name| quickthorn_vfs::VfsName::from(name.as_str()))
                .collect()
        } else {
            self.decoded.clone()
        };
        quickthorn_vfs::VPath::from_segments(names)
    }
}

/// Faithful collision kind without changing the provider's public types.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum ExistingRecord {
    File,
    Dir,
    Symlink { target_is_dir: Option<bool> },
}

impl ExistingRecord {
    fn of(kind: quickthorn_vfs::FileType) -> Self {
        match kind {
            quickthorn_vfs::FileType::File => Self::File,
            quickthorn_vfs::FileType::Dir => Self::Dir,
            quickthorn_vfs::FileType::Symlink { target } => Self::Symlink {
                target_is_dir: target.map(|t| t == quickthorn_vfs::TargetKind::Dir),
            },
        }
    }

    fn to_kind(&self) -> quickthorn_vfs::FileType {
        match self {
            Self::File => quickthorn_vfs::FileType::File,
            Self::Dir => quickthorn_vfs::FileType::Dir,
            Self::Symlink { target_is_dir } => quickthorn_vfs::FileType::Symlink {
                target: target_is_dir.map(|dir| {
                    if dir {
                        quickthorn_vfs::TargetKind::Dir
                    } else {
                        quickthorn_vfs::TargetKind::File
                    }
                }),
            },
        }
    }
}

/// One line of the journal.
#[derive(Debug, Clone, Serialize, Deserialize)]
enum Record {
    /// Always first. A journal that does not begin with one is not ours.
    Version(u32),
    /// Complete scan coverage follows every planned Item. This synced record
    /// also commits that stored plan if the following Planned record is torn.
    ScanCoverage {
        version: u16,
        job: u64,
        errors: Vec<(PathRecord, String)>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter_counts: Option<FilterCounts>,
    },
    PendingFailure {
        version: u16,
        job: u64,
        failure: crate::PendingFailure,
    },
    FailureResolved {
        version: u16,
        job: u64,
        decision: quickthorn_api::FailureDecision,
        identities: Vec<crate::FailureIdentity>,
    },
    /// A job was accepted, with the policies it runs under.
    Submitted {
        #[serde(default)]
        deferred_scan: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reviewed: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        preserve_reviewed_relocations: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        queue_incarnation: Option<[u8; 16]>,
        job: u64,
        request: RequestRecord,
        conflict: ConflictPolicy,
        error: ErrorPolicy,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retry_of: Option<JobId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transfer_options: Option<TransferOptions>,
        /// Absent for the default, so such a job journals as it always did.
        #[serde(default, skip_serializing_if = "read_only_journal::is_fail")]
        read_only: ReadOnlyPolicy,
    },
    JobSpeedLimit {
        job: u64,
        limit: Option<u64>,
    },
    /// A matching staged check completed before the provider may publish.
    VerifiedCopy {
        job: u64,
        index: usize,
        copy: VerifiedCopy,
    },
    /// One item of a job's plan, in execution order.
    Item {
        job: u64,
        action: ItemAction,
        source: Option<PathRecord>,
        target: PathRecord,
        bytes: u64,
        guarded: bool,
        /// `PlanItem::is_directory_step` — absent in journals written before
        /// this field existed, which reads back as `false` (a directory
        /// removal or move from an old journal is undercounted as a file
        /// until it next gets replanned; never overcounted, and never a
        /// panic).
        #[serde(default)]
        is_dir: bool,
        // Earlier filtered plans recorded only the regular-file requirement.
        #[serde(default, skip_serializing_if = "is_false")]
        require_regular_source: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected_source_kind: Option<MoveLeafKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attributes: Option<AttributesRecord>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        split_part: Option<SplitPartRecord>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        split_manifest: Option<SplitManifestRecord>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        combine: Option<CombineItemRecord>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trash_restore: Option<Box<TrashRestoreItemRecord>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trash_purge: Option<Box<quickthorn_platform::trash::TrashItemRef>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        move_destination: Option<PathRecord>,
    },
    /// One versioned inverse item in an engine-created reverse job.
    ReverseItem {
        version: u16,
        job: u64,
        item: ReversePlanItem,
    },
    /// A job's plan is complete and it may start.
    Planned {
        job: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter_counts: Option<FilterCounts>,
    },
    /// About to execute an item. Written and **made durable before the write
    /// handle exists**, so the staging artefact a kill would leave is already
    /// named by something that survives the kill.
    Started {
        job: u64,
        index: usize,
        tag: String,
        target: PathRecord,
    },
    /// [`Self::Started`] for several items of one job at once, made durable by
    /// one write **before any of their write handles exists**. Their
    /// [`Self::Finished`] records may then arrive in any order. Format 4.
    StartedBatch {
        job: u64,
        items: Vec<StartedItem>,
    },
    /// The checkpoint: an item finished. The provider's publish is atomic, so
    /// this records a fact the medium already guarantees.
    Finished {
        job: u64,
        index: usize,
        outcome: ItemOutcome,
        bytes: u64,
        #[serde(default)]
        effects: Vec<crate::UndoEffect>,
        #[serde(default)]
        unavailable_reasons: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transfer: Option<TransferOutcome>,
        /// Same durable checkpoint as the guarded managed relocation.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        managed_receipt: Option<crate::ManagedRelocation>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trash_failure: Option<crate::TrashItemFailureKind>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        recreated_parents: Vec<String>,
    },
    /// Archive verification result, recorded before its item is settled.
    ArchiveTestReport {
        job: u64,
        checkpoint: crate::archive_test::ArchiveTestCheckpoint,
    },
    /// A move that could not rename grew into these items.
    Expanded {
        job: u64,
        index: usize,
        items: Vec<ExpandedItem>,
    },
    /// A decision arrived for a parked job.
    Resolved {
        job: u64,
        decision: ConflictDecision,
        apply_to_all: bool,
    },
    ArchivePassword {
        job: u64,
        archive: PathRecord,
        method: quickthorn_api::ArchivePasswordMethod,
        purpose: quickthorn_api::ArchivePasswordPurpose,
        attempt: u64,
        decision: Option<quickthorn_api::ArchivePasswordDecision>,
    },
    /// A permanent delete parked on a read-only item (no decision), or the
    /// answer to it: for that item only, or for every later one.
    ReadOnly {
        job: u64,
        path: PathRecord,
        is_dir: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<ReadOnlyDecision>,
        #[serde(default, skip_serializing_if = "is_false")]
        apply_to_all: bool,
    },
    /// The actual unanswered collision, durable before it becomes answerable.
    Parked {
        version: u16,
        job: u64,
        index: usize,
        source: Option<PathRecord>,
        target: PathRecord,
        existing: ExistingRecord,
        size: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        incoming: Option<quickthorn_api::CollisionFacts>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observed: Option<quickthorn_api::CollisionFacts>,
    },
    /// A supplied destination for one exact item, durable before execution.
    NamedResolved {
        version: u16,
        job: u64,
        index: usize,
        target: PathRecord,
    },
    /// Failed items and their uncapped count, synced before Terminal. Format 12.
    Elevation {
        job: u64,
        step: crate::elevation::Checkpoint,
    },
    FailedItems {
        version: u16,
        job: u64,
        items: Vec<FailedItemRecord>,
        total: u64,
    },
    /// A job stopped for good.
    Terminal {
        job: u64,
        state: JobState,
        /// Wall-clock settlement time in whole seconds since `UNIX_EPOCH`.
        /// Absent in legacy journals, which honestly recover `finish_time: None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finished_at_unix_secs: Option<u64>,
        /// Frozen execution duration in milliseconds (format 13).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        elapsed_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files_succeeded: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files_skipped: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files_failed: Option<u64>,
    },
    /// A finished job reduced by compaction to what History shows: no plan,
    /// no checkpoints. The request keeps only the first path of each list;
    /// [`RetiredTotals::source_count`] keeps how many there were. Format 5.
    Retired {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        queue_incarnation: Option<[u8; 16]>,
        job: u64,
        request: RequestRecord,
        conflict: ConflictPolicy,
        error: ErrorPolicy,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        retry_of: Option<JobId>,
        state: JobState,
        totals: Box<RetiredTotals>,
        items_done: u64,
        bytes_done: u64,
        failures: u64,
        skipped: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transfer_options: Option<Box<TransferOptions>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter_counts: Option<FilterCounts>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transfer_history: Option<Box<TransferHistory>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        finished_at_unix_secs: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        acknowledged_issue_version: Option<u64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        recreated_parents: Vec<String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        trash_failures: BTreeMap<u64, crate::TrashItemFailureKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        elapsed_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files_succeeded: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files_skipped: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        files_failed: Option<u64>,
    },
    /// Durable record that the user reviewed `job`'s terminal issues up to
    /// `version` (format 10). Survives restarts so acknowledged failures do
    /// not re-trigger the attention badge on every launch.
    IssuesAcknowledged {
        job: u64,
        version: u64,
    },
    /// Durable record removing finished jobs from History (format 10).
    /// Compaction uses it to retain the job-id watermark and queue identity
    /// even when the last History row is removed.
    HistoryDismissed {
        jobs: Vec<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        queue_incarnation: Option<[u8; 16]>,
    },
    /// Complete semantic receipt, durable before any slot can name it ready.
    UndoReceipt {
        version: u16,
        receipt: UndoReceipt,
    },
    /// Commit that pushes a previously durable receipt onto the undo stack
    /// (before format 15: makes it the single ready slot).
    UndoReady {
        version: u16,
        source_job: u64,
        submission_sequence: u64,
        /// Bytes of the receipt's overwrite backups; absent (0) when older.
        #[serde(default, skip_serializing_if = "is_zero")]
        backup_bytes: u64,
    },
    /// An irreversible newest operation replaces the slot with an explanation.
    UndoUnavailable {
        version: u16,
        descriptor: UndoUnavailable,
        /// The size-limit barrier (format 15): its job's overwrite backups
        /// become pending cleanup on replay, like an eviction's.
        #[serde(default, skip_serializing_if = "is_false")]
        releases_backups: bool,
    },
    /// Durable consumption of one exact ready slot.
    UndoSpent {
        version: u16,
        source_job: u64,
        submission_sequence: u64,
    },
    /// Reverse submission is being committed, so the ready slot cannot be offered again.
    UndoSpendPrepared {
        version: u16,
        source_job: u64,
        submission_sequence: u64,
        reverse_job: u64,
    },
    /// One exact entry left the undo stack for good (format 15). Its
    /// remaining overwrite backups become pending cleanup on replay.
    UndoEvicted {
        version: u16,
        source_job: u64,
        submission_sequence: u64,
    },
    /// One change to the redo stack (format 15).
    Redo {
        version: u16,
        change: RedoChange,
    },
    /// Exact ownership is durable before the provider moves old bytes aside.
    BackupOwned {
        version: u16,
        ownership: BackupOwnership,
        /// Size of the entry about to be kept, when it could be measured.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bytes: Option<u64>,
    },
    /// Provider confirmed that the exact old destination is now in the backup.
    BackupStashed {
        version: u16,
        source_job: u64,
        item_index: usize,
        tag: quickthorn_vfs::UndoBackupTag,
    },
    /// Replacement publication completed while the exact backup stays owned.
    BackupPublished {
        version: u16,
        source_job: u64,
        item_index: usize,
        tag: quickthorn_vfs::UndoBackupTag,
    },
    /// Exact obsolete backup must remain discoverable until provider cleanup finishes.
    BackupCleanupPending {
        version: u16,
        ownership: BackupOwnership,
    },
    /// Provider cleanup succeeded for this exact ownership fact.
    BackupCleanupComplete {
        version: u16,
        ownership: BackupOwnership,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum VerifyFailure {
    Mismatch { path: String },
    Unreadable { path: String, message: String },
}

impl VerifyFailure {
    pub(crate) fn from_error(error: &quickthorn_vfs::VfsError) -> Option<Self> {
        match error {
            quickthorn_vfs::VfsError::VerifyMismatch { path } => {
                Some(Self::Mismatch { path: path.clone() })
            }
            quickthorn_vfs::VfsError::VerifyUnreadable { path, message } => {
                Some(Self::Unreadable {
                    path: path.clone(),
                    message: message.chars().take(1024).collect(),
                })
            }
            _ => None,
        }
    }

    pub(crate) fn into_error(self) -> quickthorn_vfs::VfsError {
        match self {
            Self::Mismatch { path } => quickthorn_vfs::VfsError::VerifyMismatch { path },
            Self::Unreadable { path, message } => {
                quickthorn_vfs::VfsError::VerifyUnreadable { path, message }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum TransferOutcome {
    Verified,
    SourceFolderKept,
    VerifyFailed(VerifyFailure),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TransferHistory {
    pub(crate) kept_folders: u64,
    pub(crate) verified: u64,
    pub(crate) verify_failed: u64,
    pub(crate) failures: Vec<(u64, VerifyFailure)>,
}

impl TransferHistory {
    fn record_failure(&mut self, ordinal: u64, failure: VerifyFailure) {
        self.verify_failed += 1;
        if self.failures.len() < 128 {
            self.failures.push((ordinal, failure));
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct VerifiedCopy {
    target: PathRecord,
    pub(crate) bytes: u64,
    pub(crate) digest: [u8; 32],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source_proof: Option<quickthorn_vfs::MutationProof>,
}

impl VerifiedCopy {
    pub(crate) fn target(&self) -> quickthorn_vfs::VPath {
        self.target.to_vpath()
    }
}

fn stored_options(options: &TransferOptions) -> Option<&TransferOptions> {
    (options != &TransferOptions::default()).then_some(options)
}

impl Record {
    fn requires_trash_inventory_format(&self) -> bool {
        matches!(
            self,
            Self::Submitted {
                request: RequestRecord::TrashRestore { .. } | RequestRecord::TrashPurge { .. },
                ..
            } | Self::Retired {
                request: RequestRecord::TrashRestore { .. } | RequestRecord::TrashPurge { .. },
                ..
            } | Self::Item {
                action: ItemAction::TrashRestore | ItemAction::TrashPurge,
                ..
            } | Self::Finished {
                trash_failure: Some(_),
                ..
            }
        ) || matches!(
            self,
            Self::Finished {
                recreated_parents,
                ..
            } if !recreated_parents.is_empty()
        ) || matches!(
            self,
            Self::Retired {
                recreated_parents,
                trash_failures,
                ..
            } if !recreated_parents.is_empty() || !trash_failures.is_empty()
        )
    }

    fn requires_archive_jobs_format(&self) -> bool {
        matches!(
            self,
            Self::Submitted {
                request: RequestRecord::Unpack(_) | RequestRecord::TestArchive { .. },
                ..
            } | Self::Retired {
                request: RequestRecord::Unpack(_) | RequestRecord::TestArchive { .. },
                ..
            } | Self::ArchiveTestReport { .. }
                | Self::Item {
                    action: ItemAction::TestArchive,
                    ..
                }
        )
    }

    fn requires_delete_children_format(&self) -> bool {
        matches!(
            self,
            Self::Submitted {
                request: RequestRecord::DeleteChildren { .. } | RequestRecord::TrashChildren { .. },
                ..
            } | Self::Retired {
                request: RequestRecord::DeleteChildren { .. } | RequestRecord::TrashChildren { .. },
                ..
            }
        )
    }

    fn requires_elevation_format(&self) -> bool {
        match self {
            Self::Elevation { .. }
            | Self::FailureResolved {
                decision: quickthorn_api::FailureDecision::RetryElevated,
                ..
            }
            | Self::Submitted {
                request: RequestRecord::ElevatedRetry(_),
                ..
            }
            | Self::Retired {
                request: RequestRecord::ElevatedRetry(_),
                ..
            } => true,
            Self::PendingFailure { failure, .. } => failure.evidence.is_some(),
            Self::FailedItems { version, items, .. } => {
                *version >= 2 || items.iter().any(|i| i.evidence.is_some())
            }
            _ => false,
        }
    }

    fn requires_archive_password_format(&self) -> bool {
        matches!(
            self,
            Self::ArchivePassword { .. }
                | Self::Item {
                    action: ItemAction::SkipEncryptedArchive,
                    ..
                }
                | Self::Finished {
                    outcome: ItemOutcome::SkippedEncrypted,
                    ..
                }
        ) || matches!(
            self,
            Self::Submitted {
                request: RequestRecord::Pack {
                    encryption: Some(_),
                    ..
                },
                ..
            } | Self::Retired {
                request: RequestRecord::Pack {
                    encryption: Some(_),
                    ..
                },
                ..
            }
        )
    }

    /// Minimum header format for this record in a compacted journal.
    /// Native path overlays in any payload additionally require format 6.
    fn compacted_format(&self) -> u32 {
        if self.requires_read_only_format() {
            return READ_ONLY_FORMAT_VERSION;
        }
        if self.requires_delete_children_format() {
            return DELETE_CHILDREN_FORMAT_VERSION;
        }
        if self.requires_elevation_format() {
            return ELEVATION_FORMAT_VERSION;
        }
        if self.requires_archive_password_format() {
            return ARCHIVE_PASSWORD_FORMAT_VERSION;
        }
        if self.requires_archive_jobs_format() {
            return ARCHIVE_JOBS_FORMAT_VERSION;
        }
        if self.requires_undo_stack_format() {
            return UNDO_STACK_FORMAT_VERSION;
        }
        if self.requires_trash_inventory_format() {
            return TRASH_INVENTORY_FORMAT_VERSION;
        }
        match self {
            Self::Terminal {
                elapsed_ms,
                files_succeeded,
                files_skipped,
                files_failed,
                ..
            }
            | Self::Retired {
                elapsed_ms,
                files_succeeded,
                files_skipped,
                files_failed,
                ..
            } if elapsed_ms.is_some()
                || files_succeeded.is_some()
                || files_skipped.is_some()
                || files_failed.is_some() =>
            {
                OUTCOME_SUMMARY_FORMAT_VERSION
            }
            Self::FailedItems { .. }
            | Self::Submitted {
                retry_of: Some(_), ..
            }
            | Self::Retired {
                retry_of: Some(_), ..
            }
            | Self::Submitted {
                request: RequestRecord::TransferPairs { .. },
                ..
            }
            | Self::Retired {
                request: RequestRecord::TransferPairs { .. },
                ..
            } => RETRY_HISTORY_FORMAT_VERSION,
            record if record.requires_transfer_format() => TRANSFER_FORMAT_VERSION,
            Self::IssuesAcknowledged { .. }
            | Self::HistoryDismissed { .. }
            | Self::Retired {
                acknowledged_issue_version: Some(_),
                ..
            } => HISTORY_LIFECYCLE_FORMAT_VERSION,
            Self::Submitted {
                request:
                    RequestRecord::ChangeAttributes { .. }
                    | RequestRecord::SplitFile { .. }
                    | RequestRecord::CombineFiles { .. },
                ..
            }
            | Self::Retired {
                request:
                    RequestRecord::ChangeAttributes { .. }
                    | RequestRecord::SplitFile { .. }
                    | RequestRecord::CombineFiles { .. },
                ..
            }
            | Self::Item {
                action:
                    ItemAction::SetAttributes
                    | ItemAction::SplitPart
                    | ItemAction::SplitManifest
                    | ItemAction::CombineFiles,
                ..
            } => ATTRIBUTES_SPLIT_FORMAT_VERSION,
            Self::Submitted { reviewed: true, .. } => REVIEWED_FORMAT_VERSION,
            record if record.compact_request().is_some() => CHILDREN_FORMAT_VERSION,
            Self::Parked { .. }
            | Self::NamedResolved { .. }
            | Self::PendingFailure { .. }
            | Self::FailureResolved { .. }
            | Self::ScanCoverage { .. }
            | Self::Submitted {
                error: ErrorPolicy::Ask,
                ..
            }
            | Self::Retired {
                error: ErrorPolicy::Ask,
                ..
            }
            | Self::Submitted {
                request: RequestRecord::CopyTo { .. } | RequestRecord::MoveTo { .. },
                ..
            }
            | Self::Retired {
                request: RequestRecord::CopyTo { .. } | RequestRecord::MoveTo { .. },
                ..
            } => DECISION_FORMAT_VERSION,
            _ => RETIRED_FORMAT_VERSION,
        }
    }

    fn requires_transfer_format(&self) -> bool {
        matches!(
            self,
            Self::Submitted {
                transfer_options: Some(_),
                ..
            } | Self::Retired {
                transfer_options: Some(_),
                ..
            } | Self::Retired {
                filter_counts: Some(_),
                ..
            } | Self::Planned {
                filter_counts: Some(_),
                ..
            } | Self::ScanCoverage {
                filter_counts: Some(_),
                ..
            } | Self::Item {
                expected_source_kind: Some(_),
                ..
            } | Self::Item {
                require_regular_source: true,
                ..
            } | Self::JobSpeedLimit { .. }
                | Self::VerifiedCopy { .. }
        ) || matches!(self, Self::Expanded { items, .. }
            if items.iter().any(|item| item.expected_source_kind.is_some()))
    }

    fn compact_request(&self) -> Option<&RequestRecord> {
        match self {
            Self::Submitted { request, .. } | Self::Retired { request, .. }
                if matches!(
                    request,
                    RequestRecord::TransferChildren { .. }
                        | RequestRecord::DeleteChildren { .. }
                        | RequestRecord::TrashChildren { .. }
                ) =>
            {
                Some(request)
            }
            _ => None,
        }
    }
    fn undo_version(&self) -> Option<u16> {
        match self {
            Self::UndoReceipt { version, .. }
            | Self::UndoReady { version, .. }
            | Self::UndoUnavailable { version, .. }
            | Self::UndoSpent { version, .. }
            | Self::UndoSpendPrepared { version, .. }
            | Self::UndoEvicted { version, .. }
            | Self::Redo { version, .. } => Some(*version),
            _ => None,
        }
    }

    /// Records only a format-15 reader understands: stack evictions, redo
    /// stack changes and redo jobs.
    fn requires_undo_stack_format(&self) -> bool {
        matches!(
            self,
            Self::UndoEvicted { .. }
                | Self::UndoUnavailable {
                    releases_backups: true,
                    ..
                }
                | Self::Redo { .. }
                | Self::Submitted {
                    request: RequestRecord::Redo { .. },
                    ..
                }
                | Self::Retired {
                    request: RequestRecord::Redo { .. },
                    ..
                }
        )
    }

    /// Records the global undo and backup state is folded from.
    fn replays_globally(&self) -> bool {
        matches!(self, Self::Version(_))
            || self.undo_version().is_some()
            || self.backup_version().is_some()
    }

    fn backup_version(&self) -> Option<u16> {
        match self {
            Self::BackupOwned { version, .. }
            | Self::BackupStashed { version, .. }
            | Self::BackupPublished { version, .. }
            | Self::BackupCleanupPending { version, .. }
            | Self::BackupCleanupComplete { version, .. } => Some(*version),
            _ => None,
        }
    }

    fn reverse_version(&self) -> Option<u16> {
        match self {
            Self::ReverseItem { version, .. } => Some(*version),
            _ => None,
        }
    }
}

/// One item in a [`Journal::finished_batch`] write.
pub(crate) struct FinishedBatchEntry<'a> {
    pub index: usize,
    pub outcome: ItemOutcome,
    pub bytes: u64,
    pub effects: &'a [crate::UndoEffect],
    pub unavailable_reasons: &'a [String],
    pub transfer: Option<&'a TransferOutcome>,
    pub trash_failure: Option<crate::TrashItemFailureKind>,
    pub recreated_parents: &'a [String],
}

/// How one item ended, for the journal's purposes.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ItemOutcome {
    Done,
    Skipped,
    SkippedEncrypted,
    Failed,
}

/// One item of a [`Record::StartedBatch`].
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StartedItem {
    index: usize,
    tag: String,
    target: PathRecord,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ExpandedItem {
    action: ItemAction,
    source: Option<PathRecord>,
    target: PathRecord,
    bytes: u64,
    guarded: bool,
    #[serde(default)]
    is_dir: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expected_source_kind: Option<MoveLeafKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attributes: Option<AttributesRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    move_destination: Option<PathRecord>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
struct AttributesRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mtime: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    atime: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hidden: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archive: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    posix_mode: Option<u32>,
}

impl AttributesRecord {
    fn of(req: quickthorn_vfs::SetAttributesRequest) -> Self {
        Self {
            mtime: req.mtime,
            atime: req.atime,
            read_only: req.read_only,
            hidden: req.hidden,
            archive: req.archive,
            posix_mode: req.posix_mode,
        }
    }

    fn to_request(self) -> quickthorn_vfs::SetAttributesRequest {
        quickthorn_vfs::SetAttributesRequest {
            mtime: self.mtime,
            atime: self.atime,
            read_only: self.read_only,
            hidden: self.hidden,
            archive: self.archive,
            posix_mode: self.posix_mode,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct SplitPartRecord {
    offset: u64,
    length: u64,
    #[serde(default)]
    manifest: crate::SplitManifestKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SplitManifestRecord {
    kind: crate::SplitManifestKind,
    source_name: String,
    expected_size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_proof: Option<quickthorn_vfs::MutationProof>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CombineItemRecord {
    parts: Vec<PathRecord>,
    verify_manifest: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum CombineSourceRecord {
    Starter(PathRecord),
    Parts(Vec<PathRecord>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum TrashRestoreDestinationRecord {
    OriginalPath,
    Folder(PathRecord),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TrashRestoreItemRecord {
    item: quickthorn_platform::trash::TrashItemRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    destination_dir: Option<PathRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file_name: Option<PathRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum RequestRecord {
    ElevatedRetry(Box<crate::ElevatedRequest>),
    TransferChildren {
        operation: quickthorn_api::TransferOperation,
        parent: PathRecord,
        // Reuse the exact component/native-overlay codec for a list of leaves.
        // This sequence is never interpreted as a joined path.
        names: PathRecord,
        destination: PathRecord,
    },
    CopyTo {
        source: PathRecord,
        target: PathRecord,
    },
    MoveTo {
        source: PathRecord,
        target: PathRecord,
    },
    TransferPairs {
        op: quickthorn_api::TransferOperation,
        pairs: Vec<(PathRecord, PathRecord)>,
    },
    Copy {
        sources: Vec<PathRecord>,
        destination: PathRecord,
    },
    Move {
        sources: Vec<PathRecord>,
        destination: PathRecord,
    },
    Delete {
        targets: Vec<PathRecord>,
        recursive: bool,
    },
    DeleteChildren {
        parent: PathRecord,
        names: PathRecord,
        recursive: bool,
    },
    Trash {
        targets: Vec<PathRecord>,
    },
    TrashChildren {
        parent: PathRecord,
        names: PathRecord,
    },
    TrashRestore {
        items: Vec<quickthorn_platform::trash::TrashItemRef>,
        destination: TrashRestoreDestinationRecord,
    },
    TrashPurge {
        items: Vec<quickthorn_platform::trash::TrashItemRef>,
    },
    Rename {
        from: PathRecord,
        to: PathRecord,
    },
    CreateLinks {
        pairs: Vec<(PathRecord, PathRecord)>,
        kind: quickthorn_vfs::LinkKind,
        relative: bool,
    },
    MultiRename {
        pairs: Vec<(PathRecord, PathRecord)>,
    },
    Mkdir {
        path: PathRecord,
    },
    MkdirAll {
        path: PathRecord,
        levels: u32,
    },
    CreateFile {
        path: PathRecord,
    },
    // Keep History's target, but never persist an editor's private local path
    // or replay an overwrite without a fresh session conflict check.
    PublishLocalFile {
        target: PathRecord,
    },
    Pack {
        sources: Vec<PathRecord>,
        destination: PathRecord,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        encryption: Option<bool>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_compression: bool,
    },
    Unpack(UnpackRecord),
    TestArchive {
        sources: Vec<PathRecord>,
    },
    ChangeAttributes {
        targets: Vec<PathRecord>,
        recursive: bool,
        attributes: AttributesRecord,
    },
    SplitFile {
        source: PathRecord,
        destination_dir: PathRecord,
        part_size_bytes: u64,
        manifest: crate::SplitManifestKind,
    },
    CombineFiles {
        source: CombineSourceRecord,
        destination: PathRecord,
        verify_manifest: bool,
    },
    Undo {
        source_job: u64,
    },
    Redo {
        source_job: u64,
        origin: crate::UndoOrigin,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UnpackRecord {
    sources: Vec<PathRecord>,
    destination: PathRecord,
    each_to_separate_subdir: bool,
    preserve_paths: bool,
    filter: Option<String>,
}

impl UnpackRecord {
    fn trimmed_unpack(&self) -> (RequestRecord, u64) {
        let record = Self {
            sources: self.sources.iter().take(1).cloned().collect(),
            destination: self.destination.clone(),
            each_to_separate_subdir: self.each_to_separate_subdir,
            preserve_paths: self.preserve_paths,
            filter: self.filter.clone(),
        };
        (RequestRecord::Unpack(record), self.sources.len() as u64)
    }

    fn unpack_request(&self) -> JobRequest {
        JobRequest::Unpack {
            sources: self.sources.iter().map(PathRecord::to_vpath).collect(),
            destination: self.destination.to_vpath(),
            each_to_separate_subdir: self.each_to_separate_subdir,
            preserve_paths: self.preserve_paths,
            filter: self.filter.clone(),
        }
    }
}

impl RequestRecord {
    fn for_spec(spec: &JobSpec) -> Self {
        let mut request = Self::of(&spec.request);
        if let Self::Pack {
            encryption,
            no_compression,
            ..
        } = &mut request
        {
            *encryption = spec.pack_encryption;
            *no_compression = spec.pack_no_compression;
        }
        request
    }

    fn pack_encryption(&self) -> Option<bool> {
        match self {
            Self::Pack { encryption, .. } => *encryption,
            _ => None,
        }
    }

    fn pack_no_compression(&self) -> bool {
        matches!(
            self,
            Self::Pack {
                no_compression: true,
                ..
            }
        )
    }

    fn pack_or_unpack_record(
        request: &JobRequest,
        sources: Vec<PathRecord>,
        destination: PathRecord,
    ) -> Self {
        let JobRequest::Unpack {
            each_to_separate_subdir,
            preserve_paths,
            filter,
            ..
        } = request
        else {
            return Self::Pack {
                sources,
                destination,
                encryption: None,
                no_compression: false,
            };
        };
        Self::Unpack(UnpackRecord {
            sources,
            destination,
            each_to_separate_subdir: *each_to_separate_subdir,
            preserve_paths: *preserve_paths,
            filter: filter.clone(),
        })
    }

    fn valid_children(&self) -> bool {
        let names = match self {
            Self::TransferChildren { names, .. }
            | Self::DeleteChildren { names, .. }
            | Self::TrashChildren { names, .. } => names,
            _ => return true,
        };
        !names.segments.is_empty()
            && if names.native_segments.is_empty() {
                names
                    .segments
                    .iter()
                    .all(|name| crate::job::valid_transfer_leaf(std::ffi::OsStr::new(name)))
            } else {
                names
                    .decoded
                    .iter()
                    .all(|name| crate::job::valid_transfer_leaf(name.as_os_str()))
            }
    }
    fn of(request: &JobRequest) -> Self {
        let many = |paths: &[quickthorn_vfs::VPath]| paths.iter().map(PathRecord::of).collect();
        match request {
            JobRequest::TransferChildren {
                operation,
                parent,
                names,
                destination,
            } => Self::TransferChildren {
                operation: *operation,
                parent: PathRecord::of(parent),
                names: PathRecord::of_names(names),
                destination: PathRecord::of(destination),
            },
            JobRequest::CopyTo { source, target } => Self::CopyTo {
                source: PathRecord::of(source),
                target: PathRecord::of(target),
            },
            JobRequest::MoveTo { source, target } => Self::MoveTo {
                source: PathRecord::of(source),
                target: PathRecord::of(target),
            },
            JobRequest::Copy {
                sources,
                destination,
            } => Self::Copy {
                sources: many(sources),
                destination: PathRecord::of(destination),
            },
            JobRequest::Move {
                sources,
                destination,
            } => Self::Move {
                sources: many(sources),
                destination: PathRecord::of(destination),
            },
            JobRequest::Delete { targets, recursive } => Self::Delete {
                targets: many(targets),
                recursive: *recursive,
            },
            JobRequest::DeleteChildren {
                parent,
                names,
                recursive,
            } => Self::DeleteChildren {
                parent: PathRecord::of(parent),
                names: PathRecord::of_names(names),
                recursive: *recursive,
            },
            JobRequest::Trash { targets } => Self::Trash {
                targets: many(targets),
            },
            JobRequest::TrashChildren { parent, names } => Self::TrashChildren {
                parent: PathRecord::of(parent),
                names: PathRecord::of_names(names),
            },
            JobRequest::TrashRestore { items, destination } => Self::TrashRestore {
                items: items.clone(),
                destination: match destination {
                    crate::TrashRestoreDestination::OriginalPath => {
                        TrashRestoreDestinationRecord::OriginalPath
                    }
                    crate::TrashRestoreDestination::Folder(dir) => {
                        TrashRestoreDestinationRecord::Folder(PathRecord::of(dir))
                    }
                },
            },
            JobRequest::ElevatedRetry(request) => Self::ElevatedRetry(request.clone()),
            JobRequest::TrashPurge { items } => Self::TrashPurge {
                items: items.clone(),
            },
            JobRequest::Rename { from, to } => Self::Rename {
                from: PathRecord::of(from),
                to: PathRecord::of(to),
            },
            JobRequest::TransferPairs { op, pairs } => Self::TransferPairs {
                op: *op,
                pairs: pairs
                    .iter()
                    .map(|(from, to)| (PathRecord::of(from), PathRecord::of(to)))
                    .collect(),
            },
            JobRequest::CreateLinks {
                pairs,
                kind,
                relative,
            } => Self::CreateLinks {
                kind: *kind,
                relative: *relative,
                pairs: pairs
                    .iter()
                    .map(|(from, to)| (PathRecord::of(from), PathRecord::of(to)))
                    .collect(),
            },
            JobRequest::MultiRename { pairs } => Self::MultiRename {
                pairs: pairs
                    .iter()
                    .map(|(from, to)| (PathRecord::of(from), PathRecord::of(to)))
                    .collect(),
            },
            JobRequest::Mkdir { path } => Self::Mkdir {
                path: PathRecord::of(path),
            },
            JobRequest::MkdirAll { path, levels } => Self::MkdirAll {
                path: PathRecord::of(path),
                levels: *levels,
            },
            JobRequest::CreateFile { path } => Self::CreateFile {
                path: PathRecord::of(path),
            },
            JobRequest::PublishLocalFile { target, .. } => Self::PublishLocalFile {
                target: PathRecord::of(target),
            },
            JobRequest::Pack {
                sources,
                destination,
            }
            | JobRequest::Unpack {
                sources,
                destination,
                ..
            } => Self::pack_or_unpack_record(request, many(sources), PathRecord::of(destination)),
            JobRequest::TestArchive { sources } => Self::TestArchive {
                sources: many(sources),
            },
            JobRequest::ChangeAttributes {
                targets,
                recursive,
                attributes,
            } => Self::ChangeAttributes {
                targets: many(targets),
                recursive: *recursive,
                attributes: AttributesRecord::of(*attributes),
            },
            JobRequest::SplitFile {
                source,
                destination_dir,
                part_size_bytes,
                manifest,
            } => Self::SplitFile {
                source: PathRecord::of(source),
                destination_dir: PathRecord::of(destination_dir),
                part_size_bytes: *part_size_bytes,
                manifest: *manifest,
            },
            JobRequest::CombineFiles {
                source,
                destination,
                verify_manifest,
            } => Self::CombineFiles {
                source: match source {
                    crate::CombineSource::Starter(starter) => {
                        CombineSourceRecord::Starter(PathRecord::of(starter))
                    }
                    crate::CombineSource::Parts(parts) => CombineSourceRecord::Parts(many(parts)),
                },
                destination: PathRecord::of(destination),
                verify_manifest: *verify_manifest,
            },
            JobRequest::Undo { source_job_id } => Self::Undo {
                source_job: source_job_id.get(),
            },
            JobRequest::Redo {
                source_job_id,
                origin,
            } => Self::Redo {
                source_job: source_job_id.get(),
                origin: *origin,
            },
        }
    }

    fn to_request(&self) -> JobRequest {
        let many = |paths: &[PathRecord]| paths.iter().map(PathRecord::to_vpath).collect();
        match self {
            Self::TransferChildren {
                operation,
                parent,
                names,
                destination,
            } => JobRequest::TransferChildren {
                operation: *operation,
                parent: parent.to_vpath(),
                names: names.to_vpath().segments().to_vec().into(),
                destination: destination.to_vpath(),
            },
            Self::CopyTo { source, target } => JobRequest::CopyTo {
                source: source.to_vpath(),
                target: target.to_vpath(),
            },
            Self::MoveTo { source, target } => JobRequest::MoveTo {
                source: source.to_vpath(),
                target: target.to_vpath(),
            },
            Self::Copy {
                sources,
                destination,
            } => JobRequest::Copy {
                sources: many(sources),
                destination: destination.to_vpath(),
            },
            Self::Move {
                sources,
                destination,
            } => JobRequest::Move {
                sources: many(sources),
                destination: destination.to_vpath(),
            },
            Self::Delete { targets, recursive } => JobRequest::Delete {
                targets: many(targets),
                recursive: *recursive,
            },
            Self::DeleteChildren {
                parent,
                names,
                recursive,
            } => JobRequest::DeleteChildren {
                parent: parent.to_vpath(),
                names: names.to_vpath().segments().to_vec().into(),
                recursive: *recursive,
            },
            Self::Trash { targets } => JobRequest::Trash {
                targets: many(targets),
            },
            Self::TrashChildren { parent, names } => JobRequest::TrashChildren {
                parent: parent.to_vpath(),
                names: names.to_vpath().segments().to_vec().into(),
            },
            Self::TrashRestore { items, destination } => JobRequest::TrashRestore {
                items: items.clone(),
                destination: match destination {
                    TrashRestoreDestinationRecord::OriginalPath => {
                        crate::TrashRestoreDestination::OriginalPath
                    }
                    TrashRestoreDestinationRecord::Folder(dir) => {
                        crate::TrashRestoreDestination::Folder(dir.to_vpath())
                    }
                },
            },
            Self::ElevatedRetry(request) => JobRequest::ElevatedRetry(request.clone()),
            Self::TrashPurge { items } => JobRequest::TrashPurge {
                items: items.clone(),
            },
            Self::Rename { from, to } => JobRequest::Rename {
                from: from.to_vpath(),
                to: to.to_vpath(),
            },
            Self::TransferPairs { op, pairs } => JobRequest::TransferPairs {
                op: *op,
                pairs: pairs
                    .iter()
                    .map(|(from, to)| (from.to_vpath(), to.to_vpath()))
                    .collect(),
            },
            Self::CreateLinks {
                pairs,
                kind,
                relative,
            } => JobRequest::CreateLinks {
                kind: *kind,
                relative: *relative,
                pairs: pairs
                    .iter()
                    .map(|(from, to)| (from.to_vpath(), to.to_vpath()))
                    .collect(),
            },
            Self::MultiRename { pairs } => JobRequest::MultiRename {
                pairs: pairs
                    .iter()
                    .map(|(from, to)| (from.to_vpath(), to.to_vpath()))
                    .collect(),
            },
            Self::Mkdir { path } => JobRequest::Mkdir {
                path: path.to_vpath(),
            },
            Self::MkdirAll { path, levels } => JobRequest::MkdirAll {
                path: path.to_vpath(),
                levels: *levels,
            },
            Self::CreateFile { path } => JobRequest::CreateFile {
                path: path.to_vpath(),
            },
            Self::PublishLocalFile { target } => JobRequest::PublishLocalFile {
                source: None,
                target: target.to_vpath(),
                expected_source_sha256: None,
                max_source_bytes: None,
            },
            Self::Pack {
                sources,
                destination,
                ..
            } => JobRequest::Pack {
                sources: many(sources),
                destination: destination.to_vpath(),
            },
            Self::Unpack(request) => request.unpack_request(),
            Self::TestArchive { sources } => JobRequest::TestArchive {
                sources: many(sources),
            },
            Self::ChangeAttributes {
                targets,
                recursive,
                attributes,
            } => JobRequest::ChangeAttributes {
                targets: many(targets),
                recursive: *recursive,
                attributes: attributes.to_request(),
            },
            Self::SplitFile {
                source,
                destination_dir,
                part_size_bytes,
                manifest,
            } => JobRequest::SplitFile {
                source: source.to_vpath(),
                destination_dir: destination_dir.to_vpath(),
                part_size_bytes: *part_size_bytes,
                manifest: *manifest,
            },
            Self::CombineFiles {
                source,
                destination,
                verify_manifest,
            } => JobRequest::CombineFiles {
                source: match source {
                    CombineSourceRecord::Starter(starter) => {
                        crate::CombineSource::Starter(starter.to_vpath())
                    }
                    CombineSourceRecord::Parts(parts) => crate::CombineSource::Parts(many(parts)),
                },
                destination: destination.to_vpath(),
                verify_manifest: *verify_manifest,
            },
            Self::Undo { source_job } => JobRequest::Undo {
                source_job_id: JobId::new(*source_job),
            },
            Self::Redo { source_job, origin } => JobRequest::Redo {
                source_job_id: JobId::new(*source_job),
                origin: *origin,
            },
        }
    }

    /// This request with every path list cut to its first entry, and how
    /// many entries the longest list had — what a [`Record::Retired`] keeps.
    fn trimmed(&self) -> (Self, u64) {
        let first = |paths: &[PathRecord]| paths.iter().take(1).cloned().collect::<Vec<_>>();
        match self {
            Self::TransferChildren {
                operation,
                parent,
                names,
                destination,
            } => {
                let first = if names.native_segments.is_empty() {
                    names
                        .segments
                        .first()
                        .map(|name| quickthorn_vfs::VfsName::from(name.as_str()))
                } else {
                    names.decoded.first().cloned()
                };
                (
                    Self::TransferChildren {
                        operation: *operation,
                        parent: parent.clone(),
                        names: PathRecord::of_names(&first.into_iter().collect::<Vec<_>>()),
                        destination: destination.clone(),
                    },
                    names.segments.len() as u64,
                )
            }
            Self::DeleteChildren {
                parent,
                names,
                recursive,
            } => {
                let first = if names.native_segments.is_empty() {
                    names
                        .segments
                        .first()
                        .map(|name| quickthorn_vfs::VfsName::from(name.as_str()))
                } else {
                    names.decoded.first().cloned()
                };
                (
                    Self::DeleteChildren {
                        parent: parent.clone(),
                        names: PathRecord::of_names(&first.into_iter().collect::<Vec<_>>()),
                        recursive: *recursive,
                    },
                    names.segments.len() as u64,
                )
            }
            Self::TrashChildren { parent, names } => {
                let first = if names.native_segments.is_empty() {
                    names
                        .segments
                        .first()
                        .map(|name| quickthorn_vfs::VfsName::from(name.as_str()))
                } else {
                    names.decoded.first().cloned()
                };
                (
                    Self::TrashChildren {
                        parent: parent.clone(),
                        names: PathRecord::of_names(&first.into_iter().collect::<Vec<_>>()),
                    },
                    names.segments.len() as u64,
                )
            }
            Self::Copy {
                sources,
                destination,
            } => (
                Self::Copy {
                    sources: first(sources),
                    destination: destination.clone(),
                },
                sources.len() as u64,
            ),
            Self::Move {
                sources,
                destination,
            } => (
                Self::Move {
                    sources: first(sources),
                    destination: destination.clone(),
                },
                sources.len() as u64,
            ),
            Self::Pack {
                sources,
                destination,
                encryption,
                no_compression,
            } => (
                Self::Pack {
                    sources: first(sources),
                    destination: destination.clone(),
                    encryption: *encryption,
                    no_compression: *no_compression,
                },
                sources.len() as u64,
            ),
            Self::Unpack(request) => request.trimmed_unpack(),
            Self::TestArchive { sources } => (
                Self::TestArchive {
                    sources: first(sources),
                },
                sources.len() as u64,
            ),
            Self::Delete { targets, recursive } => (
                Self::Delete {
                    targets: first(targets),
                    recursive: *recursive,
                },
                targets.len() as u64,
            ),
            Self::Trash { targets } => (
                Self::Trash {
                    targets: first(targets),
                },
                targets.len() as u64,
            ),
            Self::TrashRestore { items, destination } => (
                Self::TrashRestore {
                    items: items.iter().take(1).cloned().collect(),
                    destination: destination.clone(),
                },
                items.len() as u64,
            ),
            Self::ElevatedRetry(request) => (
                Self::ElevatedRetry(request.clone()),
                request.indices.len() as u64,
            ),
            Self::TrashPurge { items } => (
                Self::TrashPurge {
                    items: items.iter().take(1).cloned().collect(),
                },
                items.len() as u64,
            ),
            Self::ChangeAttributes {
                targets,
                recursive,
                attributes,
            } => (
                Self::ChangeAttributes {
                    targets: first(targets),
                    recursive: *recursive,
                    attributes: *attributes,
                },
                targets.len() as u64,
            ),
            Self::TransferPairs { op, pairs } => (
                Self::TransferPairs {
                    op: *op,
                    pairs: pairs.iter().take(1).cloned().collect(),
                },
                pairs.len() as u64,
            ),
            Self::CreateLinks {
                pairs,
                kind,
                relative,
            } => (
                Self::CreateLinks {
                    pairs: pairs.iter().take(1).cloned().collect(),
                    kind: *kind,
                    relative: *relative,
                },
                pairs.len() as u64,
            ),
            Self::MultiRename { pairs } => (
                Self::MultiRename {
                    pairs: pairs.iter().take(1).cloned().collect(),
                },
                pairs.len() as u64,
            ),
            Self::CombineFiles {
                source: CombineSourceRecord::Parts(parts),
                destination,
                verify_manifest,
            } => (
                Self::CombineFiles {
                    source: CombineSourceRecord::Parts(first(parts)),
                    destination: destination.clone(),
                    verify_manifest: *verify_manifest,
                },
                parts.len() as u64,
            ),
            Self::CopyTo { .. }
            | Self::MoveTo { .. }
            | Self::Rename { .. }
            | Self::Mkdir { .. }
            | Self::MkdirAll { .. }
            | Self::CreateFile { .. }
            | Self::PublishLocalFile { .. }
            | Self::SplitFile { .. }
            | Self::CombineFiles {
                source: CombineSourceRecord::Starter(_),
                ..
            }
            | Self::Undo { .. }
            | Self::Redo { .. } => (self.clone(), 1),
        }
    }

    fn is_exact(&self) -> bool {
        let all = |paths: &[PathRecord]| paths.iter().all(|p| p.exact);
        match self {
            Self::TransferChildren {
                parent,
                names,
                destination,
                ..
            } => parent.exact && names.exact && destination.exact,
            Self::Copy {
                sources,
                destination,
            }
            | Self::Move {
                sources,
                destination,
            }
            | Self::Pack {
                sources,
                destination,
                ..
            } => all(sources) && destination.exact,
            Self::Unpack(request) => all(&request.sources) && request.destination.exact,
            Self::TestArchive { sources } => all(sources),
            Self::DeleteChildren { parent, names, .. } | Self::TrashChildren { parent, names } => {
                parent.exact && names.exact
            }
            Self::Delete { targets, .. }
            | Self::Trash { targets }
            | Self::ChangeAttributes { targets, .. } => all(targets),
            Self::TrashRestore { destination, .. } => match destination {
                TrashRestoreDestinationRecord::OriginalPath => true,
                TrashRestoreDestinationRecord::Folder(dir) => dir.exact,
            },
            Self::ElevatedRetry(_) | Self::TrashPurge { .. } => true,
            Self::CopyTo { source, target } | Self::MoveTo { source, target } => {
                source.exact && target.exact
            }
            Self::Rename { from, to } => from.exact && to.exact,
            Self::CreateLinks { pairs, .. }
            | Self::MultiRename { pairs }
            | Self::TransferPairs { pairs, .. } => {
                pairs.iter().all(|(from, to)| from.exact && to.exact)
            }
            Self::Mkdir { path } | Self::MkdirAll { path, .. } | Self::CreateFile { path } => {
                path.exact
            }
            Self::PublishLocalFile { .. } => false,
            Self::SplitFile {
                source,
                destination_dir,
                ..
            } => source.exact && destination_dir.exact,
            Self::CombineFiles {
                source,
                destination,
                ..
            } => {
                destination.exact
                    && match source {
                        CombineSourceRecord::Starter(starter) => starter.exact,
                        CombineSourceRecord::Parts(parts) => all(parts),
                    }
            }
            Self::Undo { .. } | Self::Redo { .. } => true,
        }
    }
}

/// Encoded off the admission path; no I/O occurs until acceptance.
pub(crate) struct PreparedSubmissionRecord {
    line: Vec<u8>,
    required_format: u32,
}

// Borrowed journal encoding avoids building an owned path/string tree merely
// to serialize it. Paths and compact leaf lists share the exact native component codec.
#[derive(Clone, Copy)]
struct NativeNamesRef<'a> {
    names: &'a [quickthorn_vfs::VfsName],
}
impl Serialize for NativeNamesRef<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        struct Names<'a>(NativeNamesRef<'a>);
        impl Serialize for Names<'_> {
            fn serialize<S: serde::Serializer>(
                &self,
                serializer: S,
            ) -> std::result::Result<S::Ok, S::Error> {
                use serde::ser::SerializeSeq;
                let mut sequence = serializer.serialize_seq(Some(self.0.names.len()))?;
                for name in self.0.names.iter() {
                    match name.as_os_str().to_str() {
                        Some(text) => sequence.serialize_element(text)?,
                        None => sequence.serialize_element(&name.display())?,
                    }
                }
                sequence.end()
            }
        }
        let native = crate::native_path::encode(self.names);
        let mut path =
            serializer.serialize_struct("PathRecord", if native.is_empty() { 2 } else { 3 })?;
        path.serialize_field("segments", &Names(*self))?;
        path.serialize_field("exact", &true)?;
        if !native.is_empty() {
            path.serialize_field("native_segments", &native)?;
        }
        path.end()
    }
}
fn requires_retry_history_format(spec: &crate::JobSpec) -> bool {
    spec.retry_of.is_some() || matches!(spec.request, JobRequest::TransferPairs { .. })
}

struct RequestRef<'a>(&'a JobRequest);
impl Serialize for RequestRef<'_> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[allow(clippy::enum_variant_names)]
        enum Compact<'a> {
            TransferChildren {
                operation: quickthorn_api::TransferOperation,
                parent: NativeNamesRef<'a>,
                names: NativeNamesRef<'a>,
                destination: NativeNamesRef<'a>,
            },
            DeleteChildren {
                parent: NativeNamesRef<'a>,
                names: NativeNamesRef<'a>,
                recursive: bool,
            },
            TrashChildren {
                parent: NativeNamesRef<'a>,
                names: NativeNamesRef<'a>,
            },
        }
        match self.0 {
            JobRequest::TransferChildren {
                operation,
                parent,
                names,
                destination,
            } => Compact::TransferChildren {
                operation: *operation,
                parent: NativeNamesRef {
                    names: parent.segments(),
                },
                names: NativeNamesRef { names },
                destination: NativeNamesRef {
                    names: destination.segments(),
                },
            }
            .serialize(serializer),
            JobRequest::DeleteChildren {
                parent,
                names,
                recursive,
            } => Compact::DeleteChildren {
                parent: NativeNamesRef {
                    names: parent.segments(),
                },
                names: NativeNamesRef { names },
                recursive: *recursive,
            }
            .serialize(serializer),
            JobRequest::TrashChildren { parent, names } => Compact::TrashChildren {
                parent: NativeNamesRef {
                    names: parent.segments(),
                },
                names: NativeNamesRef { names },
            }
            .serialize(serializer),
            request => RequestRecord::of(request).serialize(serializer),
        }
    }
}

/// An append-only journal file.
pub struct Journal {
    file: File,
    #[cfg(test)]
    pub(crate) writes: usize,
    path: PathBuf,
    /// What replaying this journal produced, taken once by the engine.
    ///
    /// Carried here so that a path never has to appear in the engine's own
    /// signature: this module is the only one licensed to name one, and a
    /// constructor taking `AsRef<Path>` over there would quietly widen the
    /// exception. `tests/independence.rs` is what noticed.
    recovered: Option<Recovered>,
    /// The format the file is declared to be in so far, so the batch
    /// transition is written exactly once (a repeated `Version(4)` would be
    /// an invalid `4 -> 4` transition and make the journal unreadable).
    format: u32,
    /// Move `Started` records written since the last sync ([`Self::starting_move`]).
    unsynced_moves: usize,
    /// `VerifiedCopy` checkpoints written since the last sync ([`Self::verified_copy`]).
    unsynced_verified_copies: usize,
    /// The file's length after the last compaction (or at open): it must
    /// double past this before another is tried, so a journal whose live
    /// jobs are themselves large is not rewritten after every job.
    compacted_len: u64,
    /// A background compaction holds a snapshot of this file
    /// ([`Self::begin_compaction`]); no second one starts meanwhile.
    compacting: bool,
    retention: RetentionPolicy,
    incarnation: QueueIncarnation,
    durable_undo: DurableUndo,
    /// Keep durable move checkpoints when a derived receipt proof write failed.
    managed_proofs_need_replay: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum QueueIncarnation {
    Missing,
    Known([u8; 16]),
    Inconsistent,
}

#[derive(Default)]
pub(crate) struct ReviewedSubmission {
    pub preserve_relocations: bool,
    pub incarnation_seed: Option<[u8; 16]>,
}

/// Limits on finished jobs kept in History. `None` means no age limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPolicy {
    keep_jobs: u32,
    keep_days: Option<u32>,
}

/// A History retention limit outside the supported range.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RetentionPolicyError {
    #[error("History job limit {0} is outside 10..=100000")]
    KeepJobs(u32),
    #[error("History age limit {0} is outside 1..=3650 days (use no age limit to keep all ages)")]
    KeepDays(u32),
}

impl RetentionPolicy {
    pub const DEFAULT: Self = Self {
        keep_jobs: 1_000,
        keep_days: Some(90),
    };

    pub fn new(
        keep_jobs: u32,
        keep_days: Option<u32>,
    ) -> std::result::Result<Self, RetentionPolicyError> {
        if !(10..=100_000).contains(&keep_jobs) {
            return Err(RetentionPolicyError::KeepJobs(keep_jobs));
        }
        if let Some(days) = keep_days {
            if !(1..=3_650).contains(&days) {
                return Err(RetentionPolicyError::KeepDays(days));
            }
        }
        Ok(Self {
            keep_jobs,
            keep_days,
        })
    }

    fn is_expired(self, finished_at: Option<u64>, now: Option<u64>) -> bool {
        match (self.keep_days, finished_at, now) {
            (Some(days), Some(finished_at), Some(now)) => {
                now.saturating_sub(finished_at) >= u64::from(days) * 86_400
            }
            _ => false,
        }
    }
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// What the engine currently exposes for a job during a retention change.
pub(crate) enum LiveHistoryJob {
    Active,
    Finished(Option<u64>),
}

/// Below this a journal is never compacted: rewriting it would cost more
/// than the bytes it saves.
const COMPACT_MIN_BYTES: u64 = if cfg!(test) {
    64 * 1024
} else {
    32 * 1024 * 1024
};

/// Most move starts left unsynced before one fsync covers them: the bound on
/// how many finished moves a crash can forget (each re-runs and reports its
/// source gone).
const MOVE_SYNC_EVERY: usize = 64;

/// How many `VerifiedCopy` records are written before forcing a `sync_data`,
/// avoiding 100k individual fsyncs on verified small-file copies while keeping
/// power-loss replay bounded (process crashes still see every written record).
const VERIFIED_COPY_SYNC_EVERY: usize = 64;

impl std::fmt::Debug for Journal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Journal").field("path", &self.path).finish()
    }
}

impl Journal {
    pub(crate) fn prepare_submission(
        job: JobId,
        spec: &crate::JobSpec,
    ) -> Result<PreparedSubmissionRecord> {
        #[derive(Serialize)]
        enum Submission<'a> {
            Submitted {
                deferred_scan: bool,
                job: u64,
                request: RequestRef<'a>,
                conflict: ConflictPolicy,
                error: ErrorPolicy,
                #[serde(skip_serializing_if = "Option::is_none")]
                retry_of: Option<JobId>,
                #[serde(skip_serializing_if = "Option::is_none")]
                transfer_options: Option<&'a TransferOptions>,
                #[serde(skip_serializing_if = "read_only_journal::is_fail")]
                read_only: ReadOnlyPolicy,
            },
        }
        let transfer_options = stored_options(&spec.transfer_options);
        let capacity = match &spec.request {
            JobRequest::TransferChildren {
                parent,
                names,
                destination,
                ..
            } => {
                512 + names
                    .iter()
                    .chain(parent.segments())
                    .chain(destination.segments())
                    .map(|name| name.as_os_str().len() + 3)
                    .sum::<usize>()
            }
            JobRequest::DeleteChildren { parent, names, .. }
            | JobRequest::TrashChildren { parent, names } => {
                384 + names
                    .iter()
                    .chain(parent.segments())
                    .map(|name| name.as_os_str().len() + 3)
                    .sum::<usize>()
            }
            _ => 128,
        };
        let mut line = Vec::with_capacity(capacity);
        serde_json::to_writer(
            &mut line,
            &Submission::Submitted {
                deferred_scan: true,
                job: job.get(),
                request: RequestRef(&spec.request),
                conflict: spec.conflict_policy,
                error: spec.error_policy,
                retry_of: spec.retry_of,
                transfer_options,
                read_only: spec.read_only_policy,
            },
        )
        .map_err(|error| OpsError::Journal {
            message: format!("cannot encode a journal record: {error}"),
        })?;
        let required_format = if !read_only_journal::is_fail(&spec.read_only_policy) {
            READ_ONLY_FORMAT_VERSION
        } else if matches!(
            spec.request,
            JobRequest::DeleteChildren { .. } | JobRequest::TrashChildren { .. }
        ) {
            DELETE_CHILDREN_FORMAT_VERSION
        } else if matches!(
            spec.request,
            JobRequest::TrashRestore { .. } | JobRequest::TrashPurge { .. }
        ) {
            TRASH_INVENTORY_FORMAT_VERSION
        } else if requires_retry_history_format(spec) {
            RETRY_HISTORY_FORMAT_VERSION
        } else if transfer_options.is_some() {
            TRANSFER_FORMAT_VERSION
        } else if matches!(
            spec.request,
            JobRequest::ChangeAttributes { .. }
                | JobRequest::SplitFile { .. }
                | JobRequest::CombineFiles { .. }
        ) {
            ATTRIBUTES_SPLIT_FORMAT_VERSION
        } else if matches!(spec.request, JobRequest::TransferChildren { .. }) {
            CHILDREN_FORMAT_VERSION
        } else if spec.error_policy == ErrorPolicy::Ask
            || spec.request.has_exact_target()
            || crate::native_path::encoded_overlay(&line)
        {
            DECISION_FORMAT_VERSION
        } else {
            DEFERRED_FORMAT_VERSION
        };
        line.push(b'\n');
        Ok(PreparedSubmissionRecord {
            line,
            required_format,
        })
    }

    pub(crate) fn submit_prepared(&mut self, prepared: PreparedSubmissionRecord) -> Result<()> {
        self.declare_format(prepared.required_format)?;
        self.file
            .write_all(&prepared.line)
            .map_err(|error| Self::io(&self.path, "write to", &error))?;
        self.sync()
    }

    #[cfg(test)]
    pub(crate) fn make_read_only_for_test(&mut self) {
        self.file = File::open(&self.path).expect("reopen journal read-only");
    }

    #[cfg(test)]
    pub(crate) fn read_text_for_test(&self) -> String {
        std::fs::read_to_string(&self.path).expect("journal bytes")
    }

    /// Open (creating if needed) the journal at `path`, replaying whatever a
    /// previous run left there.
    ///
    /// The replay happens before the file is opened for appending, so a
    /// journal this build cannot understand is refused without being written
    /// to.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with(path, RetentionPolicy::DEFAULT)
    }

    /// Count visible finished jobs this policy would drop from the on-disk
    /// queue. Reading the journal does not open an engine or change the file.
    pub fn preview_history_retention(
        path: impl AsRef<Path>,
        policy: RetentionPolicy,
    ) -> std::result::Result<u64, RetentionError> {
        let records = read_records(path.as_ref(), None)?.records;
        let proofs = match queue_incarnation(&records) {
            QueueIncarnation::Known(incarnation) => {
                Some(ProofStore::new(path.as_ref(), incarnation))
            }
            _ => None,
        };
        let plan = compacted(
            &records,
            policy,
            current_unix_secs(),
            &read_acknowledged(proofs.as_ref()),
            CompactionReason::Retention {
                jobs: &BTreeMap::new(),
                dry_run: true,
            },
        )
        .ok_or(RetentionError::Busy)?;
        Ok(plan.removed.len() as u64)
    }

    /// Open with the host's History retention policy.
    pub fn open_with(path: impl AsRef<Path>, policy: RetentionPolicy) -> Result<Self> {
        Self::open_with_at(path, policy, current_unix_secs())
    }

    /// Open `path` evaluating history age retention against `now_unix_secs`
    /// (seconds since `UNIX_EPOCH`) with the default policy.
    pub fn open_at(path: impl AsRef<Path>, now_unix_secs: Option<u64>) -> Result<Self> {
        Self::open_with_at(path, RetentionPolicy::DEFAULT, now_unix_secs)
    }

    /// Open with a policy and an explicit time for evaluating age limits.
    pub fn open_with_at(
        path: impl AsRef<Path>,
        policy: RetentionPolicy,
        now_unix_secs: Option<u64>,
    ) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        // A compaction a crash interrupted before its rename: the journal
        // itself is intact, the half-written copy is not.
        let _ = std::fs::remove_file(compact_temp_path(&path));
        let mut read = read_records(&path, None)?;
        let incarnation = queue_incarnation(&read.records);
        let proofs = if let QueueIncarnation::Known(incarnation) = incarnation {
            Some(managed_receipt_proofs::ProofStore::new(&path, incarnation))
        } else {
            None
        };
        let managed_proofs_need_replay = proofs
            .as_ref()
            .is_some_and(|proofs| proofs.recover(&read.records).is_err());
        let mut acknowledged = read_acknowledged(proofs.as_ref());
        let open_compaction = if managed_proofs_need_replay {
            None
        } else {
            compacted(
                &read.records,
                policy,
                now_unix_secs,
                &acknowledged,
                CompactionReason::Open(read.valid_bytes),
            )
            .and_then(|plan| plan.records.map(|records| (records, plan.removed)))
        };
        if let Some((records, removed)) = open_compaction {
            // Best effort: a journal that cannot be rewritten (a full disk is
            // the likely reason) still opens exactly as it was.
            let written = write_compact_copy(&path, &records, false)
                .and_then(|(file, len)| publish_compact_copy(&path).map(|()| (file, len)));
            if let Ok((file, len)) = written {
                drop(file);
                OutcomeStore::for_journal(&path).remove_jobs(&removed);
                read = ReadRecords {
                    format_version: records_format(&records),
                    records,
                    valid_bytes: len,
                    discarded_tail: false,
                    needs_separator: false,
                };
            }
        }
        if let Some(proofs) = &proofs {
            preserve_replayed_acknowledgements(&read.records, &mut acknowledged);
            proofs.prune(acknowledged);
        }
        let unwritten = is_unwritten(&path);
        // Replay discards a torn tail; remove those same bytes before writing
        // anything new, or the tail would swallow the next version/job record.
        // Trim through its own write handle: on Windows an append-only handle
        // lacks `FILE_WRITE_DATA`, so `set_len` on it is refused.
        if read.discarded_tail {
            OpenOptions::new()
                .write(true)
                .open(&path)
                .and_then(|trim| trim.set_len(read.valid_bytes))
                .map_err(|err| Self::io(&path, "truncate", &err))?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|err| Self::io(&path, "open", &err))?;
        let mut journal = Journal {
            file,
            #[cfg(test)]
            writes: 0,
            path,
            recovered: None,
            format: read.format_version.max(DEFERRED_FORMAT_VERSION),
            unsynced_moves: 0,
            unsynced_verified_copies: 0,
            compacted_len: read.valid_bytes,
            compacting: false,
            retention: policy,
            incarnation,
            durable_undo: DurableUndo::default(),
            managed_proofs_need_replay,
        };
        if read.needs_separator {
            journal
                .file
                .write_all(
                    b"
",
                )
                .map_err(|err| Self::io(&journal.path, "separate records in", &err))?;
        }
        if read.discarded_tail || read.needs_separator {
            journal.sync()?;
        }
        if unwritten {
            journal.format = DEFERRED_FORMAT_VERSION;
            journal.append(&Record::Version(DEFERRED_FORMAT_VERSION))?;
        } else if read.format_version < DEFERRED_FORMAT_VERSION {
            // Declare the transition durably before pending-scan records.
            // Older readers must refuse rather than treat these as empty plans.
            journal.append(&Record::Version(DEFERRED_FORMAT_VERSION))?;
        }
        let recovered = fold(read.records);
        journal.durable_undo = DurableUndo::from_replay(&recovered.undo_replay);
        journal.recovered = Some(recovered);
        Ok(journal)
    }

    /// Rewrite the journal without the records finished jobs no longer need
    /// (see [`compacted`]). Returns whether it was rewritten.
    ///
    /// Crash-safe: the compacted copy is written and synced beside the
    /// journal and renamed over it, so a kill leaves either the old journal
    /// or the new one, never a mix.
    ///
    /// # Errors
    ///
    /// The journal cannot be read or the copy cannot be written. The journal
    /// is left as it was and stays open for appending.
    pub fn compact(&mut self) -> Result<bool> {
        self.compact_at(current_unix_secs())
    }

    /// Compact evaluating history age retention against `now_unix_secs`.
    pub fn compact_at(&mut self, now_unix_secs: Option<u64>) -> Result<bool> {
        self.sync()?;
        let read = read_records(&self.path, None)?;
        let (proofs, mut acknowledged) = self.acknowledged_receipts(&read.records)?;
        let Some((records, removed)) = compacted(
            &read.records,
            self.retention,
            now_unix_secs,
            &acknowledged,
            CompactionReason::Explicit,
        )
        .and_then(|plan| plan.records.map(|records| (records, plan.removed))) else {
            if let Some(proofs) = &proofs {
                preserve_replayed_acknowledgements(&read.records, &mut acknowledged);
                proofs.prune(acknowledged);
            }
            self.compacted_len = read.valid_bytes;
            return Ok(false);
        };
        self.replace_with_compacted(&records)?;
        OutcomeStore::for_journal(&self.path).remove_jobs(&removed);
        if let Some(proofs) = &proofs {
            preserve_replayed_acknowledgements(&records, &mut acknowledged);
            proofs.prune(acknowledged);
        }
        Ok(true)
    }

    /// The managed receipt proof store and the checkpoints a verified
    /// cleanup already acknowledged. Replays the move checkpoints into the
    /// store first when an earlier proof write failed.
    fn acknowledged_receipts(
        &mut self,
        records: &[Record],
    ) -> Result<(Option<ProofStore>, HashSet<ManagedReceiptCheckpoint>)> {
        let proofs = self.managed_proofs();
        if self.managed_proofs_need_replay {
            if let Some(proofs) = &proofs {
                proofs.recover(records).map_err(|error| {
                    Self::io(&self.path, "recover managed receipt proofs from", &error)
                })?;
            }
            self.managed_proofs_need_replay = false;
        }
        let acknowledged = read_acknowledged(proofs.as_ref());
        Ok((proofs, acknowledged))
    }

    fn replace_with_compacted(&mut self, records: &[Record]) -> Result<()> {
        let (file, len) = write_compact_copy(&self.path, records, false)?;
        publish_compact_copy(&self.path)?;
        // The copy's handle followed it through the rename: it is the
        // journal's append handle now.
        self.file = file;
        self.format = records_format(records);
        self.compacted_len = len;
        Ok(())
    }

    pub(crate) fn is_compacting(&self) -> bool {
        self.compacting
    }

    /// Claim a background compaction once the file has grown past
    /// [`COMPACT_MIN_BYTES`] and doubled since the last one: sync, and hand
    /// back the durable prefix to compact. `None` when not due, or one is
    /// already under way.
    ///
    /// The slow half ([`CompactionSnapshot::prepare`]) runs without the
    /// journal lock. Done inline, it held a job's terminal record — and so
    /// the job itself, a Cancel included — for as long as it took to parse
    /// and rewrite a 120 MB journal.
    pub(crate) fn begin_compaction(&mut self) -> Option<CompactionSnapshot> {
        if self.compacting || self.managed_proofs_need_replay {
            return None;
        }
        let len = self.file.metadata().ok()?.len();
        if len < COMPACT_MIN_BYTES || len < self.compacted_len.saturating_mul(2) {
            return None;
        }
        self.sync().ok()?;
        self.compacting = true;
        Some(CompactionSnapshot {
            path: self.path.clone(),
            len,
            retention: self.retention,
        })
    }

    /// Commit what [`CompactionSnapshot::prepare`] produced: carry over the
    /// records appended since the snapshot, then replace the journal. Best
    /// effort — on any failure the journal stays as it is, merely large, and
    /// is not retried until it doubles again.
    pub(crate) fn finish_compaction(&mut self, prepared: Result<Option<PreparedCompaction>>) {
        self.compacting = false;
        let current = self
            .file
            .metadata()
            .map_or(self.compacted_len, |meta| meta.len());
        match prepared {
            Ok(Some(prepared)) => {
                if let Err(_error) = self.commit_compaction(prepared) {
                    let _ = std::fs::remove_file(compact_temp_path(&self.path));
                    self.compacted_len = current;
                }
            }
            Ok(None) | Err(_) => self.compacted_len = current,
        }
    }

    fn commit_compaction(&mut self, prepared: PreparedCompaction) -> Result<()> {
        if self.managed_proofs_need_replay {
            return Err(OpsError::Journal {
                message: "A managed receipt proof still needs its move checkpoint.".into(),
            });
        }
        self.sync()?;
        let PreparedCompaction {
            mut copy,
            mut len,
            snapshot_len,
            format,
            mut acknowledged,
            removed,
        } = prepared;
        let tail = read_tail(&self.path, snapshot_len)?;
        preserve_replayed_acknowledgements(&tail, &mut acknowledged);
        let mut final_format = format;
        let mut out = std::io::BufWriter::new(&mut copy);
        for record in tail {
            if let Record::Version(version) = record {
                // Tail records were written under this format.
                final_format = final_format.max(version);
                continue;
            }
            let mut line = serde_json::to_vec(&record).map_err(|err| OpsError::Journal {
                message: format!("cannot encode a journal record: {err}"),
            })?;
            final_format = final_format.max(record.compacted_format());
            if final_format < DECISION_FORMAT_VERSION && crate::native_path::encoded_overlay(&line)
            {
                final_format = DECISION_FORMAT_VERSION;
            }
            line.push(b'\n');
            out.write_all(&line)
                .map_err(|err| Self::io(&self.path, "compact", &err))?;
            len += line.len() as u64;
        }
        out.flush()
            .map_err(|err| Self::io(&self.path, "compact", &err))?;
        drop(out);
        if final_format > format {
            // The snapshot reserves enough room for a newer declaration
            // without rewriting any of the compacted records.
            OpenOptions::new()
                .write(true)
                .open(compact_temp_path(&self.path))
                .and_then(|mut file| {
                    file.write_all(padded_compaction_header(final_format).as_bytes())
                })
                .map_err(|err| Self::io(&self.path, "update compaction header for", &err))?;
        }
        copy.sync_all()
            .map_err(|err| Self::io(&self.path, "compact", &err))?;
        publish_compact_copy(&self.path)?;
        OutcomeStore::for_journal(&self.path).remove_jobs(&removed);
        self.file = copy;
        self.format = final_format;
        self.compacted_len = len;
        if let Some(proofs) = self.managed_proofs() {
            proofs.prune(acknowledged);
        }
        Ok(())
    }

    /// Take the queue this journal remembered. Empty on the second call.
    pub fn take_recovered(&mut self) -> Recovered {
        self.recovered.take().unwrap_or_default()
    }

    fn io(path: &Path, what: &str, err: &std::io::Error) -> OpsError {
        OpsError::Journal {
            message: format!(
                "cannot {what} the queue journal at {}: {err}",
                path.display()
            ),
        }
    }

    /// Encode `record` and write it to the journal file **without** an fsync.
    ///
    /// Callers that need the record durable before returning (notably
    /// [`Self::starting`], so a staging tag survives a kill) must follow with
    /// [`Self::sync`]. Batching writers — [`Self::submitted`],
    /// [`Self::finished`] — write several records then sync once so a
    /// multi-thousand-item plan does not pay one fsync per line.
    fn write_record(&mut self, record: &Record) -> Result<()> {
        if self.format < DELETE_CHILDREN_FORMAT_VERSION && record.requires_delete_children_format()
        {
            self.write_record(&Record::Version(DELETE_CHILDREN_FORMAT_VERSION))?;
            self.format = DELETE_CHILDREN_FORMAT_VERSION;
        }
        if self.format < TRASH_INVENTORY_FORMAT_VERSION && record.requires_trash_inventory_format()
        {
            self.write_record(&Record::Version(TRASH_INVENTORY_FORMAT_VERSION))?;
            self.format = TRASH_INVENTORY_FORMAT_VERSION;
        }
        if self.format < TRANSFER_FORMAT_VERSION && record.requires_transfer_format() {
            self.write_record(&Record::Version(TRANSFER_FORMAT_VERSION))?;
            self.format = TRANSFER_FORMAT_VERSION;
        }
        if record.compact_request().is_some() && self.format < CHILDREN_FORMAT_VERSION {
            self.write_record(&Record::Version(CHILDREN_FORMAT_VERSION))?;
            self.format = CHILDREN_FORMAT_VERSION;
        }
        let mut line = serde_json::to_vec(record).map_err(|err| OpsError::Journal {
            message: format!("cannot encode a journal record: {err}"),
        })?;
        if self.format < DECISION_FORMAT_VERSION && crate::native_path::encoded_overlay(&line) {
            self.write_record(&Record::Version(DECISION_FORMAT_VERSION))?;
            self.format = DECISION_FORMAT_VERSION;
        }
        line.push(b'\n');
        self.write_data(&line)
    }

    fn write_data(&mut self, bytes: &[u8]) -> Result<()> {
        #[cfg(test)]
        {
            self.writes += 1;
        }
        self.file
            .write_all(bytes)
            .map_err(|err| Self::io(&self.path, "write to", &err))
    }

    /// Force every record written so far onto the medium.
    fn sync(&mut self) -> Result<()> {
        self.unsynced_moves = 0;
        self.unsynced_verified_copies = 0;
        self.file
            .sync_data()
            .map_err(|err| Self::io(&self.path, "sync", &err))
    }

    /// Append one record and make it durable before returning.
    ///
    /// Used for records whose durability is load-bearing at the call boundary
    /// — especially [`Self::starting`] (staging tag before the write begins).
    /// See [`Self::write_record`] for the batched path.
    fn append(&mut self, record: &Record) -> Result<()> {
        self.write_record(record)?;
        self.sync()
    }

    #[cfg(test)]
    pub(crate) fn submitted(
        &mut self,
        job: JobId,
        request: &JobRequest,
        conflict: ConflictPolicy,
        error: ErrorPolicy,
        items: &[PlanItem],
    ) -> Result<()> {
        self.submitted_plan(
            job,
            &JobSpec::new(request.clone(), conflict).with_error_policy(error),
            &Plan::new(items.to_vec(), Vec::new()),
        )
    }

    pub(crate) fn submitted_plan(&mut self, job: JobId, spec: &JobSpec, plan: &Plan) -> Result<()> {
        self.declare_submission(spec)?;
        // One fsync for the whole submission, not one per planned item.
        self.write_record(&Record::Submitted {
            deferred_scan: false,
            reviewed: false,
            preserve_reviewed_relocations: false,
            queue_incarnation: None,
            job: job.get(),
            request: RequestRecord::for_spec(spec),
            conflict: spec.conflict_policy,
            error: spec.error_policy,
            retry_of: spec.retry_of,
            transfer_options: stored_options(&spec.transfer_options).cloned(),
            read_only: spec.read_only_policy,
        })?;
        self.write_plan(job, plan)?;
        self.sync()
    }

    pub(crate) fn submitted_reviewed(
        &mut self,
        job: JobId,
        spec: &crate::JobSpec,
        items: &[PlanItem],
        review: &ReviewedSubmission,
    ) -> Result<()> {
        let incarnation = match (self.incarnation, review.incarnation_seed) {
            (QueueIncarnation::Known(id), Some(_)) | (QueueIncarnation::Missing, Some(id)) => {
                Some(id)
            }
            (QueueIncarnation::Inconsistent, Some(_)) => {
                return Err(OpsError::Journal {
                    message: "The queue records disagree about its identity.".into(),
                })
            }
            _ => None,
        };
        self.declare_submission(spec)?;
        self.declare_format(REVIEWED_FORMAT_VERSION)?;
        self.write_record(&Record::Submitted {
            deferred_scan: false,
            reviewed: true,
            preserve_reviewed_relocations: review.preserve_relocations,
            queue_incarnation: incarnation,
            job: job.get(),
            request: RequestRecord::for_spec(spec),
            conflict: spec.conflict_policy,
            error: spec.error_policy,
            retry_of: spec.retry_of,
            transfer_options: None,
            read_only: spec.read_only_policy,
        })?;
        self.write_plan_items(job, items)?;
        self.write_record(&Record::Planned {
            job: job.get(),
            filter_counts: None,
        })?;
        if let Some(id) = incarnation {
            self.incarnation = QueueIncarnation::Known(id);
        }
        self.sync()
    }

    pub(crate) fn incarnation(&self) -> Option<[u8; 16]> {
        match self.incarnation {
            QueueIncarnation::Known(id) => Some(id),
            _ => None,
        }
    }

    pub(crate) fn durable_undo(&self) -> &DurableUndo {
        &self.durable_undo
    }

    pub(crate) fn managed_proofs_ready(&self) -> bool {
        !self.managed_proofs_need_replay
    }

    /// Persist an accepted request before its worker scans storage. Repeating
    /// Submitted resets a torn partial plan. Planned, or a synced ScanCoverage
    /// after every Item, commits the complete execution plan.
    pub(crate) fn submitted_deferred(
        &mut self,
        job: JobId,
        spec: &JobSpec,
        plan: Option<&Plan>,
    ) -> Result<()> {
        self.declare_submission(spec)?;
        self.write_record(&Record::Submitted {
            deferred_scan: true,
            reviewed: false,
            preserve_reviewed_relocations: false,
            queue_incarnation: None,
            job: job.get(),
            request: RequestRecord::for_spec(spec),
            conflict: spec.conflict_policy,
            error: spec.error_policy,
            retry_of: spec.retry_of,
            transfer_options: stored_options(&spec.transfer_options).cloned(),
            read_only: spec.read_only_policy,
        })?;
        if let Some(plan) = plan {
            self.write_plan(job, plan)?;
        }
        self.sync()
    }

    fn write_plan(&mut self, job: JobId, plan: &Plan) -> Result<()> {
        self.write_plan_items(job, plan.items())?;
        // ScanCoverage can commit the plan without its following Planned record.
        if !plan.scan_errors().is_empty() {
            self.decision_record(&Record::ScanCoverage {
                version: 1,
                job: job.get(),
                errors: plan
                    .scan_errors()
                    .iter()
                    .map(|e| (PathRecord::of(&e.path), e.error.to_string()))
                    .collect(),
                filter_counts: plan.filter_counts(),
            })?;
        }
        self.write_record(&Record::Planned {
            job: job.get(),
            filter_counts: plan.filter_counts(),
        })
    }

    pub(crate) fn job_speed_limit(&mut self, job: JobId, limit: Option<u64>) -> Result<()> {
        self.append(&Record::JobSpeedLimit {
            job: job.get(),
            limit,
        })
    }

    pub(crate) fn archive_password(
        &mut self,
        job: JobId,
        question: &crate::engine::archive_password::Question,
        decision: Option<quickthorn_api::ArchivePasswordDecision>,
    ) -> Result<()> {
        self.declare_format(ARCHIVE_PASSWORD_FORMAT_VERSION)?;
        self.append(&Record::ArchivePassword {
            job: job.get(),
            archive: PathRecord::of(&question.path),
            method: question.method,
            purpose: question.purpose,
            attempt: question.attempt,
            decision,
        })
    }

    pub(crate) fn archive_test_report(
        &mut self,
        job: JobId,
        checkpoint: &crate::archive_test::ArchiveTestCheckpoint,
    ) -> Result<()> {
        self.append(&Record::ArchiveTestReport {
            job: job.get(),
            checkpoint: checkpoint.clone(),
        })
    }

    pub(crate) fn verified_copy(
        &mut self,
        job: JobId,
        index: usize,
        target: &quickthorn_vfs::VPath,
        bytes: u64,
        digest: [u8; 32],
        source_proof: Option<quickthorn_vfs::MutationProof>,
    ) -> Result<()> {
        self.write_record(&Record::VerifiedCopy {
            job: job.get(),
            index,
            copy: VerifiedCopy {
                target: PathRecord::of(target),
                bytes,
                digest,
                source_proof,
            },
        })?;
        self.unsynced_verified_copies += 1;
        if self.unsynced_verified_copies >= VERIFIED_COPY_SYNC_EVERY {
            self.sync()?;
        }
        Ok(())
    }

    /// Encode and write a batch of `VerifiedCopy` checkpoint records in one
    /// buffered pass, syncing once when the accumulated count crosses
    /// [`VERIFIED_COPY_SYNC_EVERY`].
    pub(crate) fn verified_copy_batch(
        &mut self,
        job: JobId,
        entries: &[(usize, &quickthorn_vfs::VPath, u64, [u8; 32])],
    ) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut buffer = Vec::with_capacity((entries.len().saturating_mul(160)).min(64 * 1024));
        for &(index, target, bytes, digest) in entries {
            let start = buffer.len();
            serde_json::to_writer(
                &mut buffer,
                &Record::VerifiedCopy {
                    job: job.get(),
                    index,
                    copy: VerifiedCopy {
                        target: PathRecord::of(target),
                        bytes,
                        digest,
                        source_proof: None,
                    },
                },
            )
            .map_err(|err| OpsError::Journal {
                message: format!("cannot encode verified copy batch record: {err}"),
            })?;
            if self.format < DECISION_FORMAT_VERSION
                && crate::native_path::encoded_overlay(&buffer[start..])
            {
                if start > 0 {
                    self.write_data(&buffer[..start])?;
                }
                self.write_record(&Record::Version(DECISION_FORMAT_VERSION))?;
                self.format = DECISION_FORMAT_VERSION;
                buffer.drain(..start);
            }
            buffer.push(b'\n');
            if buffer.len() >= 64 * 1024 {
                self.write_data(&buffer)?;
                buffer.clear();
            }
        }
        if !buffer.is_empty() {
            self.write_data(&buffer)?;
        }
        self.unsynced_verified_copies = self.unsynced_verified_copies.saturating_add(entries.len());
        if self.unsynced_verified_copies >= VERIFIED_COPY_SYNC_EVERY {
            self.sync()?;
        }
        Ok(())
    }

    /// A plan is committed only after all Item records and Planned are synced.
    /// Bound temporary encoding storage rather than issuing one syscall per item.
    fn write_plan_items(&mut self, job: JobId, items: &[PlanItem]) -> Result<()> {
        // Items are encoded straight into the buffer, past `write_record`'s
        // transition check, so declare format 11 here for leaf-kind items.
        if self.format < TRASH_INVENTORY_FORMAT_VERSION
            && items.iter().any(|item| {
                matches!(
                    item.action(),
                    ItemAction::TrashRestore | ItemAction::TrashPurge
                )
            })
        {
            self.write_record(&Record::Version(TRASH_INVENTORY_FORMAT_VERSION))?;
            self.format = TRASH_INVENTORY_FORMAT_VERSION;
        }
        if self.format < TRANSFER_FORMAT_VERSION
            && items
                .iter()
                .any(|item| item.expected_source_kind().is_some())
        {
            self.write_record(&Record::Version(TRANSFER_FORMAT_VERSION))?;
            self.format = TRANSFER_FORMAT_VERSION;
        }
        let mut buffer = Vec::with_capacity(64 * 1024);
        for item in items {
            let start = buffer.len();
            serde_json::to_writer(
                &mut buffer,
                &Record::Item {
                    job: job.get(),
                    action: item.action(),
                    source: item.source().map(PathRecord::of),
                    target: PathRecord::of(item.target()),
                    bytes: item.bytes(),
                    guarded: item.is_guarded(),
                    is_dir: item.is_directory_step(),
                    require_regular_source: false,
                    expected_source_kind: item.expected_source_kind(),
                    attributes: item.attributes().map(AttributesRecord::of),
                    split_part: item.split_part_payload().map(|p| SplitPartRecord {
                        offset: p.offset,
                        length: p.length,
                        manifest: p.manifest,
                    }),
                    split_manifest: item.split_manifest_payload().map(|p| SplitManifestRecord {
                        kind: p.kind,
                        source_name: p.source_name.clone(),
                        expected_size: p.expected_size,
                        source_proof: p.source_proof,
                    }),
                    combine: item.combine_payload().map(|p| CombineItemRecord {
                        parts: p.parts.iter().map(PathRecord::of).collect(),
                        verify_manifest: p.verify_manifest,
                    }),
                    trash_restore: item.trash_restore_payload().map(|p| {
                        Box::new(TrashRestoreItemRecord {
                            item: p.item.clone(),
                            destination_dir: p.destination_dir.as_ref().map(PathRecord::of),
                            file_name: p
                                .file_name
                                .as_ref()
                                .map(|name| PathRecord::of_names(std::slice::from_ref(name))),
                        })
                    }),
                    trash_purge: item.trash_purge_payload().map(|p| Box::new(p.item.clone())),
                    move_destination: item.move_destination().map(PathRecord::of),
                },
            )
            .map_err(|err| OpsError::Journal {
                message: format!("cannot encode plan item: {err}"),
            })?;
            if self.format < DECISION_FORMAT_VERSION
                && crate::native_path::encoded_overlay(&buffer[start..])
            {
                if start > 0 {
                    self.write_data(&buffer[..start])?;
                }
                self.write_record(&Record::Version(DECISION_FORMAT_VERSION))?;
                self.format = DECISION_FORMAT_VERSION;
                buffer.drain(..start);
            }
            buffer.push(b'\n');
            if buffer.len() >= 64 * 1024 {
                self.write_data(&buffer)?;
                buffer.clear();
            }
        }
        if !buffer.is_empty() {
            self.write_data(&buffer)?;
        }
        Ok(())
    }

    fn declare_format(&mut self, version: u32) -> Result<()> {
        if self.format < version {
            self.write_record(&Record::Version(version))?;
            self.format = version;
        }
        Ok(())
    }

    pub(crate) fn elevation(&mut self, job: u64, step: crate::elevation::Checkpoint) -> Result<()> {
        self.append(&Record::Elevation { job, step })?;
        self.sync()
    }
    fn declare_submission(&mut self, spec: &crate::JobSpec) -> Result<()> {
        if !read_only_journal::is_fail(&spec.read_only_policy) {
            self.declare_format(READ_ONLY_FORMAT_VERSION)?;
        }
        if matches!(spec.request, JobRequest::ElevatedRetry(_)) {
            self.declare_format(ELEVATION_FORMAT_VERSION)?;
            return self.sync();
        }
        if spec.pack_encryption.is_some() {
            return self.declare_format(ARCHIVE_PASSWORD_FORMAT_VERSION);
        }
        if matches!(
            spec.request,
            JobRequest::Unpack { .. } | JobRequest::TestArchive { .. }
        ) {
            return self.declare_format(ARCHIVE_JOBS_FORMAT_VERSION);
        }
        if matches!(
            spec.request,
            JobRequest::TrashRestore { .. } | JobRequest::TrashPurge { .. }
        ) {
            return self.declare_format(TRASH_INVENTORY_FORMAT_VERSION);
        }
        if requires_retry_history_format(spec) {
            return self.declare_format(RETRY_HISTORY_FORMAT_VERSION);
        }
        if matches!(
            spec.request,
            JobRequest::ChangeAttributes { .. }
                | JobRequest::SplitFile { .. }
                | JobRequest::CombineFiles { .. }
        ) {
            self.declare_format(ATTRIBUTES_SPLIT_FORMAT_VERSION)?;
        } else if spec.error_policy == ErrorPolicy::Ask || spec.request.has_exact_target() {
            self.declare_format(DECISION_FORMAT_VERSION)?;
        }
        Ok(())
    }

    pub(crate) fn pending_failure(
        &mut self,
        job: JobId,
        failure: &crate::PendingFailure,
    ) -> Result<()> {
        if failure.evidence.is_some() {
            self.declare_format(ELEVATION_FORMAT_VERSION)?;
            self.sync()?;
        }
        self.decision_record(&Record::PendingFailure {
            version: 1,
            job: job.get(),
            failure: failure.clone(),
        })
    }

    pub(crate) fn failure_resolved(
        &mut self,
        job: JobId,
        decision: quickthorn_api::FailureDecision,
        identities: &[crate::FailureIdentity],
    ) -> Result<()> {
        self.decision_record(&Record::FailureResolved {
            version: 1,
            job: job.get(),
            decision,
            identities: identities.to_vec(),
        })
    }

    /// Durably submit the complete versioned inverse plan as one queue job.
    pub(crate) fn submitted_reverse(
        &mut self,
        job: JobId,
        source_job: JobId,
        items: &[ReversePlanItem],
    ) -> Result<()> {
        let request = RequestRecord::Undo {
            source_job: source_job.get(),
        };
        self.submitted_reverse_request(job, request, items)
    }

    /// Durably submit an engine-owned reverse plan under `request`.
    fn submitted_reverse_request(
        &mut self,
        job: JobId,
        request: RequestRecord,
        items: &[ReversePlanItem],
    ) -> Result<()> {
        self.write_record(&Record::Submitted {
            deferred_scan: false,
            reviewed: false,
            preserve_reviewed_relocations: false,
            queue_incarnation: None,
            job: job.get(),
            request,
            conflict: ConflictPolicy::Fail,
            error: ErrorPolicy::Stop,
            retry_of: None,
            transfer_options: None,
            read_only: ReadOnlyPolicy::default(),
        })?;
        for item in items {
            self.write_record(&Record::ReverseItem {
                version: REVERSE_RECORD_VERSION,
                job: job.get(),
                item: item.clone(),
            })?;
        }
        self.write_record(&Record::Planned {
            job: job.get(),
            filter_counts: None,
        })?;
        self.sync()
    }

    /// Record the intent to write, **before** the write begins.
    pub(crate) fn starting(
        &mut self,
        job: JobId,
        index: usize,
        tag: &str,
        target: &quickthorn_vfs::VPath,
    ) -> Result<()> {
        // Durable before return: this is the record recovery uses to find
        // orphans. Also flushes any prior [`Self::finished`] writes that
        // were left unsynced on purpose.
        self.append(&Record::Started {
            job: job.get(),
            index,
            tag: tag.to_owned(),
            target: PathRecord::of(target),
        })
    }

    /// [`Self::starting`] for a move, without an fsync per item — that fsync
    /// was most of a mass move's time. A rename leaves no staging artefact
    /// for recovery to find; the only one a move can create, an overwrite
    /// backup, is preceded by a synced `BackupOwned` that makes this record
    /// durable too (the file is append-only). Synced every
    /// [`MOVE_SYNC_EVERY`] so a crash forgets a bounded number of finishes.
    pub(crate) fn starting_move(
        &mut self,
        job: JobId,
        index: usize,
        tag: &str,
        target: &quickthorn_vfs::VPath,
    ) -> Result<()> {
        self.write_record(&Record::Started {
            job: job.get(),
            index,
            tag: tag.to_owned(),
            target: PathRecord::of(target),
        })?;
        self.unsynced_moves += 1;
        if self.unsynced_moves >= MOVE_SYNC_EVERY {
            self.sync()?;
        }
        Ok(())
    }

    /// Record the intent to write several items of `job` — `(index, tag,
    /// target)` each — with **one** durable write, which must return before a
    /// write handle exists for any of them.
    ///
    /// The first batch in a journal carries the format-4 transition in that
    /// same write, so the record is never readable as a torn tail by a build
    /// that predates it. Public so the persistence contract is exercised from
    /// outside the crate, like the undo writers below.
    pub fn starting_batch(
        &mut self,
        job: JobId,
        items: &[(usize, &str, &quickthorn_vfs::VPath)],
    ) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        if self.format < BATCH_FORMAT_VERSION {
            self.write_record(&Record::Version(BATCH_FORMAT_VERSION))?;
            self.format = BATCH_FORMAT_VERSION;
        }
        self.write_record(&Record::StartedBatch {
            job: job.get(),
            items: items
                .iter()
                .map(|&(index, tag, target)| StartedItem {
                    index,
                    tag: tag.to_owned(),
                    target: PathRecord::of(target),
                })
                .collect(),
        })?;
        self.sync()
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn finished(
        &mut self,
        job: JobId,
        index: usize,
        outcome: ItemOutcome,
        bytes: u64,
        effects: &[crate::UndoEffect],
        unavailable_reasons: &[String],
        transfer: Option<&TransferOutcome>,
    ) -> Result<()> {
        self.finished_with_trash(
            job,
            index,
            outcome,
            bytes,
            effects,
            unavailable_reasons,
            transfer,
            None,
            &[],
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finished_with_trash(
        &mut self,
        job: JobId,
        index: usize,
        outcome: ItemOutcome,
        bytes: u64,
        effects: &[crate::UndoEffect],
        unavailable_reasons: &[String],
        transfer: Option<&TransferOutcome>,
        trash_failure: Option<crate::TrashItemFailureKind>,
        recreated_parents: &[String],
    ) -> Result<()> {
        // Write without syncing: the next [`Self::starting`] or
        // [`Self::terminal`] fsync covers it. Losing a trailing Finished
        // across a kill re-runs one completed item — acceptable and far
        // cheaper than an fsync per item on large trees.
        self.write_record(&Record::Finished {
            job: job.get(),
            index,
            outcome,
            bytes,
            effects: effects.to_vec(),
            unavailable_reasons: unavailable_reasons.to_vec(),
            transfer: transfer.cloned(),
            managed_receipt: None,
            trash_failure,
            recreated_parents: recreated_parents.to_vec(),
        })
    }

    /// Encode and write a batch of `Finished` records in bounded 64 KiB
    /// chunks without syncing — identical wire format to repeated
    /// [`Self::finished_with_trash`] calls, without one syscall per item.
    pub(crate) fn finished_batch(
        &mut self,
        job: JobId,
        entries: &[FinishedBatchEntry<'_>],
    ) -> Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        if self.format < TRASH_INVENTORY_FORMAT_VERSION
            && entries
                .iter()
                .any(|e| e.trash_failure.is_some() || !e.recreated_parents.is_empty())
        {
            self.write_record(&Record::Version(TRASH_INVENTORY_FORMAT_VERSION))?;
            self.format = TRASH_INVENTORY_FORMAT_VERSION;
        }
        let mut buffer = Vec::with_capacity((entries.len().saturating_mul(160)).min(64 * 1024));
        for entry in entries {
            let start = buffer.len();
            serde_json::to_writer(
                &mut buffer,
                &Record::Finished {
                    job: job.get(),
                    index: entry.index,
                    outcome: entry.outcome,
                    bytes: entry.bytes,
                    effects: entry.effects.to_vec(),
                    unavailable_reasons: entry.unavailable_reasons.to_vec(),
                    transfer: entry.transfer.cloned(),
                    managed_receipt: None,
                    trash_failure: entry.trash_failure,
                    recreated_parents: entry.recreated_parents.to_vec(),
                },
            )
            .map_err(|err| OpsError::Journal {
                message: format!("cannot encode finished batch record: {err}"),
            })?;
            if self.format < DECISION_FORMAT_VERSION
                && crate::native_path::encoded_overlay(&buffer[start..])
            {
                if start > 0 {
                    self.write_data(&buffer[..start])?;
                }
                self.write_record(&Record::Version(DECISION_FORMAT_VERSION))?;
                self.format = DECISION_FORMAT_VERSION;
                buffer.drain(..start);
            }
            buffer.push(b'\n');
            if buffer.len() >= 64 * 1024 {
                self.write_data(&buffer)?;
                buffer.clear();
            }
        }
        if !buffer.is_empty() {
            self.write_data(&buffer)?;
        }
        Ok(())
    }

    pub(crate) fn finished_managed_relocation(
        &mut self,
        job: JobId,
        index: usize,
        bytes: u64,
        effects: &[crate::UndoEffect],
        unavailable_reasons: &[String],
        receipt: &crate::ManagedRelocation,
    ) -> Result<()> {
        let record = Record::Finished {
            job: job.get(),
            index,
            outcome: ItemOutcome::Done,
            bytes,
            effects: effects.to_vec(),
            unavailable_reasons: unavailable_reasons.to_vec(),
            transfer: None,
            managed_receipt: Some(receipt.clone()),
            trash_failure: None,
            recreated_parents: Vec::new(),
        };
        let checkpoint =
            managed_receipt_proofs::Checkpoint::from_record(&record).ok_or_else(|| {
                OpsError::Journal {
                    message: "Managed receipt proof requires one verified relocation.".into(),
                }
            })?;
        let proofs = self.managed_proofs().ok_or_else(|| OpsError::Journal {
            message: "Managed relocation requires a known durable queue.".into(),
        })?;
        self.append(&record)?;
        if let Err(error) = proofs.completed(&checkpoint) {
            self.managed_proofs_need_replay = true;
            return Err(Self::io(&self.path, "record managed relocation in", &error));
        }
        Ok(())
    }

    /// Bounded non-mutating checkpoints: unchanged per-item wire records,
    /// one write and one durability fence before the engine publishes them.
    pub(crate) fn finished_skips(&mut self, job: JobId, indices: &[usize]) -> Result<()> {
        let mut bytes = Vec::new();
        for &index in indices {
            serde_json::to_writer(
                &mut bytes,
                &Record::Finished {
                    job: job.get(),
                    index,
                    outcome: ItemOutcome::Skipped,
                    bytes: 0,
                    effects: Vec::new(),
                    unavailable_reasons: Vec::new(),
                    transfer: None,
                    managed_receipt: None,
                    trash_failure: None,
                    recreated_parents: Vec::new(),
                },
            )
            .map_err(|err| OpsError::Journal {
                message: format!("cannot encode skip checkpoint: {err}"),
            })?;
            bytes.push(b'\n');
        }
        self.file
            .write_all(&bytes)
            .map_err(|err| Self::io(&self.path, "write skip checkpoints to", &err))?;
        self.sync()
    }

    /// Durably checkpoint one inverse item before the next guard can run.
    #[cfg(all(test, windows))]
    pub(crate) fn finished_reverse(&mut self, job: JobId, index: usize, done: bool) -> Result<()> {
        self.finished_reverse_realized(job, index, done, Default::default(), true)
    }

    /// Checkpoint one inverse item before the next guard can run, with what a
    /// redo item realized for the redone step's own undo. `sync` makes it, and
    /// every checkpoint before it, survive a power cut too.
    pub(crate) fn finished_reverse_realized(
        &mut self,
        job: JobId,
        index: usize,
        done: bool,
        (effects, unavailable_reasons): (Vec<crate::UndoEffect>, Vec<String>),
        sync: bool,
    ) -> Result<()> {
        self.write_record(&Record::Finished {
            job: job.get(),
            index,
            outcome: if done {
                ItemOutcome::Done
            } else {
                ItemOutcome::Failed
            },
            bytes: 0,
            effects,
            unavailable_reasons,
            transfer: None,
            managed_receipt: None,
            trash_failure: None,
            recreated_parents: Vec::new(),
        })?;
        if sync {
            self.sync()?;
        }
        Ok(())
    }

    pub(crate) fn record_managed_inverse(
        &mut self,
        job: JobId,
        item: &ReversePlanItem,
    ) -> Result<()> {
        // Only a relocation can update a managed proof (see reverse_completed).
        // A copy back across drives uses ordinary reverse checkpoint batching.
        if !matches!(item, ReversePlanItem::Relocate { .. }) {
            return Ok(());
        }
        let Some(proofs) = self.managed_proofs() else {
            return Ok(());
        };
        // The proof must never be ahead of the checkpoint it belongs to.
        self.sync()?;
        if let Err(error) = proofs.reverse_completed(job, item) {
            self.managed_proofs_need_replay = true;
            return Err(Self::io(
                &self.path,
                "record a completed managed inverse for",
                &error,
            ));
        }
        Ok(())
    }

    pub(crate) fn expanded(&mut self, job: JobId, index: usize, items: &[PlanItem]) -> Result<()> {
        self.append(&Record::Expanded {
            job: job.get(),
            index,
            items: items
                .iter()
                .map(|item| ExpandedItem {
                    attributes: item.attributes().map(AttributesRecord::of),
                    action: item.action(),
                    source: item.source().map(PathRecord::of),
                    target: PathRecord::of(item.target()),
                    bytes: item.bytes(),
                    guarded: item.is_guarded(),
                    is_dir: item.is_directory_step(),
                    expected_source_kind: item.expected_source_kind(),
                    move_destination: item.move_destination().map(PathRecord::of),
                })
                .collect(),
        })
    }

    pub(crate) fn resolved(
        &mut self,
        job: JobId,
        decision: ConflictDecision,
        apply_to_all: bool,
    ) -> Result<()> {
        self.append(&Record::Resolved {
            job: job.get(),
            decision,
            apply_to_all,
        })
    }

    pub(crate) fn failed_items(
        &mut self,
        job: JobId,
        items: Vec<FailedItemRecord>,
        total: u64,
    ) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let version = if items.iter().any(|i| i.evidence.is_some()) {
            self.declare_format(ELEVATION_FORMAT_VERSION)?;
            self.sync()?;
            FAILED_ITEMS_RECORD_VERSION
        } else {
            self.declare_format(RETRY_HISTORY_FORMAT_VERSION)?;
            1
        };
        self.append(&Record::FailedItems {
            version,
            job: job.get(),
            items,
            total,
        })
    }

    pub(crate) fn outcome_store(&self) -> OutcomeStore {
        OutcomeStore::for_journal(&self.path)
    }

    #[cfg(test)]
    pub(crate) fn terminal(
        &mut self,
        job: JobId,
        state: JobState,
        finished_at_unix_secs: Option<u64>,
    ) -> Result<()> {
        self.terminal_with_summary(
            job,
            state,
            finished_at_unix_secs,
            TerminalSummary::default(),
        )
    }

    pub(crate) fn terminal_with_summary(
        &mut self,
        job: JobId,
        state: JobState,
        finished_at_unix_secs: Option<u64>,
        summary: TerminalSummary,
    ) -> Result<()> {
        if summary.has_any() {
            self.declare_format(OUTCOME_SUMMARY_FORMAT_VERSION)?;
        }
        self.append(&Record::Terminal {
            job: job.get(),
            state,
            finished_at_unix_secs,
            elapsed_ms: summary.elapsed_ms,
            files_succeeded: summary.files_succeeded,
            files_skipped: summary.files_skipped,
            files_failed: summary.files_failed,
        })
    }

    fn history_lifecycle_record(&mut self, record: &Record) -> Result<()> {
        if self.format < HISTORY_LIFECYCLE_FORMAT_VERSION {
            self.write_record(&Record::Version(HISTORY_LIFECYCLE_FORMAT_VERSION))?;
            self.format = HISTORY_LIFECYCLE_FORMAT_VERSION;
        }
        self.write_record(record)?;
        self.sync()
    }

    pub(crate) fn issues_acknowledged(&mut self, job: JobId, version: u64) -> Result<()> {
        self.history_lifecycle_record(&Record::IssuesAcknowledged {
            job: job.get(),
            version,
        })
    }

    pub(crate) fn history_dismissed(&mut self, jobs: &[u64]) -> Result<()> {
        if jobs.is_empty() {
            return Ok(());
        }
        self.history_lifecycle_record(&Record::HistoryDismissed {
            jobs: jobs.to_vec(),
            queue_incarnation: None,
        })?;
        OutcomeStore::for_journal(&self.path).remove_jobs(jobs);
        Ok(())
    }

    fn decision_record(&mut self, record: &Record) -> Result<()> {
        if self.format < DECISION_FORMAT_VERSION {
            self.write_record(&Record::Version(DECISION_FORMAT_VERSION))?;
            self.format = DECISION_FORMAT_VERSION;
        }
        self.write_record(record)?;
        self.sync()
    }

    pub(crate) fn parked(
        &mut self,
        job: JobId,
        index: usize,
        item: &PlanItem,
        collision: &crate::Collision,
    ) -> Result<()> {
        self.decision_record(&Record::Parked {
            version: 1,
            job: job.get(),
            index,
            source: item.source().map(PathRecord::of),
            target: PathRecord::of(item.target()),
            existing: ExistingRecord::of(collision.existing),
            size: collision.size,
            incoming: collision.incoming.as_deref().cloned(),
            observed: collision.observed.as_deref().cloned(),
        })
    }

    pub(crate) fn resolved_named(
        &mut self,
        job: JobId,
        index: usize,
        target: &quickthorn_vfs::VPath,
    ) -> Result<()> {
        self.decision_record(&Record::NamedResolved {
            version: 1,
            job: job.get(),
            index,
            target: PathRecord::of(target),
        })
    }

    /// Persist a complete receipt, then push it onto the undo stack.
    ///
    /// Each append is synced separately. A stop after the first record leaves
    /// a durable but unarmed receipt; replay never reports it ready.
    pub fn record_undo_ready(&mut self, receipt: &UndoReceipt) -> Result<()> {
        self.record_undo_ready_sized(receipt, 0)
    }

    /// [`Self::record_undo_ready`] for a receipt whose overwrite backups hold
    /// `backup_bytes`, so the stack's byte budget survives a restart.
    pub fn record_undo_ready_sized(
        &mut self,
        receipt: &UndoReceipt,
        backup_bytes: u64,
    ) -> Result<()> {
        self.record_undo_receipt(receipt)?;
        self.append_undo(&journal_undo::ready_marker(receipt, backup_bytes))
    }

    /// Make one complete receipt durable without making it invokable yet.
    pub fn record_undo_receipt(&mut self, receipt: &UndoReceipt) -> Result<()> {
        self.append_undo(&Record::UndoReceipt {
            version: UNDO_RECORD_VERSION,
            receipt: receipt.clone(),
        })
    }

    /// Arm the exact receipt only after [`Self::record_undo_receipt`] is durable.
    pub fn record_undo_ready_marker(&mut self, receipt: &UndoReceipt) -> Result<()> {
        self.append_undo(&journal_undo::ready_marker(receipt, 0))
    }

    /// Durably push an explicit unavailable barrier onto the undo stack.
    pub fn record_undo_unavailable(&mut self, descriptor: &UndoUnavailable) -> Result<()> {
        self.append_undo(&Record::UndoUnavailable {
            version: UNDO_RECORD_VERSION,
            descriptor: descriptor.clone(),
            releases_backups: false,
        })
    }

    /// Durably push a barrier whose job's overwrite backups are discarded:
    /// replay makes them pending cleanup, so a crash cannot keep them.
    pub(crate) fn record_undo_releasing_barrier(
        &mut self,
        descriptor: &UndoUnavailable,
    ) -> Result<()> {
        self.append_undo(&Record::UndoUnavailable {
            version: UNDO_RECORD_VERSION,
            descriptor: descriptor.clone(),
            releases_backups: true,
        })
    }

    /// Durably consume one exact ready receipt.
    ///
    /// The caller must first make reverse-job submission durable. Once this
    /// synced record returns, replay will not offer the receipt again.
    pub fn record_undo_spent(&mut self, receipt: &UndoReceipt) -> Result<()> {
        self.append_undo(&Record::UndoSpent {
            version: UNDO_RECORD_VERSION,
            source_job: receipt.source_job_id().get(),
            submission_sequence: receipt.submission_sequence(),
        })
    }

    /// Durably stop offering a slot before its reverse job is committed.
    pub fn record_undo_spend_prepared(
        &mut self,
        receipt: &UndoReceipt,
        reverse_job: JobId,
    ) -> Result<()> {
        self.append_undo(&Record::UndoSpendPrepared {
            version: UNDO_RECORD_VERSION,
            source_job: receipt.source_job_id().get(),
            submission_sequence: receipt.submission_sequence(),
            reverse_job: reverse_job.get(),
        })
    }

    /// Durably remove one exact entry from the undo stack for good. From this
    /// record on, replay treats the entry's remaining overwrite backups as
    /// pending cleanup, so a stop before their cleanup records loses nothing.
    pub fn record_undo_evicted(
        &mut self,
        source_job: JobId,
        submission_sequence: u64,
    ) -> Result<()> {
        self.append_undo(&Record::UndoEvicted {
            version: UNDO_RECORD_VERSION,
            source_job: source_job.get(),
            submission_sequence,
        })
    }

    /// Append one undo record, declaring the stack format first when the
    /// single-slot rule would replay it differently.
    fn append_undo(&mut self, record: &Record) -> Result<()> {
        if self.durable_undo.needs_stack_format(record) {
            self.declare_format(UNDO_STACK_FORMAT_VERSION)?;
        }
        self.append(record)?;
        self.durable_undo.note(record);
        Ok(())
    }

    /// Make one exact backup ownership fact durable before any VFS mutation.
    pub fn record_backup_owned(&mut self, ownership: &BackupOwnership) -> Result<()> {
        self.record_backup_owned_sized(ownership, None)
    }

    /// [`Self::record_backup_owned`] with the measured size of the entry the
    /// backup is about to keep; `None` when it could not be measured.
    pub(crate) fn record_backup_owned_sized(
        &mut self,
        ownership: &BackupOwnership,
        bytes: Option<u64>,
    ) -> Result<()> {
        self.append(&Record::BackupOwned {
            version: BACKUP_RECORD_VERSION,
            ownership: ownership.clone(),
            bytes,
        })
    }

    /// Record one step for many backups. Only owning them is flushed.
    pub(crate) fn record_backups<'a>(
        &mut self,
        state: crate::runner::BackupCheckpoint,
        backups: impl Iterator<Item = (&'a BackupOwnership, u64)>,
    ) -> Result<()> {
        use crate::runner::BackupCheckpoint;

        for (ownership, bytes) in backups {
            let (version, source_job, item_index, tag) = (
                BACKUP_RECORD_VERSION,
                ownership.source_job_id().get(),
                ownership.item_index(),
                ownership.tag().clone(),
            );
            self.write_record(&match state {
                BackupCheckpoint::Owned => Record::BackupOwned {
                    version,
                    ownership: ownership.clone(),
                    bytes: Some(bytes),
                },
                BackupCheckpoint::Stashed => Record::BackupStashed {
                    version,
                    source_job,
                    item_index,
                    tag,
                },
                BackupCheckpoint::Published => Record::BackupPublished {
                    version,
                    source_job,
                    item_index,
                    tag,
                },
            })?;
        }
        if state == BackupCheckpoint::Owned {
            self.sync()?;
        }
        Ok(())
    }

    /// Durably record that the provider stashed the exact owned destination.
    pub fn record_backup_stashed(&mut self, ownership: &BackupOwnership) -> Result<()> {
        self.append(&Record::BackupStashed {
            version: BACKUP_RECORD_VERSION,
            source_job: ownership.source_job_id().get(),
            item_index: ownership.item_index(),
            tag: ownership.tag().clone(),
        })
    }

    /// Durably record that replacement bytes were published after the stash.
    pub fn record_backup_published(&mut self, ownership: &BackupOwnership) -> Result<()> {
        self.append(&Record::BackupPublished {
            version: BACKUP_RECORD_VERSION,
            source_job: ownership.source_job_id().get(),
            item_index: ownership.item_index(),
            tag: ownership.tag().clone(),
        })
    }

    /// Durably schedule exact provider cleanup before any discard call.
    pub fn record_backup_cleanup_pending(&mut self, ownership: &BackupOwnership) -> Result<()> {
        self.append(&Record::BackupCleanupPending {
            version: BACKUP_RECORD_VERSION,
            ownership: ownership.clone(),
        })
    }

    /// Durably confirm that the provider consumed this exact backup through
    /// discard or a successful exact restoration.
    pub fn record_backup_cleanup_complete(&mut self, ownership: &BackupOwnership) -> Result<()> {
        self.record_backup_cleanups_complete(std::slice::from_ref(ownership))
    }

    /// The same for several, with one flush.
    pub(crate) fn record_backup_cleanups_complete(
        &mut self,
        gone: &[BackupOwnership],
    ) -> Result<()> {
        for ownership in gone {
            self.write_record(&Record::BackupCleanupComplete {
                version: BACKUP_RECORD_VERSION,
                ownership: ownership.clone(),
            })?;
        }
        self.sync()
    }

    /// The same for a backup an undo just put back. The next flush carries it:
    /// without it a restart only looks for that backup once more.
    pub(crate) fn record_backup_restored(&mut self, ownership: &BackupOwnership) -> Result<()> {
        // Replay takes a completion only for a cleanup it knows is pending.
        self.write_record(&Record::BackupCleanupPending {
            version: BACKUP_RECORD_VERSION,
            ownership: ownership.clone(),
        })?;
        self.write_record(&Record::BackupCleanupComplete {
            version: BACKUP_RECORD_VERSION,
            ownership: ownership.clone(),
        })
    }
}

/// What replaying a journal produced.
#[derive(Debug, Default)]
pub struct Recovered {
    pub jobs: Vec<RecoveredJob>,
    /// The highest job id the journal mentions, so new ids continue past it.
    pub last_id: u64,
    /// Top of the durable workspace-global undo stack (or what the last
    /// undo spent when the stack is empty).
    pub undo: RecoveredUndo,
    /// The whole undo stack reconstructed from journal records.
    pub(crate) undo_replay: ReplayedUndo,
    /// Measured sizes of owned overwrite backups, by `(job, item index)`.
    pub(crate) backup_bytes: BTreeMap<(u64, usize), u64>,
    /// Exact overwrite backups that may still exist on their providers.
    pub pending_backups: Vec<RecoveredBackup>,
    /// Exact obsolete backups whose provider cleanup has not completed durably.
    pub pending_backup_cleanups: Vec<BackupOwnership>,
    /// Per job id, the plan indices of the items that were started and never
    /// recorded finished — the items [`RecoveredJob::in_flight`] names, by
    /// index, as they stand in [`RecoveredJob::items`] after every replayed
    /// expansion. Such an item may have published before the kill (F18).
    /// Jobs with none, or whose plan was never committed, are absent.
    pub in_flight_items: BTreeMap<u64, BTreeSet<usize>>,
    pub(crate) preserve_reviewed_relocations: BTreeSet<u64>,
}

/// Last durable checkpoint for one exact overwrite backup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupState {
    /// Ownership is durable; the old destination may not have been stashed.
    Recorded,
    /// Provider stash succeeded; replacement publication may not have run.
    Stashed,
    /// Replacement publication succeeded and the exact old entry stays owned.
    Published,
}

/// One journal-owned backup and its last durable mutation checkpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredBackup {
    pub ownership: BackupOwnership,
    pub state: BackupState,
}

/// Durable undo state reconstructed from the append-only journal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RecoveredUndo {
    /// A legacy journal, new queue, or incomplete receipt has no ready slot.
    #[default]
    Empty,
    /// A complete receipt followed by its durable ready commit.
    Ready(UndoReceipt),
    /// Newest operation is known but cannot be safely reversed.
    Unavailable(UndoUnavailable),
    /// Exact ready receipt has been durably consumed.
    Spent(UndoReceipt),
    /// Reverse submission was prepared; replay must not offer the receipt again.
    Consuming {
        receipt: UndoReceipt,
        reverse_job: JobId,
    },
}

/// One job as the journal remembers it.
#[derive(Debug)]
pub struct RecoveredJob {
    pub(crate) pack_encryption: Option<bool>,
    pub(crate) pack_no_compression: bool,
    pub(crate) archive_passwords: crate::engine::archive_password::ArchiveDecisions,
    pub(crate) archive_test: Option<crate::archive_test::ArchiveTestCheckpoint>,
    pub pending_failures: BTreeMap<crate::FailureIdentity, crate::PendingFailure>,
    /// Exact paths of pending scan failures, indexed by scan ordinal.
    pub(crate) pending_scan_paths: Vec<quickthorn_vfs::VPath>,
    /// Accepted request whose complete plan was never committed. Never execute
    /// any partial items until this request has been re-scanned and committed.
    pub deferred_scan: bool,
    pub transfer_options: TransferOptions,
    pub filter_counts: Option<FilterCounts>,
    pub(crate) verified_copies: BTreeMap<usize, VerifiedCopy>,
    pub(crate) transfer_history: TransferHistory,
    pub(crate) verified_move_sources: HashMap<quickthorn_vfs::VPath, quickthorn_vfs::MutationProof>,
    pub id: JobId,
    pub request: JobRequest,
    pub conflict: ConflictPolicy,
    pub error: ErrorPolicy,
    /// The read-only policy, rewritten by a standing answer.
    pub read_only: ReadOnlyPolicy,
    pub(crate) read_only_state: crate::engine::read_only::State,
    pub retry_of: Option<JobId>,
    pub items: Vec<PlanItem>,
    /// The next item to attempt: the lowest index not recorded complete.
    pub cursor: usize,
    pub state: JobState,
    pub items_done: u64,
    pub bytes_done: u64,
    pub failures: u64,
    /// The saved terminal failure rows and the total they represent.
    pub(crate) elevation: Vec<crate::elevation::Checkpoint>,
    pub(crate) failed_items: Option<(Vec<FailedItemRecord>, u64)>,
    pub skipped: u64,
    pub bytes_skipped: Option<u64>,
    pub for_the_rest: Option<ConflictDecision>,
    /// The answer to one parked item that had not run it yet (F56): the item
    /// the last [`Self::parked`] question was about. Forgotten as soon as the
    /// item is known to have run; the engine drops it for a finished one.
    pub(crate) once: Option<(usize, ConflictDecision)>,
    /// Named item still pending, run serially under Ask after explicit resume.
    pub named_once: Option<usize>,
    /// Durable question and exact plan index; absent in legacy journals.
    pub parked: Option<(usize, crate::ParkedConflict)>,
    /// Items that were started and never finished — what a kill left behind.
    /// Each is a destination and the tag its staging artefact carries, in
    /// item-index order.
    pub in_flight: Vec<(quickthorn_vfs::VPath, String)>,
    /// Items recorded complete above [`Self::cursor`] — items that finished
    /// out of order ahead of a lower one that did not. Resume must not run
    /// them again. Always empty for a journal without batch records.
    pub finished_beyond_cursor: BTreeSet<usize>,
    /// Recreated missing parent directories recorded during a trash-restore job.
    pub recreated_parents: Vec<String>,
    /// Typed trash failure kinds indexed by failure ordinal for recovery.
    pub trash_failures: BTreeMap<u64, crate::TrashItemFailureKind>,
    /// The last published copy recorded by replay, used to guard its
    /// immediately following per-file source removal.
    pub(crate) last_successful_copy: Option<usize>,
    /// False when any path in this job could not be recorded faithfully. Such
    /// a job is not resumed; see [`PathRecord`].
    pub exact: bool,
    /// Successful semantic effects recovered from durable item checkpoints,
    /// in item-index order.
    pub undo_effects: Vec<crate::UndoEffect>,
    /// The item index each of [`Self::undo_effects`] came from, entry for
    /// entry — so effects of items run after recovery merge into item order
    /// rather than after every recovered one.
    pub undo_effect_items: Vec<usize>,
    /// Successful mutations that lacked a complete safe inverse.
    pub undo_unavailable_reasons: Vec<String>,
    /// Versioned inverse items for an engine-created undo job.
    pub reverse_items: Vec<ReversePlanItem>,
    /// Set for a job compaction reduced to a summary: its plan is gone, so
    /// these stand in for what the plan would have counted.
    pub retired: Option<RetiredTotals>,
    /// Wall-clock settlement time recorded by the journal, if any.
    /// `None` for legacy journals that did not record settlement timestamps.
    pub finish_time: Option<std::time::SystemTime>,
    /// Durable terminal issue acknowledgement version, if the user reviewed
    /// this job's issues.
    pub acknowledged_issue_version: Option<u64>,
    /// Frozen execution duration in milliseconds (format 13), if recorded.
    pub elapsed_ms: Option<u64>,
    /// Persisted settled file counts (format 13), if recorded.
    pub files_succeeded: Option<u64>,
    pub files_skipped: Option<u64>,
    pub files_failed: Option<u64>,
}

/// What a retired job's plan counted, kept so History still reads true.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetiredTotals {
    /// How many paths the request named (its trimmed copy keeps one).
    pub source_count: u64,
    pub items_total: u64,
    pub bytes_total: u64,
    pub files_total: u64,
    pub files_settled: u64,
    #[serde(default)]
    pub bytes_skipped: Option<u64>,
}

/// Replay `path` into the queue it describes.
///
/// A torn final record is discarded along with everything after it. Nothing
/// else is tolerated: a journal that does not start with a version record, or
/// starts with a version this build does not know, is refused rather than
/// guessed at.
pub fn replay(path: impl AsRef<Path>) -> Result<Recovered> {
    Ok(fold(read_records(path.as_ref(), None)?.records))
}

/// A journal's valid records, validated against its declared format.
struct ReadRecords {
    records: Vec<Record>,
    format_version: u32,
    valid_bytes: u64,
    discarded_tail: bool,
    needs_separator: bool,
}

/// `limit` reads only the file's first `limit` bytes — a background
/// compaction's synced snapshot, which ends on a record boundary.
fn structural_children(line: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(line)
        .ok()
        .is_some_and(|value| {
            value
                .get("Submitted")
                .or_else(|| value.get("Retired"))
                .and_then(|body| body.get("request"))
                .is_some_and(|request| request.get("TransferChildren").is_some())
        })
}

fn read_records(path: &Path, limit: Option<u64>) -> Result<ReadRecords> {
    read_records_through(path, limit, FORMAT_VERSION)
}

/// Refuse an undo record this build does not understand, or a stack-only
/// record before the format-15 transition.
fn check_undo_record(record: &Record, format_version: u32, path: &Path) -> Result<()> {
    if let Some(version) = record.undo_version().filter(|v| *v != UNDO_RECORD_VERSION) {
        return Err(OpsError::Journal {
            message: format!(
                "queue journal at {} contains undo record version {version}; this build understands {UNDO_RECORD_VERSION}",
                path.display()
            ),
        });
    }
    if format_version < UNDO_STACK_FORMAT_VERSION && record.requires_undo_stack_format() {
        return Err(OpsError::Journal {
            message: format!(
                "queue journal at {} contains an undo eviction or redo record before format {UNDO_STACK_FORMAT_VERSION} transition",
                path.display()
            ),
        });
    }
    Ok(())
}

/// Whether no record was ever written at `path`. A kill between creating the
/// file and writing its version leaves it empty.
fn is_unwritten(path: &Path) -> bool {
    !path.exists() || std::fs::metadata(path).is_ok_and(|file| file.is_file() && file.len() == 0)
}

fn read_records_through(path: &Path, limit: Option<u64>, max_format: u32) -> Result<ReadRecords> {
    if is_unwritten(path) {
        return Ok(ReadRecords {
            records: Vec::new(),
            format_version: DEFERRED_FORMAT_VERSION,
            valid_bytes: 0,
            discarded_tail: false,
            needs_separator: false,
        });
    }
    let file = File::open(path).map_err(|err| Journal::io(path, "read", &err))?;

    let mut records = Vec::new();
    let mut reader = BufReader::new(std::io::Read::take(file, limit.unwrap_or(u64::MAX)));
    let mut line = Vec::new();
    let mut valid_bytes = 0;
    let mut discarded_tail = false;
    let mut needs_separator = false;
    let mut observed_format = 0;
    loop {
        line.clear();
        let bytes = reader
            .read_until(b'\n', &mut line)
            .map_err(|err| Journal::io(path, "read", &err))?;
        if bytes == 0 {
            break;
        }
        // The torn tail. A crash can only cut the last line, so the first
        // record that fails to parse ends the replay — along with anything
        // after it, which cannot be trusted either.
        if !std::str::from_utf8(&line).is_ok_and(|text| text.trim().is_empty()) {
            let native = crate::native_path::encoded_overlay(&line)
                || (observed_format < DECISION_FORMAT_VERSION
                    && line.windows(2).any(|pair| pair == b"\\u")
                    && crate::native_path::structural_overlay(&line));
            let record = match serde_json::from_slice::<Record>(&line) {
                Ok(record) => record,
                Err(error) => {
                    if crate::native_path::structural_overlay(&line) || structural_children(&line) {
                        return Err(OpsError::Journal {
                            message: format!("invalid native path journal record: {error}"),
                        });
                    }
                    discarded_tail = true;
                    break;
                }
            };
            if let Some(request) = record.compact_request() {
                let min_format = if record.requires_delete_children_format() {
                    DELETE_CHILDREN_FORMAT_VERSION
                } else {
                    CHILDREN_FORMAT_VERSION
                };
                if observed_format < min_format || !request.valid_children() {
                    return Err(OpsError::Journal {
                        message: format!(
                            "compact request requires format {min_format} and nonempty native child names without path components"
                        ),
                    });
                }
            }
            if native && observed_format < DECISION_FORMAT_VERSION {
                return Err(OpsError::Journal {
                    message: "native path record precedes format 6 declaration".into(),
                });
            }
            if let Record::Version(version) = &record {
                observed_format = *version;
            }
            records.push(record);
        }
        valid_bytes += bytes as u64;
        needs_separator = !line.ends_with(b"\n");
    }

    let mut format_version = match records.first() {
        Some(Record::Version(v)) if (LEGACY_FORMAT_VERSION..=max_format).contains(v) => *v,
        Some(Record::Version(v)) => {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} is format {v}; this build understands {max_format}",
                    path.display()
                ),
            })
        }
        _ => {
            return Err(OpsError::Journal {
                message: format!(
                    "{} does not begin with a version record, so it is not a queue journal",
                    path.display()
                ),
            })
        }
    };

    for record in records.iter().skip(1) {
        if let Record::Version(next) = record {
            if *next > format_version && *next <= max_format {
                format_version = *next;
                continue;
            }
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains invalid format transition {} -> {next}",
                    path.display(),
                    format_version
                ),
            });
        }

        if format_version < TRASH_INVENTORY_FORMAT_VERSION
            && record.requires_trash_inventory_format()
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains a trash inventory record before format {TRASH_INVENTORY_FORMAT_VERSION} transition",
                    path.display()
                ),
            });
        }
        if matches!(
            record,
            Record::Item {
                action: ItemAction::TrashRestore,
                trash_restore: None,
                ..
            } | Record::Item {
                action: ItemAction::TrashPurge,
                trash_purge: None,
                ..
            }
        ) {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains a trash inventory item without its required payload",
                    path.display()
                ),
            });
        }
        check_delete_formats(&record, format_version, path)?;
        if format_version < ELEVATION_FORMAT_VERSION && record.requires_elevation_format() {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains elevation evidence before format 18 transition",
                    path.display()
                ),
            });
        }
        if format_version < ARCHIVE_PASSWORD_FORMAT_VERSION
            && record.requires_archive_password_format()
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains an archive password record before format 17 transition",
                    path.display(),
                ),
            });
        }
        if format_version < TRANSFER_FORMAT_VERSION && record.requires_transfer_format() {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains a transfer record before format 11 transition",
                    path.display()
                ),
            });
        }
        if format_version < UNDO_FORMAT_VERSION
            && (record.undo_version().is_some()
                || record.backup_version().is_some()
                || record.reverse_version().is_some())
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains an undo or backup record before format 2 transition",
                    path.display()
                ),
            });
        }
        if format_version < DEFERRED_FORMAT_VERSION
            && matches!(
                record,
                Record::Submitted {
                    deferred_scan: true,
                    ..
                }
            )
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains deferred planning before format 3 transition",
                    path.display()
                ),
            });
        }
        if format_version < RETIRED_FORMAT_VERSION && matches!(record, Record::Retired { .. }) {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains a retired job before format 5 transition",
                    path.display()
                ),
            });
        }
        if format_version < BATCH_FORMAT_VERSION && matches!(record, Record::StartedBatch { .. }) {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains a batched in-flight record before format 4 transition",
                    path.display()
                ),
            });
        }
        check_undo_record(record, format_version, path)?;
        if let Some(version) = record.backup_version() {
            if version != BACKUP_RECORD_VERSION {
                return Err(OpsError::Journal {
                    message: format!(
                        "queue journal at {} contains backup record version {version}; this build understands {BACKUP_RECORD_VERSION}",
                        path.display()
                    ),
                });
            }
        }
        if let Some(version) = record.reverse_version() {
            if version != REVERSE_RECORD_VERSION {
                return Err(OpsError::Journal {
                    message: format!(
                        "queue journal at {} contains reverse-item record version {version}; this build understands {REVERSE_RECORD_VERSION}",
                        path.display()
                    ),
                });
            }
        }
        if format_version < DECISION_FORMAT_VERSION
            && matches!(
                record,
                Record::Parked { .. }
                    | Record::NamedResolved { .. }
                    | Record::PendingFailure { .. }
                    | Record::FailureResolved { .. }
                    | Record::ScanCoverage { .. }
                    | Record::Submitted {
                        error: ErrorPolicy::Ask,
                        ..
                    }
                    | Record::Retired {
                        error: ErrorPolicy::Ask,
                        ..
                    }
            )
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains a decision record before format 6 transition",
                    path.display()
                ),
            });
        }
        if format_version < ATTRIBUTES_SPLIT_FORMAT_VERSION
            && matches!(
                record,
                Record::Submitted {
                    request: RequestRecord::ChangeAttributes { .. }
                        | RequestRecord::SplitFile { .. }
                        | RequestRecord::CombineFiles { .. },
                    ..
                } | Record::Retired {
                    request: RequestRecord::ChangeAttributes { .. }
                        | RequestRecord::SplitFile { .. }
                        | RequestRecord::CombineFiles { .. },
                    ..
                } | Record::Item {
                    action: ItemAction::SetAttributes
                        | ItemAction::SplitPart
                        | ItemAction::SplitManifest
                        | ItemAction::CombineFiles,
                    ..
                }
            )
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains an attributes/split record before format 9 transition",
                    path.display()
                ),
            });
        }
        if format_version < HISTORY_LIFECYCLE_FORMAT_VERSION
            && matches!(
                record,
                Record::IssuesAcknowledged { .. } | Record::HistoryDismissed { .. }
            )
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains a history lifecycle record before format 10 transition",
                    path.display()
                ),
            });
        }
        if format_version < OUTCOME_SUMMARY_FORMAT_VERSION
            && matches!(
                record,
                Record::Terminal {
                    elapsed_ms: Some(_),
                    ..
                } | Record::Terminal {
                    files_succeeded: Some(_),
                    ..
                } | Record::Terminal {
                    files_skipped: Some(_),
                    ..
                } | Record::Terminal {
                    files_failed: Some(_),
                    ..
                } | Record::Retired {
                    elapsed_ms: Some(_),
                    ..
                } | Record::Retired {
                    files_succeeded: Some(_),
                    ..
                } | Record::Retired {
                    files_skipped: Some(_),
                    ..
                } | Record::Retired {
                    files_failed: Some(_),
                    ..
                }
            )
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains an outcome summary before format 13 transition",
                    path.display(),
                ),
            });
        }
        if format_version < RETRY_HISTORY_FORMAT_VERSION
            && matches!(
                record,
                Record::Submitted {
                    retry_of: Some(_),
                    ..
                } | Record::Retired {
                    retry_of: Some(_),
                    ..
                }
            )
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains a retry link before format 12 transition",
                    path.display(),
                ),
            });
        }
        if format_version < RETRY_HISTORY_FORMAT_VERSION
            && matches!(
                record,
                Record::Submitted {
                    request: RequestRecord::TransferPairs { .. },
                    ..
                } | Record::Retired {
                    request: RequestRecord::TransferPairs { .. },
                    ..
                }
            )
        {
            return Err(OpsError::Journal {
                message: format!(
                    "queue journal at {} contains transfer pairs before format 12 transition",
                    path.display()
                ),
            });
        }
        if let Record::FailedItems {
            version,
            items,
            total,
            ..
        } = record
        {
            if format_version < RETRY_HISTORY_FORMAT_VERSION {
                return Err(OpsError::Journal {
                    message: format!(
                        "queue journal at {} contains a failed-items record before format 12 transition",
                        path.display()
                    ),
                });
            }
            if !(1..=FAILED_ITEMS_RECORD_VERSION).contains(version)
                || (*version == 1 && items.iter().any(|item| item.evidence.is_some()))
                || items.len() > FAILED_ITEMS_RECORDED_MAX
                || items.len() as u64 > *total
            {
                return Err(OpsError::Journal {
                    message: format!(
                        "queue journal at {} contains an invalid failed-items payload (version {version}, {} of {total} items)",
                        path.display(),
                        items.len()
                    ),
                });
            }
        }
        if let Record::NamedResolved { version, .. }
        | Record::Parked { version, .. }
        | Record::PendingFailure { version, .. }
        | Record::FailureResolved { version, .. }
        | Record::ScanCoverage { version, .. } = record
        {
            if *version != 1 {
                return Err(OpsError::Journal {
                    message: format!("unsupported named resolution record version {version}"),
                });
            }
        }
    }

    Ok(ReadRecords {
        records,
        format_version,
        valid_bytes,
        discarded_tail,
        needs_separator,
    })
}

/// One job's item progress while its records are replayed, keyed by item
/// index so that items completing out of order are each settled exactly.
#[derive(Default)]
struct ItemProgress {
    /// Started and not yet finished, in record order (tombstoned as `None` on
    /// removal so finish/pop are O(1) rather than O(N) Vec shifts). Several
    /// entries may share an index: a resumed job re-starts its interrupted
    /// item under a fresh tag and the older entry stays listed, as it always
    /// has.
    in_flight: Vec<Option<(usize, quickthorn_vfs::VPath, String)>>,
    /// Per-index stack of live slot positions in [`Self::in_flight`], enabling
    /// O(1) removal of the most recent entry for a given item index.
    in_flight_slots: HashMap<usize, Vec<usize>>,
    /// Finished indices above the cursor.
    finished: BTreeSet<usize>,
    /// Undo effects per item index, flattened in index order at the end —
    /// the order reverse execution relies on, whatever order items finished.
    effects: BTreeMap<usize, Vec<crate::UndoEffect>>,
    /// The job holds a batch record, so a `Finished` settles only its own
    /// index (see [`Self::finish`]).
    batched: bool,
    /// Indices started and not yet finished — exactly, unlike
    /// [`Self::in_flight`], which keeps an older entry for an index a later
    /// run re-started and finished.
    in_flight_items: BTreeSet<usize>,
    verified_copies: BTreeMap<usize, VerifiedCopy>,
}

impl ItemProgress {
    fn push_in_flight(&mut self, index: usize, path: quickthorn_vfs::VPath, tag: String) {
        let slot = self.in_flight.len();
        self.in_flight.push(Some((index, path, tag)));
        self.in_flight_slots.entry(index).or_default().push(slot);
    }

    fn remove_all_in_flight(&mut self, index: usize) {
        if let Some(slots) = self.in_flight_slots.remove(&index) {
            for slot in slots {
                if let Some(entry) = self.in_flight.get_mut(slot) {
                    *entry = None;
                }
            }
        }
    }

    fn clear_in_flight(&mut self) {
        self.in_flight.clear();
        self.in_flight_slots.clear();
    }

    fn pop_last_in_flight(&mut self) {
        while let Some(last) = self.in_flight.pop() {
            if let Some((idx, _, _)) = last {
                if let Some(slots) = self.in_flight_slots.get_mut(&idx) {
                    slots.pop();
                    if slots.is_empty() {
                        self.in_flight_slots.remove(&idx);
                    }
                }
                break;
            }
        }
    }

    fn take_in_flight(&mut self) -> Vec<(usize, quickthorn_vfs::VPath, String)> {
        self.in_flight_slots.clear();
        std::mem::take(&mut self.in_flight)
            .into_iter()
            .flatten()
            .collect()
    }

    fn finish(&mut self, cursor: &mut usize, index: usize, effects: Vec<crate::UndoEffect>) {
        self.in_flight_items.remove(&index);
        self.verified_copies.remove(&index);
        let removed_slot = if let Some(slots) = self.in_flight_slots.get_mut(&index) {
            let slot = slots.pop();
            if slots.is_empty() {
                self.in_flight_slots.remove(&index);
            }
            slot
        } else {
            None
        };
        if let Some(slot) = removed_slot {
            if let Some(entry) = self.in_flight.get_mut(slot) {
                *entry = None;
            }
        } else if !self.batched {
            // A serially run item that journals no `Started` (a guard skip, a
            // pack member after the first) settles the most recent leftover,
            // as replay always has, so an older journal recovers unchanged.
            // Serially, a leftover can only be a stale entry from an earlier
            // interruption, discarded by the open that followed it. Once the
            // job has a batch a leftover may be a live sibling, so nothing is
            // removed.
            self.pop_last_in_flight();
        }
        if index >= *cursor {
            self.finished.insert(index);
            while self.finished.remove(cursor) {
                *cursor += 1;
            }
        }
        if !effects.is_empty() {
            self.effects.entry(index).or_default().extend(effects);
        }
    }

    /// The item at `index` was replaced by `count` items: keys above it move
    /// so that each still names the item it named before.
    fn expand(&mut self, index: usize, count: usize) {
        let shift = |key: usize| {
            if key > index {
                key - 1 + count
            } else {
                key
            }
        };
        self.in_flight_slots.clear();
        for (slot, entry) in self.in_flight.iter_mut().enumerate() {
            if let Some(entry) = entry.as_mut() {
                entry.0 = shift(entry.0);
                self.in_flight_slots.entry(entry.0).or_default().push(slot);
            }
        }
        // Nor does the replaced item's being in flight: it was the move that
        // started, not any of the items replacing it.
        self.in_flight_items = std::mem::take(&mut self.in_flight_items)
            .into_iter()
            .filter(|&key| key != index)
            .map(shift)
            .collect();
        self.verified_copies = std::mem::take(&mut self.verified_copies)
            .into_iter()
            .filter(|(key, _)| *key != index)
            .map(|(key, copy)| (shift(key), copy))
            .collect();
        // The replaced item's own completion, if any, does not carry over to
        // the items that replace it: none of them has run.
        self.finished = std::mem::take(&mut self.finished)
            .into_iter()
            .filter(|&key| key != index)
            .map(shift)
            .collect();
        let mut effects: BTreeMap<usize, Vec<crate::UndoEffect>> = BTreeMap::new();
        for (key, list) in std::mem::take(&mut self.effects) {
            effects.entry(shift(key)).or_default().extend(list);
        }
        self.effects = effects;
    }
}

/// A compact or read-only delete record must follow the declaration of the
/// format that introduced it.
fn check_delete_formats(record: &Record, format_version: u32, path: &Path) -> Result<()> {
    let (required, what) = if record.requires_read_only_format() {
        (READ_ONLY_FORMAT_VERSION, "a read-only delete record")
    } else if record.requires_delete_children_format() {
        (
            DELETE_CHILDREN_FORMAT_VERSION,
            "a compact delete/trash request",
        )
    } else {
        return Ok(());
    };
    if format_version < required {
        return Err(OpsError::Journal {
            message: format!(
                "queue journal at {} contains {what} before format {required} transition",
                path.display()
            ),
        });
    }
    Ok(())
}

/// Build the queue from the records, in order.
fn fold(records: Vec<Record>) -> Recovered {
    let mut jobs: BTreeMap<u64, RecoveredJob> = BTreeMap::new();
    let mut progress: BTreeMap<u64, ItemProgress> = BTreeMap::new();
    let mut pending_backups: BTreeMap<(u64, usize), RecoveredBackup> = BTreeMap::new();
    let mut pending_backup_cleanups: BTreeMap<(u64, usize), BackupOwnership> = BTreeMap::new();
    let mut backup_bytes = BTreeMap::new();
    let mut last_id = 0;
    let mut undo = UndoReplay::default();
    let mut reviewed_jobs = BTreeSet::new();
    let mut preserved_relocations = BTreeSet::new();
    let mut dismissed_jobs = BTreeSet::new();
    // Jobs whose plan no record has committed yet.
    let mut unplanned = BTreeSet::new();

    for record in records {
        match record {
            Record::Version(version) => undo.version(version),
            Record::Elevation { job, step } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    entry.elevation.push(step);
                }
            }
            Record::FailedItems {
                job, items, total, ..
            } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    entry.failed_items = Some((items, total));
                }
            }
            Record::Submitted {
                deferred_scan,
                reviewed,
                preserve_reviewed_relocations,
                job,
                request,
                conflict,
                error,
                retry_of,
                transfer_options,
                read_only,
                ..
            } => {
                last_id = last_id.max(job);
                unplanned.insert(job);
                let exact = request.is_exact();
                if reviewed {
                    reviewed_jobs.insert(job);
                }
                if reviewed && preserve_reviewed_relocations {
                    preserved_relocations.insert(job);
                } else {
                    preserved_relocations.remove(&job);
                }
                progress.insert(job, ItemProgress::default());
                let archive_passwords = jobs
                    .remove(&job)
                    .map(|previous| previous.archive_passwords)
                    .unwrap_or_default();
                jobs.insert(
                    job,
                    RecoveredJob {
                        archive_test: None,
                        pack_encryption: request.pack_encryption(),
                        pack_no_compression: request.pack_no_compression(),
                        archive_passwords,
                        pending_failures: BTreeMap::new(),
                        pending_scan_paths: Vec::new(),
                        deferred_scan,
                        transfer_options: transfer_options.unwrap_or_default(),
                        filter_counts: None,
                        verified_copies: BTreeMap::new(),
                        verified_move_sources: HashMap::new(),
                        transfer_history: TransferHistory::default(),
                        id: JobId::new(job),
                        request: request.to_request(),
                        conflict,
                        error,
                        read_only,
                        read_only_state: Default::default(),
                        retry_of,
                        items: Vec::new(),
                        cursor: 0,
                        state: JobState::Queued,
                        items_done: 0,
                        bytes_done: 0,
                        failures: 0,
                        elevation: vec![],
                        failed_items: None,
                        skipped: 0,
                        bytes_skipped: Some(0),
                        for_the_rest: None,
                        once: None,
                        named_once: None,
                        parked: None,
                        in_flight: Vec::new(),
                        finished_beyond_cursor: BTreeSet::new(),
                        recreated_parents: Vec::new(),
                        trash_failures: BTreeMap::new(),
                        last_successful_copy: None,
                        exact,
                        undo_effects: Vec::new(),
                        undo_effect_items: Vec::new(),
                        undo_unavailable_reasons: Vec::new(),
                        reverse_items: Vec::new(),
                        retired: None,
                        finish_time: None,
                        acknowledged_issue_version: None,
                        elapsed_ms: None,
                        files_succeeded: None,
                        files_skipped: None,
                        files_failed: None,
                    },
                );
            }
            Record::JobSpeedLimit { job, limit } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    entry.transfer_options.speed_limit = limit;
                }
            }
            Record::VerifiedCopy { job, index, copy } => {
                if let Some(state) = progress.get_mut(&job) {
                    if state.in_flight_items.contains(&index) && copy.target.exact {
                        state.verified_copies.insert(index, copy);
                    }
                }
            }
            Record::Retired {
                job,
                request,
                conflict,
                error,
                retry_of,
                state,
                totals,
                items_done,
                bytes_done,
                failures,
                skipped,
                transfer_options,
                filter_counts,
                transfer_history,
                finished_at_unix_secs,
                acknowledged_issue_version,
                recreated_parents,
                trash_failures,
                elapsed_ms,
                files_succeeded,
                files_skipped,
                files_failed,
                ..
            } => {
                last_id = last_id.max(job);
                // No `progress` entry: a stray checkpoint for a retired job
                // (a trailing batch item settling after `Terminal`) folds
                // into nothing, as it would for an unknown job.
                progress.remove(&job);
                jobs.insert(
                    job,
                    RecoveredJob {
                        archive_test: None,
                        pack_encryption: request.pack_encryption(),
                        pack_no_compression: request.pack_no_compression(),
                        archive_passwords: Default::default(),
                        pending_failures: BTreeMap::new(),
                        pending_scan_paths: Vec::new(),
                        deferred_scan: false,
                        transfer_options: transfer_options.map(|boxed| *boxed).unwrap_or_default(),
                        filter_counts,
                        verified_copies: BTreeMap::new(),
                        verified_move_sources: HashMap::new(),
                        transfer_history: transfer_history.map(|boxed| *boxed).unwrap_or_default(),
                        id: JobId::new(job),
                        exact: request.is_exact(),
                        request: request.to_request(),
                        conflict,
                        error,
                        read_only: ReadOnlyPolicy::default(),
                        read_only_state: Default::default(),
                        retry_of,
                        items: Vec::new(),
                        cursor: 0,
                        state,
                        items_done,
                        bytes_done,
                        failures,
                        elevation: vec![],
                        failed_items: None,
                        skipped,
                        bytes_skipped: totals.bytes_skipped.or((skipped == 0).then_some(0)),
                        for_the_rest: None,
                        once: None,
                        named_once: None,
                        parked: None,
                        in_flight: Vec::new(),
                        finished_beyond_cursor: BTreeSet::new(),
                        recreated_parents,
                        trash_failures,
                        last_successful_copy: None,
                        undo_effects: Vec::new(),
                        undo_effect_items: Vec::new(),
                        undo_unavailable_reasons: Vec::new(),
                        reverse_items: Vec::new(),
                        retired: Some(*totals),
                        finish_time: finished_at_unix_secs.and_then(unix_secs_to_system_time),
                        acknowledged_issue_version,
                        elapsed_ms,
                        files_succeeded,
                        files_skipped,
                        files_failed,
                    },
                );
            }
            Record::Item {
                job,
                action,
                source,
                target,
                bytes,
                guarded,
                is_dir,
                require_regular_source,
                expected_source_kind,
                attributes,
                split_part,
                split_manifest,
                combine,
                trash_restore,
                trash_purge,
                move_destination,
            } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    let combine_inexact = combine
                        .as_ref()
                        .is_some_and(|c| c.parts.iter().any(|p| !p.exact));
                    let trash_restore_inexact = trash_restore.as_deref().is_some_and(|r| {
                        r.destination_dir.as_ref().is_some_and(|d| !d.exact)
                            || r.file_name.as_ref().is_some_and(|n| !n.exact)
                    });
                    if !target.exact
                        || source.as_ref().is_some_and(|s| !s.exact)
                        || combine_inexact
                        || trash_restore_inexact
                    {
                        entry.exact = false;
                    }
                    let item = rebuild(
                        action,
                        source.as_ref(),
                        &target,
                        bytes,
                        guarded,
                        is_dir,
                        attributes,
                        split_part,
                        split_manifest.as_ref(),
                        combine.as_ref(),
                        trash_restore.as_deref(),
                        trash_purge.as_deref(),
                    );
                    let item = item.with_expected_source_kind(
                        expected_source_kind
                            .or(require_regular_source.then_some(MoveLeafKind::File)),
                    );
                    let item = match move_destination {
                        Some(dest) => item.with_move_destination(dest.to_vpath()),
                        None => item,
                    };
                    entry.items.push(item);
                }
            }
            Record::ReverseItem { job, item, .. } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    entry.reverse_items.push(item);
                }
            }
            Record::ArchivePassword {
                job,
                archive,
                method,
                purpose,
                attempt,
                decision,
            } => {
                if let Some(entry) = jobs
                    .get_mut(&job)
                    .filter(|entry| !entry.state.is_terminal())
                {
                    entry.exact &= archive.exact;
                    entry.archive_passwords.apply(
                        crate::engine::archive_password::Question {
                            refusal: None,
                            path: archive.to_vpath(),
                            method,
                            purpose,
                            attempt,
                        },
                        decision,
                    );
                    entry.state = if decision.is_none() {
                        JobState::AwaitingDecision
                    } else {
                        JobState::Queued
                    };
                }
            }
            Record::ArchiveTestReport { job, checkpoint } => {
                recover_archive_test_report(jobs.get_mut(&job), checkpoint);
            }
            record @ Record::ReadOnly { .. } => read_only_journal::replay(&mut jobs, record),
            Record::ScanCoverage {
                job,
                errors,
                filter_counts,
                ..
            } => {
                unplanned.remove(&job);
                if let Some(entry) = jobs.get_mut(&job) {
                    // Both submission writers emit every Item before syncing
                    // ScanCoverage. Keep that complete original plan when the
                    // crash prefix ends here: rescanning would erase accepted
                    // Scan answers and could turn a skipped source into work.
                    entry.deferred_scan = false;
                    entry.filter_counts = filter_counts;
                    for (ordinal, (path, reason)) in errors.into_iter().enumerate() {
                        if !path.exact {
                            entry.exact = false;
                        }
                        if entry.error == ErrorPolicy::Ask {
                            let identity = crate::FailureIdentity::Scan { ordinal };
                            let path = path.to_vpath();
                            entry.pending_scan_paths.push(path.clone());
                            entry.pending_failures.insert(
                                identity.clone(),
                                crate::PendingFailure {
                                    evidence: None,
                                    decisions: None,
                                    retry_proof: crate::RetryProof::Unknown,
                                    attempt_announced_bytes: 0,
                                    retry_requested: false,
                                    identity,
                                    source: Some(path.display()),
                                    target: path.display(),
                                    reason,
                                    verify_error: None,
                                    trash_failure: None,
                                    scan_coverage: Vec::new(),
                                    scan_coverage_total: 0,
                                    effects: Vec::new(),
                                    unavailable_reasons: Vec::new(),
                                },
                            );
                            entry.state = JobState::AwaitingDecision;
                        } else {
                            entry.failures += 1;
                        }
                    }
                }
            }
            Record::PendingFailure {
                job, mut failure, ..
            } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    if failure.retry_requested
                        && !crate::engine::retry_available(&failure, &entry.items)
                    {
                        failure.retry_requested = false;
                    }
                    if let crate::FailureIdentity::Item { index, end } = failure.identity {
                        if failure.retry_proof == crate::RetryProof::ExactOverwriteRestored {
                            pending_backups.remove(&(job, index));
                        }
                        if index < entry.cursor
                            || end <= index
                            || end > entry.items.len()
                            || entry.items[index].target().display() != failure.target
                            || entry.items[index].source().map(|p| p.display()) != failure.source
                        {
                            entry.exact = false;
                        }
                        if let Some(state) = progress.get_mut(&job) {
                            state.remove_all_in_flight(index);
                            state.in_flight_items.remove(&index);
                            entry.once = None;
                            state
                                .effects
                                .entry(index)
                                .or_default()
                                .extend(failure.effects.clone());
                        }
                    }
                    entry
                        .undo_unavailable_reasons
                        .extend(failure.unavailable_reasons.clone());
                    entry
                        .pending_failures
                        .insert(failure.identity.clone(), failure);
                    if !entry.state.is_terminal() {
                        entry.state = JobState::AwaitingDecision;
                    }
                }
            }
            Record::FailureResolved {
                job,
                decision,
                identities,
                ..
            } => {
                use quickthorn_api::FailureDecision;
                if let (Some(entry), Some(state)) = (jobs.get_mut(&job), progress.get_mut(&job)) {
                    if entry.state.is_terminal()
                        || !identities
                            .iter()
                            .any(|identity| entry.pending_failures.contains_key(identity))
                    {
                        continue;
                    }
                    for identity in identities {
                        // Consuming the exact pending identity makes a duplicate
                        // answer inert rather than counting a failed item twice.
                        let Some(mut failure) = entry.pending_failures.remove(&identity) else {
                            continue;
                        };
                        if decision == FailureDecision::Retry {
                            if crate::engine::retry_available(&failure, &entry.items) {
                                failure.retry_requested = true;
                                entry.pending_failures.insert(identity, failure);
                            } else {
                                failure.retry_requested = false;
                                entry.pending_failures.insert(identity, failure);
                            }
                        } else {
                            if decision != FailureDecision::RetryElevated {
                                if let Some(error) = failure.verify_error {
                                    entry
                                        .transfer_history
                                        .record_failure(entry.failures, error.kind);
                                }
                                entry.failures += 1;
                            }
                            if let crate::FailureIdentity::Item { index, end } = identity {
                                for at in index..end {
                                    state.finish(&mut entry.cursor, at, Vec::new());
                                    entry.items_done += 1;
                                    if at > index {
                                        entry.skipped += 1;
                                    }
                                }
                                if entry.named_once == Some(index) {
                                    entry.named_once = None;
                                }
                            }
                        }
                    }
                    if decision == FailureDecision::SkipAll {
                        entry.error = ErrorPolicy::Continue;
                    }
                    entry.state = if decision == FailureDecision::Abort {
                        JobState::Cancelled
                    } else if entry
                        .pending_failures
                        .values()
                        .any(|failure| !failure.retry_requested)
                        && !entry
                            .pending_failures
                            .values()
                            .any(|failure| failure.retry_requested)
                    {
                        JobState::AwaitingDecision
                    } else {
                        JobState::Queued
                    };
                }
            }
            Record::Planned { job, filter_counts } => {
                unplanned.remove(&job);
                if let Some(entry) = jobs.get_mut(&job) {
                    entry.deferred_scan = false;
                    entry.filter_counts = filter_counts;
                }
            }
            Record::Started {
                job,
                index,
                tag,
                target,
            } => {
                if let (Some(entry), Some(state)) = (jobs.get_mut(&job), progress.get_mut(&job)) {
                    if !target.exact {
                        entry.exact = false;
                    }
                    state.verified_copies.remove(&index);
                    let path = target.to_vpath();
                    if let Some(item) = entry.items.get(index) {
                        if matches!(item.action(), crate::ItemAction::CreateLink { .. })
                            && item.target() != &path
                        {
                            // Rename-beside emits a second Started before publication.
                            // Replay that sibling, never choose yet another suffix.
                            if item.target().segments().split_last().map(|(_, p)| p)
                                == path.segments().split_last().map(|(_, p)| p)
                            {
                                crate::job::apply_named_target(
                                    &mut entry.items,
                                    index,
                                    path.clone(),
                                );
                            } else {
                                entry.exact = false;
                            }
                        }
                    }
                    state.push_in_flight(index, path, tag);
                    state.in_flight_items.insert(index);
                }
            }
            Record::StartedBatch { job, items } => {
                if let (Some(entry), Some(state)) = (jobs.get_mut(&job), progress.get_mut(&job)) {
                    state.batched = true;
                    for item in items {
                        if !item.target.exact {
                            entry.exact = false;
                        }
                        state.verified_copies.remove(&item.index);
                        state.in_flight_items.insert(item.index);
                        state.push_in_flight(item.index, item.target.to_vpath(), item.tag);
                    }
                }
            }
            Record::Finished {
                job,
                index,
                outcome,
                bytes,
                effects,
                unavailable_reasons,
                transfer,
                trash_failure,
                recreated_parents,
                ..
            } => {
                if let (Some(entry), Some(state)) = (jobs.get_mut(&job), progress.get_mut(&job)) {
                    for parent in recreated_parents {
                        if entry.recreated_parents.len() < 128
                            && !entry.recreated_parents.contains(&parent)
                        {
                            entry.recreated_parents.push(parent);
                        }
                    }
                    // The item is no longer in flight: whatever it staged was
                    // either published or released by the handle's own
                    // cleanup.
                    if outcome == ItemOutcome::Done {
                        if let Some(item) = entry.items.get(index) {
                            if item.action() == ItemAction::Remove && item.is_guarded() {
                                entry.verified_move_sources.remove(item.target());
                            }
                            if let Some((source, proof)) = item.source().cloned().zip(
                                state
                                    .verified_copies
                                    .get(&index)
                                    .and_then(|copy| copy.source_proof),
                            ) {
                                entry.verified_move_sources.insert(source, proof);
                            }
                        }
                    }
                    state.finish(&mut entry.cursor, index, effects);
                    entry.pending_failures.retain(|_, failure| !matches!(failure.identity,
                        crate::FailureIdentity::Item { index: at, .. } if at == index && failure.retry_requested));
                    if entry.named_once == Some(index) {
                        entry.named_once = None;
                    }
                    entry.items_done += 1;
                    entry.bytes_done = entry.bytes_done.saturating_add(bytes);
                    entry.undo_unavailable_reasons.extend(unavailable_reasons);
                    match transfer {
                        Some(TransferOutcome::Verified) => entry.transfer_history.verified += 1,
                        Some(TransferOutcome::SourceFolderKept) => {
                            entry.transfer_history.kept_folders += 1
                        }
                        Some(TransferOutcome::VerifyFailed(error)) => {
                            entry.transfer_history.record_failure(entry.failures, error)
                        }
                        None => {}
                    }
                    match outcome {
                        ItemOutcome::Done => {
                            if entry
                                .items
                                .get(index)
                                .is_some_and(|item| item.action() == ItemAction::CopyFile)
                            {
                                entry.last_successful_copy = Some(index);
                            }
                        }
                        ItemOutcome::Skipped | ItemOutcome::SkippedEncrypted => {
                            entry.skipped += 1;
                            entry.bytes_skipped = entry.bytes_skipped.and_then(|sum| {
                                entry
                                    .items
                                    .get(index)
                                    .and_then(|item| match item.known_bytes() {
                                        crate::WorkTotal::Known(bytes) => {
                                            Some(sum.saturating_add(bytes))
                                        }
                                        crate::WorkTotal::Unknown => None,
                                    })
                            });
                        }
                        ItemOutcome::Failed => {
                            if let Some(kind) = trash_failure {
                                entry.trash_failures.insert(entry.failures, kind);
                            }
                            entry.failures += 1;
                        }
                    }
                }
            }
            Record::Expanded { job, index, items } => {
                if let (Some(entry), Some(state)) = (jobs.get_mut(&job), progress.get_mut(&job)) {
                    let mut rebuilt: Vec<PlanItem> = items
                        .iter()
                        .map(|item| {
                            let built = rebuild(
                                item.action,
                                item.source.as_ref(),
                                &item.target,
                                item.bytes,
                                item.guarded,
                                item.is_dir,
                                item.attributes,
                                None,
                                None,
                                None,
                                None,
                                None,
                            )
                            .with_expected_source_kind(item.expected_source_kind);
                            match &item.move_destination {
                                Some(dest) => built.with_move_destination(dest.to_vpath()),
                                None => built,
                            }
                        })
                        .collect();
                    if index < entry.items.len() {
                        if entry.named_once == Some(index) {
                            let target = entry.items[index].target().clone();
                            crate::job::apply_named_target(&mut rebuilt, 0, target);
                        }
                        state.expand(index, rebuilt.len());
                        crate::engine::shift_pending_failures(
                            &mut entry.pending_failures,
                            index,
                            rebuilt.len(),
                        );
                        entry.items.splice(index..=index, rebuilt);
                        entry.once = None;
                    }
                }
            }
            Record::Resolved {
                job,
                decision,
                apply_to_all,
            } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    entry.named_once = None;
                    let parked = entry.parked.take();
                    entry.state = JobState::Queued;
                    if apply_to_all {
                        entry.for_the_rest = Some(decision);
                    } else {
                        // Journals from before `Parked` cannot say which item
                        // was meant, so the question is asked again.
                        entry.once = parked.map(|(index, _)| (index, decision));
                    }
                }
            }
            Record::Parked {
                job,
                index,
                source,
                target,
                existing,
                size,
                incoming,
                observed,
                ..
            } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    if !target.exact
                        || source.as_ref().is_some_and(|p| !p.exact)
                        || index < entry.cursor
                        || entry.items.get(index).is_none_or(|item| {
                            item.target() != &target.to_vpath()
                                || item.source().cloned()
                                    != source.as_ref().map(PathRecord::to_vpath)
                        })
                    {
                        entry.exact = false;
                    } else {
                        entry.parked = Some((
                            index,
                            crate::ParkedConflict {
                                source: source.map(|p| p.to_vpath().display()),
                                target: target.to_vpath().display(),
                                collision: crate::Collision {
                                    existing: existing.to_kind(),
                                    size,
                                    incoming: incoming.map(Box::new),
                                    observed: observed
                                        .or_else(|| {
                                            Some(quickthorn_api::CollisionFacts {
                                                kind: match existing.to_kind() {
                                                    quickthorn_vfs::FileType::File => {
                                                        quickthorn_api::FileInformationKind::File
                                                    }
                                                    quickthorn_vfs::FileType::Dir => {
                                                        quickthorn_api::FileInformationKind::Directory
                                                    }
                                                    quickthorn_vfs::FileType::Symlink { .. } => {
                                                        quickthorn_api::FileInformationKind::Symlink
                                                    }
                                                },
                                                size: matches!(
                                                    existing.to_kind(),
                                                    quickthorn_vfs::FileType::File
                                                )
                                                .then_some(size),
                                                modified: None,
                                            })
                                        })
                                        .map(Box::new),
                                },
                            },
                        ));
                        entry.once = None;
                        entry.state = JobState::AwaitingDecision;
                    }
                }
            }
            Record::NamedResolved {
                job, index, target, ..
            } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    if !target.exact || index >= entry.items.len() || index < entry.cursor {
                        entry.exact = false;
                    } else {
                        crate::job::apply_named_target(&mut entry.items, index, target.to_vpath());
                        entry.named_once = Some(index);
                        entry.parked = None;
                        entry.state = JobState::Queued;
                    }
                }
            }
            Record::Terminal {
                job,
                state,
                finished_at_unix_secs,
                elapsed_ms,
                files_succeeded,
                files_skipped,
                files_failed,
            } => {
                if let Some(entry) = jobs.get_mut(&job) {
                    entry.state = state;
                    entry.parked = None;
                    if let Some(finish_time) =
                        finished_at_unix_secs.and_then(unix_secs_to_system_time)
                    {
                        entry.finish_time = Some(finish_time);
                    }
                    if elapsed_ms.is_some() {
                        entry.elapsed_ms = elapsed_ms;
                    }
                    if files_succeeded.is_some() {
                        entry.files_succeeded = files_succeeded;
                    }
                    if files_skipped.is_some() {
                        entry.files_skipped = files_skipped;
                    }
                    if files_failed.is_some() {
                        entry.files_failed = files_failed;
                    }
                }
                if let Some(items) = progress.get_mut(&job) {
                    items.clear_in_flight();
                    items.in_flight_items.clear();
                }
            }
            Record::IssuesAcknowledged { job, version } => {
                last_id = last_id.max(job);
                if let Some(entry) = jobs.get_mut(&job) {
                    let prev = entry.acknowledged_issue_version.unwrap_or(0);
                    entry.acknowledged_issue_version = Some(prev.max(version));
                }
            }
            Record::HistoryDismissed {
                jobs: dismissed, ..
            } => {
                for job in dismissed {
                    last_id = last_id.max(job);
                    dismissed_jobs.insert(job);
                }
            }
            record @ (Record::UndoReceipt { .. }
            | Record::UndoReady { .. }
            | Record::UndoUnavailable { .. }
            | Record::UndoSpent { .. }
            | Record::UndoSpendPrepared { .. }
            | Record::UndoEvicted { .. }
            | Record::Redo { .. }) => {
                undo.apply(record, &pending_backups, &mut pending_backup_cleanups);
            }
            Record::BackupOwned {
                ownership, bytes, ..
            } => {
                let key = (ownership.source_job_id().get(), ownership.item_index());
                backup_bytes.extend(bytes.map(|bytes| (key, bytes)));
                pending_backups.insert(
                    key,
                    RecoveredBackup {
                        ownership,
                        state: BackupState::Recorded,
                    },
                );
            }
            Record::BackupStashed {
                source_job,
                item_index,
                tag,
                ..
            } => {
                if let Some(backup) = pending_backups.get_mut(&(source_job, item_index)) {
                    if backup.ownership.tag() == &tag {
                        backup.state = BackupState::Stashed;
                    }
                }
            }
            Record::BackupPublished {
                source_job,
                item_index,
                tag,
                ..
            } => {
                if let Some(backup) = pending_backups.get_mut(&(source_job, item_index)) {
                    if backup.ownership.tag() == &tag && backup.state == BackupState::Stashed {
                        backup.state = BackupState::Published;
                    }
                }
            }
            Record::BackupCleanupPending { ownership, .. } => {
                pending_backup_cleanups.insert(
                    (ownership.source_job_id().get(), ownership.item_index()),
                    ownership,
                );
            }
            Record::BackupCleanupComplete { ownership, .. } => {
                let key = (ownership.source_job_id().get(), ownership.item_index());
                if pending_backup_cleanups.get(&key) == Some(&ownership) {
                    pending_backup_cleanups.remove(&key);
                    if pending_backups
                        .get(&key)
                        .is_some_and(|backup| backup.ownership == ownership)
                    {
                        pending_backups.remove(&key);
                    }
                }
            }
        }
    }

    // A successful checkpoint is also the parked item's completion.
    // Reconcile after folding so compaction order cannot affect either job.
    let completed = jobs
        .values()
        .filter_map(|entry| {
            let JobRequest::ElevatedRetry(request) = &entry.request else {
                return None;
            };
            let identity = request.parked.clone()?;
            entry
                .elevation
                .iter()
                .any(|step| {
                    matches!(
                        step,
                        crate::elevation::Checkpoint::Item {
                            index: 0,
                            outcome: quickthorn_platform::elevation::Outcome::Done
                        }
                    )
                })
                .then_some((request.manifest.review.origin, identity))
        })
        .collect::<Vec<_>>();
    for (id, identity) in completed {
        if let (Some(entry), Some(state)) = (jobs.get_mut(&id), progress.get_mut(&id)) {
            if let crate::FailureIdentity::Item { index, end } = identity {
                if !entry.state.is_terminal()
                    && end == index.saturating_add(1)
                    && index < entry.items.len()
                    && entry.pending_failures.remove(&identity).is_some()
                {
                    state.finish(&mut entry.cursor, index, Vec::new());
                    entry.items_done += 1;
                    if entry.pending_failures.is_empty() {
                        entry.state = JobState::Queued;
                    }
                }
            }
        }
    }
    // A kill inside one submission leaves part of a plan, or none of it. Running
    // that would report a job as completed that did only part of its work. An
    // undo or redo is planned from its receipt, so the engine submits it again
    // from the still prepared stack entry.
    jobs.retain(|id, entry| {
        !(unplanned.contains(id) && entry.request.is_reverse() && !entry.state.is_terminal())
    });
    let mut in_flight_items = BTreeMap::new();
    for (id, entry) in &mut jobs {
        if reviewed_jobs.contains(id) && !entry.state.is_terminal() {
            entry.state = JobState::Cancelled;
        }
        // Everything else is scanned again before it runs.
        if unplanned.contains(id) && !entry.state.is_terminal() {
            entry.deferred_scan = true;
        }
        if entry.request.has_exact_target() {
            for item in &mut entry.items {
                item.strict_target();
            }
        }
        let Some(mut state) = progress.remove(id) else {
            continue;
        };
        if !entry.deferred_scan && !state.in_flight_items.is_empty() {
            in_flight_items.insert(*id, std::mem::take(&mut state.in_flight_items));
        }
        let mut in_flight = state.take_in_flight();
        // Stable: entries sharing an index keep their record order.
        in_flight.sort_by_key(|entry| entry.0);
        entry.in_flight = in_flight
            .into_iter()
            .map(|(_, target, tag)| (target, tag))
            .collect();
        for (index, effects) in state.effects {
            entry
                .undo_effect_items
                .extend(std::iter::repeat_n(index, effects.len()));
            entry.undo_effects.extend(effects);
        }
        if !entry.deferred_scan {
            entry.verified_copies = state.verified_copies;
        }
        entry.finished_beyond_cursor = state.finished;
    }

    jobs.retain(|id, entry| !(dismissed_jobs.contains(id) && entry.state.is_terminal()));

    let undo = undo.finish();
    backup_bytes.retain(|key, _| pending_backups.contains_key(key));
    Recovered {
        jobs: jobs.into_values().collect(),
        last_id: last_id.max(undo.max_job()),
        undo: undo.view(),
        undo_replay: undo,
        backup_bytes,
        pending_backups: pending_backups.into_values().collect(),
        pending_backup_cleanups: pending_backup_cleanups.into_values().collect(),
        in_flight_items,
        preserve_reviewed_relocations: preserved_relocations,
    }
}

pub(crate) fn system_time_to_unix_secs(time: std::time::SystemTime) -> Option<u64> {
    time.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_secs())
}

fn unix_secs_to_system_time(secs: u64) -> Option<std::time::SystemTime> {
    std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(secs))
}

fn current_unix_secs() -> Option<u64> {
    system_time_to_unix_secs(std::time::SystemTime::now())
}

fn recover_archive_test_report(
    entry: Option<&mut RecoveredJob>,
    checkpoint: crate::archive_test::ArchiveTestCheckpoint,
) {
    if let Some(entry) = entry {
        entry.archive_test = Some(checkpoint);
    }
}

impl Record {
    /// The job a job-scoped record belongs to; `None` for version, undo and
    /// backup records, which describe the queue as a whole.
    fn job(&self) -> Option<u64> {
        match self {
            Self::Submitted { job, .. }
            | Self::Item { job, .. }
            | Self::ReverseItem { job, .. }
            | Self::Planned { job, .. }
            | Self::JobSpeedLimit { job, .. }
            | Self::VerifiedCopy { job, .. }
            | Self::Started { job, .. }
            | Self::StartedBatch { job, .. }
            | Self::Finished { job, .. }
            | Self::Expanded { job, .. }
            | Self::Resolved { job, .. }
            | Self::NamedResolved { job, .. }
            | Self::Parked { job, .. }
            | Self::ScanCoverage { job, .. }
            | Self::PendingFailure { job, .. }
            | Self::FailureResolved { job, .. }
            | Self::Elevation { job, .. }
            | Self::FailedItems { job, .. }
            | Self::ArchiveTestReport { job, .. }
            | Self::ArchivePassword { job, .. }
            | Self::ReadOnly { job, .. }
            | Self::Terminal { job, .. }
            | Self::Retired { job, .. }
            | Self::IssuesAcknowledged { job, .. } => Some(*job),
            Self::Version(_)
            | Self::HistoryDismissed { .. }
            | Self::UndoReceipt { .. }
            | Self::UndoReady { .. }
            | Self::UndoUnavailable { .. }
            | Self::UndoSpent { .. }
            | Self::UndoSpendPrepared { .. }
            | Self::UndoEvicted { .. }
            | Self::Redo { .. }
            | Self::BackupOwned { .. }
            | Self::BackupStashed { .. }
            | Self::BackupPublished { .. }
            | Self::BackupCleanupPending { .. }
            | Self::BackupCleanupComplete { .. } => None,
        }
    }
}

/// Run the same retention selection against a journal and the live job table.
/// The live table can include jobs a background compaction already pruned
/// from disk, or work whose terminal record landed before it finished in memory.
pub(crate) fn apply_history_retention(
    journal: Option<&mut Journal>,
    policy: RetentionPolicy,
    now: Option<u64>,
    jobs: &BTreeMap<u64, LiveHistoryJob>,
    dry_run: bool,
) -> std::result::Result<Vec<u64>, RetentionError> {
    let mut journal = journal;
    let (records, proofs, mut acknowledged) = match journal.as_deref_mut() {
        Some(journal) => {
            let records = read_records(&journal.path, None)?.records;
            let (proofs, acknowledged) = if dry_run {
                let proofs = journal.managed_proofs();
                let acknowledged = read_acknowledged(proofs.as_ref());
                (proofs, acknowledged)
            } else {
                journal.acknowledged_receipts(&records)?
            };
            (records, proofs, acknowledged)
        }
        None => (Vec::new(), None, HashSet::new()),
    };
    let plan = compacted(
        &records,
        policy,
        now,
        &acknowledged,
        CompactionReason::Retention { jobs, dry_run },
    )
    .ok_or(RetentionError::Busy)?;
    if let Some(journal) = journal.filter(|_| !dry_run) {
        if let Some(records) = plan.records {
            journal.replace_with_compacted(&records)?;
            if let Some(proofs) = &proofs {
                preserve_replayed_acknowledgements(&records, &mut acknowledged);
                proofs.prune(acknowledged);
            }
        }
        OutcomeStore::for_journal(&journal.path).remove_jobs(&plan.removed);
        journal.retention = policy;
    }
    Ok(plan.removed)
}

enum CompactionReason<'a> {
    Open(u64),
    Explicit,
    Retention {
        jobs: &'a BTreeMap<u64, LiveHistoryJob>,
        dry_run: bool,
    },
}

struct Compaction {
    records: Option<Vec<Record>>,
    removed: Vec<u64>,
}

/// The journal `records` describe, without what finished jobs no longer
/// need. `None` when compaction is skipped on open or while an undo is being
/// submitted (its reverse job must stay exactly as recorded).
///
/// - A job that has not finished keeps every record, verbatim and in order,
///   so it replays exactly as before — plan, checkpoints, in-flight tags.
/// - So does every job an overwrite backup still pending cleanup depends on:
///   its source job, and while any backup is pending, every undo job.
/// - The newest `policy.keep_jobs` non-dismissed, non-expired finished
///   jobs become one [`Record::Retired`] each, with any saved failure details.
/// - Older, dismissed, or age-expired finished jobs are dropped. A watermark
///   preserves the highest job id when needed so future job ids never regress.
/// - Live managed receipt checkpoints and their reverse jobs remain durable
///   until a verified cleanup acknowledges the exact receipt generation.
/// - The undo slot and pending backups are re-emitted from their final
///   state: the same fold, fewer records.
fn compacted(
    records: &[Record],
    policy: RetentionPolicy,
    now_unix_secs: Option<u64>,
    acknowledged: &HashSet<ManagedReceiptCheckpoint>,
    reason: CompactionReason<'_>,
) -> Option<Compaction> {
    let incarnation = queue_incarnation(records);
    if incarnation == QueueIncarnation::Inconsistent {
        return None;
    }
    let global = fold(
        records
            .iter()
            .filter(|record| record.replays_globally())
            .cloned()
            .collect(),
    );
    if global.undo_replay.consuming() {
        return None;
    }

    let mut finished: BTreeMap<u64, bool> = BTreeMap::new();
    let mut finished_at: BTreeMap<u64, u64> = BTreeMap::new();
    let mut already_retired = BTreeSet::new();
    let mut ack_after_retired = BTreeSet::new();
    let mut reverse_jobs = BTreeSet::new();
    let mut reverse_sources = BTreeMap::new();
    let mut preserved_relocations = BTreeSet::new();
    let mut dismissed = BTreeSet::new();
    let mut dismissed_record_count = 0usize;
    let mut last_dismissed_jobs: Option<&[u64]> = None;
    let mut max_seen_id = 0u64;
    // Replay starts a job afresh at each `Submitted` (a deferred job writes
    // a second one with its plan), so whatever precedes the last is dead.
    let mut last_submitted: BTreeMap<u64, usize> = BTreeMap::new();
    let mut resubmitted = BTreeSet::new();
    for (at, record) in records.iter().enumerate() {
        match record {
            Record::Submitted {
                job,
                reviewed,
                preserve_reviewed_relocations,
                request,
                ..
            } => {
                max_seen_id = max_seen_id.max(*job);
                finished.insert(*job, false);
                finished_at.remove(job);
                if let RequestRecord::Undo { source_job } = request {
                    reverse_sources.insert(*job, *source_job);
                }
                if *reviewed && *preserve_reviewed_relocations {
                    preserved_relocations.insert(*job);
                } else {
                    preserved_relocations.remove(job);
                }
                if last_submitted.insert(*job, at).is_some() {
                    resubmitted.insert(*job);
                }
            }
            Record::Terminal {
                job,
                finished_at_unix_secs,
                ..
            } => {
                max_seen_id = max_seen_id.max(*job);
                if let Some(done) = finished.get_mut(job) {
                    *done = true;
                }
                if let Some(ts) = finished_at_unix_secs {
                    finished_at.insert(*job, *ts);
                }
            }
            Record::FailureResolved {
                job,
                decision: quickthorn_api::FailureDecision::Abort,
                ..
            } => {
                max_seen_id = max_seen_id.max(*job);
                if let Some(done) = finished.get_mut(job) {
                    *done = true;
                }
            }
            Record::Retired {
                job,
                finished_at_unix_secs,
                ..
            } => {
                max_seen_id = max_seen_id.max(*job);
                finished.insert(*job, true);
                already_retired.insert(*job);
                if let Some(ts) = finished_at_unix_secs {
                    finished_at.insert(*job, *ts);
                }
            }
            Record::IssuesAcknowledged { job, .. } => {
                max_seen_id = max_seen_id.max(*job);
                if already_retired.contains(job) {
                    ack_after_retired.insert(*job);
                }
            }
            Record::HistoryDismissed { jobs, .. } => {
                dismissed_record_count += 1;
                last_dismissed_jobs = Some(jobs.as_slice());
                for job in jobs {
                    max_seen_id = max_seen_id.max(*job);
                    dismissed.insert(*job);
                }
            }
            Record::ReverseItem { job, .. } => {
                max_seen_id = max_seen_id.max(*job);
                reverse_jobs.insert(*job);
            }
            _ => {}
        }
    }

    if let CompactionReason::Retention { jobs, .. } = reason {
        for (&id, state) in jobs {
            match state {
                LiveHistoryJob::Active => {
                    finished.insert(id, false);
                }
                LiveHistoryJob::Finished(at) => {
                    if let std::collections::btree_map::Entry::Vacant(entry) = finished.entry(id) {
                        entry.insert(true);
                        if let Some(at) = at {
                            finished_at.insert(id, *at);
                        }
                    }
                }
            }
        }
    }

    // A replacement plan supersedes old items, but a prior password decision
    // can still govern that plan (for example skipping encrypted headers).
    let archive_decisions_before_plan: BTreeMap<u64, Vec<&Record>> = records
        .iter()
        .enumerate()
        .filter_map(|(index, record)| match record {
            Record::ArchivePassword { job, .. }
                if last_submitted.get(job).is_some_and(|last| index < *last) =>
            {
                Some((*job, record))
            }
            _ => None,
        })
        .fold(BTreeMap::new(), |mut by_job, (job, record)| {
            by_job.entry(job).or_default().push(record);
            by_job
        });
    let live_record =
        |job: u64, index: usize| last_submitted.get(&job).is_none_or(|&first| index >= first);
    let checkpoints: BTreeMap<_, _> = records
        .iter()
        .enumerate()
        .filter_map(|(index, record)| {
            let checkpoint = ManagedReceiptCheckpoint::from_record(record)?;
            live_record(checkpoint.job.get(), index).then_some((index, checkpoint))
        })
        .collect();
    let mut latest = HashMap::new();
    for checkpoint in checkpoints.values() {
        let job = latest
            .entry(&checkpoint.route)
            .or_insert(checkpoint.job.get());
        *job = (*job).max(checkpoint.job.get());
    }
    let mut settled_checkpoints = BTreeSet::new();
    let mut live_managed_jobs = BTreeSet::new();
    for (index, checkpoint) in &checkpoints {
        if acknowledged.contains(checkpoint)
            || latest
                .get(&checkpoint.route)
                .is_some_and(|job| *job > checkpoint.job.get())
        {
            settled_checkpoints.insert(*index);
        } else {
            live_managed_jobs.insert(checkpoint.job.get());
        }
    }

    let mut pinned: BTreeSet<u64> = finished
        .iter()
        .filter(|(_, done)| !**done)
        .map(|(job, _)| *job)
        .collect();
    let undo_sequence = global.undo_replay.frontier();
    pinned.extend(
        preserved_relocations
            .into_iter()
            .filter(|job| undo_sequence.is_none_or(|sequence| *job > sequence)),
    );
    pinned.extend(
        global
            .pending_backups
            .iter()
            .map(|backup| &backup.ownership)
            .chain(&global.pending_backup_cleanups)
            .map(|ownership| ownership.source_job_id().get()),
    );
    if !global.pending_backups.is_empty() || !global.pending_backup_cleanups.is_empty() {
        pinned.extend(&reverse_jobs);
    }
    pinned.extend(
        reverse_sources
            .iter()
            .filter_map(|(&reverse, source)| live_managed_jobs.contains(source).then_some(reverse)),
    );

    let is_expired = |job: u64| policy.is_expired(finished_at.get(&job).copied(), now_unix_secs);

    let keep_jobs = policy.keep_jobs as usize;
    if let CompactionReason::Open(bytes) = reason {
        if bytes < COMPACT_MIN_BYTES
            && finished.values().filter(|&&done| done).count() <= keep_jobs
            && !finished.iter().any(|(&job, &done)| {
                done && (dismissed.contains(&job) || (!pinned.contains(&job) && is_expired(job)))
            })
        {
            return None;
        }
    }

    let retained: BTreeSet<u64> = finished
        .keys()
        .rev()
        .filter(|job| !pinned.contains(job) && !dismissed.contains(job) && !is_expired(**job))
        .take(keep_jobs)
        .copied()
        .collect();
    let removed: Vec<u64> = finished
        .keys()
        .filter(|job| !pinned.contains(job) && !retained.contains(job))
        .copied()
        .collect();
    if matches!(reason, CompactionReason::Retention { dry_run: true, .. }) {
        return Some(Compaction {
            records: None,
            removed: removed
                .into_iter()
                .filter(|job| !dismissed.contains(job))
                .collect(),
        });
    }

    let has_records = |job: &u64| last_submitted.contains_key(job) || already_retired.contains(job);
    let mut out_dismissed_set: BTreeSet<u64> = pinned
        .iter()
        .filter(|job| dismissed.contains(job))
        .copied()
        .collect();
    let out_max_job = pinned
        .iter()
        .chain(retained.iter())
        .filter(|job| has_records(job))
        .copied()
        .max()
        .unwrap_or(0);
    if max_seen_id > out_max_job {
        out_dismissed_set.insert(max_seen_id);
    }
    let out_dismissed: Vec<u64> = out_dismissed_set.into_iter().collect();
    let dismissed_unchanged = match (dismissed_record_count, out_dismissed.is_empty()) {
        (0, true) => true,
        (1, false) => last_dismissed_jobs == Some(out_dismissed.as_slice()),
        _ => false,
    };

    if !removed.iter().any(has_records)
        && resubmitted.is_disjoint(&pinned)
        && retained.iter().all(|job| already_retired.contains(job))
        && settled_checkpoints.is_empty()
        && retained.iter().all(|job| !ack_after_retired.contains(job))
        && dismissed_unchanged
    {
        return Some(Compaction {
            records: None,
            removed,
        });
    }

    let mut out = vec![Record::Version(RETIRED_FORMAT_VERSION)];
    let mut by_job: BTreeMap<u64, Vec<Record>> = BTreeMap::new();
    for (at, record) in records.iter().enumerate() {
        match record.job() {
            Some(job) if !live_record(job, at) => {}
            Some(job) if pinned.contains(&job) => {
                let mut record = record.clone();
                if settled_checkpoints.contains(&at) {
                    if let Record::Finished {
                        managed_receipt, ..
                    } = &mut record
                    {
                        *managed_receipt = None;
                    }
                }
                out.push(record);
                if last_submitted.get(&job) == Some(&at) {
                    if let Some(decisions) = archive_decisions_before_plan.get(&job) {
                        out.extend(decisions.iter().map(|record| (*record).clone()));
                    }
                }
            }
            Some(job) => {
                if retained.contains(&job) {
                    by_job.entry(job).or_default().push(record.clone());
                }
                // Orphan checkpoints are placed before History summaries, so
                // old readers do not count them as completed items a second time.
                if checkpoints.contains_key(&at) && !settled_checkpoints.contains(&at) {
                    out.push(record.clone());
                }
            }
            _ => {}
        }
    }
    for records in by_job.into_values() {
        retire_job_records(&mut out, records);
    }
    if !out_dismissed.is_empty() {
        out.push(Record::HistoryDismissed {
            jobs: out_dismissed,
            queue_incarnation: match incarnation {
                QueueIncarnation::Known(id) => Some(id),
                _ => None,
            },
        });
    } else if let QueueIncarnation::Known(id) = incarnation {
        if let Some(slot) = out.iter_mut().find_map(|record| match record {
            Record::Submitted {
                queue_incarnation, ..
            }
            | Record::Retired {
                queue_incarnation, ..
            } => Some(queue_incarnation),
            _ => None,
        }) {
            *slot = Some(id);
        }
    }

    let undo_format = global.undo_replay.compacted_into(&mut out);
    for backup in global.pending_backups {
        let (source_job, item_index, tag) = (
            backup.ownership.source_job_id().get(),
            backup.ownership.item_index(),
            backup.ownership.tag().clone(),
        );
        out.push(Record::BackupOwned {
            version: BACKUP_RECORD_VERSION,
            bytes: global.backup_bytes.get(&(source_job, item_index)).copied(),
            ownership: backup.ownership,
        });
        if matches!(backup.state, BackupState::Stashed | BackupState::Published) {
            out.push(Record::BackupStashed {
                version: BACKUP_RECORD_VERSION,
                source_job,
                item_index,
                tag: tag.clone(),
            });
        }
        if backup.state == BackupState::Published {
            out.push(Record::BackupPublished {
                version: BACKUP_RECORD_VERSION,
                source_job,
                item_index,
                tag,
            });
        }
    }
    out.extend(global.pending_backup_cleanups.into_iter().map(|ownership| {
        Record::BackupCleanupPending {
            version: BACKUP_RECORD_VERSION,
            ownership,
        }
    }));
    let mut format = out
        .iter()
        .map(Record::compacted_format)
        .max()
        .unwrap_or(RETIRED_FORMAT_VERSION)
        .max(undo_format);
    if format < DECISION_FORMAT_VERSION
        && records_format(records) >= DECISION_FORMAT_VERSION
        && out.iter().any(|record| {
            serde_json::to_vec(record).is_ok_and(|line| crate::native_path::encoded_overlay(&line))
        })
    {
        format = DECISION_FORMAT_VERSION;
    }
    out[0] = Record::Version(format);
    Some(Compaction {
        records: Some(out),
        removed,
    })
}

fn read_acknowledged(proofs: Option<&ProofStore>) -> HashSet<ManagedReceiptCheckpoint> {
    proofs.map_or_else(HashSet::new, ProofStore::acknowledged)
}

fn preserve_replayed_acknowledgements(
    records: &[Record],
    pending_prune: &mut HashSet<ManagedReceiptCheckpoint>,
) {
    if !pending_prune.is_empty() {
        for checkpoint in records
            .iter()
            .filter_map(ManagedReceiptCheckpoint::from_record)
        {
            pending_prune.remove(&checkpoint);
        }
    }
}

fn queue_incarnation(records: &[Record]) -> QueueIncarnation {
    let mut ids = records.iter().filter_map(|record| match record {
        Record::Submitted {
            queue_incarnation, ..
        }
        | Record::Retired {
            queue_incarnation, ..
        }
        | Record::HistoryDismissed {
            queue_incarnation, ..
        } => *queue_incarnation,
        _ => None,
    });
    match ids.next() {
        None => QueueIncarnation::Missing,
        Some(first) if ids.all(|id| id == first) => QueueIncarnation::Known(first),
        Some(_) => QueueIncarnation::Inconsistent,
    }
}

fn retire_job_records(out: &mut Vec<Record>, records: Vec<Record>) {
    let newest = |matches: fn(&Record) -> bool| records.iter().rev().find(|r| matches(r)).cloned();
    let elevation = records
        .iter()
        .filter(|record| matches!(record, Record::Elevation { .. }))
        .cloned()
        .collect::<Vec<_>>();
    let failed = newest(|record| matches!(record, Record::FailedItems { .. }));
    let report = newest(|record| matches!(record, Record::ArchiveTestReport { .. }));
    if let Some(summary) = retire(records) {
        out.push(summary);
        out.extend(elevation);
        out.extend(failed);
        out.extend(report);
    }
}

/// One finished job's records as a single [`Record::Retired`]; a job already
/// retired keeps its summary (folding any later acknowledgement into it).
fn retire(records: Vec<Record>) -> Option<Record> {
    let latest_ack = records
        .iter()
        .filter_map(|record| match record {
            Record::IssuesAcknowledged { version, .. } => Some(*version),
            Record::Retired {
                acknowledged_issue_version,
                ..
            } => *acknowledged_issue_version,
            _ => None,
        })
        .max();
    if let Some(summary) = records
        .iter()
        .rev()
        .find(|record| matches!(record, Record::Retired { .. }))
    {
        let mut summary = summary.clone();
        if let Record::Retired {
            acknowledged_issue_version,
            ..
        } = &mut summary
        {
            *acknowledged_issue_version = latest_ack;
        }
        return Some(summary);
    }
    let request = records.iter().rev().find_map(|record| match record {
        Record::Submitted { request, .. } => Some(request.clone()),
        _ => None,
    })?;
    let job = fold(records).jobs.pop()?;
    // An unplanned job's partial items were never its plan.
    let items: &[PlanItem] = if job.deferred_scan { &[] } else { &job.items };
    let files_settled = crate::engine::count_file_items(&items[..job.cursor.min(items.len())])
        + job
            .finished_beyond_cursor
            .iter()
            .filter_map(|&index| items.get(index))
            .filter(|item| crate::engine::is_file_item(item))
            .count() as u64;
    let (request, source_count) = request.trimmed();
    Some(Record::Retired {
        queue_incarnation: None,
        job: job.id.get(),
        request,
        conflict: job.conflict,
        error: job.error,
        retry_of: job.retry_of,
        state: job.state,
        totals: Box::new(RetiredTotals {
            source_count,
            items_total: if job.reverse_items.is_empty() {
                items.len() as u64
            } else {
                job.reverse_items.len() as u64
            },
            bytes_total: items
                .iter()
                .fold(0u64, |sum, item| sum.saturating_add(item.bytes())),
            files_total: crate::engine::count_file_items(items),
            files_settled,
            bytes_skipped: job.bytes_skipped,
        }),
        items_done: job.items_done,
        bytes_done: job.bytes_done,
        failures: job.failures,
        skipped: job.skipped,
        transfer_options: stored_options(&job.transfer_options).cloned().map(Box::new),
        filter_counts: job.filter_counts,
        transfer_history: (job.transfer_history != TransferHistory::default())
            .then(|| Box::new(job.transfer_history)),
        finished_at_unix_secs: job.finish_time.and_then(system_time_to_unix_secs),
        acknowledged_issue_version: job.acknowledged_issue_version,
        recreated_parents: job.recreated_parents,
        trash_failures: job.trash_failures,
        elapsed_ms: job.elapsed_ms,
        files_succeeded: job.files_succeeded,
        files_skipped: job.files_skipped,
        files_failed: job.files_failed,
    })
}

fn compact_temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".compact");
    PathBuf::from(name)
}

/// A durable prefix of the journal a background compaction works from
/// ([`Journal::begin_compaction`]).
pub(crate) struct CompactionSnapshot {
    path: PathBuf,
    len: u64,
    retention: RetentionPolicy,
}

/// A written, synced compacted copy not yet in place
/// ([`Journal::finish_compaction`]).
pub(crate) struct PreparedCompaction {
    copy: File,
    len: u64,
    snapshot_len: u64,
    format: u32,
    acknowledged: HashSet<ManagedReceiptCheckpoint>,
    removed: Vec<u64>,
}

impl CompactionSnapshot {
    /// The slow half: read the snapshot, compact it, write the copy. Holds no
    /// lock; `Ok(None)` when there is nothing to drop.
    pub(crate) fn prepare(self) -> Result<Option<PreparedCompaction>> {
        let read = read_records(&self.path, Some(self.len))?;
        let proofs = match queue_incarnation(&read.records) {
            QueueIncarnation::Known(incarnation) => Some(ProofStore::new(&self.path, incarnation)),
            _ => None,
        };
        let mut acknowledged = read_acknowledged(proofs.as_ref());
        let Some((records, removed)) = compacted(
            &read.records,
            self.retention,
            current_unix_secs(),
            &acknowledged,
            CompactionReason::Explicit,
        )
        .and_then(|plan| plan.records.map(|records| (records, plan.removed))) else {
            return Ok(None);
        };
        preserve_replayed_acknowledgements(&records, &mut acknowledged);
        let (copy, len) = write_compact_copy(&self.path, &records, true)?;
        Ok(Some(PreparedCompaction {
            copy,
            len,
            snapshot_len: self.len,
            format: records_format(&records),
            acknowledged,
            removed,
        }))
    }
}

/// Every record appended to the journal at `path` past byte `from`.
fn read_tail(path: &Path, from: u64) -> Result<Vec<Record>> {
    use std::io::{Seek, SeekFrom};
    let mut file = File::open(path).map_err(|err| Journal::io(path, "read", &err))?;
    file.seek(SeekFrom::Start(from))
        .map_err(|err| Journal::io(path, "read", &err))?;
    let mut records = Vec::new();
    for line in BufReader::new(file).split(b'\n') {
        let line = line.map_err(|err| Journal::io(path, "read", &err))?;
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        records.push(
            serde_json::from_slice(&line).map_err(|err| OpsError::Journal {
                message: format!("cannot read a record appended during compaction: {err}"),
            })?,
        );
    }
    Ok(records)
}

/// Rename the synced copy over the journal at `path`.
fn publish_compact_copy(path: &Path) -> Result<()> {
    let temp = compact_temp_path(path);
    let published = std::fs::rename(&temp, path).and_then(|()| sync_parent(path));
    published.map_err(|err| {
        let _ = std::fs::remove_file(&temp);
        Journal::io(path, "compact", &err)
    })
}

/// Make a rename in `path`'s directory survive a crash too. Windows commits
/// a rename's metadata with the file system's own journal.
fn sync_parent(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn padded_compaction_header(format: u32) -> String {
    // Whitespace before the version number reserves room for any u32.
    format!("{{\"Version\":{format:>10}}}\n")
}

/// Write `records` to a synced copy beside `path`. Returns the append handle
/// it was written through — it follows the copy through the rename and
/// becomes the journal's — and the copy's length.
fn write_compact_copy(
    path: &Path,
    records: &[Record],
    reserve_header_width: bool,
) -> Result<(File, u64)> {
    let temp = compact_temp_path(path);
    let written = (|| -> std::io::Result<(File, u64)> {
        let _ = std::fs::remove_file(&temp);
        let file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .append(true)
            .open(&temp)?;
        let mut len = 0u64;
        {
            let mut out = std::io::BufWriter::new(&file);
            for record in records {
                let line = match record {
                    Record::Version(format) if reserve_header_width => {
                        padded_compaction_header(*format).into_bytes()
                    }
                    _ => {
                        let mut line = serde_json::to_vec(record).map_err(std::io::Error::other)?;
                        line.push(b'\n');
                        line
                    }
                };
                out.write_all(&line)?;
                len += line.len() as u64;
            }
            out.flush()?;
        }
        file.sync_all()?;
        Ok((file, len))
    })();
    written.map_err(|err| {
        let _ = std::fs::remove_file(&temp);
        Journal::io(path, "compact", &err)
    })
}

/// The path a source-less item gets when the journal somehow lacks one.
///
/// Unreachable through the writer, which always records a source for the two
/// actions that have one. It exists so a hand-edited or truncated journal
/// produces an item that fails cleanly rather than a panic in a crate that
/// denies them.
fn empty_path() -> quickthorn_vfs::VPath {
    quickthorn_vfs::VPath::from_segments(Vec::new())
}

#[allow(clippy::too_many_arguments)]
fn rebuild(
    action: ItemAction,
    source: Option<&PathRecord>,
    target: &PathRecord,
    bytes: u64,
    guarded: bool,
    is_dir: bool,
    attributes: Option<AttributesRecord>,
    split_part: Option<SplitPartRecord>,
    split_manifest: Option<&SplitManifestRecord>,
    combine: Option<&CombineItemRecord>,
    trash_restore: Option<&TrashRestoreItemRecord>,
    trash_purge: Option<&quickthorn_platform::trash::TrashItemRef>,
) -> PlanItem {
    let target = target.to_vpath();
    let item = match action {
        ItemAction::CreateDir => PlanItem::create_dir(target)
            .with_folder_mode(attributes.and_then(|a| a.to_request().posix_mode)),
        ItemAction::EnsureDir => PlanItem::ensure_dir(target)
            .with_folder_mode(attributes.and_then(|a| a.to_request().posix_mode)),
        ItemAction::CreateLink { kind, relative } => PlanItem::create_link(
            source.map_or_else(empty_path, PathRecord::to_vpath),
            target,
            kind,
            relative,
        ),
        ItemAction::CreateFile => PlanItem::create_file(target),
        ItemAction::PublishLocalFile => PlanItem::publish_local_file(target, None, bytes),
        ItemAction::CopyFile => PlanItem::copy_file(
            source.map_or_else(empty_path, PathRecord::to_vpath),
            target,
            bytes,
        ),
        ItemAction::MoveEntry => {
            let item = PlanItem::move_entry(
                source.map_or_else(empty_path, PathRecord::to_vpath),
                target,
                bytes,
            );
            if is_dir {
                item.as_directory()
            } else {
                item
            }
        }
        ItemAction::Remove => {
            let item = PlanItem::remove(target, bytes);
            if is_dir {
                item.as_directory()
            } else {
                item
            }
        }
        ItemAction::RemoveEmptySourceDir => PlanItem::remove_empty_source_dir(target),
        ItemAction::Trash => PlanItem::trash(target),
        ItemAction::TrashRestore => {
            if let Some(restore) = trash_restore {
                let file_name = restore
                    .file_name
                    .as_ref()
                    .and_then(|record| record.to_vpath().segments().first().cloned());
                PlanItem::trash_restore(
                    restore.item.clone(),
                    restore.destination_dir.as_ref().map(PathRecord::to_vpath),
                    file_name,
                    target,
                )
            } else {
                PlanItem::invalid_trash_restore(target)
            }
        }
        ItemAction::TrashPurge => {
            if let Some(item_ref) = trash_purge {
                PlanItem::trash_purge(item_ref.clone(), target)
            } else {
                PlanItem::invalid_trash_purge(target)
            }
        }
        ItemAction::PackMember => PlanItem::pack_member(
            source.map_or_else(empty_path, PathRecord::to_vpath),
            target,
            bytes,
        ),
        ItemAction::TestArchive => PlanItem::test_archive(target),
        ItemAction::SkipEncryptedArchive => PlanItem::skip_encrypted_archive(target),
        ItemAction::SetAttributes => {
            let item =
                PlanItem::set_attributes(target, attributes.unwrap_or_default().to_request());
            if is_dir {
                item.as_directory()
            } else {
                item
            }
        }
        ItemAction::SplitPart => {
            let (offset, length, manifest) = match split_part {
                Some(p) => (p.offset, p.length, p.manifest),
                None => (0, bytes, crate::SplitManifestKind::None),
            };
            PlanItem::split_part(
                source.map_or_else(empty_path, PathRecord::to_vpath),
                target,
                offset,
                length,
                manifest,
            )
        }
        ItemAction::SplitManifest => {
            let (kind, source_name, expected_size, source_proof) = match split_manifest {
                Some(m) => (
                    m.kind,
                    m.source_name.clone(),
                    m.expected_size,
                    m.source_proof,
                ),
                None => (crate::SplitManifestKind::None, String::new(), 0, None),
            };
            PlanItem::split_manifest(
                source.map_or_else(empty_path, PathRecord::to_vpath),
                target,
                kind,
                source_name,
                expected_size,
                source_proof,
            )
        }
        ItemAction::CombineFiles => {
            let (parts, verify_manifest) = match combine {
                Some(c) => (
                    c.parts.iter().map(PathRecord::to_vpath).collect(),
                    c.verify_manifest,
                ),
                None => (Vec::new(), true),
            };
            PlanItem::combine_files(parts, target, verify_manifest, bytes)
        }
    };
    if guarded {
        item.guarded()
    } else {
        item
    }
}

fn records_format(records: &[Record]) -> u32 {
    records
        .iter()
        .filter_map(|r| match r {
            Record::Version(v) => Some(*v),
            _ => None,
        })
        .max()
        .unwrap_or(DEFERRED_FORMAT_VERSION)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use super::*;
    use quickthorn_vfs::VPath;

    #[test]
    fn cross_drive_inverse_keeps_pending_checkpoints_batched() {
        let dir = tempfile::tempdir().expect("directory");
        let mut journal = Journal::open(dir.path().join("queue.jsonl")).expect("journal");
        journal.incarnation = QueueIncarnation::Known([1; 16]);
        assert!(journal.managed_proofs().is_some());
        let path = |name| {
            crate::EffectPath::new(
                crate::ProviderIdentity::new("local:test"),
                VPath::parse(name).expect("path"),
            )
        };
        let item = ReversePlanItem::RestoreCrossVolumeMove {
            from: path("/from"),
            to: path("/to"),
            proof: quickthorn_vfs::MutationProof::new(1, [1; 16]),
            tag: quickthorn_vfs::UndoBackupTag::new("return").expect("tag"),
            backup: None,
            rollback_tag: None,
        };
        // Any sync clears this count, even when there was no proof to update.
        journal.unsynced_moves = 1;
        journal
            .record_managed_inverse(JobId::new(1), &item)
            .expect("inverse");
        assert_eq!(journal.unsynced_moves, 1);
    }

    #[test]
    fn edit_publication_journals_the_target_without_the_staged_source() {
        let dir = tempfile::tempdir().expect("directory");
        let source = quickthorn_platform::edit_temp::StagedEditFile::from_absolute(
            dir.path().join("private-edit"),
        )
        .expect("staged source");
        let target = VPath::parse("/target").expect("target");
        let spec = crate::JobSpec::new(
            JobRequest::PublishLocalFile {
                source: Some(source),
                target: target.clone(),
                expected_source_sha256: None,
                max_source_bytes: None,
            },
            ConflictPolicy::Overwrite,
        );
        let prepared = Journal::prepare_submission(JobId::new(1), &spec).expect("encode");
        let text = std::str::from_utf8(&prepared.line).expect("text");
        assert!(!text.contains("private-edit"));
        let Record::Submitted { request, .. } = serde_json::from_str(text).expect("record") else {
            panic!("submission");
        };
        assert!(matches!(
            request.to_request(),
            JobRequest::PublishLocalFile { source: None, target: recovered, .. }
                if recovered == target
        ));
    }

    #[test]
    fn ux_d4_compact_intent_writes_its_parent_once_and_rejects_corrupt_leaves() {
        let parent = VPath::parse("/source/uniquely_shared_source_parent").expect("parent");
        let names: std::sync::Arc<[quickthorn_vfs::VfsName]> = (0..2000)
            .map(|index| quickthorn_vfs::VfsName::from(format!("file{index:05}")))
            .collect::<Vec<_>>()
            .into();
        let spec = crate::JobSpec::new(
            JobRequest::TransferChildren {
                operation: quickthorn_api::TransferOperation::Copy,
                parent: parent.clone(),
                names: names.clone(),
                destination: VPath::parse("/out").expect("out"),
            },
            ConflictPolicy::Fail,
        );
        let encoded = Journal::prepare_submission(JobId::new(1), &spec).expect("encode");
        let text = std::str::from_utf8(&encoded.line).expect("text");
        assert_eq!(text.matches("uniquely_shared_source_parent").count(), 1);
        let legacy = RequestRecord::Copy {
            sources: names
                .iter()
                .map(|name| {
                    let mut path = parent.clone();
                    path.push(name.clone());
                    PathRecord::of(&path)
                })
                .collect(),
            destination: PathRecord::of(&VPath::parse("/out").expect("out")),
        };
        assert!(encoded.line.len() * 2 < serde_json::to_vec(&legacy).expect("legacy").len());
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("queue.jsonl");
        let value: serde_json::Value = serde_json::from_slice(&encoded.line).expect("value");
        for name in ["", ".", "..", "../a", "a/b", "nul\0name"] {
            let mut invalid = value.clone();
            invalid["Submitted"]["request"]["TransferChildren"]["names"]["segments"] =
                serde_json::json!([name]);
            std::fs::write(&path, format!("{{\"Version\":7}}\n{invalid}\n")).expect("write");
            assert!(replay(&path).is_err(), "invalid leaf {name:?}");
        }
        let mut invalid = value.clone();
        invalid["Submitted"]["request"]["TransferChildren"]["operation"] =
            serde_json::json!("Delete");
        std::fs::write(&path, format!("{{\"Version\":7}}\n{invalid}\n")).expect("write");
        assert!(
            replay(&path).is_err(),
            "malformed compact records are not torn tails"
        );
        std::fs::write(&path, format!("{{\"Version\":6}}\n{}", text)).expect("write");
        assert!(
            replay(&path).is_err(),
            "compact record needs its format declaration"
        );
        std::fs::write(&path, format!("{{\"Version\":7}}\n{}", text)).expect("write");
        assert_eq!(replay(&path).expect("replay").jobs[0].request, spec.request);
    }

    #[test]
    fn ux_d4_compact_transition_survives_compaction_and_retains_history_count() {
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("journal");
        let names: Vec<String> = (0..2000).map(|i| format!("{i:060}")).collect();
        let (request, items) = copy_of(&names);
        journal
            .submitted(
                JobId::new(1),
                &request,
                ConflictPolicy::Fail,
                ErrorPolicy::Continue,
                &items,
            )
            .expect("history");
        journal
            .terminal(JobId::new(1), JobState::Completed, None)
            .expect("terminal");
        let compacting = journal.begin_compaction().expect("snapshot").prepare();
        let spec = crate::JobSpec::new(
            JobRequest::TransferChildren {
                operation: quickthorn_api::TransferOperation::Move,
                parent: VPath::parse("/source").expect("source"),
                names: names
                    .iter()
                    .map(|name| quickthorn_vfs::VfsName::from(name.as_str()))
                    .collect::<Vec<_>>()
                    .into(),
                destination: VPath::parse("/out").expect("out"),
            },
            ConflictPolicy::Fail,
        );
        journal
            .submit_prepared(Journal::prepare_submission(JobId::new(2), &spec).expect("encode"))
            .expect("submit");
        journal.finish_compaction(compacting);
        journal
            .submit_prepared(
                Journal::prepare_submission(JobId::new(3), &spec).expect("encode after swap"),
            )
            .expect("no repeated transition");
        assert_eq!(
            replay(&path)
                .expect("valid transition")
                .jobs
                .iter()
                .find(|job| job.id == JobId::new(2))
                .expect("job")
                .request,
            spec.request
        );
        journal
            .terminal(JobId::new(2), JobState::Cancelled, None)
            .expect("cancel");
        assert!(journal.compact().expect("compact"));
        let replay = replay(&path).expect("retired");
        let job = replay
            .jobs
            .iter()
            .find(|job| job.id == JobId::new(2))
            .expect("job");
        assert_eq!(job.retired.expect("totals").source_count, 2000);
        assert!(
            matches!(&job.request, JobRequest::TransferChildren { names, .. } if names.len() == 1)
        );
    }

    #[test]
    fn ux_d5_compact_record_preserves_escaped_unicode_values() {
        for operation in [
            quickthorn_api::TransferOperation::Copy,
            quickthorn_api::TransferOperation::Move,
        ] {
            for parent in ["/", "/src/deep", "/quote\"/snow雪"] {
                for error in [ErrorPolicy::Ask, ErrorPolicy::Continue] {
                    let spec = crate::JobSpec::new(
                        JobRequest::TransferChildren {
                            operation,
                            parent: VPath::parse(parent).expect("parent"),
                            names: ["plain", "quote\"tab\t", "back\\slash", "雪😀"]
                                .into_iter()
                                .map(quickthorn_vfs::VfsName::from)
                                .collect::<Vec<_>>()
                                .into(),
                            destination: VPath::parse("/target/quote\"").expect("destination"),
                        },
                        ConflictPolicy::Fail,
                    )
                    .with_error_policy(error);
                    let expected = serde_json::to_vec(&Record::Submitted {
                        deferred_scan: true,
                        reviewed: false,
                        preserve_reviewed_relocations: false,
                        queue_incarnation: None,
                        job: 17,
                        request: RequestRecord::for_spec(&spec),
                        conflict: spec.conflict_policy,
                        error,
                        retry_of: None,
                        transfer_options: None,
                        read_only: spec.read_only_policy,
                    })
                    .expect("existing format");
                    let mut actual =
                        Journal::prepare_submission(JobId::new(17), &spec).expect("encode");
                    assert_eq!(actual.required_format, 7);
                    actual.line.pop();
                    assert_eq!(actual.line, expected, "{operation:?} {parent} {error:?}");
                }
            }
        }
    }

    #[test]
    fn ux_d5_compact_children_round_trip_exact_native_names() {
        #[cfg(windows)]
        let raw = {
            use std::os::windows::ffi::OsStringExt;
            std::ffi::OsString::from_wide(&[b'a' as u16, 0xd800])
        };
        #[cfg(unix)]
        let raw = {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(vec![b'a', 0xff])
        };
        for operation in [
            quickthorn_api::TransferOperation::Copy,
            quickthorn_api::TransferOperation::Move,
        ] {
            for raw_location in 0..3 {
                let mut parent = VPath::parse("/src/deep").expect("parent");
                let mut names = vec![quickthorn_vfs::VfsName::from("ordinary")];
                let mut destination = VPath::parse("/out").expect("destination");
                match raw_location {
                    0 => names.push(quickthorn_vfs::VfsName::from(raw.clone())),
                    1 => parent.push(quickthorn_vfs::VfsName::from(raw.clone())),
                    _ => destination.push(quickthorn_vfs::VfsName::from(raw.clone())),
                }
                let spec = crate::JobSpec::new(
                    JobRequest::TransferChildren {
                        operation,
                        parent,
                        names: names.into(),
                        destination,
                    },
                    ConflictPolicy::Ask,
                )
                .with_error_policy(ErrorPolicy::Continue);
                let mut expected = serde_json::to_vec(&Record::Submitted {
                    deferred_scan: true,
                    reviewed: false,
                    preserve_reviewed_relocations: false,
                    queue_incarnation: None,
                    job: 17,
                    request: RequestRecord::for_spec(&spec),
                    conflict: spec.conflict_policy,
                    error: spec.error_policy,
                    retry_of: None,
                    transfer_options: None,
                    read_only: spec.read_only_policy,
                })
                .expect("ordinary format");
                expected.push(b'\n');
                let actual =
                    Journal::prepare_submission(JobId::new(17), &spec).expect("borrowed encoding");
                assert_eq!(actual.line, expected);
                assert_eq!(actual.required_format, CHILDREN_FORMAT_VERSION);
                let record: Record = serde_json::from_slice(&actual.line).expect("record");
                let Record::Submitted { request, .. } = record else {
                    panic!("submission");
                };
                assert_eq!(request.to_request(), spec.request);
            }
        }
    }

    fn copy_of(names: &[String]) -> (JobRequest, Vec<PlanItem>) {
        let path = |p: &str| VPath::parse(p).expect("path");
        let sources: Vec<VPath> = names.iter().map(|n| path(&format!("/src/{n}"))).collect();
        let items = names
            .iter()
            .map(|n| PlanItem::copy_file(path(&format!("/src/{n}")), path(&format!("/dst/{n}")), 1))
            .collect();
        (
            JobRequest::Copy {
                sources,
                destination: path("/dst"),
            },
            items,
        )
    }

    /// A copy or a move between drives resumed after a restart still knows
    /// the permissions of the folders it has to make (F124).
    #[test]
    fn a_folder_keeps_its_planned_permissions_across_a_restart() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("open");
        let (request, mut items) = copy_of(&["a".to_owned()]);
        let folder = |name: &str, mode| {
            PlanItem::ensure_dir(VPath::parse(name).expect("path")).with_folder_mode(mode)
        };
        items.push(folder("/dst/open", None));
        items.push(folder("/dst/private", Some(0o700)));
        let id = JobId::new(1);
        journal
            .submitted(
                id,
                &request,
                ConflictPolicy::Fail,
                ErrorPolicy::Continue,
                &items,
            )
            .expect("submit");
        journal
            .expanded(id, 0, &[folder("/dst/expanded", Some(0o550))])
            .expect("expand");
        let replay = fold(read_records(&path, None).expect("journal").records);
        let modes: Vec<_> = replay.jobs[0]
            .items
            .iter()
            .map(|item| item.attributes().and_then(|a| a.posix_mode))
            .collect();
        assert_eq!(modes, [Some(0o750), None, Some(0o700)]);
    }

    #[test]
    fn decision_format_transition_appended_during_compaction_is_preserved() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("open");
        let names: Vec<String> = (0..2_000).map(|i| format!("{:0>60}", i)).collect();
        let (request, items) = copy_of(&names);
        journal
            .submitted(
                JobId::new(1),
                &request,
                ConflictPolicy::Fail,
                ErrorPolicy::Continue,
                &items,
            )
            .expect("history");
        journal
            .terminal(JobId::new(1), JobState::Completed, None)
            .expect("terminal");
        let prepared = journal.begin_compaction().expect("snapshot").prepare();
        let (request, items) = copy_of(&["a".to_owned()]);
        let id = JobId::new(2);
        journal
            .submitted(
                id,
                &request,
                ConflictPolicy::Ask,
                ErrorPolicy::Continue,
                &items,
            )
            .expect("submit");
        journal
            .parked(
                id,
                0,
                &items[0],
                &crate::Collision {
                    existing: quickthorn_vfs::FileType::File,
                    size: 17,
                    incoming: None,
                    observed: None,
                },
            )
            .expect("park");
        let chosen = VPath::parse("/dst/chosen").expect("chosen");
        journal.resolved_named(id, 0, &chosen).expect("answer");
        journal.finish_compaction(prepared);
        let mut renamed = items;
        crate::job::apply_named_target(&mut renamed, 0, chosen.clone());
        journal
            .parked(
                id,
                0,
                &renamed[0],
                &crate::Collision {
                    existing: quickthorn_vfs::FileType::Dir,
                    size: 29,
                    incoming: None,
                    observed: None,
                },
            )
            .expect("repark after swap");
        let read = read_records(&path, None).expect("valid compacted journal");
        assert!(matches!(
            read.records.first(),
            Some(Record::Version(DECISION_FORMAT_VERSION))
        ));
        assert_eq!(
            read.records
                .iter()
                .filter(|record| matches!(record, Record::Version(_)))
                .count(),
            1
        );
        let replay = fold(read.records);
        let job = replay.jobs.iter().find(|j| j.id == id).expect("job");
        assert_eq!(job.items[0].target(), &chosen);
        assert_eq!(job.parked.as_ref().expect("park").1.collision.size, 29);
        assert_eq!(
            job.parked.as_ref().expect("park").1.collision.existing,
            quickthorn_vfs::FileType::Dir
        );
    }

    /// A background compaction works from a snapshot while the queue keeps
    /// journaling; whatever lands meanwhile must survive the swap.
    #[test]
    fn records_appended_during_a_background_compaction_are_kept() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("open");
        let names: Vec<String> = (0..2_000).map(|i| format!("{:0>60}", i)).collect();
        let (request, items) = copy_of(&names);
        let old = JobId::new(1);
        journal
            .submitted(
                old,
                &request,
                ConflictPolicy::Fail,
                ErrorPolicy::Continue,
                &items,
            )
            .expect("submit");
        journal
            .terminal(old, JobState::Completed, None)
            .expect("terminal");
        assert!(journal.file.metadata().expect("meta").len() >= COMPACT_MIN_BYTES);

        let snapshot = journal.begin_compaction().expect("due");
        assert!(journal.begin_compaction().is_none(), "one at a time");
        let prepared = snapshot.prepare();

        // Meanwhile a new job arrives and a batch declares format 4.
        let (request, items) = copy_of(&names[..2]);
        let new = JobId::new(2);
        journal
            .submitted(
                new,
                &request,
                ConflictPolicy::Fail,
                ErrorPolicy::Continue,
                &items,
            )
            .expect("submit during compaction");
        let target = VPath::parse("/dst/x").expect("path");
        journal
            .starting_batch(new, &[(0, "j2-i0", &target)])
            .expect("batch");

        journal.finish_compaction(prepared);
        journal
            .finished(new, 0, ItemOutcome::Done, 1, &[], &[], None)
            .expect("after swap");
        journal.sync().expect("sync");
        assert!(journal.file.metadata().expect("meta").len() < COMPACT_MIN_BYTES);

        let recovered = replay(&path).expect("replay");
        let old_job = recovered
            .jobs
            .iter()
            .find(|job| job.id == old)
            .expect("old job");
        assert!(old_job.retired.is_some(), "the finished job was retired");
        let new_job = recovered
            .jobs
            .iter()
            .find(|job| job.id == new)
            .expect("new job");
        assert_eq!((new_job.items.len(), new_job.items_done), (2, 1));
    }
}

#[cfg(test)]
mod phase3_plan_write_tests {
    use super::*;
    use quickthorn_testkit::FakeVfs;

    #[test]
    fn phase3_plan_writes_are_bounded_by_bytes_not_file_count() {
        let mut builder = FakeVfs::builder().dir("/src").dir("/dst");
        let mut sources = Vec::new();
        for index in 0..500 {
            let source = format!("/src/{index:03}");
            builder = builder.file_with_content(&source, vec![1; 500]);
            sources.push(quickthorn_vfs::VPath::parse(&source).expect("source"));
        }
        let request = JobRequest::Copy {
            sources,
            destination: quickthorn_vfs::VPath::parse("/dst").expect("destination"),
        };
        let plan = crate::scan(
            &builder.build(),
            &crate::JobSpec::new(request.clone(), ConflictPolicy::Fail),
        )
        .expect("scan");
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("journal");
        let before = journal.writes;
        journal
            .submitted(
                JobId::new(1),
                &request,
                ConflictPolicy::Fail,
                ErrorPolicy::Continue,
                plan.items(),
            )
            .expect("durable plan");
        assert!(
            journal.writes - before < 20,
            "500 files must not require 500 journal writes: {}",
            journal.writes - before
        );
        let recovered = replay(&path).expect("replay after return");
        assert_eq!(recovered.jobs[0].items.len(), 500);
        assert!(!recovered.jobs[0].deferred_scan);
    }
    #[test]
    fn a_restarted_reviewed_job_cannot_publish_with_discarded_live_evidence() {
        let dir = tempfile::tempdir().expect("queue directory");
        let path = dir.path().join("queue.jsonl");
        let target = quickthorn_vfs::VPath::parse("/fixture/approved").expect("target");
        let request = crate::JobSpec::new(
            crate::JobRequest::Mkdir {
                path: target.clone(),
            },
            ConflictPolicy::Fail,
        );
        let job = JobId::new(1);
        let mut journal = Journal::open(&path).expect("journal");
        journal
            .submitted_reviewed(
                job,
                &request,
                &[PlanItem::create_dir(target)],
                &ReviewedSubmission::default(),
            )
            .expect("reviewed submission");
        let pending = replay(&path).expect("pending replay");
        assert_eq!(pending.jobs[0].state, JobState::Cancelled);
        journal
            .terminal(job, JobState::Completed, None)
            .expect("completed checkpoint");
        let complete = replay(&path).expect("completed replay");
        assert_eq!(complete.jobs[0].state, JobState::Completed);
    }

    #[test]
    fn background_compaction_header_includes_retry_appended_after_snapshot() {
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("journal");
        let spec = crate::JobSpec::new(
            JobRequest::CreateFile {
                path: quickthorn_vfs::VPath::parse("/original").expect("path"),
            },
            ConflictPolicy::Fail,
        );
        let original = JobId::new(1);
        journal
            .submitted_plan(original, &spec, &Plan::new(Vec::new(), Vec::new()))
            .expect("submit");
        journal
            .terminal(original, JobState::Completed, None)
            .expect("terminal");
        journal
            .declare_format(RETRY_HISTORY_FORMAT_VERSION)
            .expect("earlier transition");
        journal.sync().expect("sync");
        let snapshot = CompactionSnapshot {
            path: path.clone(),
            len: journal.file.metadata().expect("metadata").len(),
            retention: journal.retention,
        };
        let prepared = snapshot
            .prepare()
            .expect("prepare")
            .expect("compacted copy");
        assert_eq!(prepared.format, RETIRED_FORMAT_VERSION);

        let retry = JobId::new(2);
        let mut retry_spec = spec;
        retry_spec.retry_of = Some(original);
        journal
            .submitted_plan(retry, &retry_spec, &Plan::new(Vec::new(), Vec::new()))
            .expect("retry");
        journal.finish_compaction(Ok(Some(prepared)));

        let read = read_records(&path, None).expect("read compacted journal");
        assert!(matches!(
            read.records.first(),
            Some(Record::Version(RETRY_HISTORY_FORMAT_VERSION))
        ));
        assert!(read
            .records
            .iter()
            .any(|record| matches!(record, Record::Retired { job, .. } if *job == original.get())));
        let recovered = fold(read.records);
        assert!(recovered
            .jobs
            .iter()
            .any(|job| job.id == retry && job.retry_of == Some(original)));
    }

    #[test]
    fn format_11_reader_refuses_transfer_pairs_submission() {
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("journal");
        journal
            .job_speed_limit(JobId::new(1), Some(crate::MIN_TRANSFER_SPEED_LIMIT))
            .expect("write format 11");
        let request = JobRequest::TransferPairs {
            op: quickthorn_api::TransferOperation::Move,
            pairs: vec![(
                quickthorn_vfs::VPath::parse("/source").expect("source"),
                quickthorn_vfs::VPath::parse("/target").expect("target"),
            )],
        };
        let spec = crate::JobSpec::new(request.clone(), ConflictPolicy::Fail);
        let id = JobId::new(2);
        let prepared = Journal::prepare_submission(id, &spec).expect("encode submission");
        journal
            .submit_prepared(prepared)
            .expect("deferred submission");
        let error = read_records_through(&path, None, TRANSFER_FORMAT_VERSION)
            .err()
            .expect("format 11 refuses format 12");
        assert!(error.to_string().contains("11 -> 12"), "{error}");
        let recovered = fold(read_records(&path, None).expect("current format").records);
        assert_eq!(recovered.jobs[0].request, request);
        assert!(recovered.jobs[0].deferred_scan);
    }

    #[test]
    fn a_reader_pinned_to_format_11_refuses_the_written_format_12_transition() {
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("journal");
        journal
            .job_speed_limit(JobId::new(1), Some(crate::MIN_TRANSFER_SPEED_LIMIT))
            .expect("write format 11");
        let earlier = read_records_through(&path, None, TRANSFER_FORMAT_VERSION)
            .expect("format 11 accepts its own records");
        let job = JobId::new(2);
        let target = quickthorn_vfs::VPath::parse("/failed").expect("target");
        let items = vec![FailedItemRecord::new(None, Some(&target), "failed".into())];
        let total = items.len() as u64;
        journal
            .failed_items(job, items, total)
            .expect("write format 12");
        journal
            .terminal(job, JobState::Failed, None)
            .expect("terminal");

        assert_eq!(earlier.format_version, TRANSFER_FORMAT_VERSION);
        let error = read_records_through(&path, None, TRANSFER_FORMAT_VERSION)
            .err()
            .expect("format 11 refuses format 12");
        assert!(error.to_string().contains("11 -> 12"), "{error}");
        let current = read_records(&path, None).expect("current reader");
        assert!(current.records.iter().any(|record| matches!(
            record,
            Record::FailedItems { job: id, items, total: actual, .. }
                if *id == job.get() && items.len() as u64 == total && *actual == total
        )));
    }

    #[test]
    fn transfer_and_retry_formats_are_declared_lazily_in_increasing_order() {
        let count = |path: &Path, version: u32| {
            let line = format!("{{\"Version\":{version}}}\n");
            std::fs::read_to_string(path)
                .expect("read queue")
                .matches(&line)
                .count()
        };
        let target = quickthorn_vfs::VPath::parse("/failed").expect("target");
        let failed = || vec![FailedItemRecord::new(None, Some(&target), "failed".into())];

        // A transfer (11) journal gains format 12 once, at the first retry-history record.
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("journal");
        journal
            .job_speed_limit(JobId::new(1), Some(crate::MIN_TRANSFER_SPEED_LIMIT))
            .expect("write format 11");
        journal
            .failed_items(JobId::new(2), failed(), 1)
            .expect("write format 12");
        journal
            .failed_items(JobId::new(3), failed(), 1)
            .expect("stay at format 12");
        drop(journal);
        assert_eq!(count(&path, TRANSFER_FORMAT_VERSION), 1);
        assert_eq!(count(&path, RETRY_HISTORY_FORMAT_VERSION), 1);
        let read = read_records(&path, None).expect("current reader");
        assert_eq!(read.format_version, RETRY_HISTORY_FORMAT_VERSION);

        // A format-12 journal writes no Version record for a later transfer record.
        let dir = tempfile::tempdir().expect("directory");
        let path = dir.path().join("queue.jsonl");
        let mut journal = Journal::open(&path).expect("journal");
        journal
            .failed_items(JobId::new(1), failed(), 1)
            .expect("write format 12");
        journal
            .job_speed_limit(JobId::new(2), Some(crate::MIN_TRANSFER_SPEED_LIMIT))
            .expect("transfer record in a format-12 journal");
        drop(journal);
        assert_eq!(count(&path, TRANSFER_FORMAT_VERSION), 0);
        assert_eq!(count(&path, RETRY_HISTORY_FORMAT_VERSION), 1);
        let read = read_records(&path, None).expect("current reader");
        assert!(read
            .records
            .iter()
            .any(|record| matches!(record, Record::JobSpeedLimit { job: 2, .. })));
    }
}

#[cfg(test)]
mod transfer_journal {
    use super::*;
    use quickthorn_vfs::VPath;

    #[test]
    fn previous_reader_refuses_the_transfer_transition() {
        let dir = tempfile::tempdir().expect("queue directory");
        let path = dir.path().join("queue");
        let mut journal = Journal::open(&path).expect("journal");
        let spec = JobSpec::new(
            JobRequest::CopyTo {
                source: VPath::parse("/source").expect("source"),
                target: VPath::parse("/target").expect("target"),
            },
            ConflictPolicy::Fail,
        )
        .with_error_policy(ErrorPolicy::Continue);
        let plain = Journal::prepare_submission(JobId::new(1), &spec).expect("plain request");
        journal
            .submit_prepared(plain)
            .expect("accept plain request");
        assert!(read_records_through(&path, None, ATTRIBUTES_SPLIT_FORMAT_VERSION).is_ok());

        let verified = spec.with_transfer_options(TransferOptions {
            verify: true,
            ..TransferOptions::default()
        });
        let job = JobId::new(2);
        let prepared = Journal::prepare_submission(job, &verified).expect("verify request");
        journal
            .submit_prepared(prepared)
            .expect("accept verify request");
        journal
            .job_speed_limit(job, Some(crate::MIN_TRANSFER_SPEED_LIMIT))
            .expect("set limit");
        drop(journal);

        let error = read_records_through(&path, None, ATTRIBUTES_SPLIT_FORMAT_VERSION)
            .err()
            .expect("format 9 reader must reject the transition");
        assert!(error.to_string().contains("invalid format transition"));
        let text = std::fs::read_to_string(&path).expect("read queue");
        let transition = format!("{{\"Version\":{TRANSFER_FORMAT_VERSION}}}\n");
        assert_eq!(text.matches(&transition).count(), 1);
        assert!(
            text.find(&transition).expect("transition precedes")
                < text.find("\"transfer_options\"").expect("options")
        );
        std::fs::write(&path, text.replace(&transition, "")).expect("remove transition");
        assert!(replay(&path)
            .expect_err("transfer record without transition is invalid")
            .to_string()
            .contains("before format 11 transition"));
    }
    #[test]
    fn review4journal_batched_plan_items_declare_format_11_first() {
        let dir = tempfile::tempdir().expect("queue directory");
        let path = dir.path().join("queue");
        let mut journal = Journal::open(&path).expect("journal");
        let item = PlanItem::move_entry(
            VPath::parse("/source").expect("source"),
            VPath::parse("/dst/source").expect("target"),
            4,
        )
        .with_expected_source_kind(Some(crate::job::MoveLeafKind::File));
        journal
            .write_plan_items(JobId::new(1), &[item])
            .expect("write plan items");
        journal.sync().expect("sync");
        drop(journal);
        let text = std::fs::read_to_string(&path).expect("read queue");
        let transition = format!("{{\"Version\":{TRANSFER_FORMAT_VERSION}}}");
        assert!(
            text.find(&transition).expect("transition written")
                < text
                    .find("\"expected_source_kind\"")
                    .expect("leaf kind written")
        );
        replay(&path).expect("journal reopens");
    }
    #[test]
    fn review3journal_leaf_kind_records_require_format_11() {
        let path_record = "{\"segments\":[\"source\"],\"exact\":true}";
        let target = "{\"segments\":[\"dst\",\"source\"],\"exact\":true}";
        let head = format!(
            "{{\"Version\":9}}
{{\"Submitted\":{{\"job\":41,\"request\":{{\"Move\":{{\"sources\":[{path_record}],\"destination\":{{\"segments\":[\"dst\"],\"exact\":true}}}}}},\"conflict\":\"Fail\",\"error\":\"Continue\"}}}}
"
        );
        let item = format!(
            "{{\"Item\":{{\"job\":41,\"action\":\"MoveEntry\",\"source\":{path_record},\"target\":{target},\"bytes\":4,\"guarded\":false,\"expected_source_kind\":\"File\"}}}}
"
        );
        let plain_item = item.replace(",\"expected_source_kind\":\"File\"", "");
        let expanded = format!(
            "{{\"Expanded\":{{\"job\":41,\"index\":0,\"items\":[{{\"action\":\"Remove\",\"source\":null,\"target\":{path_record},\"bytes\":4,\"guarded\":true,\"expected_source_kind\":\"Symlink\"}}]}}}}
"
        );
        let dir = tempfile::tempdir().expect("queue directory");
        let path = dir.path().join("queue");
        for text in [
            format!("{head}{item}"),
            format!(
                "{head}{plain_item}{{\"Planned\":{{\"job\":41}}}}
{expanded}"
            ),
        ] {
            std::fs::write(&path, text).expect("write queue");
            assert!(replay(&path)
                .expect_err("a leaf kind without the transition is invalid")
                .to_string()
                .contains("before format 11 transition"));
        }
    }
    #[test]
    fn compaction_keeps_completed_transfer_options_and_filter_counts() {
        let dir = tempfile::tempdir().expect("queue directory");
        let path = dir.path().join("queue");
        let mut journal = Journal::open(&path).expect("journal");
        let omitted = ["omit.tmp"];
        let spec = JobSpec::new(
            JobRequest::CopyTo {
                source: VPath::parse("/omit.tmp").expect("source"),
                target: VPath::parse("/target").expect("target"),
            },
            ConflictPolicy::Fail,
        )
        .with_error_policy(ErrorPolicy::Continue)
        .with_transfer_options(TransferOptions {
            filter: Some(crate::TransferFilter {
                exclude_files: omitted.iter().map(|name| (*name).to_owned()).collect(),
                ..crate::TransferFilter::default()
            }),
            ..TransferOptions::default()
        });
        let counts = FilterCounts {
            files_excluded: omitted.len() as u64,
            ..FilterCounts::default()
        };
        let job = JobId::new(1);
        let plan = Plan::default().with_filter_counts(counts);
        journal
            .submitted_plan(job, &spec, &plan)
            .expect("filtered plan");
        let limit = Some(crate::MIN_TRANSFER_SPEED_LIMIT);
        journal.job_speed_limit(job, limit).expect("new limit");
        journal
            .terminal(job, JobState::Completed, None)
            .expect("settle job");
        assert!(journal.compact().expect("compact completed job"));
        let retired = replay(&path).expect("replay").jobs.pop().expect("job");
        assert!(retired.retired.is_some());
        assert_eq!(
            retired.transfer_options.filter,
            spec.transfer_options.filter
        );
        assert_eq!(retired.transfer_options.speed_limit, limit);
        assert_eq!(retired.filter_counts, Some(counts));
    }

    #[test]
    fn item_progress_handles_large_out_of_order_batch_and_duplicates() {
        let mut progress = ItemProgress {
            batched: true,
            ..ItemProgress::default()
        };
        let n = 4096usize;
        for i in 0..n {
            progress.push_in_flight(
                i,
                VPath::parse(&format!("/f_{i:04}.txt")).expect("vpath"),
                format!("tag-{i}"),
            );
        }
        // Re-start index 7 under a fresh tag (duplicate index preserves older tag when finished once).
        progress.push_in_flight(
            7,
            VPath::parse("/f_0007.txt").expect("vpath"),
            "tag-7-v2".into(),
        );

        let mut cursor = 0usize;
        // Finish all odd indices except 1, then even indices, out of order.
        for i in (0..n).rev() {
            if i == 1 {
                continue;
            }
            progress.finish(&mut cursor, i, Vec::new());
        }
        assert_eq!(cursor, 1);
        let remaining = progress.take_in_flight();
        assert_eq!(remaining.len(), 2);
        assert_eq!(remaining[0].0, 1);
        assert_eq!(remaining[0].2, "tag-1");
        assert_eq!(remaining[1].0, 7);
        assert_eq!(remaining[1].2, "tag-7");
    }

    #[test]
    fn delete_and_trash_children_round_trip_compact_and_require_format_19() {
        let dir = tempfile::tempdir().expect("queue directory");
        let path = dir.path().join("queue");
        let mut journal = Journal::open(&path).expect("journal");

        let parent = VPath::parse("/bulk").expect("parent");
        let names: std::sync::Arc<[quickthorn_vfs::VfsName]> = vec![
            quickthorn_vfs::VfsName::from("a.txt"),
            quickthorn_vfs::VfsName::from("b.txt"),
        ]
        .into();

        let del_spec = JobSpec::new(
            JobRequest::DeleteChildren {
                parent: parent.clone(),
                names: names.clone(),
                recursive: true,
            },
            ConflictPolicy::Fail,
        );
        let trash_spec = JobSpec::new(
            JobRequest::TrashChildren {
                parent: parent.clone(),
                names: names.clone(),
            },
            ConflictPolicy::Fail,
        );

        let prepared_del = Journal::prepare_submission(JobId::new(1), &del_spec).expect("prepare");
        assert_eq!(prepared_del.required_format, DELETE_CHILDREN_FORMAT_VERSION);
        let prepared_trash =
            Journal::prepare_submission(JobId::new(2), &trash_spec).expect("prepare");
        assert_eq!(
            prepared_trash.required_format,
            DELETE_CHILDREN_FORMAT_VERSION
        );

        journal
            .submit_prepared(prepared_del)
            .expect("submit delete children");
        journal
            .submit_prepared(prepared_trash)
            .expect("submit trash children");

        let recovered = replay(&path).expect("replay format 19");
        assert_eq!(recovered.jobs.len(), 2);
        assert_eq!(recovered.jobs[0].request, del_spec.request);
        assert_eq!(recovered.jobs[1].request, trash_spec.request);

        // Compaction trims both retired requests to one representative leaf and original count.
        journal
            .terminal(JobId::new(1), JobState::Completed, None)
            .expect("settle 1");
        journal
            .terminal(JobId::new(2), JobState::Completed, None)
            .expect("settle 2");
        assert!(journal.compact().expect("compact"));
        let compacted = replay(&path).expect("replay compacted");
        assert_eq!(compacted.jobs.len(), 2);
        assert!(matches!(
            &compacted.jobs[0].request,
            JobRequest::DeleteChildren { names, .. } if names.len() == 1
        ));
        assert!(matches!(
            &compacted.jobs[1].request,
            JobRequest::TrashChildren { names, .. } if names.len() == 1
        ));

        // Format < 19 must reject DeleteChildren / TrashChildren records.
        let bad_path = dir.path().join("bad-queue");
        let raw = format!(
            "{{\"Version\":18}}\n{}",
            String::from_utf8(
                Journal::prepare_submission(JobId::new(3), &del_spec)
                    .expect("prepare")
                    .line
            )
            .expect("utf8")
        );
        std::fs::write(&bad_path, raw).expect("write bad journal");
        let err = replay(&bad_path).expect_err("format 18 must reject DeleteChildren");
        assert!(
            err.to_string().contains("format 19"),
            "unexpected error: {err}"
        );
    }
}
