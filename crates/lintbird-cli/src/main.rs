#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use lintbird_app::{
    AppError, ChangedSymbolsRequest, ContextSliceRequest, EditSymbolRequest, FileOutlineRequest,
    FormatRequest, LintRequest, ReferencesRequest, RepoLintReport, SearchRequest,
};
use lintbird_cli::mcp;
use lintbird_infra::jail::WorkspaceJail;
use serde::Serialize;
use serde_json::json;

const MAX_STDIN_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Parser)]
#[command(
    name = "lintbird",
    version,
    about = "Hybrid Rust + Blood code inspector for AI coding tools"
)]
struct Cli {
    /// Workspace root boundary (defaults to current directory)
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
enum LintOutput {
    Text,
    Json,
    Github,
    Sarif,
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
enum InitClient {
    Mcp,
    Cursor,
    All,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Configure MCP (and optional pre-commit hook) for the current project
    Init(InitCmd),
    /// Find symbol definitions in a file or directory
    Search(SearchCmd),
    /// Show a file's symbol skeleton (signatures + line ranges, no bodies)
    Outline(OutlineCmd),
    /// Find references, calls, and imports for a symbol (impact radius)
    #[command(visible_aliases = ["references", "impact"])]
    Refs(RefsCmd),
    /// Return the enclosing symbol + related type definitions for file:line
    #[command(visible_alias = "context-slice")]
    Slice(SliceCmd),
    /// AST-anchored symbol replacement (preview diff by default; --apply writes)
    #[command(visible_alias = "edit-symbol")]
    Edit(EditCmd),
    /// Check only changed lines in a file or repository
    Lint(LintCmd),
    /// Run staged pre-commit lint + format checks
    #[command(visible_alias = "pre-commit")]
    Hook(HookCmd),
    /// Preview or apply TOML, JSON, and YAML formatting
    Format(FormatCmd),
    /// Find symbols intersecting Git-changed lines
    #[command(visible_alias = "changed-symbols")]
    Changed(ChangedCmd),
    /// Run the MCP stdio server
    Mcp,
}

#[derive(Debug, Args)]
struct InitCmd {
    /// Which MCP config file(s) to write: mcp (.mcp.json), cursor (.cursor/mcp.json), or all
    #[arg(long, value_enum, default_value_t = InitClient::Mcp)]
    client: InitClient,
    /// Also install .git/hooks/pre-commit when inside a Git repository
    #[arg(long)]
    hook: bool,
    /// Preview config changes without writing files
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct SearchCmd {
    query: String,
    #[arg(default_value = ".")]
    path: String,
    #[arg(long, default_value_t = 60)]
    max_lines: u64,
    #[arg(long, default_value_t = 20)]
    max_results: u64,
    #[arg(long)]
    kind: Option<String>,
    #[arg(long)]
    exact: bool,
    #[arg(long, value_delimiter = ',')]
    ext: Vec<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct OutlineCmd {
    path: String,
    #[arg(long)]
    kind: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct RefsCmd {
    query: String,
    #[arg(default_value = ".")]
    path: String,
    #[arg(long, default_value_t = 100)]
    max_results: u64,
    #[arg(long, value_delimiter = ',')]
    ext: Vec<String>,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct SliceCmd {
    /// File path or `file:line`
    target: String,
    #[arg(long)]
    line: Option<u64>,
    #[arg(long, default_value_t = 60)]
    max_lines: u64,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct EditCmd {
    symbol: String,
    path: String,
    /// Replacement code string (or pass --from-file)
    #[arg(long)]
    code: Option<String>,
    /// File inside workspace containing replacement code (or `-` for stdin)
    #[arg(long)]
    from_file: Option<String>,
    #[arg(long)]
    kind: Option<String>,
    #[arg(long)]
    apply: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct LintCmd {
    #[arg(default_value = ".")]
    path: String,
    #[arg(long, alias = "line", value_delimiter = ',')]
    lines: Option<Vec<u64>>,
    #[arg(long)]
    base: Option<String>,
    #[arg(long)]
    staged: bool,
    #[arg(long)]
    fix: bool,
    #[arg(long)]
    apply: bool,
    #[arg(long, value_delimiter = ',')]
    rule: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    ignore_rule: Vec<String>,
    #[arg(long)]
    max_line_length: Option<u64>,
    #[arg(long)]
    max_files: Option<u64>,
    #[arg(long)]
    max_lines: Option<u64>,
    #[arg(long, value_enum, default_value_t = LintOutput::Text)]
    output: LintOutput,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct HookCmd {
    #[arg(default_value = ".")]
    path: String,
    /// Print a .git/hooks/pre-commit shell script snippet
    #[arg(long)]
    print: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct FormatCmd {
    path: Option<String>,
    #[arg(long)]
    apply: bool,
    #[arg(long)]
    check: bool,
    #[arg(long)]
    stdin: bool,
    #[arg(long = "format")]
    format_kind: Option<String>,
    #[arg(long)]
    allow_comment_loss: bool,
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct ChangedCmd {
    #[arg(default_value = ".")]
    path: String,
    #[arg(long)]
    base: Option<String>,
    #[arg(long)]
    staged: bool,
    #[arg(long, default_value_t = 60)]
    max_lines: u64,
    #[arg(long, default_value_t = 20)]
    max_results: u64,
    #[arg(long)]
    json: bool,
}

#[derive(Serialize)]
struct SingleLintJson<'a> {
    file: &'a str,
    count: u64,
    warnings: &'a [String],
    issues: &'a [lintbird_bridge::LintIssue],
}

#[derive(Serialize)]
struct RepoLintJson<'a> {
    path: &'a str,
    count: u64,
    changed_files_count: u64,
    changed_lines_count: u64,
    warnings: &'a [String],
    files: &'a [lintbird_app::FileLintReport],
    fixes: &'a [lintbird_app::FileFixReport],
}

fn resolve_mcp_command() -> String {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("lintbird-mcp");
        if sibling.exists() {
            return sibling.display().to_string();
        }
    }
    "lintbird-mcp".to_string()
}

fn upsert_mcp_json(
    jail: &WorkspaceJail,
    rel_str: &str,
    mcp_cmd: &str,
    root_str: &str,
    dry_run: bool,
) -> Result<serde_json::Value, String> {
    let rel_path = Path::new(rel_str);
    if let Some(parent) = rel_path.parent()
        && !parent.as_os_str().is_empty()
        && !dry_run
    {
        jail.ensure_dir(parent).map_err(|e| e.to_string())?;
    }

    let existing_rel = jail.resolve_new_rel(rel_path).map_err(|e| e.to_string());
    let mut doc = if jail.exists(rel_path) {
        let rel = jail.resolve_rel(rel_path).map_err(|e| e.to_string())?;
        let text = jail.read_text(&rel, rel_str).map_err(|e| e.to_string())?;
        serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|e| format!("invalid JSON in {rel_str}: {e}"))?
    } else {
        json!({})
    };

    let obj = doc
        .as_object_mut()
        .ok_or_else(|| format!("{rel_str} must contain a JSON object"))?;
    let servers = obj
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("mcpServers in {rel_str} must be a JSON object"))?;

    servers.insert(
        "lintbird".to_string(),
        json!({
            "command": mcp_cmd,
            "args": ["--root", root_str]
        }),
    );

    if !dry_run {
        let rel = existing_rel?;
        let formatted = serde_json::to_string_pretty(&doc).expect("json") + "\n";
        jail.write_text_atomic(&rel, &formatted, rel_str)
            .map_err(|e| e.to_string())?;
    }
    Ok(doc)
}

fn run_init(jail: &WorkspaceJail, cmd: InitCmd) -> ExitCode {
    let mcp_cmd = resolve_mcp_command();
    let root_str = jail.root_canon().display().to_string();
    let targets: &[&str] = match cmd.client {
        InitClient::Mcp => &[".mcp.json"],
        InitClient::Cursor => &[".cursor/mcp.json"],
        InitClient::All => &[".mcp.json", ".cursor/mcp.json"],
    };

    let mut written_files = Vec::new();
    let mut last_doc = json!({});
    for t in targets {
        match upsert_mcp_json(jail, t, &mcp_cmd, &root_str, cmd.dry_run) {
            Ok(doc) => {
                written_files.push((*t).to_string());
                last_doc = doc;
            }
            Err(msg) => {
                println!("error: {msg}");
                return ExitCode::from(2);
            }
        }
    }

    let mut hook_installed = false;
    if cmd.hook && jail.is_dir(Path::new(".git")) {
        let lintbird_exe = std::env::current_exe()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "lintbird".to_string());
        let hook_body = format!("#!/bin/sh\nset -e\nexec \"{lintbird_exe}\" hook\n");
        if !cmd.dry_run {
            if let Err(e) = jail.ensure_dir(Path::new(".git/hooks")) {
                println!("error: {e}");
                return ExitCode::from(2);
            }
            let hook_rel = Path::new(".git/hooks/pre-commit");
            if let Err(e) = jail.write_text_atomic(hook_rel, &hook_body, ".git/hooks/pre-commit") {
                println!("error: {e}");
                return ExitCode::from(2);
            }
            if let Err(e) = jail.set_executable(hook_rel) {
                println!("error: {e}");
                return ExitCode::from(2);
            }
        }
        hook_installed = true;
    }

    if cmd.json {
        println!(
            "{}",
            serde_json::to_string(&json!({
                "root": root_str,
                "command": mcp_cmd,
                "files": written_files,
                "hook_installed": hook_installed,
                "dry_run": cmd.dry_run,
                "config": last_doc
            }))
            .expect("json")
        );
    } else {
        let verb = if cmd.dry_run { "would write" } else { "configured" };
        for f in &written_files {
            println!("{verb} {f} (command: {mcp_cmd} --root {root_str})");
        }
        if cmd.hook {
            if hook_installed {
                println!("{verb} .git/hooks/pre-commit");
            } else {
                println!("skipped --hook (no .git directory in {root_str})");
            }
        }
    }
    ExitCode::SUCCESS
}

fn open_jail(root: &Path) -> Result<WorkspaceJail, ExitCode> {
    WorkspaceJail::open(root).map_err(|e| {
        println!("error: {e}");
        ExitCode::from(2)
    })
}

fn read_stdin_utf8() -> Result<String, String> {
    let mut buf = Vec::new();
    std::io::stdin()
        .take(MAX_STDIN_BYTES)
        .read_to_end(&mut buf)
        .map_err(|e| format!("cannot read stdin: {e}"))?;
    String::from_utf8(buf).map_err(|_| "stdin is not valid UTF-8".to_string())
}

fn run_search(jail: &WorkspaceJail, cmd: SearchCmd) -> ExitCode {
    if cmd.max_lines == 0 || cmd.max_results == 0 {
        println!("error: --max-lines and --max-results must be positive");
        return ExitCode::from(2);
    }
    let req = SearchRequest {
        query: cmd.query,
        path: cmd.path,
        max_lines: cmd.max_lines,
        max_results: cmd.max_results,
        kind: cmd.kind,
        exact: cmd.exact,
        exts: cmd.ext,
    };
    match lintbird_app::search(jail, &req) {
        Ok(res) => {
            if cmd.json {
                println!("{}", serde_json::to_string(&res).expect("json"));
            } else if res.matches.is_empty() {
                println!("no matches");
            } else {
                for m in &res.matches {
                    println!("{}:{}-{} ({} {})", m.path, m.start_line, m.end_line, m.kind, m.name);
                    println!("{}", m.text);
                    if m.truncated {
                        println!("... truncated");
                    }
                    println!();
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run_outline(jail: &WorkspaceJail, cmd: OutlineCmd) -> ExitCode {
    let req = FileOutlineRequest {
        path: cmd.path,
        kind: cmd.kind,
    };
    match lintbird_app::file_outline(jail, &req) {
        Ok(res) => {
            if cmd.json {
                println!("{}", serde_json::to_string(&res).expect("json"));
            } else if res.symbols.is_empty() {
                println!("no symbols");
            } else {
                for s in &res.symbols {
                    println!("{} [L{}-L{}] ({})", s.signature, s.start_line, s.end_line, s.kind);
                }
                println!(
                    "# {} symbols ({} -> {} lines, ~{} tokens saved)",
                    res.count,
                    res.telemetry.file_lines,
                    res.telemetry.returned_lines,
                    res.telemetry.estimated_tokens_saved
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run_refs(jail: &WorkspaceJail, cmd: RefsCmd) -> ExitCode {
    if cmd.max_results == 0 {
        println!("error: --max-results must be positive");
        return ExitCode::from(2);
    }
    let req = ReferencesRequest {
        query: cmd.query,
        path: cmd.path,
        max_results: cmd.max_results,
        exts: cmd.ext,
    };
    match lintbird_app::references(jail, &req) {
        Ok(res) => {
            if cmd.json {
                println!("{}", serde_json::to_string(&res).expect("json"));
            } else if res.references.is_empty() {
                println!("no references");
            } else {
                for r in &res.references {
                    println!("{}:{}:{}: [{}] {}", r.path, r.line, r.column, r.kind, r.text);
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn parse_slice_target(target: &str, line_opt: Option<u64>) -> Result<(String, u64), String> {
    if let Some(ln) = line_opt {
        if ln == 0 {
            return Err("--line must be positive".to_string());
        }
        return Ok((target.to_string(), ln));
    }
    if let Some((file_part, line_part)) = target.rsplit_once(':')
        && let Ok(ln) = line_part.parse::<u64>()
        && ln > 0
        && !file_part.is_empty()
    {
        return Ok((file_part.to_string(), ln));
    }
    Err("slice needs `file:line` or `--line N`".to_string())
}

fn run_slice(jail: &WorkspaceJail, cmd: SliceCmd) -> ExitCode {
    if cmd.max_lines == 0 {
        println!("error: --max-lines must be positive");
        return ExitCode::from(2);
    }
    let (path, line) = match parse_slice_target(&cmd.target, cmd.line) {
        Ok(v) => v,
        Err(msg) => {
            println!("error: {msg}");
            return ExitCode::from(2);
        }
    };
    let req = ContextSliceRequest {
        path,
        line,
        max_lines: cmd.max_lines,
    };
    match lintbird_app::context_slice(jail, &req) {
        Ok(res) => {
            if cmd.json {
                println!("{}", serde_json::to_string(&res).expect("json"));
            } else {
                let e = &res.enclosing;
                println!(
                    "{}:{}-{} ({} {})",
                    e.path, e.start_line, e.end_line, e.kind, e.name
                );
                println!("{}", e.text);
                for rt in &res.related_types {
                    println!(
                        "\n# related {} {} ({}:{}-{})",
                        rt.kind, rt.name, rt.path, rt.start_line, rt.end_line
                    );
                    println!("{}", rt.text);
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run_edit(jail: &WorkspaceJail, cmd: EditCmd) -> ExitCode {
    let replacement = if let Some(code) = cmd.code {
        code
    } else if let Some(from_file) = cmd.from_file {
        if from_file == "-" {
            match read_stdin_utf8() {
                Ok(s) => s,
                Err(msg) => {
                    println!("error: {msg}");
                    return ExitCode::from(2);
                }
            }
        } else {
            let rel = match jail.resolve_rel(Path::new(&from_file)) {
                Ok(r) => r,
                Err(e) => {
                    println!("error: {e}");
                    return ExitCode::from(2);
                }
            };
            match jail.read_text(&rel, &from_file) {
                Ok(s) => s,
                Err(e) => {
                    println!("error: {e}");
                    return ExitCode::from(2);
                }
            }
        }
    } else {
        println!("error: edit needs --code or --from-file");
        return ExitCode::from(2);
    };

    let req = EditSymbolRequest {
        path: cmd.path,
        symbol: cmd.symbol,
        kind: cmd.kind,
        replacement,
        apply: cmd.apply,
    };
    match lintbird_app::edit_symbol(jail, &req) {
        Ok(res) => {
            if cmd.json {
                println!("{}", serde_json::to_string(&res).expect("json"));
            } else if !res.changed {
                println!("no changes for {}", res.symbol);
            } else if res.applied {
                println!("updated {} ({}:{}-{})", res.symbol, res.path, res.start_line, res.end_line);
            } else {
                print!("{}", res.diff);
                println!("preview only; pass --apply to write");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn sarif_level(severity: &str) -> &'static str {
    match severity {
        "error" => "error",
        "info" => "note",
        _ => "warning",
    }
}

fn render_sarif(report: &RepoLintReport) -> serde_json::Value {
    let mut rules_seen = BTreeSet::new();
    let mut rules = Vec::new();
    let mut results = Vec::new();

    for fr in &report.files {
        for issue in &fr.issues {
            if rules_seen.insert(issue.rule.clone()) {
                rules.push(json!({
                    "id": issue.rule,
                    "shortDescription": { "text": issue.message },
                    "defaultConfiguration": { "level": sarif_level(&issue.severity) }
                }));
            }
            results.push(json!({
                "ruleId": issue.rule,
                "level": sarif_level(&issue.severity),
                "message": { "text": issue.message },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": fr.file },
                        "region": { "startLine": issue.line }
                    }
                }]
            }));
        }
    }

    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "lintbird",
                    "version": env!("CARGO_PKG_VERSION"),
                    "rules": rules
                }
            },
            "results": results
        }]
    })
}

fn run_lint(jail: &WorkspaceJail, cmd: LintCmd) -> ExitCode {
    if let Some(0) = cmd.max_line_length {
        println!("error: --max-line-length must be positive");
        return ExitCode::from(2);
    }
    let output_mode = if cmd.json { LintOutput::Json } else { cmd.output };
    let req = LintRequest {
        path: cmd.path,
        lines: cmd.lines,
        base: cmd.base,
        staged: cmd.staged,
        fix: cmd.fix,
        apply: cmd.apply,
        only_rules: cmd.rule,
        ignore_rules: cmd.ignore_rule,
        max_line_length: cmd.max_line_length,
        max_files: cmd.max_files,
        max_lines: cmd.max_lines,
    };
    match lintbird_app::lint(jail, &req) {
        Ok(report) => {
            match output_mode {
                LintOutput::Json => {
                    if report.is_single_file && !cmd.fix {
                        let payload = SingleLintJson {
                            file: &report.file,
                            count: report.count,
                            warnings: &report.warnings,
                            issues: &report.issues,
                        };
                        println!("{}", serde_json::to_string(&payload).expect("json"));
                    } else {
                        let payload = RepoLintJson {
                            path: &report.file,
                            count: report.count,
                            changed_files_count: report.changed_files_count,
                            changed_lines_count: report.changed_lines_count,
                            warnings: &report.warnings,
                            files: &report.files,
                            fixes: &report.fixes,
                        };
                        println!("{}", serde_json::to_string(&payload).expect("json"));
                    }
                }
                LintOutput::Sarif => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&render_sarif(&report)).expect("sarif")
                    );
                }
                LintOutput::Github => {
                    for w in &report.warnings {
                        println!("::warning title=scope_drift::{w}");
                    }
                    for fr in &report.files {
                        for issue in &fr.issues {
                            let cmd_level = if issue.severity == "error" { "error" } else { "warning" };
                            println!(
                                "::{cmd_level} file={},line={},title={}::{}",
                                fr.file, issue.line, issue.rule, issue.message
                            );
                        }
                    }
                }
                LintOutput::Text => {
                    for w in &report.warnings {
                        println!("warning: {w}");
                    }
                    for fx in &report.fixes {
                        if fx.applied {
                            println!("fixed {}", fx.file);
                        } else {
                            print!("{}", fx.diff);
                            println!("fix preview for {}; pass --apply to write", fx.file);
                        }
                    }
                    if report.count == 0 {
                        println!("no issues");
                    } else {
                        for fr in &report.files {
                            for issue in &fr.issues {
                                println!(
                                    "{}:{}: [{}] {}: {}",
                                    fr.file, issue.line, issue.severity, issue.rule, issue.message
                                );
                            }
                        }
                    }
                }
            }
            if report.count > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(AppError::Usage(msg)) => {
            println!("error: {msg}");
            ExitCode::from(2)
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run_hook(jail: &WorkspaceJail, cmd: HookCmd) -> ExitCode {
    if cmd.print {
        println!("#!/bin/sh\nset -e\nexec lintbird hook\n");
        return ExitCode::SUCCESS;
    }
    match lintbird_app::pre_commit_hook(jail, &cmd.path) {
        Ok(report) => {
            if cmd.json {
                println!("{}", serde_json::to_string(&report).expect("json"));
            } else if report.passed {
                println!("pre-commit ok ({} staged files)", report.staged_files);
            } else {
                for fr in &report.files {
                    for issue in &fr.issues {
                        println!(
                            "{}:{}: [{}] {}: {}",
                            fr.file, issue.line, issue.severity, issue.rule, issue.message
                        );
                    }
                }
                for f in &report.format_needs_changes {
                    println!("format check failed: {f} (run `lintbird format {f} --apply`)");
                }
            }
            if report.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run_format(jail: &WorkspaceJail, cmd: FormatCmd) -> ExitCode {
    let from_stdin = cmd.stdin || cmd.path.as_deref() == Some("-");
    if !from_stdin && cmd.path.is_none() {
        println!("error: format needs <path> or --stdin");
        return ExitCode::from(2);
    }
    if from_stdin && cmd.apply {
        println!("error: cannot use --apply with --stdin");
        return ExitCode::from(2);
    }

    let result = if from_stdin {
        let src = match read_stdin_utf8() {
            Ok(s) => s,
            Err(msg) => {
                println!("error: {msg}");
                return ExitCode::from(1);
            }
        };
        lintbird_app::format_stdin(&src, cmd.format_kind.as_deref(), cmd.allow_comment_loss)
    } else {
        let path = cmd.path.expect("checked");
        lintbird_app::format(
            jail,
            &FormatRequest {
                path,
                explicit_format: cmd.format_kind,
                apply: cmd.apply && !cmd.check,
                allow_comment_loss: cmd.allow_comment_loss,
            },
        )
    };

    match result {
        Ok(preview) => {
            if cmd.json {
                println!("{}", serde_json::to_string(&preview).expect("json"));
            } else {
                for w in &preview.warnings {
                    println!("warning: {w}");
                }
                if !preview.changed {
                    println!("already formatted");
                } else if cmd.check {
                    print!("{}", preview.diff);
                    println!("check failed: formatting needed");
                } else if cmd.apply {
                    println!("formatted");
                } else {
                    print!("{}", preview.diff);
                    println!("preview only; pass --apply to write");
                }
            }
            if cmd.check && preview.changed {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn run_changed(jail: &WorkspaceJail, cmd: ChangedCmd) -> ExitCode {
    if cmd.max_lines == 0 || cmd.max_results == 0 {
        println!("error: --max-lines and --max-results must be positive");
        return ExitCode::from(2);
    }
    let req = ChangedSymbolsRequest {
        path: cmd.path,
        base: cmd.base,
        staged: cmd.staged,
        max_lines: cmd.max_lines,
        max_results: cmd.max_results,
    };
    match lintbird_app::changed_symbols(jail, &req) {
        Ok(res) => {
            if cmd.json {
                println!("{}", serde_json::to_string(&res).expect("json"));
            } else if res.symbols.is_empty() {
                println!("no changed symbols");
            } else {
                for sym in &res.symbols {
                    println!(
                        "{}:{}-{} ({} {})",
                        sym.path, sym.start_line, sym.end_line, sym.kind, sym.name
                    );
                    println!("{}", sym.text);
                    if sym.truncated {
                        println!("... truncated");
                    }
                    println!();
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if matches!(cli.command, Commands::Mcp) {
        return mcp::serve_stdio(&cli.root);
    }
    let jail = match open_jail(&cli.root) {
        Ok(j) => j,
        Err(code) => return code,
    };
    match cli.command {
        Commands::Init(c) => run_init(&jail, c),
        Commands::Search(c) => run_search(&jail, c),
        Commands::Outline(c) => run_outline(&jail, c),
        Commands::Refs(c) => run_refs(&jail, c),
        Commands::Slice(c) => run_slice(&jail, c),
        Commands::Edit(c) => run_edit(&jail, c),
        Commands::Lint(c) => run_lint(&jail, c),
        Commands::Hook(c) => run_hook(&jail, c),
        Commands::Format(c) => run_format(&jail, c),
        Commands::Changed(c) => run_changed(&jail, c),
        Commands::Mcp => unreachable!(),
    }
}
