//! Read-only deletion crosses the boundary as data (frontend-api spec,
//! change `delete-read-only-and-share-trash`).

use quickthorn_api::{
    Command, DecisionAvailability, JobId, JobSubmission, ParkedDecisions, ReadOnlyDecision,
    ReadOnlyDecisions, ReadOnlyPolicy, ReadOnlyQuestion, VPathRepr,
};
use serde_json::json;

#[test]
fn read_only_answer_without_apply_to_all_means_this_item() {
    let decoded: Command = serde_json::from_value(json!({
        "ResolveReadOnly": { "job": 3, "decision": "Skip" }
    }))
    .expect("answer without apply_to_all deserializes");

    assert_eq!(
        decoded,
        Command::ResolveReadOnly {
            job: JobId::new(3),
            decision: ReadOnlyDecision::Skip,
            apply_to_all: false,
            expected_generation: None,
        }
    );
}

#[test]
fn read_only_answer_round_trips_with_apply_to_all_and_generation() {
    let answer = Command::ResolveReadOnly {
        job: JobId::new(4),
        decision: ReadOnlyDecision::Delete,
        apply_to_all: true,
        expected_generation: Some(9),
    };

    let encoded = serde_json::to_value(&answer).expect("answer serializes");
    assert_eq!(
        encoded,
        json!({ "ResolveReadOnly": {
            "job": 4, "decision": "Delete", "apply_to_all": true, "expected_generation": 9
        } })
    );
    assert_eq!(
        serde_json::from_value::<Command>(encoded).expect("answer deserializes"),
        answer
    );
}

#[test]
fn read_only_policy_omitted_from_delete_means_fail() {
    let legacy = json!({ "Delete": { "targets": ["/work/report.txt"], "recursive": true } });

    let decoded: JobSubmission =
        serde_json::from_value(legacy.clone()).expect("legacy delete deserializes");
    assert_eq!(
        decoded,
        JobSubmission::Delete {
            targets: vec![VPathRepr::new("/work/report.txt")],
            recursive: true,
            read_only: ReadOnlyPolicy::Fail,
        }
    );
    assert_eq!(ReadOnlyPolicy::default(), ReadOnlyPolicy::Fail);
    assert_eq!(
        serde_json::to_value(&decoded).expect("default delete serializes"),
        legacy,
        "the default policy serializes exactly as before"
    );
}

#[test]
fn read_only_policy_round_trips_every_non_default_value() {
    for (policy, name) in [
        (ReadOnlyPolicy::Ask, "Ask"),
        (ReadOnlyPolicy::Delete, "Delete"),
        (ReadOnlyPolicy::Skip, "Skip"),
    ] {
        let submission = JobSubmission::Delete {
            targets: vec![VPathRepr::new("/work/locked")],
            recursive: false,
            read_only: policy,
        };
        let encoded = serde_json::to_value(&submission).expect("delete serializes");
        assert_eq!(encoded["Delete"]["read_only"], json!(name));
        assert_eq!(
            serde_json::from_value::<JobSubmission>(encoded).expect("delete deserializes"),
            submission
        );
    }
}

#[test]
fn read_only_question_names_the_item_kind_and_answer_availability() {
    let question = ParkedDecisions::ReadOnly(ReadOnlyQuestion {
        path: VPathRepr::new("/work/archive"),
        is_dir: true,
        decisions: ReadOnlyDecisions {
            delete: DecisionAvailability::Available,
            skip: DecisionAvailability::Unavailable {
                reason: "nothing left to skip".to_owned(),
            },
        },
    });

    let encoded = serde_json::to_value(&question).expect("question serializes");
    assert_eq!(
        encoded,
        json!({ "ReadOnly": {
            "path": "/work/archive",
            "is_dir": true,
            "decisions": {
                "delete": "Available",
                "skip": { "Unavailable": { "reason": "nothing left to skip" } }
            }
        } })
    );
    assert_eq!(
        serde_json::from_value::<ParkedDecisions>(encoded).expect("question deserializes"),
        question
    );
}
