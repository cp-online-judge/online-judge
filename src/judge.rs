//! src/judge.rs — chấm submission từ A→Z
//!
//! Sửa:
//! - Thêm OutputLimitExceeded / InvalidReturn
//! - find_compiler() tìm rustc ở ~/.cargo/bin khi chạy sudo
//! - Smoke test dùng hết mọi variant → hết warning

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tokio::sync::mpsc::UnboundedSender;

use crate::sandbox::{Sandbox, SandboxConfig, Verdict};

// ============================================================
// Language
// ============================================================

#[derive(Debug, Clone)]
pub struct TestResult {
    pub index: usize,
    pub verdict: JudgeVerdict,
    pub time_sec: f64,
    pub memory_kb: u64,
    pub score: i32,
    pub max_score: i32,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct JudgeOutcome {
    pub verdict: JudgeVerdict,
    /// Max CPU time across all tests đã chạy
    pub max_time_sec: f64,
    /// Max memory across all tests đã chạy
    pub max_memory_kb: u64,
    pub tests: Vec<TestResult>,
    pub score: i32,
    pub max_score: i32,
}

#[derive(Debug, Clone)]
pub enum JudgeProgress {
    Compiling,
    Running(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Cpp,
    C,
    Rust,
    /// Sẽ hỗ trợ sau — hiện chưa dùng được
    Python,
}

impl Language {
    pub fn source_filename(self) -> &'static str {
        match self {
            Self::Cpp => "main.cpp",
            Self::C => "main.c",
            Self::Rust => "main.rs",
            Self::Python => "main.py",
        }
    }

    fn compile_command(self, work: &Path) -> Option<(String, Vec<String>)> {
        let src = work.join(self.source_filename()).to_string_lossy().into_owned();
        let out = work.join("main").to_string_lossy().into_owned();
        match self {
            Self::Cpp => Some((
                "g++".into(),
                vec![
                    "-O2".into(),
                    "-std=c++20".into(),
                    "-Wall".into(),
                    "-o".into(),
                    out,
                    src,
                ],
            )),
            Self::C => Some((
                "gcc".into(),
                vec![
                    "-O2".into(),
                    "-std=c11".into(),
                    "-Wall".into(),
                    "-o".into(),
                    out,
                    src,
                ],
            )),
            Self::Rust => Some((
                "rustc".into(),
                vec!["-O".into(), "-o".into(), out, src],
            )),
            Self::Python => None, // chưa hỗ trợ
        }
    }

    pub fn run_command(self) -> (&'static str, Vec<&'static str>) {
        match self {
            Self::Cpp | Self::C | Self::Rust => ("./main", vec![]),
            Self::Python => ("/usr/bin/python3", vec!["main.py"]),
        }
    }

