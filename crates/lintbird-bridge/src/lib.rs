//! Audited C ABI bridge to the capability-zero Blood domain core (`blood-core`).
//!
//! This is the ONLY crate in the workspace permitted to contain `unsafe`.
//! All communication crosses via caller-owned UTF-8 JSON `[u8]` slices with
//! explicit bounds checking; no heap pointers are shared across the FFI boundary.

use std::cell::Cell;
use std::ffi::CStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const INITIAL_OUT_BUF: usize = 64 * 1024;
const MAX_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;

unsafe extern "C" {
    fn lintbird_core_dispatch(
        req_ptr: *const u8,
        req_len: usize,
        out_ptr: *mut u8,
        out_len: usize,
        out_len_2: *mut u32,
    ) -> i32;
    fn lbcore_thread_enter() -> i32;
    fn lbcore_thread_leave();
    fn lbcore_last_trap_code() -> i32;
    fn lbcore_last_trap_msg() -> *const std::ffi::c_char;
}

struct ThreadRegistration {
    entered: Cell<bool>,
}

impl ThreadRegistration {
    fn ensure(&self) {
        if !self.entered.get() {
            // SAFETY: Registers the current foreign OS thread with Blood's runtime
            // once before any FFI dispatch on that thread.
            let rc = unsafe { lbcore_thread_enter() };
            if rc == 0 {
                self.entered.set(true);
            }
        }
    }
}

impl Drop for ThreadRegistration {
    fn drop(&mut self) {
        if self.entered.get() {
            // SAFETY: Matches a prior successful `lbcore_thread_enter` on thread exit.
            unsafe { lbcore_thread_leave() };
        }
    }
}

