#![cfg(all(unix, feature = "sqlite"))]

use nulang::authority::{AuthorityGrant, AuthorityManifest};
use nulang::bytecode::CodeModule;
use nulang::durable_effect::{DurableEffectId, DurableEffectRecord};
use nulang::lexer::Lexer;
use nulang::parser::Parser;
use nulang::runtime::{LibsqlStore, PersistedValue, PersistenceStore, Runtime};
use nulang::typechecker::TypeChecker;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CHILD_DIRECTORY: &str = "NULANG_DURABLE_ACTOR_CRASH_DIRECTORY";
const PROVIDER_RESULT: &str = "committed";
const REQUEST: &str = "order-42";

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "nulang-durable-actor-crash-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct ChildProcess(Child);

impl ChildProcess {
    fn spawn(test: &str, directory: &Path) -> Self {
        Self(
            Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env(CHILD_DIRECTORY, directory)
                .spawn()
                .unwrap(),
        )
    }

    fn wait_until(&mut self, ready: impl Fn() -> bool) -> Option<ExitStatus> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready() {
            if let Some(status) = self.0.try_wait().unwrap() {
                return Some(status);
            }
            assert!(
                Instant::now() < deadline,
                "durable actor subprocess timed out"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }
}

impl Drop for ChildProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn compile_actor() -> CodeModule {
    let source = r#"
        persistent actor Orders {
            state durable completed: Int = 0
            behavior charge() {
                let receipt = perform Inference.ask("order-42")
                if receipt == "committed" then {
                    self.completed = self.completed + 1
                }
            }
        }
    "#;
    let ast = Parser::new(Lexer::new(source).lex().unwrap())
        .parse_module()
        .unwrap();
    let mut checker = TypeChecker::new();
    checker.check_module(&ast).unwrap();
    nulang::effect_checker::EffectChecker::new()
        .check_module(&ast.decls)
        .unwrap();
    let hir = nulang::hir_lower::lower_module(&ast, &checker.inferred_decl_types);
    let mut mir = nulang::mir_lower::lower_module(&hir).unwrap();
    nulang::mir_codegen::compile_mir(&mut mir, "orders-crash").unwrap()
}

fn grant(operation: &str) -> AuthorityGrant {
    AuthorityGrant::Other {
        namespace: "Inference".into(),
        operation: operation.into(),
        argument: None,
    }
}

// This provider commits independently of Nulang's journal. Each durable file
// represents one mutation, keyed by the operation ID supplied by the runtime.
fn provider_commit(directory: &Path, operation_id: &str, request: &str) -> io::Result<String> {
    assert_eq!(request, REQUEST);
    assert_eq!(operation_id.len(), 64);
    assert!(operation_id.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let mut attempts = OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("attempts"))?;
    writeln!(attempts, "{operation_id}")?;
    attempts.sync_all()?;

    let mutation = directory.join("mutations").join(operation_id);
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&mutation)
    {
        Ok(mut file) => {
            file.write_all(PROVIDER_RESULT.as_bytes())?;
            file.sync_all()?;
            fs::File::open(directory.join("mutations"))?.sync_all()?;
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    fs::read_to_string(mutation)
}

fn runtime(directory: &Path, crash: bool) -> Runtime {
    let mut runtime = Runtime::new();
    runtime.persistence = Box::new(LibsqlStore::new(&directory.join("runtime.db")).unwrap());
    let directory = directory.to_owned();
    runtime.set_durable_inference_provider(move |operation_id, request| {
        let receipt = provider_commit(&directory, operation_id, request)?;
        if crash {
            // Publish the signal after the provider mutation is committed.
            // Block inside the callback so Nulang cannot yet save a receipt.
            fs::File::create(directory.join("provider-committed"))?;
            loop {
                std::thread::park();
            }
        }
        Ok(receipt)
    });
    runtime
}

#[test]
fn durable_actor_crash_child() {
    let Some(directory) = std::env::var_os(CHILD_DIRECTORY).map(PathBuf::from) else {
        return;
    };
    let module = compile_actor();
    fs::write(directory.join("actor.nbc"), module.to_nbc(None).unwrap()).unwrap();
    let mut runtime = runtime(&directory, true);
    let behavior = module.actor_metadata[0].behavior_indices[0];
    let actor_id = runtime
        .spawn_from_module(&module, behavior, vec![])
        .as_actor_id()
        .unwrap();
    runtime.checkpoint_actor(actor_id);
    runtime
        .actors
        .get_mut(&actor_id)
        .unwrap()
        .install_authority_manifest(&AuthorityManifest::from_grants([
            grant("ask"),
            grant("durable_ask"),
        ]));
    fs::write(directory.join("actor-id"), actor_id.to_string()).unwrap();

    runtime.send_message(actor_id, "charge", &[]);
    runtime.run_scheduler();
    panic!("actor finished without reaching the provider commit barrier");
}

#[test]
fn perform_async_reuses_operation_id_after_sigkill() {
    let directory = TestDirectory::new();
    let path = &directory.0;
    fs::create_dir(path.join("mutations")).unwrap();
    let mut child = ChildProcess::spawn("durable_actor_crash_child", path);
    let exit = child.wait_until(|| path.join("provider-committed").exists());
    assert!(
        exit.is_none(),
        "actor exited before the provider committed: {exit:?}"
    );
    child.0.kill().unwrap();
    assert_eq!(child.0.wait().unwrap().signal(), Some(libc::SIGKILL));

    let actor_id = fs::read_to_string(path.join("actor-id"))
        .unwrap()
        .parse()
        .unwrap();
    let attempts = fs::read_to_string(path.join("attempts")).unwrap();
    let first_id = attempts.trim_end();
    assert_eq!(attempts.lines().count(), 1);
    let effect_id = first_id.parse::<DurableEffectId>().unwrap();
    {
        let store = LibsqlStore::new(&path.join("runtime.db")).unwrap();
        let record = store
            .load_durable_effect(actor_id, effect_id)
            .unwrap()
            .unwrap();
        assert!(matches!(
            record.effect(),
            DurableEffectRecord::Prepared { .. }
        ));
        let journal = store.read_journal(actor_id);
        assert_eq!(journal.len(), 1);
        let snapshot = store.load_snapshot(actor_id).unwrap();
        assert!(snapshot.sequence < journal[0].sequence);
        assert_eq!(snapshot.state["completed"], PersistedValue::Int(0));
    }

    let status = ChildProcess::spawn("durable_actor_recovery_child", path)
        .wait_until(|| false)
        .unwrap();
    assert!(status.success(), "actor recovery failed: {status}");

    let attempts = fs::read_to_string(path.join("attempts")).unwrap();
    assert_eq!(attempts.lines().collect::<Vec<_>>(), [first_id, first_id]);
    assert_eq!(fs::read_dir(path.join("mutations")).unwrap().count(), 1);
    let store = LibsqlStore::new(&path.join("runtime.db")).unwrap();
    let record = store
        .load_durable_effect(actor_id, effect_id)
        .unwrap()
        .unwrap();
    assert!(matches!(
        record.effect(),
        DurableEffectRecord::Completed { result, .. } if result == PROVIDER_RESULT.as_bytes()
    ));
    let journal = store.read_journal(actor_id);
    assert_eq!(journal.len(), 1);
    let snapshot = store.load_snapshot(actor_id).unwrap();
    assert!(snapshot.sequence > journal[0].sequence);
    assert_eq!(snapshot.state["completed"], PersistedValue::Int(1));
}

#[test]
fn durable_actor_recovery_child() {
    let Some(directory) = std::env::var_os(CHILD_DIRECTORY).map(PathBuf::from) else {
        return;
    };
    let path = &directory;
    let actor_id = fs::read_to_string(path.join("actor-id"))
        .unwrap()
        .parse()
        .unwrap();
    let mut recovered = runtime(path, false);
    let module = CodeModule::from_nbc(&fs::read(path.join("actor.nbc")).unwrap())
        .unwrap()
        .module;
    let offsets = module
        .behaviors
        .iter()
        .map(|behavior| behavior.code_offset as usize)
        .collect();
    let compensation_offsets = module
        .behaviors
        .iter()
        .map(|behavior| behavior.compensate_offset)
        .collect();
    recovered.register_recovery_module(actor_id, module, offsets, compensation_offsets);
    assert_eq!(recovered.recover_actor(actor_id), Some(actor_id));
    recovered.run_scheduler();
    assert_eq!(
        recovered.actors[&actor_id]
            .get_state_field("completed")
            .and_then(|value| value.as_int()),
        Some(1)
    );
}
