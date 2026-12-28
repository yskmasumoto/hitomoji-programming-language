use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use h1c::codegen::emit_c;
use h1c::parser::Parser;
use h1c::semantic::SemanticAnalyzer;
use h1c::tokenizer::Tokenizer;

mod common;
use common::load_fixture;

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn cc_command() -> String {
    std::env::var("CC").unwrap_or_else(|_| "cc".to_string())
}

fn cc_available() -> bool {
    Command::new(cc_command())
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// H1 ソースをトランスパイル → cc でコンパイル → 実行して stdout を返す。
/// stdin は `input` から流し込む。cc が利用不能なら `None` を返してテストをスキップさせる。
fn compile_and_run(h1_source: &str, input: &str) -> Option<String> {
    let output = compile_and_run_output(h1_source, input)?;
    if !output.status.success() {
        panic!(
            "binary exited unsuccessfully: {}\nstderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

/// `compile_and_run` と同じだが、終了コードを問わず実行結果をそのまま返す。
fn compile_and_run_output(h1_source: &str, input: &str) -> Option<std::process::Output> {
    if !cc_available() {
        return None;
    }

    let tokens = Tokenizer::new(h1_source).tokenize().expect("tokenize");
    let program = Parser::new(tokens).parse().expect("parse");
    SemanticAnalyzer::new()
        .analyze(&program)
        .expect("semantic");
    let c_source = emit_c(&program);

    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let work_dir: PathBuf = std::env::temp_dir()
        .join(format!("h1c_test_{}_{}", std::process::id(), n));
    std::fs::create_dir_all(&work_dir).expect("create temp dir");

    let c_path = work_dir.join("a.c");
    let bin_path = work_dir.join("a.out");
    std::fs::write(&c_path, &c_source).expect("write c source");

    let compile = Command::new(cc_command())
        .arg("-std=c11")
        .arg(&c_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .expect("run cc");
    if !compile.status.success() {
        let stderr = String::from_utf8_lossy(&compile.stderr);
        let _ = std::fs::remove_dir_all(&work_dir);
        panic!("cc failed:\n{stderr}\n--- generated C ---\n{c_source}");
    }

    let mut child = Command::new(&bin_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn binary");
    if !input.is_empty() {
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write stdin");
    }
    let output = child.wait_with_output().expect("wait child");
    let _ = std::fs::remove_dir_all(&work_dir);
    Some(output)
}

#[test]
fn hello_fixture_runs() {
    let Some(out) = compile_and_run(&load_fixture("hello.h1"), "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(out, "5\n2\n");
}

#[test]
fn factorial_fixture_runs() {
    let Some(out) = compile_and_run(&load_fixture("factorial.h1"), "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    // 5! = 120
    assert_eq!(out, "120\n");
}

#[test]
fn while_loop_fixture_runs_with_stdin() {
    let Some(out) = compile_and_run(&load_fixture("while_loop.h1"), "3\n") else {
        eprintln!("skipping: cc not available");
        return;
    };
    // 0 1 2 を改行区切りで出力するはず
    assert_eq!(out, "0\n1\n2\n");
}

#[test]
fn if_else_branches() {
    let src = "v:i = 5\nI (v < 10) { O 1\n } E { O 2\n }\n";
    let Some(out) = compile_and_run(src, "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(out, "1\n");
}

#[test]
fn cast_int_to_float_then_output() {
    let src = "v:i = 7\nO C v:f\n";
    let Some(out) = compile_and_run(src, "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    // %g で float を出力 → "7"
    assert_eq!(out.trim(), "7");
}

#[test]
fn boolean_comparison_output() {
    let src = "O 3 < 5\nO 5 < 3\n";
    let Some(out) = compile_and_run(src, "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(out, "true\nfalse\n");
}

#[test]
fn strings_fixture_runs() {
    let Some(out) = compile_and_run(&load_fixture("strings.h1"), "line in\n") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(
        out,
        "こんにちは\n\
         tab:\t\"quoted\" ??=\n\
         foobar\n\
         Hello, H1!\n\
         true\n\
         false\n\
         match\n\
         [line in]\n"
    );
}

#[test]
fn get_string_at_eof_is_empty() {
    let Some(out) = compile_and_run(&load_fixture("strings.h1"), "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert!(out.ends_with("match\n[]\n"), "got: {out:?}");
}

#[test]
fn get_string_strips_crlf_and_reads_long_lines() {
    let long = "x".repeat(5000);
    let src = "F m:v () {\n  G a:s\n  G b:s\n  O a\n  O b == \"\"\n}\n";
    let Some(out) = compile_and_run(src, &format!("{long}\r\n")) else {
        eprintln!("skipping: cc not available");
        return;
    };
    // 64 バイト初期バッファを超える行も欠けずに読め、\r\n は除去される。2 行目は EOF → 空文字列
    assert_eq!(out, format!("{long}\ntrue\n"));
}

#[test]
fn uninitialized_string_prints_empty() {
    let src = "s:s\nO s\nO s + \"x\"\n";
    let Some(out) = compile_and_run(src, "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(out, "\nx\n");
}

#[test]
fn arithmetic_precedence() {
    let src = "O 1 + 2 * 3\nO (1 + 2) * 3\n";
    let Some(out) = compile_and_run(src, "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(out, "7\n9\n");
}

#[test]
fn bools_fixture_runs() {
    let Some(out) = compile_and_run(&load_fixture("bools.h1"), "true\n") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(
        out,
        "true\n\
         false\n\
         false\n\
         true\n\
         false\n\
         true\n\
         3\n\
         got true\n"
    );
}

#[test]
fn get_bool_reads_false_without_trailing_newline() {
    let src = "G g:b\nO g\n";
    let Some(out) = compile_and_run(src, "false") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(out, "false\n");
}

#[test]
fn get_bool_accepts_crlf() {
    let src = "G g:b\nO g\n";
    let Some(out) = compile_and_run(src, "true\r\n") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(out, "true\n");
}

#[test]
fn get_bool_rejects_other_input() {
    let src = "G g:b\nO \"unreachable\"\n";
    for (input, expected) in [
        ("1\n", "got \"1\""),
        ("Y\n", "got \"Y\""),
        ("True\n", "got \"True\""),
        (" true\n", "got \" true\""),
        ("\n", "got \"\""),
        ("", "got end of input"),
    ] {
        let Some(output) = compile_and_run_output(src, input) else {
            eprintln!("skipping: cc not available");
            return;
        };
        assert_eq!(output.status.code(), Some(1), "input {input:?}");
        assert!(output.stdout.is_empty(), "input {input:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            stderr,
            format!("h1: G expected 'true' or 'false', {expected}\n"),
            "input {input:?}"
        );
    }
}

#[test]
fn logic_fixture_runs() {
    let Some(out) = compile_and_run(&load_fixture("logic.h1"), "") else {
        eprintln!("skipping: cc not available");
        return;
    };
    assert_eq!(
        out,
        // 真理値表 (a, b, a & b, a | b)
        "TTTT\nTFFT\nFTFT\nFFFF\n\
         false\ntrue\n\
         in range\n\
         3\n\
         called\n\
         true\n"
    );
}