thread_local! {
    static BLOOD_THREAD: ThreadRegistration = const { ThreadRegistration { entered: Cell::new(false) } };
}

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("request exceeds {MAX_PAYLOAD_BYTES} byte cap")]
    PayloadTooLarge,
    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("domain error ({code}): {message}")]
    Domain { code: String, message: String },
    #[error("blood core internal trap ({code}): {message}")]
    Trap { code: i32, message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SymbolMatch {
    pub path: String,
    pub kind: String,
    pub name: String,
    pub signature: String,
    pub start_line: u64,
    pub end_line: u64,
    pub truncated: bool,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OutlineSymbol {
    pub kind: String,
    pub name: String,
    pub signature: String,
    pub start_line: u64,
    pub end_line: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ScoredSymbol {
    pub score: i64,
    pub item: SymbolMatch,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChangedSymbol {
    pub path: String,
    pub kind: String,
    pub name: String,
    pub signature: String,
    pub start_line: u64,
    pub end_line: u64,
    pub changed_lines: Vec<u64>,
    pub truncated: bool,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LintIssue {
    pub line: u64,
    pub rule: String,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SeverityRule {
    pub rule: String,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LintConfigDto {
    pub max_line_length: u64,
    pub disabled_rules: Vec<String>,
    pub only_rules: Vec<String>,
    pub ignore_paths: Vec<String>,
    pub severities: Vec<SeverityRule>,
}

impl Default for LintConfigDto {
    fn default() -> Self {
        Self {
            max_line_length: 120,
            disabled_rules: Vec::new(),
            only_rules: Vec::new(),
            ignore_paths: Vec::new(),
            severities: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FormatPreview {
    pub format: String,
    pub changed: bool,
    pub comments_preserved: bool,
    pub warnings: Vec<String>,
    pub before: String,
    pub after: String,
    pub diff: String,
}

#[derive(Debug, Deserialize)]
struct ErrorDto {
    code: String,
    message: String,
}

#[derive(Debug, Deserialize)]
struct LintResDto {
    issues: Vec<LintIssue>,
}

#[derive(Debug, Deserialize)]
struct FormatResDto {
    preview: FormatPreview,
}

#[derive(Debug, Deserialize)]
struct SearchResDto {
    matches: Vec<ScoredSymbol>,
}

#[derive(Debug, Deserialize)]
struct ChangedSymResDto {
    symbols: Vec<ChangedSymbol>,
}

#[derive(Debug, Deserialize)]
struct ConfigResDto {
    config: LintConfigDto,
}

#[derive(Debug, Deserialize)]
struct DiffResDto {
    diff: String,
}

#[derive(Debug, Deserialize)]
struct OutlineResDto {
    symbols: Vec<OutlineSymbol>,
}

fn read_last_trap() -> BridgeError {
    // SAFETY: Queries thread-local trap state set by Blood's staticlib runtime.
    unsafe {
        let code = lbcore_last_trap_code();
        let ptr = lbcore_last_trap_msg();
        let message = if ptr.is_null() {
            "unknown blood trap".to_string()
        } else {
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        };
        BridgeError::Trap { code, message }
    }
}

fn dispatch_raw<T: for<'de> Deserialize<'de>>(req: &serde_json::Value) -> Result<T, BridgeError> {
    let req_bytes = serde_json::to_vec(req)?;
    if req_bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(BridgeError::PayloadTooLarge);
    }

    BLOOD_THREAD.with(ThreadRegistration::ensure);

    let mut out = vec![0u8; INITIAL_OUT_BUF];
    let mut written: u32 = 0;

    let mut rc = call_dispatch(&req_bytes, &mut out, &mut written);
    if rc == 1 {
        let needed = written as usize;
        if needed > MAX_PAYLOAD_BYTES {
            return Err(BridgeError::PayloadTooLarge);
        }
        out.resize(needed.max(1), 0);
        written = 0;
        rc = call_dispatch(&req_bytes, &mut out, &mut written);
    }

    let used = (written as usize).min(out.len());
    let slice = &out[..used];

    match rc {
        0 => Ok(serde_json::from_slice(slice)?),
        2 => {
            let err: ErrorDto = serde_json::from_slice(slice)?;
            Err(BridgeError::Domain {
                code: err.code,
                message: err.message,
            })
        }
        _ => Err(read_last_trap()),
    }
}

fn call_dispatch(req: &[u8], out: &mut [u8], written: &mut u32) -> i32 {
    // SAFETY: `req` and `out` are distinct, valid slices (`req` read-only, `out`
    // and `written` uniquely borrowed for the duration of the FFI call).
    unsafe {
        lintbird_core_dispatch(
            req.as_ptr(),
            req.len(),
            out.as_mut_ptr(),
            out.len(),
            written as *mut u32,
        )
    }
}

pub fn lint_lines(
    path: &str,
    source: &str,
    lines: &[u64],
    config: &LintConfigDto,
) -> Result<Vec<LintIssue>, BridgeError> {
    let req = serde_json::json!({
        "op": "lint",
        "path": path,
        "source": source,
        "lines": lines,
        "config": config,
    });
    let res: LintResDto = dispatch_raw(&req)?;
    Ok(res.issues)
}

pub fn file_outline(
    path: &str,
    source: &str,
    kind: Option<&str>,
) -> Result<Vec<OutlineSymbol>, BridgeError> {
    let req = serde_json::json!({
        "op": "outline",
        "path": path,
        "source": source,
        "kind": kind,
    });
    let res: OutlineResDto = dispatch_raw(&req)?;
    Ok(res.symbols)
}

pub fn fix_lines(
    path: &str,
    source: &str,
    lines: &[u64],
    config: &LintConfigDto,
) -> Result<FormatPreview, BridgeError> {
    let req = serde_json::json!({
        "op": "fix",
        "path": path,
        "source": source,
        "lines": lines,
        "config": config,
    });
    let res: FormatResDto = dispatch_raw(&req)?;
    Ok(res.preview)
}

pub fn format_preview(
    path: &str,
    source: &str,
    explicit_format: Option<&str>,
    allow_comment_loss: bool,
) -> Result<FormatPreview, BridgeError> {
    let req = serde_json::json!({
        "op": "format",
        "path": path,
        "source": source,
        "format": explicit_format,
        "allow_comment_loss": allow_comment_loss,
    });
    let res: FormatResDto = dispatch_raw(&req)?;
    Ok(res.preview)
}

pub fn parse_lint_config(source: &str) -> Result<LintConfigDto, BridgeError> {
    let req = serde_json::json!({
        "op": "parse_config",
        "source": source,
    });
    let res: ConfigResDto = dispatch_raw(&req)?;
    Ok(res.config)
}

pub struct BloodSearchQuery<'a> {
    pub path: &'a str,
    pub source: &'a str,
    pub query: &'a str,
    pub max_lines: u64,
    pub max_results: u64,
    pub kind: Option<&'a str>,
    pub exact: bool,
    pub fuzzy: bool,
}

pub fn search_symbols(q: &BloodSearchQuery<'_>) -> Result<Vec<ScoredSymbol>, BridgeError> {
    let req = serde_json::json!({
        "op": "search",
        "path": q.path,
        "source": q.source,
        "query": q.query,
        "max_lines": q.max_lines,
        "max_results": q.max_results,
        "kind": q.kind,
        "exact": q.exact,
        "fuzzy": q.fuzzy,
    });
    let res: SearchResDto = dispatch_raw(&req)?;
    Ok(res.matches)
}

pub fn changed_symbols_in_source(
    path: &str,
    source: &str,
    lines: &[u64],
    max_lines: u64,
) -> Result<Vec<ChangedSymbol>, BridgeError> {
    let req = serde_json::json!({
        "op": "changed_symbols",
        "path": path,
        "source": source,
        "lines": lines,
        "max_lines": max_lines,
    });
    let res: ChangedSymResDto = dispatch_raw(&req)?;
    Ok(res.symbols)
}

pub fn unified_diff(path: &str, before: &str, after: &str) -> Result<String, BridgeError> {
    let req = serde_json::json!({
        "op": "diff",
        "path": path,
        "before": before,
        "after": after,
    });
    let res: DiffResDto = dispatch_raw(&req)?;
    Ok(res.diff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_lint_format_diff_and_config() {
        let cfg = parse_lint_config("max_line_length = 80\ndisable = [\"todo_marker\"]\n")
            .expect("config parses");
        assert_eq!(cfg.max_line_length, 80);

        let issues = lint_lines("app.rs", "let x = 1;   \n// TODO: skip\n", &[1, 2], &cfg)
            .expect("lint succeeds");
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].rule, "trailing_whitespace");

        let sec = lint_lines("app.rs", "let k = \"AKIAIOSFODNN7EXAMPLE\";\n", &[1], &cfg)
            .expect("secret lint succeeds");
        assert_eq!(sec.len(), 1);
        assert_eq!(sec[0].rule, "secret_leak");

        let preview = format_preview("cfg.toml", "# keep\nname=\"lintbird\"\n", None, false)
            .expect("toml format succeeds");
        assert!(preview.changed);
        assert!(preview.comments_preserved);
        assert!(preview.after.contains("# keep"));

        let diff = unified_diff("a.txt", "1\n2\n3\n", "1\n2-edit\n3\n").expect("diff succeeds");
        assert!(diff.contains("-2\n+2-edit"));
    }
}
