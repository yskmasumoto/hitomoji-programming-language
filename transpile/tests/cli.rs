//! h1c バイナリのエラー表示 (ソース該当行 + キャレット) を確認する。

use std::path::PathBuf;
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn h1c_stderr(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_h1c"))
        .args(args)
        .output()
        .expect("run h1c");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn semantic_error_shows_source_line() {
    let path = fixture("invalid_undefined_var.h1");
    let (ok, stderr) = h1c_stderr(&["emit", path.to_str().unwrap()]);
    assert!(!ok);
    let expected = format!(
        "error: variable 'm' is not declared\n \
         --> {}:1:3\n  \
         |\n\
         1 | O m\n  \
         |   ^\n",
        path.display()
    );
    assert_eq!(stderr, expected);
}

#[test]
fn type_mismatch_points_at_value() {
    let path = fixture("invalid_type_mismatch.h1");
    let (ok, stderr) = h1c_stderr(&["check", path.to_str().unwrap()]);
    assert!(!ok);
    assert!(stderr.starts_with("error: cannot assign"), "{stderr}");
    assert!(stderr.ends_with("1 | v:b = 5\n  |       ^\n"), "{stderr}");
}

#[test]
fn missing_file_is_plain_error() {
    let (ok, stderr) = h1c_stderr(&["emit", "does-not-exist.h1"]);
    assert!(!ok);
    assert!(stderr.starts_with("Error: failed to read"), "{stderr}");
}
