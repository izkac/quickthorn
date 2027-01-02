//! Undo order and observation under a parallel batch — task 5.4 of
//! `copy-engine-throughput` (operation-engine: "Small independent items run
//! in parallel within a job" — "Undo of a parallel copy reverses
//! leaf-first"; queue-persistence: "Items completed out of order are not
//! redone").
//!
//! Completion order is forced out of index order with per-path hang gates, so
//! a receipt that recorded effects in completion order — rather than item
//! order — is visible every run, not only when the scheduler happens to
//! interleave. The width-one run of the same job is the oracle.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use crate::parallel_support;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use parallel_support::{
    content, effect_shapes, eventually, expected_batches, file_rows, open_engine, read_journal,
    tree, vp,
};
use quickthorn_api::JobId;
use quickthorn_ops::{
    scan, ConflictPolicy, Engine, FileOutcomeRow, JobRequest, JobSpec, JobState, UndoEffect,
};
use quickthorn_testkit::{FakeVfs, FaultRule, HangGate, OpKind};
use quickthorn_vfs::{VPath, VfsProvider};
use tempfile::TempDir;

const WIDTH: usize = 4;
const WAIT: Duration = Duration::from_secs(10);

/// `/src/t` with loose files and one subdirectory of files.
fn small_tree(width: usize) -> Arc<FakeVfs> {
    let mut builder = FakeVfs::builder()
        .dir("/src")
        .dir("/src/t")
        .dir("/src/t/sub")
        .dir("/dst")
        .parallel_items(width);
    for file in (1..=5)
        .map(|n| format!("/src/t/f{n}.txt"))
        .chain((1..=4).map(|n| format!("/src/t/sub/g{n}.txt")))
    {
        builder = builder.file_with_content(&file, content(&file));
    }
    Arc::new(builder.build())
}

fn copy_t() -> JobSpec {
    JobSpec::new(
        JobRequest::Copy {
            sources: vec![vp("/src/t")],
            destination: vp("/dst"),
        },
        ConflictPolicy::Fail,
    )
}

fn items_done(engine: &Engine, id: JobId) -> u64 {
    engine.job(id).expect("job").progress.items_done
}

/// What an uninterrupted width-one run of `copy_t` records.
struct Oracle {
    effects: Vec<(String, String)>,
    rows: Vec<FileOutcomeRow>,
    tree: std::collections::BTreeMap<String, Option<Vec<u8>>>,
}

fn width_one_oracle() -> Oracle {
    let vfs = small_tree(1);
    let dir = TempDir::new().expect("tempdir");
    let engine = open_engine(Arc::clone(&vfs) as Arc<_>, &dir.path().join("q.jsonl"));
    let id = engine.submit(copy_t()).expect("submit");
    assert_eq!(engine.wait(id), Some(JobState::Completed));
    Oracle {
        effects: effect_shapes(engine.undo_facts(id).expect("facts").effects()),
        rows: file_rows(&engine, id),
        tree: tree(&*vfs, &vp("/dst")),
    }
}

/// Every created file's effect must come after the effect that created its
/// directory, so walking the receipt backwards removes the file first.
fn assert_leaf_first(effects: &[UndoEffect]) {
    let shapes = effect_shapes(effects);
    for (position, (_, path)) in shapes.iter().enumerate() {
        let parent = VPath::parse(path).expect("path");
        let segments = parent.segments();
        let parent = VPath::from_segments(segments[..segments.len() - 1].to_vec()).display();
        if let Some(dir_position) = shapes.iter().position(|(_, p)| *p == parent) {
            assert!(
                dir_position < position,
                "{path} would be undone after its directory {parent}: {shapes:?}"
            );
        }
    }
}

fn undo_everything(engine: &Engine, vfs: &FakeVfs) {
    let undo = engine.submit_undo().expect("submit undo");
    assert_eq!(engine.wait(undo), Some(JobState::Completed));
    assert!(
        vfs.metadata(&vp("/dst/t")).is_err(),
        "undo removed the whole copied tree: {:?}",
        tree(vfs, &vp("/dst"))
    );
}