    /// IR (Invalid Return) dùng cho ngôn ngữ thông dịch.
    fn is_interpreted(self) -> bool {
        matches!(self, Self::Python)
    }
}

// ============================================================
// Comparator
// ============================================================

#[derive(Debug, Clone)]
pub enum Comparator {
    Exact,
    Token,
    Float { abs_eps: f64, rel_eps: f64 },
}

impl Comparator {
    pub fn compare(&self, expected: &str, actual: &str) -> bool {
        match self {
            Self::Exact => compare_exact(expected, actual),
            Self::Token => compare_token(expected, actual),
            Self::Float { abs_eps, rel_eps } => {
                compare_float(expected, actual, *abs_eps, *rel_eps)
            }
        }
    }
}

fn normalize_exact(s: &str) -> String {
    s.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end_matches('\n')
        .to_string()
}

fn compare_exact(expected: &str, actual: &str) -> bool {
    normalize_exact(expected) == normalize_exact(actual)
}

fn compare_token(expected: &str, actual: &str) -> bool {
    expected.split_whitespace().eq(actual.split_whitespace())
}

fn compare_float(expected: &str, actual: &str, abs_eps: f64, rel_eps: f64) -> bool {
    let exp: Vec<&str> = expected.split_whitespace().collect();
    let act: Vec<&str> = actual.split_whitespace().collect();
    if exp.len() != act.len() {
        return false;
    }
    for (e, a) in exp.iter().zip(act.iter()) {
        match (e.parse::<f64>(), a.parse::<f64>()) {
            (Ok(ev), Ok(av)) => {
                let diff = (ev - av).abs();
                let max = ev.abs().max(av.abs());
                if diff > abs_eps && diff > rel_eps * max {
                    return false;
                }
            }
            _ => {
                if e != a {
                    return false;
                }
            }
        }
    }
    true
}

// ============================================================
// Problem & TestCase
// ============================================================

#[derive(Debug, Clone)]
pub struct TestCase {
    pub input: String,
    pub expected_output: String,
}

#[derive(Debug, Clone)]
pub struct Problem {
    pub name: String,
    pub time_limit_sec: f64,
    pub memory_limit_kb: u64,
    /// Nếu output.txt > giá trị này (KB) → OLE
    pub output_limit_kb: u64,
    pub comparator: Comparator,
    pub tests: Vec<TestCase>,
}

// ============================================================
// JudgeVerdict — kết quả cuối cùng
// ============================================================

#[derive(Debug, Clone)]
pub enum JudgeVerdict {
    /// AC — tất cả test PASS
    Accepted,
    /// WA — output sai
    WrongAnswer {
        test: usize,
        expected_preview: String,
        actual_preview: String,
    },
    /// TLE
    TimeLimitExceeded {
        test: usize,
        time_sec: f64,
        wall_sec: f64,
    },
    /// MLE
    MemoryLimitExceeded { test: usize, memory_kb: u64 },
    /// OLE
    OutputLimitExceeded { test: usize, output_kb: u64 },
    /// RTE — C/C++/Rust crash, segfault, non-zero exit
    RuntimeError {
        test: usize,
        exit_code: Option<i32>,
        signal: Option<i32>,
        stderr_preview: String,
    },
    /// IR — Python/Java uncaught exception
    InvalidReturn { test: usize, exit_code: Option<i32> },
    /// CE — compile lỗi
    CompilationError(String),
    /// IE — lỗi hệ thống
    InternalError(String),
}

impl JudgeVerdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Accepted => "AC",
            Self::WrongAnswer { .. } => "WA",
            Self::TimeLimitExceeded { .. } => "TLE",
            Self::MemoryLimitExceeded { .. } => "MLE",
            Self::OutputLimitExceeded { .. } => "OLE",
            Self::RuntimeError { .. } => "RTE",
            Self::InvalidReturn { .. } => "IR",
            Self::CompilationError(_) => "CE",
            Self::InternalError(_) => "IE",
        }
    }

    #[allow(dead_code)]
    pub fn is_accepted(&self) -> bool {
        matches!(self, Self::Accepted)
    }
}

