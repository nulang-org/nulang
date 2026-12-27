#![cfg(feature = "sqlite")]

/*!
Compiler-owned async effect metadata through a real file-backed libSQL restart.

This is a trusted Rust host-adapter test: it does not claim that an ordinary
Nulang VM PerformAsync callback automatically uses the durable coordinator, or
that dropping a store is equivalent to killing a process. The subprocess cases abort before and after receipt commit.
*/

use nulang::authority::{AuthorityGrant, AuthorityManifest};
use nulang::bytecode::CodeModule;
use nulang::durable_effect_runtime::{DurableAsyncDispatchError, DurableEffectCoordinator};
use nulang::hir_lower;
use nulang::lexer::Lexer;
use nulang::mir_codegen;
use nulang::mir_lower;
use nulang::parser::Parser;
use nulang::runtime::{Actor, LibsqlStore, PersistenceStore};
use nulang::typechecker::TypeChecker;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const ACTOR_ID: u64 = 42;
const EXECUTION_KEY: &str = "order:42:payment";
const REQUEST: &[u8] = b"order=42&cents=100";
static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

struct TestDb {
    dir: PathBuf,
    path: PathBuf,
}

impl TestDb {
    fn new(label: &str) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "nulang-compiled-durable-reopen-{label}-{}-{nonce}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).expect("isolated test directory");
        let path = dir.join("effects.db");
        Self { dir, path }
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn compiled_nbc() -> CodeModule {
    let source =
        "actor Payments { behavior charge(order: String) { perform Inference.ask(order) } }";
    let tokens = Lexer::new(source).lex().unwrap();
    let ast = Parser::new(tokens).parse_module().unwrap();
    let mut types = TypeChecker::new();
    types.check_module(&ast).unwrap();
    let hir = hir_lower::lower_module(&ast, &types.inferred_decl_types);
    let mut mir = mir_lower::lower_module(&hir).unwrap();
    let compiled = mir_codegen::compile_mir(&mut mir, "sqlite-effect-reopen").unwrap();
    let bytes = compiled.to_nbc(None).expect("serialize compiled artifact");
    let restored = CodeModule::from_nbc(&bytes)
        .expect("load compiled artifact")
        .module;
    assert_eq!(restored.effect_sites.len(), 1);
    assert_eq!(restored.effect_sites[0].effect_operation, "Inference.ask");
    restored
}

fn grant() -> AuthorityGrant {
    AuthorityGrant::Other {
        namespace: "Inference".into(),
        operation: "ask".into(),
        argument: None,
    }
}

fn actor(authorized: bool) -> Actor {
    let mut actor = Actor::new(ACTOR_ID, "Payments", 16);
    actor.persistent = true;
    actor.activation_epoch = 1;
    let grants: Vec<AuthorityGrant> = if authorized { vec![grant()] } else { vec![] };
    actor.install_authority_manifest(&AuthorityManifest::from_grants(grants));
    actor
}

#[test]
fn test_compiled_receipt_replays_after_sqlite_reopen_without_provider_or_journal_mutation() {
    let db = TestDb::new("completed");
    let module = compiled_nbc();
    let pc = module.effect_sites[0].pc;
    let authorized = actor(true);
    let denied = actor(false);
    let result = b"provider-receipt-42".to_vec();

    {
        let mut store = LibsqlStore::new(&db.path).unwrap();
        let mut coordinator = DurableEffectCoordinator::new(&mut store, ACTOR_ID, 1);
        let first = coordinator
            .execute_compiled_async_with_deduplication(
                &authorized,
                &grant(),
                &module,
                pc,
                EXECUTION_KEY,
                0,
                REQUEST,
                |key, request| {
                    assert_eq!(key.len(), 64);
                    assert_eq!(request, REQUEST);
                    Ok(result.clone())
                },
            )
            .unwrap();
        assert_eq!(first, result);
        assert_eq!(store.latest_sequence(ACTOR_ID), 2);
    }

    // A fresh store object must load Prepared/Completed from actual disk, not
    // reuse an in-memory coordinator or provider response.
    {
        let mut reopened = LibsqlStore::new(&db.path).unwrap();
        let mut coordinator = DurableEffectCoordinator::new(&mut reopened, ACTOR_ID, 1);
        let replayed = coordinator
            .execute_compiled_async_with_deduplication(
                &authorized,
                &grant(),
                &module,
                pc,
                EXECUTION_KEY,
                0,
                REQUEST,
                |_, _| panic!("completed receipt must never redispatch"),
            )
            .unwrap();
        assert_eq!(replayed, result);
        assert_eq!(reopened.latest_sequence(ACTOR_ID), 2);
    }

    {
        let mut reopened = LibsqlStore::new(&db.path).unwrap();
        let mut coordinator = DurableEffectCoordinator::new(&mut reopened, ACTOR_ID, 1);
        assert!(matches!(
            coordinator.execute_compiled_async_with_deduplication(
                &authorized,
                &grant(),
                &module,
                pc,
                EXECUTION_KEY,
                0,
                b"order=42&cents=200",
                |_, _| panic!("recovery request drift must not reach provider"),
            ),
            Err(DurableAsyncDispatchError::Recovery(_))
        ));
        assert_eq!(reopened.latest_sequence(ACTOR_ID), 2);
    }

    {
        let mut reopened = LibsqlStore::new(&db.path).unwrap();
        let mut coordinator = DurableEffectCoordinator::new(&mut reopened, ACTOR_ID, 1);
        assert!(matches!(
            coordinator.execute_compiled_async_with_deduplication(
                &denied,
                &grant(),
                &module,
                pc,
                EXECUTION_KEY,
                0,
                REQUEST,
                |_, _| panic!("revoked authority must not reveal receipt or dispatch"),
            ),
            Err(DurableAsyncDispatchError::Authorization(_))
        ));
        assert_eq!(reopened.latest_sequence(ACTOR_ID), 2);
    }
}

#[test]
fn test_sqlite_reopen_retries_prepared_effect_with_same_key_but_requires_live_authority() {
    let db = TestDb::new("prepared");
    let module = compiled_nbc();
    let pc = module.effect_sites[0].pc;
    let authorized = actor(true);
    let denied = actor(false);
    let mut prepared_key = String::new();

    {
        let mut store = LibsqlStore::new(&db.path).unwrap();
        let mut coordinator = DurableEffectCoordinator::new(&mut store, ACTOR_ID, 1);
        let failure = coordinator.execute_compiled_async_with_deduplication(
            &authorized,
            &grant(),
            &module,
            pc,
            EXECUTION_KEY,
            0,
            REQUEST,
            |key, _| {
                prepared_key = key.to_owned();
                Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "external provider may have committed",
                ))
            },
        );
        assert!(matches!(
            failure,
            Err(DurableAsyncDispatchError::Provider(_))
        ));
        assert_eq!(store.latest_sequence(ACTOR_ID), 1);
    }
    assert_eq!(prepared_key.len(), 64);

    {
        let mut reopened = LibsqlStore::new(&db.path).unwrap();
        let mut coordinator = DurableEffectCoordinator::new(&mut reopened, ACTOR_ID, 1);
        assert!(matches!(
            coordinator.execute_compiled_async_with_deduplication(
                &denied,
                &grant(),
                &module,
                pc,
                EXECUTION_KEY,
                0,
                REQUEST,
                |_, _| panic!("revoked authority must not retry Prepared"),
            ),
            Err(DurableAsyncDispatchError::Authorization(_))
        ));
        assert_eq!(reopened.latest_sequence(ACTOR_ID), 1);
    }

    {
        let mut reopened = LibsqlStore::new(&db.path).unwrap();
        let mut coordinator = DurableEffectCoordinator::new(&mut reopened, ACTOR_ID, 1);
        let receipt = coordinator
            .execute_compiled_async_with_deduplication(
                &authorized,
                &grant(),
                &module,
                pc,
                EXECUTION_KEY,
                0,
                REQUEST,
                |key, request| {
                    assert_eq!(key, prepared_key);
                    assert_eq!(request, REQUEST);
                    Ok(b"deduplicated-provider-receipt".to_vec())
                },
            )
            .unwrap();
        assert_eq!(receipt.as_slice(), b"deduplicated-provider-receipt");
        assert_eq!(reopened.latest_sequence(ACTOR_ID), 2);
    }

    {
        let mut reopened = LibsqlStore::new(&db.path).unwrap();
        let mut coordinator = DurableEffectCoordinator::new(&mut reopened, ACTOR_ID, 1);
        let replayed = coordinator
            .execute_compiled_async_with_deduplication(
                &authorized,
                &grant(),
                &module,
                pc,
                EXECUTION_KEY,
                0,
                REQUEST,
                |_, _| panic!("terminal receipt must not redispatch"),
            )
            .unwrap();
        assert_eq!(replayed.as_slice(), b"deduplicated-provider-receipt");
        assert_eq!(reopened.latest_sequence(ACTOR_ID), 2);
    }
}

