use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use h1c::ast::Program;
use h1c::codegen::emit_c;
use h1c::parser::Parser;
use h1c::semantic::SemanticAnalyzer;
use h1c::tokenizer::Tokenizer;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    match cmd {
        "check" => cmd_check(&args[1..]),
        "emit" => cmd_emit(&args[1..]),
        "build" => cmd_build(&args[1..]),
        "" | "help" | "-h" | "--help" => {
            print_usage();
            Ok(())
        }
        other => {
            print_usage();
            Err(format!("unknown subcommand '{other}'").into())
        }
    }
}

fn print_usage() {
    eprintln!("h1c — H1 language transpiler");
    eprintln!();
    eprintln!("USAGE:");
    eprintln!("  h1c check <file.h1>            tokens, AST, semantic check");
    eprintln!("  h1c emit  <file.h1>            generate C source to stdout");
    eprintln!("  h1c build <file.h1> [-o name]  generate C and compile with $CC (default: cc)");
}

fn cmd_check(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let path = require_path(args, "check")?;
    let source = std::fs::read_to_string(&path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let tokens = Tokenizer::new(&source).tokenize()?;
    println!("Tokens:");
    for t in &tokens {
        println!("  {:?} @ {}:{}", t.kind, t.span.line, t.span.col);
    }
    let program = Parser::new(tokens).parse()?;
    SemanticAnalyzer::new().analyze(&program)?;
    println!("\nParsed Program:");
    println!("{program:#?}");
    Ok(())
}

fn cmd_emit(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let path = require_path(args, "emit")?;
    let program = compile_frontend(&path)?;
    print!("{}", emit_c(&program));
    Ok(())
}

fn cmd_build(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    // 引数解析: <file.h1> [-o name]
    let mut file: Option<PathBuf> = None;
    let mut output = PathBuf::from("a.out");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" => {
                i += 1;
                output = args
                    .get(i)
                    .ok_or("'-o' requires a value")?
                    .into();
            }
            other if file.is_none() => file = Some(PathBuf::from(other)),
            other => return Err(format!("unexpected argument '{other}'").into()),
        }
        i += 1;
    }
    let path = file.ok_or("build: missing <file.h1>")?;
    let program = compile_frontend(&path)?;
    let c_source = emit_c(&program);

    // テンポラリ .c に書き出して cc を呼ぶ
    let tmp_dir = std::env::temp_dir().join(format!("h1c_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir)?;
    let c_path = tmp_dir.join("a.c");
    std::fs::write(&c_path, &c_source)?;

    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let status = Command::new(&cc)
        .arg("-std=c11")
        .arg(&c_path)
        .arg("-o")
        .arg(&output)
        .status()
        .map_err(|e| format!("failed to invoke {cc}: {e}"))?;

    // ベストエフォートで掃除
    let _ = std::fs::remove_dir_all(&tmp_dir);

    if !status.success() {
        return Err(format!("{cc} exited with {status}").into());
    }
    eprintln!("Built: {}", output.display());
    Ok(())
}

fn compile_frontend(path: &Path) -> Result<Program, Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let tokens = Tokenizer::new(&source).tokenize()?;
    let program = Parser::new(tokens).parse()?;
    SemanticAnalyzer::new().analyze(&program)?;
    Ok(program)
}

fn require_path(args: &[String], cmd: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    args.first()
        .map(PathBuf::from)
        .ok_or_else(|| format!("{cmd}: missing <file.h1>").into())
}
