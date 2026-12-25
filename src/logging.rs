//! Python-`logging`-compatible log files so the existing HEP dashboard log parsers keep working.
//! Format: `%(asctime)s - HEP_parquet_generation - LEVEL - message`.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Global console switch for the Python-style `print()` messages of the library modules
/// (`say!`). Set by `-q/--quiet`; log files are unaffected.
pub static QUIET: AtomicBool = AtomicBool::new(false);

pub fn set_quiet(q: bool) {
    QUIET.store(q, Ordering::Relaxed);
}

pub fn is_quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

/// `println!` that is silenced by `--quiet`.
#[macro_export]
macro_rules! say {
    ($($t:tt)*) => {
        if !$crate::logging::is_quiet() {
            println!($($t)*);
        }
    };
}

pub struct Logger {
    files: Mutex<Vec<std::fs::File>>,
    pub run_log: PathBuf,
    pub quiet: bool,
}

impl Logger {
    pub fn new(log_dir: &Path, run_log_name: &str, quiet: bool) -> anyhow::Result<Logger> {
        std::fs::create_dir_all(log_dir)?;
        let main = OpenOptions::new().create(true).append(true).open(log_dir.join("hep_parquet_generation.log"))?;
        let run_log = log_dir.join(run_log_name);
        let run = OpenOptions::new().create(true).append(true).open(&run_log)?;
        Ok(Logger { files: Mutex::new(vec![main, run]), run_log, quiet })
    }

    pub fn log(&self, level: &str, msg: &str) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S,%3f");
        let line = format!("{ts} - HEP_parquet_generation - {level} - {msg}\n");
        let mut f = self.files.lock().unwrap();
        for (i, h) in f.iter_mut().enumerate() {
            // the shared log is INFO+ (Python basicConfig level), run log is DEBUG+
            if i == 0 && level == "DEBUG" {
                continue;
            }
            let _ = h.write_all(line.as_bytes());
        }
    }
    pub fn info(&self, msg: &str) {
        self.log("INFO", msg)
    }
    pub fn warning(&self, msg: &str) {
        self.log("WARNING", msg)
    }
    pub fn error(&self, msg: &str) {
        self.log("ERROR", msg)
    }
    pub fn debug(&self, msg: &str) {
        self.log("DEBUG", msg)
    }

    /// `log_stage` helper from process_patients_n1_stage_hep: prints + logs with prefixes.
    pub fn stage(&self, stage: &str, msg: &str, patient: Option<&str>, file: Option<&Path>, level: &str) {
        let mut parts = vec![format!("[{stage}]")];
        if let Some(p) = patient {
            parts.push(format!("[patient={p}]"));
        }
        if let Some(f) = file {
            parts.push(format!("[file={}]", f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()));
        }
        let text = format!("{} {}", parts.join(" "), msg);
        if !self.quiet {
            println!("{text}");
        }
        self.log(level, &text);
    }
}

/// "rss X MiB, peak Y MiB" from /proc/self/status (Linux; empty elsewhere). Profiling aid.
pub fn mem_status() -> String {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let get = |k: &str| s.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
    if s.is_empty() { String::new() } else { format!("rss {:.0} MiB, peak {:.0} MiB", get("VmRSS:"), get("VmHWM:")) }
}

static STAGE_TIMES: std::sync::Mutex<Vec<(String, f64)>> = std::sync::Mutex::new(Vec::new());

/// Add `secs` to the named pipeline stage (summed over recordings; benchmark aid, see NEEG4SPEED_STAGE_TIMES).
pub fn stage_time(name: &str, secs: f64) {
    let mut v = STAGE_TIMES.lock().unwrap();
    match v.iter_mut().find(|(n, _)| n == name) {
        Some(e) => e.1 += secs,
        None => v.push((name.to_string(), secs)),
    }
}

/// `{"stage_times": {...}}` for the stages timed so far.
pub fn stage_times_json() -> String {
    let v = STAGE_TIMES.lock().unwrap();
    let m: serde_json::Map<String, serde_json::Value> = v.iter().map(|(n, t)| (n.clone(), serde_json::json!(t))).collect();
    serde_json::json!({ "stage_times": m }).to_string()
}
