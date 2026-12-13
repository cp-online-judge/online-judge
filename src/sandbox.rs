//! src/sandbox.rs — wrapper isolate
//! Sửa: thêm file_size_limit_kb (chống disk fill + hỗ trợ OLE detection),
//!       box_file_size_kb() để judge check OLE.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// ============================================================
// Error
// ============================================================

#[derive(Debug)]
pub enum SandboxError {
    Io(io::Error),
    Isolate(String),
    MissingMeta(String),
    NotInitialized,
}

impl std::fmt::Display for SandboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io: {e}"),
            Self::Isolate(msg) => write!(f, "isolate: {msg}"),
            Self::MissingMeta(msg) => write!(f, "missing meta: {msg}"),
            Self::NotInitialized => write!(f, "sandbox chưa init"),
        }
    }
}

impl std::error::Error for SandboxError {}
impl From<io::Error> for SandboxError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

// ============================================================
// Verdict
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    TimeLimitExceeded,
    MemoryLimitExceeded,
    RuntimeError,
    InternalError,
}

impl Verdict {
    #[allow(dead_code)] // Dùng trong debug log / future CLI
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::TimeLimitExceeded => "TLE",
            Self::MemoryLimitExceeded => "MLE",
            Self::RuntimeError => "RE",
            Self::InternalError => "IE",
        }
    }
}

// ============================================================
// Config / Result
// ============================================================

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub time_limit_sec: f64,
    pub wall_time_sec: f64,
    pub memory_limit_kb: u64,
    pub stack_limit_kb: u64,
    pub process_limit: u32,
    /// Giới hạn kích thước file — chống chương trình spam disk.
    /// `--fsize` của isolate. 0 = unlimited.
    pub file_size_limit_kb: u64,
    pub stdin_filename: Option<String>,
    pub stdout_filename: Option<String>,
    pub stderr_filename: Option<String>,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            time_limit_sec: 1.0,
            wall_time_sec: 0.0,
            memory_limit_kb: 256 * 1024,
            stack_limit_kb: 8 * 1024,
            process_limit: 64,
            file_size_limit_kb: 0, // unlimited (isolate default)
            stdin_filename: None,
            stdout_filename: None,
            stderr_filename: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SandboxResult {
    pub verdict: Verdict,
    pub time_sec: f64,
    pub wall_time_sec: f64,
    pub memory_kb: u64,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub message: String,
    pub killed_by_sandbox: bool,
}

// ============================================================
// Sandbox
// ============================================================

pub struct Sandbox {
    box_id: u32,
    box_root: Option<PathBuf>,
    initialized: bool,
}

impl Sandbox {
    pub fn new(box_id: u32) -> Self {
        Self {
            box_id,
            box_root: None,
            initialized: false,
        }
    }

    #[allow(dead_code)] // Public API surface
    pub fn box_id(&self) -> u32 {
        self.box_id
    }

    pub fn box_root(&self) -> Result<&Path, SandboxError> {
        self.box_root
            .as_deref()
            .ok_or(SandboxError::NotInitialized)
    }

