use chrono::{Duration as ChronoDuration, Utc};
use nulang_ai_core::{
    AgentSession, ArtifactKind, ArtifactRef, Evidence, EvidenceKind, EvidenceStatus, TaskAttempt,
    TaskAttemptExecution, WorkspaceLease,
};
use nulang_ai_local::{SqliteStore, StoreError};
use uuid::Uuid;

fn execution_attempt(
    task_id: Uuid,
    ordinal: u32,
    session_id: Uuid,
    agent_id: &str,
    workspace_id: &str,
    base_revision: &str,
) -> TaskAttempt {
    let mut attempt = TaskAttempt::new(task_id, "physical-worker", 17);
    attempt.execution = Some(TaskAttemptExecution {
        attempt_number: std::num::NonZeroU32::new(ordinal).unwrap(),
        session_id,
        agent_id: agent_id.into(),
        workspace_id: workspace_id.into(),
        workspace_lease_id: None,
        base_revision: base_revision.into(),
        change_set_id: None,
        evidence_ids: vec![],
        failure: None,
        started_at: None,
        heartbeat_at: None,
        completed_at: None,
    });
    attempt
}

#[test]
fn execution_state_roundtrips_through_local_sqlite_store() {
    let tmp = std::env::temp_dir().join(format!("nulang-ai-store-test-{}", Uuid::new_v4()));
    let store = SqliteStore::open(&tmp).unwrap();

    let session = AgentSession::new("project-a", "agent-7", "smart");
    store.upsert_session(&session).unwrap();

    let task_id = Uuid::new_v4();
    let mut attempt = execution_attempt(
        task_id,
        1,
        session.id,
        "agent-7",
        "workspace-42",
        "rev-base",
    );

    let lease = WorkspaceLease::new(
        "project-a",
        "workspace-42",
        attempt.id,
        "rev-base",
        3,
        Some(Utc::now() + ChronoDuration::minutes(10)),
    );
    attempt.execution.as_mut().unwrap().workspace_lease_id = Some(lease.id);

    store.upsert_workspace_lease(&lease).unwrap();
    store.upsert_task_attempt(&attempt).unwrap();

    let artifact = ArtifactRef::new(
        attempt.id,
        ArtifactKind::TestReport,
        "artifact://test-report/123",
        "application/json",
        "blake3:report",
    );
    store.upsert_artifact(&artifact).unwrap();

    let evidence = Evidence::new(
        attempt.id,
        EvidenceKind::Test,
        EvidenceStatus::Passed,
        "focused execution-contract tests passed",
        Some(artifact.id),
    );
    store.upsert_evidence(&evidence).unwrap();

    let loaded_session = store.get_session(session.id).unwrap();
    let loaded_attempt = store.get_task_attempt(attempt.id).unwrap();
    let loaded_lease = store.get_workspace_lease(lease.id).unwrap();
    let artifacts = store.list_artifacts_for_attempt(attempt.id).unwrap();
    let evidence_rows = store.list_evidence_for_attempt(attempt.id).unwrap();

    assert_eq!(loaded_session.agent_id, "agent-7");
    assert_eq!(loaded_attempt.task_id, task_id);
    assert_eq!(
        loaded_attempt
            .execution
            .as_ref()
            .unwrap()
            .workspace_lease_id,
        Some(lease.id)
    );
    assert_eq!(loaded_lease.lease_epoch, 3);
    assert_eq!(artifacts, vec![artifact]);
    assert_eq!(evidence_rows, vec![evidence]);

    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn task_attempt_listing_is_scoped_to_one_task_and_ordered_by_attempt_number() {
    let tmp = std::env::temp_dir().join(format!("nulang-ai-store-test-{}", Uuid::new_v4()));
    let store = SqliteStore::open(&tmp).unwrap();

    let session = AgentSession::new("project-a", "agent-7", "smart");
    store.upsert_session(&session).unwrap();

    let task_id = Uuid::new_v4();
    let other_task_id = Uuid::new_v4();
    let mut attempt_two =
        execution_attempt(task_id, 2, session.id, "agent-7", "workspace-2", "rev-2");
    attempt_two.lease_epoch = 18;
    let attempt_one = execution_attempt(task_id, 1, session.id, "agent-7", "workspace-1", "rev-1");
    let other = execution_attempt(
        other_task_id,
        1,
        session.id,
        "agent-7",
        "workspace-other",
        "rev-other",
    );

    store.upsert_task_attempt(&attempt_two).unwrap();
    store.upsert_task_attempt(&attempt_one).unwrap();
    store.upsert_task_attempt(&other).unwrap();

    let attempts = store.list_task_attempts_for_task(task_id).unwrap();

    assert_eq!(attempts.len(), 2);
    assert_eq!(
        attempts[0].execution.as_ref().unwrap().attempt_number.get(),
        1
    );
    assert_eq!(
        attempts[1].execution.as_ref().unwrap().attempt_number.get(),
        2
    );
    assert!(attempts.iter().all(|attempt| attempt.task_id == task_id));

    let _ = std::fs::remove_dir_all(tmp);
}

#[test]
fn history_upsert_cannot_rebind_a_fenced_attempt() {
    let tmp = std::env::temp_dir().join(format!("nulang-attempt-identity-{}", Uuid::new_v4()));
    let store = SqliteStore::open(&tmp).unwrap();
    let mut attempt = execution_attempt(Uuid::new_v4(), 1, Uuid::new_v4(), "agent", "work", "rev");
    attempt.lease_epoch = u64::MAX - 1;
    store.upsert_task_attempt(&attempt).unwrap();
    let mut replacement = attempt.clone();
    replacement.lease_epoch = u64::MAX;
    assert!(matches!(
        store.upsert_task_attempt(&replacement),
        Err(StoreError::AttemptIdentityConflict(_))
    ));
    replacement = attempt.clone();
    replacement.worker_id = "other-worker".into();
    assert!(matches!(
        store.upsert_task_attempt(&replacement),
        Err(StoreError::AttemptIdentityConflict(_))
    ));
    assert_eq!(store.get_task_attempt(attempt.id).unwrap(), attempt);
}

#[test]
fn workspace_lease_history_rejects_rebinding_and_resurrection_after_reopen() {
    use nulang_ai_core::WorkspaceLeaseStatus;
    let tmp = std::env::temp_dir().join(format!("nulang-workspace-lease-{}", Uuid::new_v4()));
    let store = SqliteStore::open(&tmp).unwrap();
    let lease = WorkspaceLease::new("project", "work", Uuid::new_v4(), "rev", 7, None);
    store.upsert_workspace_lease(&lease).unwrap();
    let mut rebound = lease.clone();
    rebound.holder_attempt_id = Uuid::new_v4();
    assert!(matches!(
        store.upsert_workspace_lease(&rebound),
        Err(StoreError::WorkspaceLeaseConflict(_))
    ));
    let mut ended = lease.clone();
    ended.status = WorkspaceLeaseStatus::Revoked;
    ended.released_at = Some(Utc::now());
    store.upsert_workspace_lease(&ended).unwrap();
    drop(store);
    let reopened = SqliteStore::open(&tmp).unwrap();
    assert!(matches!(
        reopened.upsert_workspace_lease(&lease),
        Err(StoreError::WorkspaceLeaseConflict(_))
    ));
    assert_eq!(reopened.get_workspace_lease(lease.id).unwrap(), ended);
    let mut overflow =
        WorkspaceLease::new("project", "work", Uuid::new_v4(), "rev", u64::MAX, None);
    assert!(matches!(
        reopened.upsert_workspace_lease(&overflow),
        Err(StoreError::WorkspaceLeaseEpochOutOfRange(_))
    ));
    overflow.lease_epoch = i64::MAX as u64;
    reopened.upsert_workspace_lease(&overflow).unwrap();
    assert_eq!(reopened.get_workspace_lease(overflow.id).unwrap(), overflow);
}

#[test]
fn evidence_custody_rejects_rebinding_and_terminal_overwrite_after_reopen() {
    let tmp = std::env::temp_dir().join(format!("nulang-evidence-custody-{}", Uuid::new_v4()));
    let store = SqliteStore::open(&tmp).unwrap();
    let attempt = Uuid::new_v4();
    let artifact = ArtifactRef::new(
        attempt,
        ArtifactKind::TestReport,
        "artifact://report",
        "application/json",
        "sha256:original",
    );
    store.upsert_artifact(&artifact).unwrap();
    let mut rewritten = artifact.clone();
    rewritten.digest = "sha256:replacement".into();
    assert!(matches!(
        store.upsert_artifact(&rewritten),
        Err(StoreError::ArtifactCustodyConflict(_))
    ));
    let foreign = Evidence::new(
        Uuid::new_v4(),
        EvidenceKind::Test,
        EvidenceStatus::Pending,
        "foreign",
        Some(artifact.id),
    );
    assert!(matches!(
        store.upsert_evidence(&foreign),
        Err(StoreError::EvidenceCustodyConflict(_))
    ));
    let pending = Evidence::new(
        attempt,
        EvidenceKind::Test,
        EvidenceStatus::Pending,
        "pending",
        None,
    );
    store.upsert_evidence(&pending).unwrap();
    let mut passed = pending.clone();
    passed.status = EvidenceStatus::Passed;
    passed.artifact_id = Some(artifact.id);
    passed.summary = "passed".into();
    store.upsert_evidence(&passed).unwrap();
    drop(store);
    let reopened = SqliteStore::open(&tmp).unwrap();
    assert!(matches!(
        reopened.upsert_evidence(&pending),
        Err(StoreError::EvidenceCustodyConflict(_))
    ));
    reopened.upsert_evidence(&passed).unwrap();
    reopened.upsert_artifact(&artifact).unwrap();
    assert_eq!(
        reopened.list_evidence_for_attempt(attempt).unwrap(),
        vec![passed]
    );
    assert_eq!(
        reopened.list_artifacts_for_attempt(attempt).unwrap(),
        vec![artifact]
    );
}