// ============================================================
// TempDir guard
// ============================================================

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<Self> {
        let base = std::env::temp_dir().join(format!(
            "oj-judge-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&base)?;
        Ok(Self(base))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// ============================================================
// Compiler finder — fix sudo PATH
// ============================================================

/// Tìm compiler trong PATH, fallback SUDO_USER's cargo/rustup.
///
/// Khi chạy `sudo ./cpoj`, sudo reset PATH về `/usr/local/sbin:...` —
/// không có `~/.cargo/bin` của user. Hàm này tìm lại qua `SUDO_USER`.
fn find_compiler(name: &str) -> Result<PathBuf, String> {
    // 1. PATH hiện tại
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in path_var.split(':') {
            if dir.is_empty() {
                continue;
            }
            let candidate = Path::new(dir).join(name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    // 2. SUDO_USER's cargo/rustup
    if let Ok(sudo_user) = std::env::var("SUDO_USER") {
        let direct = [
            format!("/home/{sudo_user}/.cargo/bin/{name}"),
            format!("/root/.cargo/bin/{name}"),
        ];
        for c in &direct {
            if Path::new(c).is_file() {
                return Ok(PathBuf::from(c));
            }
        }
        // rustup toolchains: ~/.rustup/toolchains/<name>/bin/
        let rustup = format!("/home/{sudo_user}/.rustup/toolchains");
        if let Ok(entries) = fs::read_dir(&rustup) {
            for entry in entries.flatten() {
                let candidate = entry.path().join("bin").join(name);
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }

    // 3. System paths phổ biến
    for base in &["/usr/bin", "/usr/local/bin"] {
        let candidate = Path::new(base).join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    Err(format!(
        "không tìm thấy `{name}`. Cài hoặc thêm vào PATH. \
         Gợi ý: dùng `sudo -E ./target/release/cpoj` để giữ PATH, \
         hoặc thêm user vào nhóm `isolate` để chạy không cần sudo."
    ))
}

// ============================================================
// Compile
// ============================================================

fn compile(lang: Language, work: &Path) -> Result<(), String> {
    let Some((prog, args)) = lang.compile_command(work) else {
        return Ok(());
    };
    let compiler = find_compiler(&prog)?;

    let mut cmd = Command::new(&compiler);
    cmd.args(&args).current_dir(work);

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    // rustup proxy cần HOME trỏ về user thật khi chạy qua sudo
    if prog == "rustc" {
        if let Ok(sudo_user) = std::env::var("SUDO_USER") {
            let home = format!("/home/{sudo_user}");
            cmd.env("HOME", &home)
                .env("RUSTUP_HOME", format!("{home}/.rustup"))
                .env("CARGO_HOME", format!("{home}/.cargo"));
        }
    }

    let output = cmd
        .output()
        .map_err(|e| format!("không chạy được {}: {e}", compiler.display()))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut diagnostics = String::new();
    if !stdout.trim().is_empty() {
        diagnostics.push_str(stdout.trim());
    }
    if !stderr.trim().is_empty() {
        if !diagnostics.is_empty() {
            diagnostics.push('\n');
        }
        diagnostics.push_str(stderr.trim());
    }

    if !output.status.success() {
        if output.status.code().is_none() {
            return Err(
                "[HỆ THỐNG] Trình biên dịch bị hệ điều hành kill (quá tải RAM/CPU). Vui lòng thử lại sau."
                    .to_string(),
            );
        }
        return Err(format!(
            "compile failed (exit {:?}):\n{}",
            output.status.code(),
            diagnostics
        ));
    }

    if !diagnostics.is_empty() {
        tracing::warn!("compiler diagnostics:\n{diagnostics}");
    }

    Ok(())
}

// ============================================================
// judge() — entry point
// ============================================================

pub fn judge(
    source_code: &str,
    lang: Language,
    problem: &Problem,
    box_id: u32,
    progress_tx: UnboundedSender<JudgeProgress>,
) -> JudgeOutcome {
    let mut max_time_sec: f64 = 0.0;
    let mut max_memory_kb: u64 = 0;
    let mut test_results = Vec::with_capacity(problem.tests.len());

    // helper closure để wrap kết quả
    macro_rules! ret {
        ($v:expr) => {
            return JudgeOutcome {
                verdict: $v,
                max_time_sec,
                max_memory_kb,
                tests: test_results,
                score: 0,
                max_score: 100,
            }
        };
    }

    let work = match TempDir::new() {
        Ok(d) => d,
        Err(e) => ret!(JudgeVerdict::InternalError(format!("tạo temp: {e}"))),
    };

    let src_path = work.path().join(lang.source_filename());
    if let Err(e) = fs::write(&src_path, source_code) {
        ret!(JudgeVerdict::InternalError(format!("ghi source: {e}")));
    }

    let _ = progress_tx.send(JudgeProgress::Compiling);
    if let Err(msg) = compile(lang, work.path()) {
        ret!(JudgeVerdict::CompilationError(msg));
    }

    let binary_host = work.path().join("main");
    if !lang.is_interpreted() && !binary_host.exists() {
        ret!(JudgeVerdict::InternalError("không thấy binary sau compile".into()));
    }

    let mut sb = Sandbox::new(box_id);
    if let Err(e) = sb.init_with_retry() {
        ret!(JudgeVerdict::InternalError(format!("sandbox init: {e}")));
    }

    if !lang.is_interpreted() {
        if let Err(e) = sb.copy_in_exec(&binary_host, "main") {
            ret!(JudgeVerdict::InternalError(format!("copy binary: {e}")));
        }
    }

    let (run_cmd, run_args) = lang.run_command();
    let box_root = match sb.box_root() {
        Ok(p) => p.to_path_buf(),
        Err(e) => ret!(JudgeVerdict::InternalError(format!("box_root: {e}"))),
    };

    let fsize = if problem.output_limit_kb > 0 {
        problem.output_limit_kb.saturating_add(1024)
    } else {
        0
    };

    let mut final_verdict = JudgeVerdict::Accepted;

    for (i, tc) in problem.tests.iter().enumerate() {
        let test_no = i + 1;
        let _ = progress_tx.send(JudgeProgress::Running(test_no));

        if let Err(e) = sb.write_box_file("input.txt", tc.input.as_bytes()) {
            ret!(JudgeVerdict::InternalError(format!("write input test {test_no}: {e}")));
        }

        let _ = fs::remove_file(box_root.join("output.txt"));
        let _ = fs::remove_file(box_root.join("stderr.txt"));

        let cfg = SandboxConfig {
            time_limit_sec: problem.time_limit_sec,
            wall_time_sec: problem.time_limit_sec * 2.0 + 1.0,
            memory_limit_kb: problem.memory_limit_kb,
            file_size_limit_kb: fsize,
            stdin_filename: Some("input.txt".into()),
            stdout_filename: Some("output.txt".into()),
            stderr_filename: Some("stderr.txt".into()),
            ..Default::default()
        };

        let result = match sb.run(run_cmd, &run_args, &cfg) {
            Ok(r) => r,
            Err(e) => ret!(JudgeVerdict::InternalError(format!("run test {test_no}: {e}"))),
        };

        max_time_sec = max_time_sec.max(result.time_sec);
        max_memory_kb = max_memory_kb.max(result.memory_kb);

        let mut test_message = None;
        let mut current_test_verdict = JudgeVerdict::Accepted;

        if problem.output_limit_kb > 0 {
            let out_kb = sb.box_file_size_kb("output.txt");
            if out_kb > problem.output_limit_kb {
                current_test_verdict = JudgeVerdict::OutputLimitExceeded {
                    test: test_no,
                    output_kb: out_kb,
                };
                test_message = Some(format!("Output limit exceeded: {out_kb}KB"));
            }
        }

        if matches!(current_test_verdict, JudgeVerdict::Accepted) {
            match result.verdict {
                Verdict::Ok => {
                    let actual = match sb.read_box_file("output.txt") {
                        Ok(output) => output,
                        Err(error) => {
                            current_test_verdict = JudgeVerdict::InternalError(format!(
                                "read output test {test_no}: {error}"
                            ));
                            String::new()
                        }
                    };
                    if matches!(current_test_verdict, JudgeVerdict::Accepted)
                        && !problem.comparator.compare(&tc.expected_output, &actual)
                    {
                        current_test_verdict = JudgeVerdict::WrongAnswer {
                            test: test_no,
                            expected_preview: truncate(&tc.expected_output, 200),
                            actual_preview: truncate(&actual, 200),
                        };
                        test_message = Some(format!(
                            "Expected: {}\nActual: {}",
                            truncate(&tc.expected_output, 200),
                            truncate(&actual, 200)
                        ));
                    }
                }
                Verdict::TimeLimitExceeded => {
                    current_test_verdict = JudgeVerdict::TimeLimitExceeded {
                    test: test_no,
                    time_sec: result.time_sec,
                    wall_sec: result.wall_time_sec,
                    };
                    test_message = Some("Time limit exceeded".into());
                }
                Verdict::MemoryLimitExceeded => {
                    current_test_verdict = JudgeVerdict::MemoryLimitExceeded {
                        test: test_no,
                        memory_kb: result.memory_kb,
                    };
                    test_message = Some("Memory limit exceeded".into());
                }
                Verdict::RuntimeError => {
                    if lang.is_interpreted() {
                        current_test_verdict = JudgeVerdict::InvalidReturn {
                            test: test_no,
                            exit_code: result.exit_code,
                        };
                    } else {
                        let stderr = sb.read_box_file("stderr.txt").unwrap_or_default();
                        current_test_verdict = JudgeVerdict::RuntimeError {
                            test: test_no,
                            exit_code: result.exit_code,
                            signal: result.signal,
                            stderr_preview: truncate(&stderr, 500),
                        };
                        test_message = Some(stderr);
                    }
                }
                Verdict::InternalError => {
                    current_test_verdict = JudgeVerdict::InternalError(format!(
                        "sandbox IE test {test_no}: {}",
                        result.message
                    ));
                    test_message = Some(result.message);
                }
            }
        }

        let test_score = if matches!(current_test_verdict, JudgeVerdict::Accepted) {
            1
        } else {
            0
        };
        if test_score == 0 && matches!(final_verdict, JudgeVerdict::Accepted) {
            final_verdict = current_test_verdict.clone();
        }
        let is_internal_error = matches!(current_test_verdict, JudgeVerdict::InternalError(_));
        test_results.push(TestResult {
            index: test_no,
            verdict: current_test_verdict,
            time_sec: result.time_sec,
            memory_kb: result.memory_kb,
            score: test_score,
            max_score: 1,
            message: test_message,
        });

        if is_internal_error {
            let _ = sb.cleanup();
            return JudgeOutcome {
                verdict: final_verdict,
                max_time_sec,
                max_memory_kb,
                tests: test_results,
                score: 0,
                max_score: 100,
            };
        }
    }

    let _ = sb.cleanup();
    let total_tests = test_results.len();
    let passed_tests = test_results
        .iter()
        .filter(|test| test.score == test.max_score)
        .count();
    let score = if total_tests == 0 {
        0
    } else {
        ((passed_tests as f64 / total_tests as f64) * 100.0) as i32
    };

    JudgeOutcome {
        verdict: final_verdict,
        max_time_sec,
        max_memory_kb,
        tests: test_results,
        score,
        max_score: 100,
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}...(truncated)", &s[..max])
    }
}

// ============================================================
// Smoke test
// ============================================================

pub fn smoke_test() -> Result<(), Box<dyn std::error::Error>> {
    println!("\n========== JUDGE SMOKE TEST ==========");

    let problem = Problem {
        name: "A+B".into(),
        time_limit_sec: 1.0,
        memory_limit_kb: 256 * 1024,
        output_limit_kb: 1024,
        comparator: Comparator::Exact,
        tests: vec![
            TestCase {
                input: "3 5\n".into(),
                expected_output: "8\n".into(),
            },
            TestCase {
                input: "10 20\n".into(),
                expected_output: "30\n".into(),
            },
            TestCase {
                input: "-1 1\n".into(),
                expected_output: "0\n".into(),
            },
        ],
    };
    println!("Problem: {}", problem.name);

    let cpp_ac = r#"#include <iostream>
int main(){int a,b;std::cin>>a>>b;std::cout<<a+b<<"\n";}"#;

    let c_ac = r#"#include <stdio.h>
int main(){int a,b;scanf("%d%d",&a,&b);printf("%d\n",a+b);}"#;

    let rust_ac = r#"
use std::io::{self, Read};
fn main() {
    let mut s = String::new();
    io::stdin().read_to_string(&mut s).unwrap();
    let mut it = s.split_whitespace();
    let a: i64 = it.next().unwrap().parse().unwrap();
    let b: i64 = it.next().unwrap().parse().unwrap();
    println!("{}", a + b);
}
"#;

    let cpp_wa = r#"#include <iostream>
int main(){std::cout<<"42\n";}"#;

    let cpp_ce = "not valid c++ at all !!!";

    let cpp_tle = r#"int main(){while(true){}}"#;

    let cpp_rte = r#"int main(){volatile int* p=(volatile int*)0;*p=42;return 0;}"#;

    let cpp_ole = r#"#include <cstdio>
int main(){for(int i=0;i<20000000;i++)puts("XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX");}"#;

    let cases: &[(&str, &str, Language)] = &[
        ("AC ", cpp_ac, Language::Cpp),
        ("AC ", c_ac, Language::C),
        ("AC ", rust_ac, Language::Rust),
        ("WA ", cpp_wa, Language::Cpp),
        ("CE ", cpp_ce, Language::Cpp),
        ("TLE", cpp_tle, Language::Cpp),
        ("RTE", cpp_rte, Language::Cpp),
        ("OLE", cpp_ole, Language::Cpp),
    ];

    for (label, src, lang) in cases {
        let (progress_tx, _progress_rx) = tokio::sync::mpsc::unbounded_channel();
        let outcome = judge(src, *lang, &problem, 0, progress_tx);
        print_verdict(label, &outcome.verdict);
        println!(
            "       ↳ {:.3}s {}KB",
            outcome.max_time_sec, outcome.max_memory_kb
        );
    }

    // ---- Test comparator ----
    println!("\n-- Comparator --");
    let ex = Comparator::Exact;
    let tok = Comparator::Token;
    let flt = Comparator::Float {
        abs_eps: 1e-6,
        rel_eps: 1e-6,
    };
    assert!(ex.compare("8\n", "8"));
    assert!(ex.compare("8\n", "8\n\n"));
    assert!(!ex.compare("8", "9"));
    assert!(tok.compare("1 2 3", "1   2\n3"));
    assert!(flt.compare("3.141592", "3.141593"));
    assert!(!flt.compare("3.14", "3.15"));
    println!("  Exact ✔ / Token ✔ / Float ✔");

    println!("✅ Judge smoke test done");
    Ok(())
}

fn print_verdict(label: &str, v: &JudgeVerdict) {
    match v {
        JudgeVerdict::Accepted => println!("[{label}] AC"),
        JudgeVerdict::WrongAnswer { test, expected_preview, actual_preview } => {
            println!(
                "[{label}] WA test={test} expected={expected_preview:?} actual={actual_preview:?}"
            );
        }
        JudgeVerdict::TimeLimitExceeded { test, time_sec, wall_sec } => {
            println!("[{label}] TLE test={test} time={time_sec:.3}s wall={wall_sec:.3}s");
        }
        JudgeVerdict::MemoryLimitExceeded { test, memory_kb } => {
            println!("[{label}] MLE test={test} mem={memory_kb}KB");
        }
        JudgeVerdict::OutputLimitExceeded { test, output_kb } => {
            println!("[{label}] OLE test={test} output={output_kb}KB");
        }
        JudgeVerdict::RuntimeError { test, exit_code, signal, stderr_preview } => {
            let first = stderr_preview.lines().next().unwrap_or("");
            println!(
                "[{label}] RTE test={test} exit={exit_code:?} signal={signal:?} stderr={first:?}"
            );
        }
        JudgeVerdict::InvalidReturn { test, exit_code } => {
            println!("[{label}] IR test={test} exit={exit_code:?}");
        }
        JudgeVerdict::CompilationError(msg) => {
            let first = msg.lines().next().unwrap_or("");
            println!("[{label}] CE: {first}");
        }
        JudgeVerdict::InternalError(msg) => {
            println!("[{label}] IE: {msg}");
        }
    }
}