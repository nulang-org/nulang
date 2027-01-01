#![cfg(feature = "native-codegen")]

use std::process::Command;

#[test]
fn float_pairs_keep_lane_order_through_loops_and_boxed_boundaries() {
    let file = std::env::temp_dir().join(format!("nulang-float-pair-{}.nula", std::process::id()));
    std::fs::write(
        &file,
        r#"
fn local_masks() {
    let boundary = perform Float.pair(5.0, 2.0)
    let delta = perform Float.pair(3.0, -1.0)
    var pair = perform Float.pair(0.0, 4.0)
    var i = 0
    var history = 0
    while i < 3 {
        pair = perform Float.pair_add(pair, delta)
        let mask = perform Float.pair_gt_mask(pair, boundary)
        history = history * 4 + mask
        i = i + 1
    }
    history
}

fn boxed_pair() {
    let left = perform Float.pair(3.0, -2.0)
    let right = perform Float.pair(4.0, 3.0)
    perform Float.pair_mul(left, right)
}

fn unordered_mask() {
    let broad = 1.0e300
    let inf = broad * broad
    let high = perform Float.pair(inf, 5.0)
    let low = perform Float.pair(inf, 1.0)
    let a = perform Float.pair_sub(high, low)
    let b = perform Float.pair(0.0, 3.0)
    perform Float.pair_gt_mask(a, b)
}

fn main() {
    perform Test.assert_eq(local_masks(), 37)
    let pair = boxed_pair()
    let threshold = perform Float.pair(11.0, -5.0)
    perform Test.assert_eq(perform Float.pair_gt_mask(pair, threshold), 1)
    perform Test.assert_eq(unordered_mask(), 2)
    perform IO.print("RESULT=PASS")
    unit
}
"#,
    )
    .unwrap();

    for backend in ["bytecode", "native"] {
        let output = Command::new(env!("CARGO_BIN_EXE_nulang"))
            .args(["--backend", backend])
            .arg(&file)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{backend}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            "RESULT=PASS"
        );
    }
    std::fs::remove_file(file).unwrap();
}
