#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::Path;

use lintbird_bridge::{
    ChangedSymbol, FormatPreview, LintConfigDto, LintIssue, OutlineSymbol, SymbolMatch,
};
use lintbird_infra::ast::{self, ReferenceHit};
use lintbird_infra::git;
use lintbird_infra::jail::{format_rel_display, WorkspaceJail};
use lintbird_infra::InfraError;
use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Infra(#[from] InfraError),
    #[error("{0}")]
    Bridge(#[from] lintbird_bridge::BridgeError),
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Telemetry {
    pub file_lines: u64,
    pub returned_lines: u64,
    pub estimated_tokens_saved: u64,
}

fn compute_telemetry(
    total_lines: u64,
    total_bytes: usize,
    returned_lines: u64,
    returned_bytes: usize,
) -> Telemetry {
    let saved_bytes = total_bytes.saturating_sub(returned_bytes) as u64;
    Telemetry {
        file_lines: total_lines,
        returned_lines,
        estimated_tokens_saved: saved_bytes / 4,
    }
}

#[derive(Debug, Clone)]
pub struct SearchRequest {
    pub query: String,
    pub path: String,
    pub max_lines: u64,
    pub max_results: u64,
    pub kind: Option<String>,
    pub exact: bool,
    pub exts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResult {
    pub path: String,
    pub count: u64,
    pub matches: Vec<SymbolMatch>,
    pub telemetry: Telemetry,
}

#[derive(Debug, Clone)]
pub struct FileOutlineRequest {
    pub path: String,
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileOutlineResult {
    pub path: String,
    pub count: u64,
    pub symbols: Vec<OutlineSymbol>,
    pub telemetry: Telemetry,
}

#[derive(Debug, Clone)]
pub struct ReferencesRequest {
    pub query: String,
    pub path: String,
    pub max_results: u64,
    pub exts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReferencesResult {
    pub query: String,
    pub path: String,
    pub count: u64,
    pub references: Vec<ReferenceHit>,
}

#[derive(Debug, Clone)]
pub struct ContextSliceRequest {
    pub path: String,
    pub line: u64,
    pub max_lines: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextSliceResult {
    pub path: String,
    pub line: u64,
    pub enclosing: SymbolMatch,
    pub related_types: Vec<SymbolMatch>,
    pub telemetry: Telemetry,
}

#[derive(Debug, Clone)]
pub struct EditSymbolRequest {
    pub path: String,
    pub symbol: String,
    pub kind: Option<String>,
    pub replacement: String,
    pub apply: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EditSymbolResult {
    pub path: String,
    pub symbol: String,
    pub start_line: u64,
    pub end_line: u64,
    pub changed: bool,
    pub applied: bool,
    pub before: String,
    pub after: String,
    pub diff: String,
}

#[derive(Debug, Clone)]
pub struct LintRequest {
    pub path: String,
    pub lines: Option<Vec<u64>>,
    pub base: Option<String>,
    pub staged: bool,
    pub fix: bool,
    pub apply: bool,
    pub only_rules: Vec<String>,
    pub ignore_rules: Vec<String>,
    pub max_line_length: Option<u64>,
    pub max_files: Option<u64>,
    pub max_lines: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileLintReport {
    pub file: String,
    pub count: u64,
    pub issues: Vec<LintIssue>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileFixReport {
    pub file: String,
    pub changed: bool,
    pub applied: bool,
    pub diff: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoLintReport {
    pub file: String,
    pub count: u64,
    pub is_single_file: bool,
    pub changed_files_count: u64,
    pub changed_lines_count: u64,
    pub warnings: Vec<String>,
    pub issues: Vec<LintIssue>,
    pub files: Vec<FileLintReport>,
    pub fixes: Vec<FileFixReport>,
}

#[derive(Debug, Clone)]
pub struct ChangedSymbolsRequest {
    pub path: String,
    pub base: Option<String>,
    pub staged: bool,
    pub max_lines: u64,
    pub max_results: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChangedSymbolsResult {
    pub path: String,
    pub count: u64,
    pub symbols: Vec<ChangedSymbol>,
    pub telemetry: Telemetry,
}

#[derive(Debug, Clone)]
pub struct FormatRequest {
    pub path: String,
    pub explicit_format: Option<String>,
    pub apply: bool,
    pub allow_comment_loss: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HookReport {
    pub passed: bool,
    pub staged_files: u64,
    pub lint_count: u64,
    pub format_needs_changes: Vec<String>,
    pub files: Vec<FileLintReport>,
}

fn all_line_numbers(source: &str) -> Vec<u64> {
    let total = source.lines().count() as u64;
    (1..=total).collect()
}

fn is_path_ignored(path: &str, cfg: &LintConfigDto) -> bool {
    cfg.ignore_paths.iter().any(|pat| {
        !pat.is_empty()
            && (path == pat || path.starts_with(pat) || path.ends_with(pat) || path.contains(pat))
    })
}

pub fn search(jail: &WorkspaceJail, req: &SearchRequest) -> Result<SearchResult, AppError> {
    let rel = jail.resolve_rel(Path::new(&req.path))?;
    let cfg = jail.load_config(&rel)?;
    let files = git::collect_files(jail, &rel, &req.exts, &cfg.ignore_paths)?;
    let max_lines = if req.max_lines == 0 { 60 } else { req.max_lines };
    let max_results = if req.max_results == 0 { 20 } else { req.max_results };

    let mut all_scored = Vec::new();
    let mut searched_lines: u64 = 0;
    let mut searched_bytes: usize = 0;
    let mut matched_paths = BTreeSet::new();

    for (file_rel, display) in files {
        let Ok(source) = jail.read_text(&file_rel, &display) else {
            continue;
        };
        let flines = source.lines().count() as u64;
        let fbytes = source.len();
        let mut hits = ast::search_symbols(
            &display,
            &source,
            &req.query,
            max_lines,
            max_results,
            req.kind.as_deref(),
            req.exact,
        )?;
        if !hits.is_empty() && matched_paths.insert(display) {
            searched_lines += flines;
            searched_bytes += fbytes;
        }
        all_scored.append(&mut hits);
    }

    all_scored.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.item.path.cmp(&b.item.path))
            .then_with(|| a.item.start_line.cmp(&b.item.start_line))
    });

    let matches: Vec<SymbolMatch> = all_scored
        .into_iter()
        .take(max_results as usize)
        .map(|s| s.item)
        .collect();

    let ret_lines: u64 = matches
        .iter()
        .map(|m| m.end_line.saturating_sub(m.start_line) + 1)
        .sum();
    let ret_bytes: usize = matches.iter().map(|m| m.text.len()).sum();

    Ok(SearchResult {
        path: format_rel_display(&rel),
        count: matches.len() as u64,
        matches,
        telemetry: compute_telemetry(searched_lines, searched_bytes, ret_lines, ret_bytes),
    })
}

pub fn file_outline(
    jail: &WorkspaceJail,
    req: &FileOutlineRequest,
) -> Result<FileOutlineResult, AppError> {
    let rel = jail.resolve_rel(Path::new(&req.path))?;
    let display = format_rel_display(&rel);
    let source = jail.read_text(&rel, &display)?;
    let symbols = ast::file_outline(&display, &source, req.kind.as_deref())?;
    let file_lines = source.lines().count() as u64;
    let ret_lines = symbols.len() as u64;
    let ret_bytes: usize = symbols.iter().map(|s| s.signature.len() + 24).sum();
    Ok(FileOutlineResult {
        path: display,
        count: symbols.len() as u64,
        symbols,
        telemetry: compute_telemetry(file_lines, source.len(), ret_lines, ret_bytes),
    })
}

pub fn references(
    jail: &WorkspaceJail,
    req: &ReferencesRequest,
) -> Result<ReferencesResult, AppError> {
    let rel = jail.resolve_rel(Path::new(&req.path))?;
    let cfg = jail.load_config(&rel)?;
    let files = git::collect_files(jail, &rel, &req.exts, &cfg.ignore_paths)?;
    let max_results = if req.max_results == 0 { 100 } else { req.max_results };
    let mut hits = Vec::new();

    for (file_rel, display) in files {
        let Ok(source) = jail.read_text(&file_rel, &display) else {
            continue;
        };
        let file_hits = ast::find_references(&display, &source, &req.query)?;
        for h in file_hits {
            hits.push(h);
            if hits.len() >= max_results as usize {
                return Ok(ReferencesResult {
                    query: req.query.clone(),
                    path: format_rel_display(&rel),
                    count: hits.len() as u64,
                    references: hits,
                });
            }
        }
    }

    Ok(ReferencesResult {
        query: req.query.clone(),
        path: format_rel_display(&rel),
        count: hits.len() as u64,
        references: hits,
    })
}

pub fn context_slice(
    jail: &WorkspaceJail,
    req: &ContextSliceRequest,
) -> Result<ContextSliceResult, AppError> {
    let rel = jail.resolve_rel(Path::new(&req.path))?;
    let display = format_rel_display(&rel);
    let source = jail.read_text(&rel, &display)?;
    let data = ast::context_slice(&display, &source, req.line, req.max_lines)?;
    let file_lines = source.lines().count() as u64;
    let mut ret_lines = data.enclosing.end_line.saturating_sub(data.enclosing.start_line) + 1;
    let mut ret_bytes = data.enclosing.text.len();
    for rt in &data.related_types {
        ret_lines += rt.end_line.saturating_sub(rt.start_line) + 1;
        ret_bytes += rt.text.len();
    }
    Ok(ContextSliceResult {
        path: display,
        line: req.line,
        enclosing: data.enclosing,
        related_types: data.related_types,
        telemetry: compute_telemetry(file_lines, source.len(), ret_lines, ret_bytes),
    })
}

pub fn edit_symbol(
    jail: &WorkspaceJail,
    req: &EditSymbolRequest,
) -> Result<EditSymbolResult, AppError> {
    let rel = jail.resolve_rel(Path::new(&req.path))?;
    let display = format_rel_display(&rel);
    let before = jail.read_text(&rel, &display)?;
    let (start_line, end_line, after, diff) = ast::replace_symbol_block(
        &display,
        &before,
        &req.symbol,
        req.kind.as_deref(),
        &req.replacement,
    )?;
    let changed = after != before;
    let mut applied = false;
    if req.apply && changed {
        jail.write_text_atomic(&rel, &after, &display)?;
        applied = true;
    }
    Ok(EditSymbolResult {
        path: display,
        symbol: req.symbol.clone(),
        start_line,
        end_line,
        changed,
        applied,
        before,
        after,
        diff,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FixMode {
    None,
    Preview,
    Apply,
}

struct LintContext<'a> {
    cfg: &'a LintConfigDto,
    fix_mode: FixMode,
    files_out: Vec<FileLintReport>,
    fixes_out: Vec<FileFixReport>,
}

fn lint_one_file(
    jail: &WorkspaceJail,
    rel: &Path,
    display: &str,
    lines: &[u64],
    ctx: &mut LintContext<'_>,
) -> Result<Vec<LintIssue>, AppError> {
    let mut source = jail.read_text(rel, display)?;
    if ctx.fix_mode != FixMode::None {
        let preview = lintbird_bridge::fix_lines(display, &source, lines, ctx.cfg)?;
        let mut applied = false;
        if ctx.fix_mode == FixMode::Apply && preview.changed {
            jail.write_text_atomic(rel, &preview.after, display)?;
            applied = true;
            source = preview.after;
        }
        if preview.changed {
            ctx.fixes_out.push(FileFixReport {
                file: display.to_string(),
                changed: preview.changed,
                applied,
                diff: preview.diff,
            });
        }
    }
    let issues = lintbird_bridge::lint_lines(display, &source, lines, ctx.cfg)?;
    ctx.files_out.push(FileLintReport {
        file: display.to_string(),
        count: issues.len() as u64,
        issues: issues.clone(),
    });
    Ok(issues)
}

pub fn lint(jail: &WorkspaceJail, req: &LintRequest) -> Result<RepoLintReport, AppError> {
    if req.apply && !req.fix {
        return Err(AppError::Usage(
            "--apply with lint requires --fix".to_string(),
        ));
    }
    if req.staged && req.base.is_some() {
        return Err(AppError::Usage(
            "--staged cannot be combined with --base".to_string(),
        ));
    }
    if let Some(ref lines) = req.lines
        && lines.contains(&0)
    {
        return Err(AppError::Usage(
            "line numbers must be positive (1-based)".to_string(),
        ));
    }

    let rel = jail.resolve_rel(Path::new(&req.path))?;
    let display = format_rel_display(&rel);
    let mut cfg = jail.load_config(&rel)?;
    if let Some(lim) = req.max_line_length
        && lim > 0
    {
        cfg.max_line_length = lim;
    }
    cfg.only_rules.extend(req.only_rules.iter().cloned());
    cfg.disabled_rules.extend(req.ignore_rules.iter().cloned());

    let fix_mode = if req.fix {
        if req.apply {
            FixMode::Apply
        } else {
            FixMode::Preview
        }
    } else {
        FixMode::None
    };

    let mut ctx = LintContext {
        cfg: &cfg,
        fix_mode,
        files_out: Vec::new(),
        fixes_out: Vec::new(),
    };
    let mut flat_issues = Vec::new();
    let is_dir = jail.is_dir(&rel);
    let mut changed_files_count: u64 = 0;
    let mut changed_lines_count: u64 = 0;

    if is_dir {
        if req.lines.is_some() {
            return Err(AppError::Usage(
                "--lines cannot be used when target is a directory".to_string(),
            ));
        }
        let changed = git::changed_files_with(jail, &rel, req.base.as_deref(), req.staged)?;
        for cf in changed {
            if is_path_ignored(&cf.display_path, &cfg) {
                continue;
            }
            let lines = if cf.untracked {
                let Ok(src) = jail.read_text(&cf.rel_path, &cf.display_path) else {
                    continue;
                };
                all_line_numbers(&src)
            } else {
                cf.lines
            };
            if lines.is_empty() {
                continue;
            }
            changed_files_count += 1;
            changed_lines_count += lines.len() as u64;
            let Ok(mut issues) = lint_one_file(jail, &cf.rel_path, &cf.display_path, &lines, &mut ctx)
            else {
                continue;
            };
            flat_issues.append(&mut issues);
        }
    } else {
        let lines = match &req.lines {
            Some(explicit) => explicit.clone(),
            None => {
                let gl = git::changed_lines_with(jail, &rel, req.base.as_deref(), req.staged)?;
                if gl.untracked {
                    let src = jail.read_text(&rel, &display)?;
                    all_line_numbers(&src)
                } else {
                    gl.lines
                }
            }
        };
        if !lines.is_empty() {
            changed_files_count = 1;
            changed_lines_count = lines.len() as u64;
        }
        flat_issues = lint_one_file(jail, &rel, &display, &lines, &mut ctx)?;
    }

    let mut warnings = Vec::new();
    if let Some(max_f) = req.max_files
        && changed_files_count > max_f
    {
        warnings.push(format!(
            "scope_drift: {changed_files_count} changed files exceed --max-files limit ({max_f})"
        ));
    }
    if let Some(max_l) = req.max_lines
        && changed_lines_count > max_l
    {
        warnings.push(format!(
            "scope_drift: {changed_lines_count} changed lines exceed --max-lines limit ({max_l})"
        ));
    }

    let total = flat_issues.len() as u64;
    Ok(RepoLintReport {
        file: display,
        count: total,
        is_single_file: !is_dir,
        changed_files_count,
        changed_lines_count,
        warnings,
        issues: flat_issues,
        files: ctx.files_out,
        fixes: ctx.fixes_out,
    })
}

pub fn changed_symbols(
    jail: &WorkspaceJail,
    req: &ChangedSymbolsRequest,
) -> Result<ChangedSymbolsResult, AppError> {
    let rel = jail.resolve_rel(Path::new(&req.path))?;
    let display = format_rel_display(&rel);
    let max_lines = if req.max_lines == 0 { 60 } else { req.max_lines };
    let max_results = if req.max_results == 0 { 20 } else { req.max_results };
    let mut out = Vec::new();
    let mut total_lines: u64 = 0;
    let mut total_bytes: usize = 0;

    if jail.is_dir(&rel) {
        let changed = git::changed_files_with(jail, &rel, req.base.as_deref(), req.staged)?;
        for cf in changed {
            let Ok(src) = jail.read_text(&cf.rel_path, &cf.display_path) else {
                continue;
            };
            let lines = if cf.untracked {
                all_line_numbers(&src)
            } else {
                cf.lines
            };
            let hits = ast::changed_symbols_in_source(&cf.display_path, &src, &lines, max_lines)?;
            if !hits.is_empty() {
                total_lines += src.lines().count() as u64;
                total_bytes += src.len();
            }
            for h in hits {
                if out.len() >= max_results as usize {
                    break;
                }
                out.push(h);
            }
            if out.len() >= max_results as usize {
                break;
            }
        }
    } else {
        let src = jail.read_text(&rel, &display)?;
        let gl = git::changed_lines_with(jail, &rel, req.base.as_deref(), req.staged)?;
        let lines = if gl.untracked {
            all_line_numbers(&src)
        } else {
            gl.lines
        };
        total_lines = src.lines().count() as u64;
        total_bytes = src.len();
        out = ast::changed_symbols_in_source(&display, &src, &lines, max_lines)?;
        out.truncate(max_results as usize);
    }

    let ret_lines: u64 = out
        .iter()
        .map(|s| s.end_line.saturating_sub(s.start_line) + 1)
        .sum();
    let ret_bytes: usize = out.iter().map(|s| s.text.len()).sum();

    Ok(ChangedSymbolsResult {
        path: display,
        count: out.len() as u64,
        symbols: out,
        telemetry: compute_telemetry(total_lines, total_bytes, ret_lines, ret_bytes),
    })
}

pub fn format(jail: &WorkspaceJail, req: &FormatRequest) -> Result<FormatPreview, AppError> {
    let rel = jail.resolve_rel(Path::new(&req.path))?;
    let display = format_rel_display(&rel);
    let source = jail.read_text(&rel, &display)?;
    let preview = lintbird_bridge::format_preview(
        &display,
        &source,
        req.explicit_format.as_deref(),
        req.allow_comment_loss,
    )?;
    if req.apply && preview.changed {
        jail.write_text_atomic(&rel, &preview.after, &display)?;
    }
    Ok(preview)
}

pub fn format_stdin(
    source: &str,
    explicit_format: Option<&str>,
    allow_comment_loss: bool,
) -> Result<FormatPreview, AppError> {
    Ok(lintbird_bridge::format_preview(
        "stdin",
        source,
        explicit_format,
        allow_comment_loss,
    )?)
}

fn is_formattable_config(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "toml" | "json" | "yaml" | "yml")
}

/// Run pre-commit checks on staged files: lint staged lines and verify
/// formatting of staged TOML/JSON/YAML config files.
pub fn pre_commit_hook(jail: &WorkspaceJail, path: &str) -> Result<HookReport, AppError> {
    let rel = jail.resolve_rel(Path::new(path))?;
    let cfg = jail.load_config(&rel)?;
    let staged = git::changed_files_with(jail, &rel, None, true)?;

    let mut files_out = Vec::new();
    let mut lint_count: u64 = 0;
    let mut format_needs_changes = Vec::new();

    for cf in &staged {
        if is_path_ignored(&cf.display_path, &cfg) || cf.lines.is_empty() {
            continue;
        }
        let Ok(src) = jail.read_text(&cf.rel_path, &cf.display_path) else {
            continue;
        };
        let issues = lintbird_bridge::lint_lines(&cf.display_path, &src, &cf.lines, &cfg)?;
        if !issues.is_empty() {
            lint_count += issues.len() as u64;
            files_out.push(FileLintReport {
                file: cf.display_path.clone(),
                count: issues.len() as u64,
                issues,
            });
        }
        if is_formattable_config(&cf.display_path)
            && let Ok(preview) = lintbird_bridge::format_preview(&cf.display_path, &src, None, false)
            && preview.changed
        {
            format_needs_changes.push(cf.display_path.clone());
        }
    }

    let passed = lint_count == 0 && format_needs_changes.is_empty();
    Ok(HookReport {
        passed,
        staged_files: staged.len() as u64,
        lint_count,
        format_needs_changes,
        files: files_out,
    })
}