#[cfg(unix)]
#[test]
fn test_compiled_receipt_replays_after_process_abort() {
    run_receipt_crash("receipt-committed-v1", false);
}

#[cfg(unix)]
#[test]
fn test_compiled_effect_retries_after_provider_commit_and_process_abort() {
    run_receipt_crash("provider-committed-v1", true);
}

#[cfg(unix)]
fn run_receipt_crash(boundary: &str, before_receipt: bool) {
    use std::io::Write;
    use std::os::unix::process::ExitStatusExt;
    use std::process::{self, Command};

    const CHILD_DB: &str = "NULANG_TEST_RECEIPT_CRASH_DB";
    const RECEIPT: &[u8] = b"provider-receipt-42";

    let module = compiled_nbc();
    let pc = module.effect_sites[0].pc;
    let authorized = actor(true);
    if let Some(path) = std::env::var_os(CHILD_DB) {
        let path = PathBuf::from(path);
        let ledger = path.with_file_name("provider-operation");
        let mut store = LibsqlStore::new(&path).unwrap();
        let abort_at_boundary = || {
            {
                let mut stdout = io::stdout().lock();
                writeln!(stdout, "{boundary}").unwrap();
                stdout.flush().unwrap();
            }
            process::abort();
        };
        let mut coordinator = DurableEffectCoordinator::new(&mut store, ACTOR_ID, 1);
        let mut provider_calls = 0;
        let result = coordinator
            .execute_compiled_async_with_deduplication(
                &authorized,
                &grant(),
                &module,
                pc,
                EXECUTION_KEY,
                0,
                REQUEST,
                |key, request| {
                    assert_eq!(request, REQUEST);
                    provider_calls += 1;
                    let mut operation = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&ledger)
                        .unwrap();
                    operation.write_all(key.as_bytes()).unwrap();
                    operation.sync_all().unwrap();
                    if before_receipt {
                        abort_at_boundary();
                    }
                    Ok(RECEIPT.to_vec())
                },
            )
            .unwrap();
        assert_eq!(result, RECEIPT);
        assert_eq!(provider_calls, 1);
        assert_eq!(store.latest_sequence(ACTOR_ID), 2);
        abort_at_boundary();
    }

    let db = TestDb::new(boundary);
    let test_name = if before_receipt {
        "test_compiled_effect_retries_after_provider_commit_and_process_abort"
    } else {
        "test_compiled_receipt_replays_after_process_abort"
    };
    let worker = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test_name, "--nocapture"])
        .env(CHILD_DB, &db.path)
        .current_dir(&db.dir)
        .output()
        .expect("run receipt crash worker");
    assert!(
        worker.status.signal().is_some()
            && String::from_utf8_lossy(&worker.stdout)
                .lines()
                .any(|line| line == boundary),
        "worker did not terminate after {boundary}: {}\nstdout: {}\nstderr: {}",
        worker.status,
        String::from_utf8_lossy(&worker.stdout),
        String::from_utf8_lossy(&worker.stderr),
    );

    let committed_key = fs::read_to_string(db.dir.join("provider-operation")).unwrap();
    let mut store = LibsqlStore::new(&db.path).unwrap();
    assert_eq!(
        store.latest_sequence(ACTOR_ID),
        if before_receipt { 1 } else { 2 }
    );
    let mut retry_calls = 0;
    let mut coordinator = DurableEffectCoordinator::new(&mut store, ACTOR_ID, 1);
    let replayed = coordinator
        .execute_compiled_async_with_deduplication(
            &authorized,
            &grant(),
            &module,
            pc,
            EXECUTION_KEY,
            0,
            REQUEST,
            |key, request| {
                assert!(
                    before_receipt,
                    "a committed receipt must prevent redispatch"
                );
                assert_eq!(key, committed_key);
                assert_eq!(request, REQUEST);
                retry_calls += 1;
                Ok(RECEIPT.to_vec())
            },
        )
        .unwrap();
    assert_eq!(replayed, RECEIPT);
    assert_eq!(retry_calls, if before_receipt { 1 } else { 0 });
    assert_eq!(store.latest_sequence(ACTOR_ID), 2);
}

