//! Shared API answers and confirmed submission execute through production dispatch.
#![allow(clippy::expect_used, clippy::panic)]
use quickthorn_api::{Command, Query};
use quickthorn_core::{
    build_registry, default_keymap, handle_command, handle_query, PaneSide, Workspace,
};
use quickthorn_testkit::FakeVfs;
use quickthorn_vfs::{MountTable, VPath, VfsProvider};
use serde_json::{json, Value};
use std::sync::Arc;

fn path(s: &str) -> VPath {
    VPath::parse(s).expect("fixture path")
}
fn fixture(
    directory: bool,
) -> (
    Workspace,
    Arc<FakeVfs>,
    Arc<quickthorn_ops::Engine>,
    tempfile::TempDir,
) {
    let b = FakeVfs::builder().dir("/src").dir("/out");
    let vfs = Arc::new(
        if directory {
            b.dir("/src/tree")
                .file_with_content("/src/tree/leaf", b"tree bytes")
        } else {
            b.file_with_content("/src/a", b"actual bytes")
        }
        .build(),
    );
    let mut mounts = MountTable::new();
    mounts.mount(VPath::root(), vfs.clone());
    let mut ws = Workspace::new(mounts, path("/src"), path("/out")).expect("workspace");
    while !ws
        .column(PaneSide::Left)
        .active()
        .file()
        .expect("file")
        .session()
        .is_complete()
    {
        std::thread::yield_now();
    }
    ws.select_all().expect("selection");
    let tmp = tempfile::tempdir().expect("queue");
    let engine = Arc::new(
        quickthorn_ops::Engine::open_with_provider_identity(
            vfs.clone(),
            quickthorn_ops::ProviderIdentity::new("fake:transfer-commands"),
            quickthorn_ops::Journal::open(tmp.path().join("queue.jsonl")).expect("journal"),
            ws.job_event_sink(),
        )
        .expect("engine"),
    );
    ws.attach_engine(engine.clone());
    (ws, vfs, engine, tmp)
}
fn query(ws: &mut Workspace, q: Value) -> Value {
    serde_json::to_value(
        handle_query(
            Some(ws),
            &build_registry().expect("registry"),
            &default_keymap().expect("keymap"),
            serde_json::from_value::<Query>(q).expect("query"),
        )
        .expect("query runs"),
    )
    .expect("serialized")
}
fn command(
    ws: &mut Workspace,
    c: Value,
) -> Result<Option<quickthorn_api::QueryResult>, quickthorn_api::ApiError> {
    handle_command(
        ws,
        &build_registry().expect("registry"),
        serde_json::from_value::<Command>(c).expect("command exists"),
    )
}
fn settle(
    engine: &quickthorn_ops::Engine,
    id: quickthorn_api::JobId,
) -> quickthorn_ops::JobSummary {
    for _ in quickthorn_testkit::tries() {
        let j = engine.job(id).expect("job");
        if j.state.is_terminal() || j.state == quickthorn_api::JobState::AwaitingDecision {
            return j;
        }
        std::thread::yield_now();
    }
    panic!("worker did not settle")
}
#[test]
fn confirmed_copy_move_use_one_exact_job_and_consume_capture() {
    for (operation, directory, destination, interpretation) in [
        ("Copy", false, "/out/renamed", "ExactPath"),
        ("Move", false, "/out/moved", "ExactPath"),
        ("Copy", true, "/out/newtree", "ExactPath"),
        ("Move", true, "/out/newtree", "ExactPath"),
        ("Copy", false, "/out", "Directory"),
        ("Move", true, "/out", "Directory"),
    ] {
        let (mut ws, vfs, engine, _tmp) = fixture(directory);
        let draft = query(&mut ws, json!({"PrepareTransfer":{"operation":operation}}))
            ["TransferDraft"]
            .clone();
        let c = json!({"ConfirmTransfer":{"capture":draft["capture"],"destination":destination,"interpretation":interpretation}});
        let result =
            serde_json::to_value(command(&mut ws, c.clone()).expect("confirm")).expect("result");
        let id = quickthorn_api::JobId::new(
            result["TransferConfirmation"]["job"]
                .as_u64()
                .expect("real queued job"),
        );
        let j = settle(&engine, id);
        assert_eq!(j.verb, operation.to_ascii_lowercase());
        assert_eq!(j.state, quickthorn_api::JobState::Completed);
        let reports = ws.reconcile_completed_operations();
        assert_eq!(
            reports.len(),
            1,
            "{operation} {interpretation} without preview still captures its mark"
        );
        assert_eq!(reports[0].cleared, 1);
        let target = if interpretation == "Directory" {
            format!(
                "{destination}/{}",
                if directory { "tree/leaf" } else { "a" }
            )
        } else if directory {
            format!("{destination}/leaf")
        } else {
            destination.into()
        };
        let bytes = vfs
            .read(&path(&target))
            .expect("actual destination")
            .read_to_end()
            .expect("bytes");
        assert_eq!(
            bytes,
            if directory {
                b"tree bytes".as_slice()
            } else {
                b"actual bytes".as_slice()
            }
        );
        if operation == "Move" {
            assert!(vfs
                .metadata(&path(if directory { "/src/tree" } else { "/src/a" }))
                .is_err());
        }
        let again =
            serde_json::to_value(command(&mut ws, c).expect("stale refusal")).expect("result");
        assert_eq!(
            again["TransferConfirmation"]["validation"]["refusal"],
            "StaleCapture"
        );
        assert_eq!(engine.jobs().len(), 1);
    }
}
/// Total Commander's Shift+F5: the proposal is the item's own path, which is
/// refused as it stands and copies under any new name beside it.
#[test]
fn same_folder_copy_proposes_the_source_and_takes_a_new_name() {
    let (mut ws, vfs, engine, _tmp) = fixture(false);
    let draft = query(
        &mut ws,
        json!({"PrepareTransfer":{"operation":"Copy","same_folder":true}}),
    )["TransferDraft"]
        .clone();
    assert_eq!(draft["destination"], "/src/a");
    let confirm = |destination: &str| json!({"ConfirmTransfer":{"capture":draft["capture"],"destination":destination,"interpretation":"ExactPath"}});
    let same = serde_json::to_value(command(&mut ws, confirm("/src/a")).expect("typed refusal"))
        .expect("result");
    assert_eq!(
        same["TransferConfirmation"]["validation"]["refusal"],
        "SameSource"
    );
    let result = serde_json::to_value(command(&mut ws, confirm("/src/b")).expect("confirm"))
        .expect("result");
    let id =
        quickthorn_api::JobId::new(result["TransferConfirmation"]["job"].as_u64().expect("job"));
    assert_eq!(
        settle(&engine, id).state,
        quickthorn_api::JobState::Completed
    );
    for name in ["/src/a", "/src/b"] {
        assert!(vfs.metadata(&path(name)).is_ok(), "{name}");
    }
}

