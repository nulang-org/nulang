#![cfg(feature = "native-codegen")]

use std::process::Command;

#[test]
fn byte_scans_match_across_string_storage_and_backends() {
    let path =
        std::env::temp_dir().join(format!("nulang-string-bytes-{}.nula", std::process::id()));
    std::fs::write(
        &path,
        r#"
fn check(text: String) {
    perform Test.assert_eq(perform String.find_either_byte(text, 0, 34, 92), 64)
    perform Test.assert_eq(perform String.find_either_byte(text, 65, 34, 92), 67)
    perform Test.assert_eq(perform String.find_either_byte(text, 67, 92, 34), 67)
    perform Test.assert_eq(perform String.find_either_byte(text, 68, 34, 92), -1)
    perform Test.assert_eq(perform String.find_either_byte(text, 100, 34, 92), -1)
    perform Test.assert_eq(perform String.find_either_byte(text, -1, 34, 92), -1)
    perform Test.assert_eq(perform String.find_either_byte(text, 0, 256, 92), -1)
    perform Test.assert_eq(perform String.find_either_byte(text, 0, 0, 34), 65)
    perform Test.assert_eq(perform String.byte_at(text, 65), 0)
    perform Test.assert_eq(perform String.byte_at(text, 67), 34)
    perform Test.assert_eq(perform String.byte_at(text, 68), 195)
    perform Test.assert_eq(perform String.byte_at(text, 69), 169)
    perform Test.assert_eq(perform String.byte_at(text, 70), -1)
    perform Test.assert_eq(perform String.byte_at(text, -1), -1)
}

fn main() {
    let text = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef\\\0a\"é"
    check(text)
    var builder = perform StrBuilder.new()
    builder = perform StrBuilder.push(builder, text)
    check(perform StrBuilder.to_string(builder))
    perform Test.assert_eq(perform String.find_either_byte("", 0, 0, 34), -1)
    perform IO.print("RESULT=PASS")
    unit
}
"#,
    )
    .unwrap();

    for backend in ["bytecode", "native"] {
        let output = Command::new(env!("CARGO_BIN_EXE_nulang"))
            .args(["--backend", backend])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{backend}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).trim(),
            "RESULT=PASS"
        );
    }
    std::fs::remove_file(path).unwrap();
}
