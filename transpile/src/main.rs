use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use h1c::ast::Program;
use h1c::codegen::emit_c;
use h1c::diagnostic::CompileError;
use h1c::parser::Parser;
use h1c::semantic::SemanticAnalyzer;
use h1c::tokenizer::Tokenizer;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Diagnostic(rendered)) => {
            eprint!("{rendered}");
            ExitCode::FAILURE
        }
        Err(CliError::Other(e)) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// CLI の失敗。ソース由来のエラーは該当行付きで整形済みの文字列を持つ。
enum CliError {
    Diagnostic(String),
    Other(Box<dyn std::error::Error>),
}

impl<E: Into<Box<dyn std::error::Error>>> From<E> for CliError {
    fn from(e: E) -> Self {
        CliError::Other(e.into())
    }
}

type CliResult<T> = Result<T, CliError>;

/// フロントエンドのエラーをソース行付きの診断に変換する。
fn diagnose(path: &Path, source: &str) -> impl Fn(CompileError) -> CliError {
    let color = use_color();
    move |e| CliError::Diagnostic(e.render(source, &path.display().to_string(), color))
}

/// stderr が端末で、`NO_COLOR` (https://no-color.org) が未設定のときだけ着色する。
fn use_color() -> bool {
    std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty())
}

fn run(args: &[String]) -> CliResult<()> {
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
    eprintln!("  h1c build <file.h1> [-o name] [-O0|-O1|-O2|-O3|-Os] [-g]");
    eprintln!("                                 generate C and compile with $CC (default: cc)");
}

fn cmd_check(args: &[String]) -> CliResult<()> {
    let path = require_path(args, "check")?;
    let source = read_source(&path)?;
    let diag = diagnose(&path, &source);
    let tokens = Tokenizer::new(&source)
        .tokenize()
        .map_err(|e| diag(e.into()))?;
    println!("Tokens:");
    for t in &tokens {
        println!("  {:?} @ {}:{}", t.kind, t.span.line, t.span.col);
    }
    let program = Parser::new(tokens).parse().map_err(|e| diag(e.into()))?;
    SemanticAnalyzer::new()
        .analyze(&program)
        .map_err(|e| diag(e.into()))?;
    println!("\nParsed Program:");
    println!("{program:#?}");
    Ok(())
}

fn cmd_emit(args: &[String]) -> CliResult<()> {
    let path = require_path(args, "emit")?;
    let program = compile_frontend(&path)?;
    print!("{}", emit_c(&program));
    Ok(())
}

/// `build` サブコマンドの引数。
#[derive(Debug, PartialEq)]
struct BuildOptions {
    file: PathBuf,
    output: PathBuf,
    /// `-O0` 〜 `-O3`, `-Os`。未指定なら C コンパイラの既定に任せる。
    opt_level: Option<&'static str>,
    /// `-g`: デバッグシンボルを付ける。
    debug: bool,
}

impl BuildOptions {
    /// 引数解析: `<file.h1> [-o name] [-O0|-O1|-O2|-O3|-Os] [-g]`。
    /// `-O` は複数指定すると最後のものが有効 (cc と同じ)。
    fn parse(args: &[String]) -> Result<Self, String> {
        const OPT_LEVELS: [&str; 5] = ["-O0", "-O1", "-O2", "-O3", "-Os"];
        let mut file: Option<PathBuf> = None;
        let mut output = PathBuf::from("a.out");
        let mut opt_level = None;
        let mut debug = false;
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "-o" => output = it.next().ok_or("'-o' requires a value")?.into(),
                "-g" => debug = true,
                o if o.starts_with("-O") => {
                    opt_level = Some(*OPT_LEVELS.iter().find(|&&l| l == o).ok_or_else(|| {
                        format!(
                            "unsupported optimization flag '{o}' (expected one of {})",
                            OPT_LEVELS.join(", ")
                        )
                    })?);
                }
                o if o.starts_with('-') => return Err(format!("unknown option '{o}'")),
                other if file.is_none() => file = Some(PathBuf::from(other)),
                other => return Err(format!("unexpected argument '{other}'")),
            }
        }
        Ok(Self {
            file: file.ok_or("build: missing <file.h1>")?,
            output,
            opt_level,
            debug,
        })
    }

    /// C コンパイラに渡す追加フラグ。
    fn cc_flags(&self) -> Vec<&'static str> {
        self.opt_level
            .into_iter()
            .chain(self.debug.then_some("-g"))
            .collect()
    }
}