#[test]
fn confirmation_refuses_changed_interpretation_invalid_and_released_without_jobs() {
    let (mut ws, _, engine, _tmp) = fixture(false);
    let draft =
        query(&mut ws, json!({"PrepareTransfer":{"operation":"Copy"}}))["TransferDraft"].clone();
    for (destination, interpretation) in [("/out", "ExactPath"), ("/missing/", "Directory")] {
        let r=serde_json::to_value(command(&mut ws,json!({"ConfirmTransfer":{"capture":draft["capture"],"destination":destination,"interpretation":interpretation}})).expect("typed refusal")).expect("result");
        assert!(r["TransferConfirmation"]["job"].is_null());
        assert!(!r["TransferConfirmation"]["validation"]["refusal"].is_null());
    }
    query(
        &mut ws,
        json!({"ReleaseTransfer":{"capture":draft["capture"]}}),
    );
    command(&mut ws,json!({"ConfirmTransfer":{"capture":draft["capture"],"destination":"/out/new","interpretation":"ExactPath"}})).expect("released refuses");
    assert!(engine.jobs().is_empty());
}

#[test]
fn ux_d4_cursor_only_transfer_does_not_invent_captured_marks() {
    let (mut ws, _, engine, _tmp) = fixture(false);
    ws.clear_selection().expect("cursor only");
    ws.cursor_to(1).expect("the file after parent");
    let draft =
        query(&mut ws, json!({"PrepareTransfer":{"operation":"Copy"}}))["TransferDraft"].clone();
    query(
        &mut ws,
        json!({"ValidateTransfer":{"capture":draft["capture"],"destination":"/out"}}),
    );
    let result = serde_json::to_value(command(&mut ws, json!({"ConfirmTransfer":{"capture":draft["capture"],"destination":"/out","interpretation":"Directory"}})).expect("confirm")).expect("result");
    let id =
        quickthorn_api::JobId::new(result["TransferConfirmation"]["job"].as_u64().expect("job"));
    assert_eq!(engine.wait(id), Some(quickthorn_api::JobState::Completed));
    assert!(
        ws.reconcile_completed_operations().is_empty(),
        "a cursor-only copy has no marks or cursor landing to reconcile"
    );
}