/// "Undo of a parallel copy reverses leaf-first", with the receipt and the
/// per-file rows equal to the width-one run's although the batch completed
/// out of order.
#[test]
fn undo_of_a_parallel_tree_copy_reverses_leaf_first_and_matches_the_width_one_receipt() {
    let oracle = width_one_oracle();
    let vfs = small_tree(WIDTH);
    let plan = scan(&*vfs, &copy_t()).expect("plan").items().to_vec();
    let first_batch = expected_batches(&plan)
        .into_iter()
        .next()
        .expect("the tree has a batch");
    // Hold the batch's lowest item until every other item of the batch has
    // settled: the batch then completes in anything but index order.
    let held = plan[first_batch[0]].target().clone();
    let (hold, gate) = FaultRule::hang(OpKind::Write);
    vfs.schedule(hold.on_path(&held));
    let dir = TempDir::new().expect("tempdir");
    let engine = open_engine(Arc::clone(&vfs) as Arc<_>, &dir.path().join("q.jsonl"));
    let id = engine.submit(copy_t()).expect("submit");

    let before_batch = first_batch[0] as u64;
    assert!(gate.wait_until_waiting(1, WAIT));
    let others_settled = eventually(WAIT, || {
        items_done(&engine, id) == before_batch + first_batch.len() as u64 - 1
    });
    gate.release();
    assert!(
        others_settled,
        "every other item of the batch settled first"
    );
    assert_eq!(engine.wait(id), Some(JobState::Completed));

    let effects = engine.undo_facts(id).expect("facts").effects().to_vec();
    assert_eq!(
        effect_shapes(&effects),
        oracle.effects,
        "receipt in item order"
    );
    assert_eq!(file_rows(&engine, id), oracle.rows, "rows in item order");
    assert_eq!(tree(&*vfs, &vp("/dst")), oracle.tree);
    assert_leaf_first(&effects);
    undo_everything(&engine, &vfs);
}

/// Hold `path`'s write open until released.
fn hold(vfs: &FakeVfs, path: &VPath) -> HangGate {
    let (rule, gate) = FaultRule::hang(OpKind::Write);
    vfs.schedule(rule.on_path(path));
    gate
}

/// A batch that stopped with its first and third items finished — out of
/// order — four interrupted and the rest never started, whose queue is then
/// reopened by a new engine and resumed: the recovered effects and the
/// resumed ones make one receipt in item order, and undo reverses it
/// leaf-first.
#[test]
fn undo_after_a_resumed_batch_reverses_leaf_first_in_item_order() {
    let oracle = width_one_oracle();
    let vfs = small_tree(WIDTH);
    let plan = scan(&*vfs, &copy_t()).expect("plan").items().to_vec();
    let batch = expected_batches(&plan)
        .into_iter()
        .next()
        .expect("the tree has a batch");
    assert!(
        batch.len() > WIDTH + 2,
        "some items must still be waiting when the job pauses"
    );
    let [a, b, c, d, e, f] = [0, 1, 2, 3, 4, 5].map(|n| batch[n]);
    let gate_a = hold(&vfs, plan[a].target());
    let gate_b = hold(&vfs, plan[b].target());
    let gate_d = hold(&vfs, plan[d].target());
    // `e` is taken by the worker `c` frees; held so it cannot finish either.
    let gate_e = hold(&vfs, plan[e].target());
    // Likewise `f`, by the worker `a` frees.
    let gate_f = hold(&vfs, plan[f].target());
    let dir = TempDir::new().expect("tempdir");
    let journal = dir.path().join("q.jsonl");
    let id = {
        let engine = open_engine(Arc::clone(&vfs) as Arc<_>, &journal);
        let id = engine.submit(copy_t()).expect("submit");
        let before = a as u64;
        for gate in [&gate_a, &gate_b, &gate_d] {
            assert!(gate.wait_until_waiting(1, WAIT));
        }
        // `c` finishes first, then `a`; `b`, `d`, `e` and `f` are still held.
        assert!(eventually(WAIT, || items_done(&engine, id) == before + 1));
        assert!(gate_e.wait_until_waiting(1, WAIT));
        gate_a.release();
        assert!(eventually(WAIT, || items_done(&engine, id) == before + 2));
        assert!(gate_f.wait_until_waiting(1, WAIT));
        engine.pause(id).expect("pause");
        for gate in [&gate_b, &gate_d, &gate_e, &gate_f] {
            gate.release();
        }
        assert_eq!(engine.wait(id), Some(JobState::Paused));
        id
    };
    let unfinished: Vec<usize> = batch
        .iter()
        .copied()
        .filter(|n| ![a, c].contains(n))
        .collect();
    assert_stopped_batch(&journal, id, &batch, &[c, a], &unfinished);
    for n in unfinished {
        assert!(
            vfs.metadata(plan[n].target()).is_err(),
            "item {n} is unfinished"
        );
    }

    let engine = open_engine(Arc::clone(&vfs) as Arc<_>, &journal);
    engine.resume_recovered();
    assert_eq!(engine.wait(id), Some(JobState::Completed));
    assert_eq!(tree(&*vfs, &vp("/dst")), oracle.tree);

    let effects = engine.undo_facts(id).expect("facts").effects().to_vec();
    assert_eq!(
        effect_shapes(&effects),
        oracle.effects,
        "recovered and resumed effects merge in item order"
    );
    assert_leaf_first(&effects);
    undo_everything(&engine, &vfs);
}

