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

fn cc_available() -> bool {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    Command::new(cc)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[test]
fn build_with_opt_and_debug_flags_runs() {
    if !cc_available() {
        eprintln!("skipping: cc not available");
        return;
    }
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../test2.h1");
    let dir = std::env::temp_dir().join(format!("h1c_cli_opt_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for flags in [&["-O2", "-g"][..], &["-Os"][..], &["-O0"][..]] {
        let exe = dir.join(format!("fact{}", flags.join("")));
        let mut args = vec!["build", src.to_str().unwrap(), "-o", exe.to_str().unwrap()];
        args.extend_from_slice(flags);
        let (ok, stderr) = h1c_stderr(&args);
        assert!(ok, "{flags:?}: {stderr}");
        let out = Command::new(&exe).output().expect("run built binary");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "120\n", "{flags:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn build_rejects_bad_opt_flag() {
    let (ok, stderr) = h1c_stderr(&["build", "x.h1", "-O9"]);
    assert!(!ok);
    assert!(
        stderr.starts_with("Error: unsupported optimization flag '-O9'"),
        "{stderr}"
    );
}

#[test]
fn bool_operand_mismatch_points_at_operator() {
    let path = fixture("invalid_bool_operand.h1");
    let (ok, stderr) = h1c_stderr(&["check", path.to_str().unwrap()]);
    assert!(!ok);
    assert!(
        stderr.starts_with("error: operand types of '==' do not match: b and i"),
        "{stderr}"
    );
    assert!(stderr.ends_with("2 | O t == 1\n  |     ^\n"), "{stderr}");
}