#[test]
fn ux_d4_bounded_copy_capture_reconciles_a_root_destination() {
    let (mut ws, vfs, engine, _tmp) = fixture(false);
    ws.navigate(PaneSide::Right, path("/"))
        .expect("inactive root");
    let draft = ws
        .prepare_transfer(quickthorn_api::TransferOperation::Copy)
        .expect("capture");
    let outcome = ws
        .prepare_transfer_validation(draft.capture, "/".into())
        .perform();
    assert!(ws.finish_transfer_validation(outcome).refusal.is_none());
    let prepared = ws
        .prepare_transfer_confirmation(draft.capture, "/".into(), None)
        .expect("confirmation");
    let job = ws
        .finish_transfer_confirmation(
            prepared.perform(),
            quickthorn_api::TransferInterpretation::Directory,
        )
        .expect("accepted")
        .job
        .expect("job");
    assert_eq!(engine.wait(job), Some(quickthorn_api::JobState::Completed));
    assert_eq!(
        vfs.read(&path("/a"))
            .expect("target")
            .read_to_end()
            .expect("bytes"),
        b"actual bytes"
    );
    assert_eq!(ws.reconcile_completed_operations()[0].cleared, 1);
}

#[test]
fn ux_d4_large_move_keeps_cursor_continuity_outside_the_mark_capture_cap() {
    let mut builder = FakeVfs::builder().dir("/src").dir("/out");
    for index in 0..4097 {
        builder = builder.file(&format!("/src/f{index:04}"), 0);
    }
    let vfs = Arc::new(builder.build());
    let mut mounts = MountTable::new();
    mounts.mount(VPath::root(), vfs.clone());
    let mut ws = Workspace::new(mounts, path("/src"), path("/out")).expect("workspace");
    while !ws
        .column(PaneSide::Left)
        .active()
        .file()
        .expect("file")
        .session()
        .is_complete()
    {
        std::thread::yield_now();
    }
    ws.select_all().expect("marks");
    let file = ws.column(PaneSide::Left).active().file().expect("file");
    let cursor = *file.session().view_ids().last().expect("last chosen slot");
    let position = file.session().position_of(cursor).expect("listed");
    assert!(file.query_window(0, 1).has_parent_entry);
    ws.cursor_to(position + 1).expect("chosen moved cursor");
    let dir = tempfile::tempdir().expect("queue");
    let engine = Arc::new(
        quickthorn_ops::Engine::open_with_provider_identity(
            vfs,
            quickthorn_ops::ProviderIdentity::new("fake:large-transfer"),
            quickthorn_ops::Journal::open(dir.path().join("queue.jsonl")).expect("journal"),
            ws.job_event_sink(),
        )
        .expect("engine"),
    );
    ws.attach_engine(engine.clone());
    let draft = ws
        .prepare_transfer(quickthorn_api::TransferOperation::Move)
        .expect("capture");
    let outcome = ws
        .prepare_transfer_validation(draft.capture, "/out".into())
        .perform();
    assert!(ws.finish_transfer_validation(outcome).refusal.is_none());
    let prepared = ws
        .prepare_transfer_confirmation(draft.capture, "/out".into(), None)
        .expect("confirm");
    let id = ws
        .finish_transfer_confirmation(
            prepared.perform(),
            quickthorn_api::TransferInterpretation::Directory,
        )
        .expect("accepted")
        .job
        .expect("job");
    assert_eq!(engine.wait(id), Some(quickthorn_api::JobState::Completed));
    let reports = ws.reconcile_completed_operations();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].cleared, 4096);
    assert!(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .selection()
            .contains(&cursor),
        "the cursor's source must be outside the retained mark cap"
    );
    // A settled bulk job rescans its folder in the background, so the cursor's
    // row may or may not be gone yet. Either way the cursor was captured.
    assert!(
        matches!(
            reports[0].cursor_outcome,
            quickthorn_core::CursorReconciliation::Waiting
                | quickthorn_core::CursorReconciliation::EmptyListing
        ),
        "the moved cursor must be captured: {:?}",
        reports[0].cursor_outcome
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        ws.reconcile_completed_operations();
        let file = ws.column(PaneSide::Left).active().file().expect("file");
        if file.cursor().is_none() {
            assert!(file.session().view_ids().is_empty());
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the cursor must leave the moved row"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
#[test]
fn named_api_answer_uses_displayed_generation_and_reparks_occupied_name() {
    let (mut ws, vfs, engine, _tmp) = fixture(false);
    let create = |p: &str| {
        let mut w = vfs
            .write(&path(p), quickthorn_vfs::WriteOptions::default())
            .expect("fixture write");
        w.write_all(b"occupant").expect("fixture bytes");
        w.finish().expect("fixture publish");
    };
    create("/out/a");
    create("/out/b");
    let r=command(&mut ws,json!({"SubmitJob":{"submission":{"Copy":{"sources":["/src/a"],"destination":"/out"}},"conflict":"Ask","error":"Ask"}})).expect("submit");
    let Some(quickthorn_api::QueryResult::JobQueued(id)) = r else {
        panic!("job")
    };
    let j = settle(&engine, id);
    let info = query(&mut ws, json!({"Job":{"job":id}}))["Job"].clone();
    assert_eq!(info["decisions"]["Collision"]["supplied_name"], "Available");
    assert!(info["parked_failure"].is_null());
    let answer = |generation, name: &str| json!({"ResolveConflictNamed":{"job":id,"name":name,"expected_generation":generation}});
    assert!(command(&mut ws, answer(j.generation + 1, "free")).is_err());
    assert_eq!(engine.job(id).expect("unchanged").generation, j.generation);
    command(&mut ws, answer(j.generation, "b")).expect("named answer");
    let second = settle(&engine, id);
    assert_eq!(second.state, quickthorn_api::JobState::AwaitingDecision);
    assert_eq!(second.parked_on.expect("collision").target, "/out/b");
    command(&mut ws, answer(second.generation, "final")).expect("fresh answer");
    assert_eq!(
        settle(&engine, id).state,
        quickthorn_api::JobState::Completed,
        "{:?}",
        engine.failures(id, 0, 10)
    );
    assert!(vfs.metadata(&path("/out/final")).is_ok());
    for (name, expected) in [
        ("/out/a", b"occupant".as_slice()),
        ("/out/b", b"occupant".as_slice()),
        ("/out/final", b"actual bytes".as_slice()),
        ("/src/a", b"actual bytes".as_slice()),
    ] {
        assert_eq!(
            vfs.read(&path(name))
                .expect("retained content")
                .read_to_end()
                .expect("bytes"),
            expected
        );
    }
}

#[test]
fn failure_api_answers_skip_and_refuses_unsafe_cleanup() {
    use quickthorn_testkit::{FaultRule, OpKind};
    use quickthorn_vfs::VfsError;
    for answer in ["Retry", "Skip"] {
        let (mut ws, vfs, engine, tmp) = fixture(false);
        // A planned missing source is a scan failure, whose Retry is unavailable.
        let id = engine
            .submit(
                quickthorn_ops::JobSpec::new(
                    quickthorn_ops::JobRequest::Copy {
                        sources: vec![path("/src/missing")],
                        destination: path("/out"),
                    },
                    quickthorn_api::ConflictPolicy::Ask,
                )
                .with_error_policy(quickthorn_api::ErrorPolicy::Ask),
            )
            .expect("job");
        let j = settle(&engine, id);
        let info = query(&mut ws, json!({"Job":{"job":id}}))["Job"].clone();
        assert!(info["parked_on"].is_null());
        assert_eq!(info["parked_failure"]["origin"], "Scan");
        assert_eq!(info["failure_count"], 0);
        assert_eq!(info["pending_failure_count"], 1);
        let before = std::fs::read(tmp.path().join("queue.jsonl")).expect("journal");
        assert!(command(&mut ws,json!({"ResolveFailure":{"job":id,"decision":"Retry","expected_generation":j.generation}})).is_err());
        assert_eq!(
            before,
            std::fs::read(tmp.path().join("queue.jsonl")).expect("unchanged")
        );
        command(&mut ws,json!({"ResolveFailure":{"job":id,"decision":"Skip","expected_generation":j.generation}})).expect("skip scan");
        assert_eq!(settle(&engine, id).failure_count, 1);

        vfs.schedule(
            FaultRule::fail(
                OpKind::Rename,
                VfsError::CrossDevice {
                    from: "/src/a".into(),
                    to: "/out/a".into(),
                },
            )
            .on_path(&path("/src/a")),
        );
        vfs.schedule(
            FaultRule::fail(
                OpKind::Delete,
                VfsError::Other {
                    message: "cleanup may have mutated".into(),
                },
            )
            .on_path(&path("/src/a")),
        );
        let id = engine
            .submit(
                quickthorn_ops::JobSpec::new(
                    quickthorn_ops::JobRequest::MoveTo {
                        source: path("/src/a"),
                        target: path("/out/moved"),
                    },
                    quickthorn_api::ConflictPolicy::Ask,
                )
                .with_error_policy(quickthorn_api::ErrorPolicy::Ask),
            )
            .expect("move");
        let j = settle(&engine, id);
        let info = query(&mut ws, json!({"Job":{"job":id}}))["Job"].clone();
        assert_eq!(info["parked_failure"]["origin"], "Item");
        assert_eq!(info["parked_failure"]["target"], "/src/a");
        assert!(info["decisions"]["Failure"]["retry"]["Unavailable"]["reason"].is_string());
        assert!(command(
            &mut ws,
            json!({"ResolveConflictNamed":{"job":id,"name":"wrong"}})
        )
        .is_err());
        assert!(command(&mut ws,json!({"ResolveFailure":{"job":id,"decision":"SkipAll","expected_generation":j.generation+1}})).is_err());
        let before = std::fs::read(tmp.path().join("queue.jsonl")).expect("journal");
        assert!(command(&mut ws,json!({"ResolveFailure":{"job":id,"decision":"Retry","expected_generation":j.generation}})).is_err());
        assert_eq!(
            before,
            std::fs::read(tmp.path().join("queue.jsonl")).expect("unchanged")
        );
        command(&mut ws,json!({"ResolveFailure":{"job":id,"decision":if answer=="Retry" {"Abort"}else{"Skip"},"expected_generation":j.generation}})).expect("safe answer");
        let settled = settle(&engine, id);
        assert_eq!(settled.failure_count, 1);
        assert_eq!(
            vfs.read(&path("/out/moved"))
                .expect("landed copy")
                .read_to_end()
                .expect("bytes"),
            b"actual bytes"
        );
        assert!(vfs.metadata(&path("/src/a")).is_ok());
    }
}

struct OneRead {
    inner: Arc<FakeVfs>,
    fail: std::sync::atomic::AtomicBool,
}
impl VfsProvider for OneRead {
    fn capabilities(&self) -> quickthorn_vfs::Capabilities {
        quickthorn_vfs::Capabilities {
            metadata_no_follow: false,
            read_bounded_no_follow: false,
            ..self.inner.capabilities()
        }
    }
    fn list(
        &self,
        p: &VPath,
        o: quickthorn_vfs::ListOptions,
    ) -> quickthorn_vfs::Result<quickthorn_vfs::ListingStream> {
        self.inner.list(p, o)
    }
    fn metadata(&self, p: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::Metadata> {
        self.inner.metadata(p)
    }
    fn read(&self, p: &VPath) -> quickthorn_vfs::Result<quickthorn_vfs::ReadHandle> {
        if self.fail.swap(false, std::sync::atomic::Ordering::AcqRel) {
            return Err(quickthorn_vfs::VfsError::Other {
                message: "one source-open refusal".into(),
            });
        }
        self.inner.read(p)
    }
    fn write(
        &self,
        p: &VPath,
        o: quickthorn_vfs::WriteOptions,
    ) -> quickthorn_vfs::Result<quickthorn_vfs::WriteHandle> {
        self.inner.write(p, o)
    }
}
#[test]
fn failure_api_retry_completes_the_same_item_without_finalizing_a_failure() {
    let (mut ws, vfs, _old, tmp) = fixture(false);
    let engine = Arc::new(
        quickthorn_ops::Engine::open_with_provider_identity(
            Arc::new(OneRead {
                inner: vfs.clone(),
                fail: std::sync::atomic::AtomicBool::new(true),
            }),
            quickthorn_ops::ProviderIdentity::new("fake:read"),
            quickthorn_ops::Journal::open(tmp.path().join("retry.jsonl")).expect("journal"),
            ws.job_event_sink(),
        )
        .expect("engine"),
    );
    ws.attach_engine(engine.clone());
    let Some(quickthorn_api::QueryResult::JobQueued(id))=command(&mut ws,json!({"SubmitJob":{"submission":{"CopyTo":{"source":"/src/a","target":"/out/retried"}},"conflict":"Ask","error":"Ask"}})).expect("submit") else{panic!("job")};
    let parked = settle(&engine, id);
    let info = query(&mut ws, json!({"Job":{"job":id}}))["Job"].clone();
    assert_eq!(info["decisions"]["Failure"]["retry"], "Available");
    assert_eq!(info["failure_count"], 0);
    assert_eq!(info["pending_failure_count"], 1);
    assert_eq!(info["parked_failure"]["source"], "/src/a");
    assert_eq!(info["parked_failure"]["target"], "/out/retried");
    command(&mut ws,json!({"ResolveFailure":{"job":id,"decision":"Retry","expected_generation":parked.generation}})).expect("retry");
    let final_job = settle(&engine, id);
    assert_eq!(final_job.state, quickthorn_api::JobState::Completed);
    assert_eq!(final_job.failure_count, 0);
    assert_eq!(final_job.pending_failure_count, 0);
    assert_eq!(final_job.progress.items_done, 1);
    assert_eq!(final_job.progress.bytes_done, b"actual bytes".len() as u64);
    assert_eq!(
        vfs.read(&path("/out/retried"))
            .expect("landed")
            .read_to_end()
            .expect("bytes"),
        b"actual bytes"
    );
}

#[test]
fn confirmation_outcomes_are_fenced_by_new_edits_release_and_nested_routing() {
    for action in ["edit", "release", "mount"] {
        let (mut ws, _, engine, _tmp) = fixture(false);
        let draft = ws
            .prepare_transfer(quickthorn_api::TransferOperation::Copy)
            .expect("capture");
        let prepared = ws.prepare_transfer_validation(draft.capture, "/out/exact".into());
        let outcome = prepared.perform();
        match action {
            "edit" => {
                let _newer = ws.prepare_transfer_validation(draft.capture, "/out/other".into());
            }
            "release" => ws.release_transfer(draft.capture),
            _ => {
                ws.mounted_provider().mount(
                    path("/src/a"),
                    Arc::new(FakeVfs::builder().file("/x", 1).build()),
                );
            }
        }
        let result = ws
            .finish_transfer_confirmation(
                outcome,
                quickthorn_api::TransferInterpretation::ExactPath,
            )
            .expect("typed refusal");
        assert_eq!(
            result.validation.refusal,
            Some(quickthorn_api::TransferRefusal::StaleCapture)
        );
        assert!(result.job.is_none());
        assert!(engine.jobs().is_empty());
    }
}

#[test]
fn confirmation_uses_raw_captured_source_and_write_time_collision_authority() {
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
    let vfs = Arc::new(
        FakeVfs::builder()
            .dir("/src")
            .dir("/out")
            .file_named("/src", raw.clone(), 5)
            .file_named("/src", raw.to_string_lossy().to_string(), 9)
            .build(),
    );
    let mut mounts = MountTable::new();
    mounts.mount(VPath::root(), vfs.clone());
    let mut ws = Workspace::new(mounts, path("/src"), path("/out")).expect("workspace");
    while !ws
        .column(PaneSide::Left)
        .active()
        .file()
        .expect("file")
        .session()
        .is_complete()
    {
        std::thread::yield_now();
    }
    let entries = vfs.inspect(&path("/src")).expect("entries").published;
    let index = entries
        .iter()
        .position(|e| e.name.as_os_str() == raw.as_os_str())
        .expect("raw index");
    let parent = u64::from(
        ws.column(PaneSide::Left)
            .active()
            .file()
            .expect("file")
            .query_window(0, 1)
            .has_parent_entry,
    );
    ws.cursor_to(index as u64 + parent).expect("cursor");
    let tmp = tempfile::tempdir().expect("queue");
    let engine = Arc::new(
        quickthorn_ops::Engine::open_with_provider_identity(
            vfs.clone(),
            quickthorn_ops::ProviderIdentity::new("fake:raw"),
            quickthorn_ops::Journal::open(tmp.path().join("queue.jsonl")).expect("journal"),
            ws.job_event_sink(),
        )
        .expect("engine"),
    );
    ws.attach_engine(engine.clone());
    let draft = ws
        .prepare_transfer(quickthorn_api::TransferOperation::Copy)
        .expect("capture");
    let outcome = ws
        .prepare_transfer_validation(draft.capture, "/out/raw".into())
        .perform();
    let confirmation = ws
        .finish_transfer_confirmation(outcome, quickthorn_api::TransferInterpretation::ExactPath)
        .expect("confirm");
    let id = confirmation.job.expect("job");
    assert_eq!(
        settle(&engine, id).state,
        quickthorn_api::JobState::Completed
    );
    assert_eq!(
        vfs.read(&path("/out/raw"))
            .expect("output")
            .read_to_end()
            .expect("bytes"),
        vec![0; entries[index].metadata.size as usize]
    );
    let draft = ws
        .prepare_transfer(quickthorn_api::TransferOperation::Copy)
        .expect("capture");
    let outcome = ws
        .prepare_transfer_validation(draft.capture, "/out/race".into())
        .perform();
    let mut writer = vfs
        .write(&path("/out/race"), quickthorn_vfs::WriteOptions::default())
        .expect("competitor");
    writer.write_all(b"competitor bytes").expect("bytes");
    writer.finish().expect("publish");
    let id = ws
        .finish_transfer_confirmation(outcome, quickthorn_api::TransferInterpretation::ExactPath)
        .expect("confirm")
        .job
        .expect("job");
    assert_eq!(
        settle(&engine, id).state,
        quickthorn_api::JobState::AwaitingDecision
    );
    assert_eq!(
        vfs.read(&path("/out/race"))
            .expect("occupant")
            .read_to_end()
            .expect("bytes"),
        b"competitor bytes"
    );
    ws.select_all().expect("both raw entries");
    let draft = ws
        .prepare_transfer(quickthorn_api::TransferOperation::Copy)
        .expect("capture two");
    assert_eq!(draft.count, entries.len() as u64);
    let outcome = ws
        .prepare_transfer_validation(draft.capture, "/out".into())
        .perform();
    let id = ws
        .finish_transfer_confirmation(outcome, quickthorn_api::TransferInterpretation::Directory)
        .expect("confirm directory")
        .job
        .expect("job");
    assert_eq!(
        settle(&engine, id).state,
        quickthorn_api::JobState::Completed,
        "{:?}",
        engine.failures(id, 0, 10)
    );
    for entry in entries {
        let mut target = path("/out");
        target.push(entry.name);
        assert_eq!(
            vfs.read(&target)
                .expect("each captured raw output")
                .read_to_end()
                .expect("bytes")
                .len(),
            entry.metadata.size as usize
        );
    }
}

#[test]
fn a_new_file_never_inherits_the_mark_of_a_deleted_one() {
    let vfs = Arc::new(
        FakeVfs::builder()
            .dir("/out")
            .dir("/src")
            .file("/src/a", 1)
            .file("/src/b", 1)
            .build(),
    );
    let script = vfs.watch_script(&path("/src"));
    let mut mounts = MountTable::new();
    mounts.mount(VPath::root(), vfs.clone());
    let mut ws = Workspace::new(mounts, path("/src"), path("/out")).expect("workspace");
    let names = |ws: &mut Workspace| -> Vec<String> {
        let file = ws.column(PaneSide::Left).active().file().expect("file");
        file.query_window(0, 10)
            .rows
            .iter()
            .map(|r| r.name.clone())
            .filter(|name| name != "..")
            .collect()
    };
    let wait_for = |ws: &mut Workspace, expected: &[&str]| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while names(ws) != expected {
            assert!(std::time::Instant::now() < deadline, "{:?}", names(ws));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    wait_for(&mut ws, &["a", "b"]);
    ws.select_all().expect("marks");

    // Another program deletes `b`, and later creates `c`.
    vfs.delete(&path("/src/b"), quickthorn_vfs::DeleteMode::Single)
        .expect("delete");
    script.emit(quickthorn_vfs::WatchEvent {
        path: path("/src/b"),
        kind: quickthorn_vfs::WatchEventKind::Deleted,
    });
    wait_for(&mut ws, &["a"]);
    let mut c = vfs
        .write(&path("/src/c"), quickthorn_vfs::WriteOptions::default())
        .expect("write");
    c.write_all(b"new").expect("bytes");
    c.finish().expect("publish");
    script.emit(quickthorn_vfs::WatchEvent {
        path: path("/src/c"),
        kind: quickthorn_vfs::WatchEventKind::Created,
    });
    wait_for(&mut ws, &["a", "c"]);

    let tab = ws.column(PaneSide::Left).active().id();
    let summary = query(&mut ws, json!({"SelectionSummary":{"tab":tab.get()}}));
    assert_eq!(
        summary["SelectionSummary"]["selected_count"], 1,
        "only `a` was ever marked"
    );
}