fn cmd_build(args: &[String]) -> CliResult<()> {
    let opts = BuildOptions::parse(args)?;
    let program = compile_frontend(&opts.file)?;
    let c_source = emit_c(&program);

    // テンポラリ .c に書き出して cc を呼ぶ
    let tmp_dir = std::env::temp_dir().join(format!("h1c_{}", std::process::id()));
    std::fs::create_dir_all(&tmp_dir)?;
    let c_path = tmp_dir.join("a.c");
    std::fs::write(&c_path, &c_source)?;

    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let output = &opts.output;
    let status = Command::new(&cc)
        .arg("-std=c11")
        .args(opts.cc_flags())
        .arg(&c_path)
        .arg("-o")
        .arg(output)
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

fn compile_frontend(path: &Path) -> CliResult<Program> {
    let source = read_source(path)?;
    frontend(&source).map_err(diagnose(path, &source))
}

fn frontend(source: &str) -> Result<Program, CompileError> {
    let tokens = Tokenizer::new(source).tokenize()?;
    let program = Parser::new(tokens).parse()?;
    SemanticAnalyzer::new().analyze(&program)?;
    Ok(program)
}

fn read_source(path: &Path) -> CliResult<String> {
    std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()).into())
}

fn require_path(args: &[String], cmd: &str) -> CliResult<PathBuf> {
    args.first()
        .map(PathBuf::from)
        .ok_or_else(|| format!("{cmd}: missing <file.h1>").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<BuildOptions, String> {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        BuildOptions::parse(&args)
    }

    #[test]
    fn defaults() {
        let o = parse(&["a.h1"]).unwrap();
        assert_eq!(o.file, PathBuf::from("a.h1"));
        assert_eq!(o.output, PathBuf::from("a.out"));
        assert_eq!(o.opt_level, None);
        assert!(!o.debug);
        assert!(o.cc_flags().is_empty());
    }

    #[test]
    fn opt_and_debug_in_any_order() {
        let o = parse(&["-g", "-O2", "a.h1", "-o", "x"]).unwrap();
        assert_eq!(o.file, PathBuf::from("a.h1"));
        assert_eq!(o.output, PathBuf::from("x"));
        assert_eq!(o.cc_flags(), vec!["-O2", "-g"]);
    }

    #[test]
    fn last_opt_level_wins() {
        let o = parse(&["a.h1", "-O3", "-Os"]).unwrap();
        assert_eq!(o.cc_flags(), vec!["-Os"]);
    }

    #[test]
    fn rejects_unsupported_opt_level() {
        for bad in ["-O", "-O4", "-Ofast", "-Oz"] {
            let e = parse(&["a.h1", bad]).unwrap_err();
            assert!(e.contains("unsupported optimization flag"), "{bad}: {e}");
        }
    }

    #[test]
    fn rejects_unknown_option() {
        assert_eq!(parse(&["a.h1", "-x"]).unwrap_err(), "unknown option '-x'");
    }

    #[test]
    fn missing_values() {
        assert_eq!(parse(&["a.h1", "-o"]).unwrap_err(), "'-o' requires a value");
        assert_eq!(parse(&["-O2"]).unwrap_err(), "build: missing <file.h1>");
        assert_eq!(
            parse(&["a.h1", "b.h1"]).unwrap_err(),
            "unexpected argument 'b.h1'"
        );
    }
}