/// The journal the stopped engine left: one batch record covering `batch`,
/// `finished` recorded complete in that order, `unfinished` not at all.
fn assert_stopped_batch(
    journal: &Path,
    id: JobId,
    batch: &[usize],
    finished: &[usize],
    unfinished: &[usize],
) {
    let view = read_journal(journal, id);
    assert_eq!(view.batch_indices().first().map(Vec::as_slice), Some(batch));
    let order: Vec<usize> = view
        .finished
        .iter()
        .map(|(_, index)| *index)
        .filter(|index| batch.contains(index))
        .collect();
    assert_eq!(order, finished.to_vec(), "finished out of index order");
    for &n in unfinished {
        assert_eq!(view.finish_count(n), 0, "item {n} never finished");
    }
}

/// "`current_item` = most recently started in-flight item": while a batch
/// drains, observation never names an item that already finished, and
/// names nothing once the job is done.
#[test]
fn observation_never_names_a_finished_batch_item_as_current() {
    let vfs = small_tree(WIDTH);
    let plan = scan(&*vfs, &copy_t()).expect("plan").items().to_vec();
    let batch = expected_batches(&plan)
        .into_iter()
        .next()
        .expect("the tree has a batch");
    assert!(batch.len() > WIDTH, "more items than workers, so one waits");
    // Every item of the batch is held; only `WIDTH` are in flight at once.
    let gates: Vec<(usize, HangGate)> = batch
        .iter()
        .map(|&n| (n, hold(&vfs, plan[n].target())))
        .collect();
    let dir = TempDir::new().expect("tempdir");
    let engine = open_engine(Arc::clone(&vfs) as Arc<_>, &dir.path().join("q.jsonl"));
    let id = engine.submit(copy_t()).expect("submit");
    assert!(
        eventually(WAIT, || gates
            .iter()
            .filter(|(_, gate)| gate.waiting() == 1)
            .count()
            == WIDTH),
        "a full batch in flight"
    );

    // Unfinished batch items; the one named current must always be among
    // them (and in flight, since it is the most recently started).
    let mut running: BTreeSet<String> = batch.iter().map(|&n| plan[n].target().display()).collect();
    let mut done = items_done(&engine, id);
    while !running.is_empty() {
        // A worker takes its next item a moment before that item is named, so
        // right after a finish there may briefly be nothing to name.
        let mut named = None;
        assert!(
            eventually(WAIT, || {
                named = engine.observation(id).expect("observation").current_item;
                named.is_some()
            }),
            "items are left ({running:?}), so one must be named current"
        );
        let current = named.expect("just seen");
        assert!(
            running.contains(&current.path),
            "{} is named current but already finished ({running:?})",
            current.path
        );
        let (_, gate) = gates
            .iter()
            .find(|(n, _)| plan[*n].target().display() == current.path)
            .expect("gate of the current item");
        // It is named current a moment before its worker reaches the gate.
        assert!(
            eventually(WAIT, || gate.waiting() == 1),
            "{} is current but not in flight",
            current.path
        );
        // Finish the one named current: the name must move to another item
        // still in flight, never stay on the finished one.
        gate.release();
        assert!(eventually(WAIT, || items_done(&engine, id) > done));
        done = items_done(&engine, id);
        running.remove(&current.path);
        if let Some(named) = engine.observation(id).expect("observation").current_item {
            assert_ne!(named.path, current.path, "a finished item is still current");
        }
    }
    assert_eq!(engine.wait(id), Some(JobState::Completed));
    assert_eq!(
        engine.observation(id).expect("observation").current_item,
        None
    );
}
