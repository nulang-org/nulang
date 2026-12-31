use std::process::{Command, Output};

const WORKERS: &str = r#"
actor Collector {
    state completed: Int = 0
    state total: Int = 0
    behavior finished(index: Int) {
        self.completed = self.completed + 1
        self.total = self.total + index
        if self.completed == 16 then {
            perform IO.print("RESULT=" + perform Int.to_string(self.total))
        } else unit
    }
}

actor Worker {
    behavior run(index: Int) {
        perform Test.assert(perform Shard.current() == index, "worker on wrong shard")
        let slots = perform Array.new(2, [index])
        perform Test.assert(slots[1][0] == index, "worker array allocation failed")
        let snapshot: [Float] = perform Shard.get_floats("input")
        perform Test.assert(snapshot[0] == 7.0, "snapshot was changed by publisher")
        snapshot[0] = 99.0
        let fresh: [Float] = perform Shard.get_floats("input")
        perform Test.assert(fresh[0] == 7.0, "snapshot was changed by reader")
        var delay = 0
        while delay < (index + 1) * 2000 { delay = delay + 1 }
        let collector = perform Shard.lookup("collector")
        collector ! finished(index)
    }
}

fn main() {
    perform Test.assert(perform Shard.count() == 16, "wrong shard count")
    let values = perform Array.new(1, 7.0)
    perform Test.assert(perform Shard.put_floats("input", values), "publish failed")
    values[0] = 11.0
    let collector = perform Shard.start(0, "Collector", "collector")
    perform Test.assert(collector != nil, "collector placement failed")
    perform Test.assert(perform Shard.start(1, "Worker", "collector") == nil, "duplicate name accepted")
    perform Test.assert(perform Shard.start(16, "Worker", "invalid") == nil, "invalid shard accepted")
    var index = 0
    while index < 16 {
        let worker = perform Shard.start(index, "Worker", "worker." + perform Int.to_string(index))
        perform Test.assert(worker != nil, "worker placement failed")
        worker ! run(index)
        index = index + 1
    }
    unit
}
"#;

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn source_places_workers_and_drains_replies_across_shards() {
    let dir = std::env::temp_dir().join(format!("nulang-cli-shards-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("workers.nula");
    let artifact = dir.join("workers.nbc");
    std::fs::write(&source, WORKERS).unwrap();
    let bin = env!("CARGO_BIN_EXE_nulang");
    success(
        Command::new(bin)
            .args(["--emit-nbc", "--out"])
            .arg(&artifact)
            .arg(&source)
            .output()
            .unwrap(),
    );
    for entry in [&source, &artifact] {
        let stdout = success(
            Command::new(bin)
                .env("NULANG_SHARDS", "16")
                .arg(entry)
                .output()
                .unwrap(),
        );
        assert_eq!(stdout.lines().collect::<Vec<_>>(), ["RESULT=120"]);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