#[test]
fn test_stale_activation_process_cannot_commit_late_receipt() {
    use nulang::durable_effect::{DurableEffectRecord, DurableEffectSpec};
    use nulang::durable_effect_runtime::{
        DurableEffectDispatchDecision, DurableEffectRuntimeError,
    };
    use nulang::primitives::{DeliverySemantics, EffectBoundary};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::{Command, Stdio};

    const CHILD_DB: &str = "NULANG_TEST_STALE_ACTIVATION_DB";
    const PREPARED: &str = "activation-one-prepared";
    let module = compiled_nbc();
    let spec = |key| {
        DurableEffectSpec::from_compiled_async_site(
            &module,
            module.effect_sites[0].pc,
            ACTOR_ID,
            key,
            0,
            EffectBoundary::External,
            DeliverySemantics::EffectivelyOnceWithDeduplication,
        )
        .unwrap()
    };
    let original = spec(EXECUTION_KEY);
    let effect_id = original.id;
    if let Some(path) = std::env::var_os(CHILD_DB) {
        let path = PathBuf::from(path);
        {
            let mut store = LibsqlStore::new(&path).unwrap();
            let mut owner = DurableEffectCoordinator::new(&mut store, ACTOR_ID, 1);
            assert_eq!(
                owner.begin(original, REQUEST).unwrap(),
                DurableEffectDispatchDecision::DispatchWithDeduplication {
                    operation_id: effect_id
                }
            );
        }
        {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "{PREPARED}").unwrap();
            stdout.flush().unwrap();
        }
        let mut signal = String::new();
        io::stdin().read_line(&mut signal).unwrap();
        assert_eq!(signal.trim(), "complete");

        let mut store = LibsqlStore::new(&path).unwrap();
        let mut owner = DurableEffectCoordinator::new(&mut store, ACTOR_ID, 1);
        assert!(matches!(
            owner.complete(effect_id, REQUEST, b"late-receipt".to_vec()),
            Err(DurableEffectRuntimeError::Storage(ref error))
                if error.kind() == io::ErrorKind::PermissionDenied
        ));
        return;
    }

    let db = TestDb::new("stale-activation");
    let mut worker = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "test_stale_activation_process_cannot_commit_late_receipt",
            "--nocapture",
        ])
        .env(CHILD_DB, &db.path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start original activation");
    let mut child_input = worker.stdin.take().unwrap();
    let mut output = BufReader::new(worker.stdout.take().unwrap());
    assert!(output
        .by_ref()
        .lines()
        .any(|line| line.unwrap() == PREPARED));

    {
        let mut store = LibsqlStore::new(&db.path).unwrap();
        let mut successor = DurableEffectCoordinator::new(&mut store, ACTOR_ID, 2);
        successor
            .begin(spec("order:43:payment"), b"order=43&cents=100")
            .unwrap();
        assert_eq!(store.latest_sequence(ACTOR_ID), 2);
    }
    writeln!(child_input, "complete").unwrap();
    drop(child_input);
    assert!(worker.wait().unwrap().success());

    let store = LibsqlStore::new(&db.path).unwrap();
    assert_eq!(store.latest_sequence(ACTOR_ID), 2);
    assert!(matches!(
        store
            .load_durable_effect(ACTOR_ID, effect_id)
            .unwrap()
            .unwrap()
            .effect(),
        DurableEffectRecord::Prepared { .. }
    ));
}