    pub fn init(&mut self) -> Result<(), SandboxError> {
        let mut cmd = Command::new("isolate");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let out = cmd
            .args(["--init", "--wait"])
            .arg(format!("--box-id={}", self.box_id))
            .output()?;
        if !out.status.success() {
            return Err(SandboxError::Isolate(format!(
                "isolate --init failed (exit {:?}): {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if path.is_empty() {
            return Err(SandboxError::Isolate(
                "isolate --init không trả về box path".into(),
            ));
        }
        self.box_root = Some(PathBuf::from(path).join("box"));
        self.initialized = true;
        Ok(())
    }

    pub fn init_with_retry(&mut self) -> Result<(), SandboxError> {
        let mut attempt = 0;
        loop {
            match self.init() {
                Ok(()) => return Ok(()),
                Err(error) if attempt == 2 => return Err(error),
                Err(error) => {
                    tracing::warn!(
                        "isolate init attempt {} failed: {error} — cleaning up and retrying",
                        attempt + 1
                    );
                    let mut cmd = Command::new("isolate");
                    #[cfg(unix)]
                    {
                        use std::os::unix::process::CommandExt;
                        cmd.process_group(0);
                    }
                    match cmd
                        .args(["--cleanup", "--wait"])
                        .arg(format!("--box-id={}", self.box_id))
                        .output()
                    {
                        Ok(output) if !output.status.success() => {
                            tracing::warn!(
                                "isolate cleanup before retry failed (exit {:?}): {}",
                                output.status.code(),
                                String::from_utf8_lossy(&output.stderr).trim()
                            );
                        }
                        Ok(_) => {}
                        Err(cleanup_error) => {
                            tracing::warn!("could not run isolate cleanup before retry: {cleanup_error}");
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    attempt += 1;
                }
            }
        }
    }

    pub fn copy_in(&self, host_path: &Path, box_path: &str) -> Result<(), SandboxError> {
        let dst = self.box_root()?.join(box_path);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(host_path, &dst)?;
        Ok(())
    }

    pub fn copy_in_exec(&self, host_path: &Path, box_path: &str) -> Result<(), SandboxError> {
        self.copy_in(host_path, box_path)?;
        let dst = self.box_root()?.join(box_path);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&dst)?.permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&dst, perms)?;
        }
        Ok(())
    }

    #[allow(dead_code)] // Dùng khi debug — copy output ra host để xem
    pub fn copy_out(&self, box_path: &str, host_path: &Path) -> Result<(), SandboxError> {
        let src = self.box_root()?.join(box_path);
        if let Some(parent) = host_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&src, host_path)?;
        Ok(())
    }

    pub fn read_box_file(&self, box_path: &str) -> Result<String, SandboxError> {
        Ok(fs::read_to_string(self.box_root()?.join(box_path))?)
    }

    pub fn write_box_file(&self, box_path: &str, content: &[u8]) -> Result<(), SandboxError> {
        let dst = self.box_root()?.join(box_path);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(dst, content)?;
        Ok(())
    }

    /// Kích thước file trong box (KB). Trả 0 nếu file không tồn tại.
    /// Dùng để detect OLE (Output Limit Exceeded) sau khi run.
    pub fn box_file_size_kb(&self, box_path: &str) -> u64 {
        self.box_root()
            .ok()
            .and_then(|root| fs::metadata(root.join(box_path)).ok())
            .map(|m| m.len() / 1024)
            .unwrap_or(0)
    }

    pub fn run(
        &self,
        command: &str,
        args: &[&str],
        cfg: &SandboxConfig,
    ) -> Result<SandboxResult, SandboxError> {
        let meta_path = std::env::temp_dir().join(format!(
            "isolate-meta-{}-{}-{}.txt",
            self.box_id,
            std::process::id(),
            nanos_since_epoch()
        ));

        let mut cmd = Command::new("isolate");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        cmd.arg("--run")
            .arg("--wait")
            .arg(format!("--box-id={}", self.box_id))
            .arg(format!("--time={:.3}", cfg.time_limit_sec))
            .arg(format!("--mem={}", cfg.memory_limit_kb))
            .arg(format!("--stack={}", cfg.stack_limit_kb))
            .arg(format!("--processes={}", cfg.process_limit))
            .arg(format!("--meta={}", meta_path.display()));

        if cfg.wall_time_sec > 0.0 {
            cmd.arg(format!("--wall-time={:.3}", cfg.wall_time_sec));
        }
        if cfg.file_size_limit_kb > 0 {
            cmd.arg(format!("--fsize={}", cfg.file_size_limit_kb));
        }
        if let Some(s) = &cfg.stdin_filename {
            cmd.arg(format!("--stdin={s}"));
        }
        if let Some(s) = &cfg.stdout_filename {
            cmd.arg(format!("--stdout={s}"));
        }
        if let Some(s) = &cfg.stderr_filename {
            cmd.arg(format!("--stderr={s}"));
        }

        cmd.arg("--").arg(command).args(args);
        cmd.stdout(Stdio::null()).stderr(Stdio::piped());

        let output = cmd.output()?;

        let meta_content = match fs::read_to_string(&meta_path) {
            Ok(s) => s,
            Err(e) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(SandboxError::MissingMeta(format!(
                    "{}: {} (stderr: {})",
                    meta_path.display(),
                    e,
                    stderr.trim()
                )));
            }
        };
        let _ = fs::remove_file(&meta_path);

        let meta = parse_meta(&meta_content);
        Ok(build_result(&meta, cfg))
    }

    pub fn cleanup(&mut self) -> Result<(), SandboxError> {
        if !self.initialized {
            return Ok(());
        }
        let mut cmd = Command::new("isolate");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let out = cmd
            .args(["--cleanup", "--wait"])
            .arg(format!("--box-id={}", self.box_id))
            .output()?;
        self.initialized = false;
        self.box_root = None;
        if !out.status.success() {
            return Err(SandboxError::Isolate(format!(
                "isolate --cleanup failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Ok(())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

// ============================================================
// Helpers
// ============================================================

fn nanos_since_epoch() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

fn parse_meta(content: &str) -> HashMap<String, String> {
    content
        .lines()
        .filter_map(|line| {
            line.split_once(':')
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        })
        .collect()
}

fn build_result(meta: &HashMap<String, String>, cfg: &SandboxConfig) -> SandboxResult {
    let time_sec = meta.get("time").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let wall_time_sec = meta
        .get("time-wall")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let memory_kb: u64 = meta
        .get("cg-mem")
        .or_else(|| meta.get("max-rss"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let exit_code = meta.get("exitcode").and_then(|s| s.parse::<i32>().ok());
    let exit_sig = meta.get("exitsig").and_then(|s| s.parse::<i32>().ok());
    let signal = exit_sig.or_else(|| {
        exit_code.and_then(|c| {
            if (129..=192).contains(&c) {
                Some(c - 128)
            } else {
                None
            }
        })
    });
    let status = meta.get("status").map(|s| s.as_str()).unwrap_or("OK");
    let message = meta.get("message").cloned().unwrap_or_default();
    let killed_by_sandbox = meta.get("killed").map(|s| s == "1").unwrap_or(false)
        || meta.contains_key("cg-oom-killed");

    let verdict = match status {
        "TO" => Verdict::TimeLimitExceeded,
        "XX" => Verdict::InternalError,
        "SG" | "RE" => {
            let oom = meta.contains_key("cg-oom-killed")
                || (cfg.memory_limit_kb > 0
                    && memory_kb >= cfg.memory_limit_kb.saturating_sub(4096));
            if oom {
                Verdict::MemoryLimitExceeded
            } else {
                Verdict::RuntimeError
            }
        }
        _ => match exit_code {
            Some(0) => Verdict::Ok,
            Some(_) => Verdict::RuntimeError,
            None => Verdict::InternalError,
        },
    };

    SandboxResult {
        verdict,
        time_sec,
        wall_time_sec,
        memory_kb,
        exit_code,
        signal,
        message,
        killed_by_sandbox,
    }
}