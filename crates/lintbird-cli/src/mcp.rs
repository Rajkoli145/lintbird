use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::ExitCode;

use lintbird_app::{
    ChangedSymbolsRequest, ContextSliceRequest, EditSymbolRequest, FileOutlineRequest,
    FormatRequest, LintRequest, ReferencesRequest, SearchRequest,
};
use lintbird_infra::git;
use lintbird_infra::jail::WorkspaceJail;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const PROTOCOL_VERSION: &str = "2025-11-25";

#[derive(Debug, Deserialize)]
struct JsonRpcReq {
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    params: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    query: String,
    path: Option<String>,
    max_lines: Option<u64>,
    max_results: Option<u64>,
    kind: Option<String>,
    exact: Option<bool>,
    exts: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutlineArgs {
    path: String,
    kind: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RefsArgs {
    query: String,
    path: Option<String>,
    max_results: Option<u64>,
    exts: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SliceArgs {
    path: String,
    line: u64,
    max_lines: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditSymbolArgs {
    path: String,
    symbol: String,
    replacement: String,
    kind: Option<String>,
    apply: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LintArgs {
    path: Option<String>,
    lines: Option<Vec<u64>>,
    base: Option<String>,
    staged: Option<bool>,
    fix: Option<bool>,
    apply: Option<bool>,
    rules: Option<Vec<String>>,
    ignore_rules: Option<Vec<String>>,
    max_line_length: Option<u64>,
    max_files: Option<u64>,
    max_lines: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FormatArgs {
    path: String,
    apply: Option<bool>,
    format: Option<String>,
    allow_comment_loss: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangedSymbolsArgs {
    path: Option<String>,
    base: Option<String>,
    staged: Option<bool>,
    max_lines: Option<u64>,
    max_results: Option<u64>,
}

#[derive(Debug, Serialize)]
struct LintToolOut {
    file: String,
    count: u64,
    changed_files_count: u64,
    changed_lines_count: u64,
    warnings: Vec<String>,
    issues: Vec<lintbird_bridge::LintIssue>,
    files: Vec<lintbird_app::FileLintReport>,
    fixes: Vec<lintbird_app::FileFixReport>,
}

#[derive(Debug, Serialize)]
struct ChangedFileResource {
    path: String,
    untracked: bool,
    lines: Vec<u64>,
}

fn tool_definitions() -> Value {
    json!({
        "tools": [
            {
                "name": "search_symbols",
                "description": "Find symbol definitions in a file or directory using Tree-sitter AST and Blood core. Read-only.",
                "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Symbol name to find" },
                        "path": { "type": "string", "description": "File or directory inside workspace root (default '.')" },
                        "max_lines": { "type": "integer", "minimum": 1 },
                        "max_results": { "type": "integer", "minimum": 1 },
                        "kind": { "type": "string" },
                        "exact": { "type": "boolean" },
                        "exts": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            },
            {
                "name": "file_outline",
                "description": "Return a skeleton outline (signatures, kinds, and line ranges with bodies stripped) plus token-savings telemetry. Read-only.",
                "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "File to outline" },
                        "kind": { "type": "string" }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }
            },
            {
                "name": "impact_radius",
                "description": "Find call sites, imports, and type references to a symbol across a file or repository. Read-only.",
                "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Exact symbol name" },
                        "path": { "type": "string", "description": "File or directory inside workspace root (default '.')" },
                        "max_results": { "type": "integer", "minimum": 1 },
                        "exts": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["query"],
                    "additionalProperties": false
                }
            },
            {
                "name": "context_slice",
                "description": "Given file and 1-based line (e.g. from an error), return the enclosing symbol plus related type definitions. Read-only.",
                "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "line": { "type": "integer", "minimum": 1 },
                        "max_lines": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["path", "line"],
                    "additionalProperties": false
                }
            },
            {
                "name": "edit_symbol",
                "description": "AST-anchored symbol replacement. Returns a diff preview by default; writes atomically only when apply is true.",
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "symbol": { "type": "string" },
                        "replacement": { "type": "string" },
                        "kind": { "type": "string" },
                        "apply": { "type": "boolean" }
                    },
                    "required": ["path", "symbol", "replacement"],
                    "additionalProperties": false
                }
            },
            {
                "name": "lint_patch",
                "description": "Check only changed lines (secrets, risky patterns, conflicts, style) in a file or repository. Read-only unless fix and apply are true.",
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "lines": { "type": "array", "items": { "type": "integer", "minimum": 1 } },
                        "base": { "type": "string" },
                        "staged": { "type": "boolean" },
                        "fix": { "type": "boolean" },
                        "apply": { "type": "boolean" },
                        "rules": { "type": "array", "items": { "type": "string" } },
                        "ignore_rules": { "type": "array", "items": { "type": "string" } },
                        "max_line_length": { "type": "integer", "minimum": 1 },
                        "max_files": { "type": "integer", "minimum": 1 },
                        "max_lines": { "type": "integer", "minimum": 1 }
                    },
                    "additionalProperties": false
                }
            },
            {
                "name": "format_diff",
                "description": "Preview comment-safe TOML, JSON, or YAML formatting. Writes only when apply is true.",
                "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "apply": { "type": "boolean" },
                        "format": { "type": "string" },
                        "allow_comment_loss": { "type": "boolean" }
                    },
                    "required": ["path"],
                    "additionalProperties": false
                }
            },
            {
                "name": "changed_symbols",
                "description": "Find symbols intersecting Git-changed lines in a file or repository. Read-only.",
                "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true },
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "base": { "type": "string" },
                        "staged": { "type": "boolean" },
                        "max_lines": { "type": "integer", "minimum": 1 },
                        "max_results": { "type": "integer", "minimum": 1 }
                    },
                    "additionalProperties": false
                }
            }
        ]
    })
}

fn resource_definitions() -> Value {
    json!({
        "resources": [
            {
                "uri": "lintbird://changed-files",
                "name": "Changed Git Files",
                "description": "Current modified, staged, and untracked files with changed line numbers.",
                "mimeType": "application/json"
            },
            {
                "uri": "lintbird://changed-symbols",
                "name": "Changed Symbols",
                "description": "AST symbols intersecting current Git-changed lines.",
                "mimeType": "application/json"
            }
        ]
    })
}

fn prompt_definitions() -> Value {
    json!({
        "prompts": [
            {
                "name": "review_patch",
                "description": "Inspect changed symbols and check changed lines for secrets, risky patterns, and formatting.",
                "arguments": [
                    {
                        "name": "base",
                        "description": "Optional Git base ref (e.g. main)",
                        "required": false
                    }
                ]
            }
        ]
    })
}

fn tool_ok<T: Serialize>(val: &T) -> Value {
    let structured = serde_json::to_value(val).unwrap_or(Value::Null);
    let text = serde_json::to_string(val).unwrap_or_default();
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": structured,
        "isError": false
    })
}

fn tool_err(msg: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": msg }],
        "isError": true
    })
}

fn call_tool(jail: &WorkspaceJail, params: Value) -> Value {
    let Some(name) = params.get("name").and_then(|v| v.as_str()) else {
        return tool_err("missing tool name");
    };
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match name {
        "search_symbols" => match serde_json::from_value::<SearchArgs>(args) {
            Ok(a) => {
                let req = SearchRequest {
                    query: a.query,
                    path: a.path.unwrap_or_else(|| ".".to_string()),
                    max_lines: a.max_lines.unwrap_or(60),
                    max_results: a.max_results.unwrap_or(20),
                    kind: a.kind,
                    exact: a.exact.unwrap_or(false),
                    exts: a.exts.unwrap_or_default(),
                };
                match lintbird_app::search(jail, &req) {
                    Ok(res) => tool_ok(&res),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            Err(e) => tool_err(&format!("invalid arguments: {e}")),
        },
        "file_outline" => match serde_json::from_value::<OutlineArgs>(args) {
            Ok(a) => {
                let req = FileOutlineRequest {
                    path: a.path,
                    kind: a.kind,
                };
                match lintbird_app::file_outline(jail, &req) {
                    Ok(res) => tool_ok(&res),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            Err(e) => tool_err(&format!("invalid arguments: {e}")),
        },
        "impact_radius" => match serde_json::from_value::<RefsArgs>(args) {
            Ok(a) => {
                let req = ReferencesRequest {
                    query: a.query,
                    path: a.path.unwrap_or_else(|| ".".to_string()),
                    max_results: a.max_results.unwrap_or(100),
                    exts: a.exts.unwrap_or_default(),
                };
                match lintbird_app::references(jail, &req) {
                    Ok(res) => tool_ok(&res),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            Err(e) => tool_err(&format!("invalid arguments: {e}")),
        },
        "context_slice" => match serde_json::from_value::<SliceArgs>(args) {
            Ok(a) => {
                let req = ContextSliceRequest {
                    path: a.path,
                    line: a.line,
                    max_lines: a.max_lines.unwrap_or(60),
                };
                match lintbird_app::context_slice(jail, &req) {
                    Ok(res) => tool_ok(&res),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            Err(e) => tool_err(&format!("invalid arguments: {e}")),
        },
        "edit_symbol" => match serde_json::from_value::<EditSymbolArgs>(args) {
            Ok(a) => {
                let req = EditSymbolRequest {
                    path: a.path,
                    symbol: a.symbol,
                    kind: a.kind,
                    replacement: a.replacement,
                    apply: a.apply.unwrap_or(false),
                };
                match lintbird_app::edit_symbol(jail, &req) {
                    Ok(res) => tool_ok(&res),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            Err(e) => tool_err(&format!("invalid arguments: {e}")),
        },
        "lint_patch" => match serde_json::from_value::<LintArgs>(args) {
            Ok(a) => {
                let req = LintRequest {
                    path: a.path.unwrap_or_else(|| ".".to_string()),
                    lines: a.lines,
                    base: a.base,
                    staged: a.staged.unwrap_or(false),
                    fix: a.fix.unwrap_or(false),
                    apply: a.apply.unwrap_or(false),
                    only_rules: a.rules.unwrap_or_default(),
                    ignore_rules: a.ignore_rules.unwrap_or_default(),
                    max_line_length: a.max_line_length,
                    max_files: a.max_files,
                    max_lines: a.max_lines,
                };
                match lintbird_app::lint(jail, &req) {
                    Ok(r) => tool_ok(&LintToolOut {
                        file: r.file,
                        count: r.count,
                        changed_files_count: r.changed_files_count,
                        changed_lines_count: r.changed_lines_count,
                        warnings: r.warnings,
                        issues: r.issues,
                        files: r.files,
                        fixes: r.fixes,
                    }),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            Err(e) => tool_err(&format!("invalid arguments: {e}")),
        },
        "format_diff" => match serde_json::from_value::<FormatArgs>(args) {
            Ok(a) => {
                let req = FormatRequest {
                    path: a.path,
                    explicit_format: a.format,
                    apply: a.apply.unwrap_or(false),
                    allow_comment_loss: a.allow_comment_loss.unwrap_or(false),
                };
                match lintbird_app::format(jail, &req) {
                    Ok(p) => tool_ok(&p),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            Err(e) => tool_err(&format!("invalid arguments: {e}")),
        },
        "changed_symbols" => match serde_json::from_value::<ChangedSymbolsArgs>(args) {
            Ok(a) => {
                let req = ChangedSymbolsRequest {
                    path: a.path.unwrap_or_else(|| ".".to_string()),
                    base: a.base,
                    staged: a.staged.unwrap_or(false),
                    max_lines: a.max_lines.unwrap_or(60),
                    max_results: a.max_results.unwrap_or(20),
                };
                match lintbird_app::changed_symbols(jail, &req) {
                    Ok(res) => tool_ok(&res),
                    Err(e) => tool_err(&e.to_string()),
                }
            }
            Err(e) => tool_err(&format!("invalid arguments: {e}")),
        },
        other => tool_err(&format!("unknown tool: {other}")),
    }
}

fn read_resource(jail: &WorkspaceJail, params: Value) -> Result<Value, (i64, String)> {
    let uri = params
        .get("uri")
        .and_then(|v| v.as_str())
        .ok_or_else(|| (-32602, "missing resource uri".to_string()))?;

    match uri {
        "lintbird://changed-files" => {
            let files = git::changed_files(jail, Path::new(""), None)
                .map_err(|e| (-32603, e.to_string()))?;
            let items: Vec<ChangedFileResource> = files
                .into_iter()
                .map(|f| ChangedFileResource {
                    path: f.display_path,
                    untracked: f.untracked,
                    lines: f.lines,
                })
                .collect();
            let text = serde_json::to_string(&items).unwrap_or_default();
            Ok(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": text
                }]
            }))
        }
        "lintbird://changed-symbols" => {
            let res = lintbird_app::changed_symbols(
                jail,
                &ChangedSymbolsRequest {
                    path: ".".to_string(),
                    base: None,
                    staged: false,
                    max_lines: 60,
                    max_results: 20,
                },
            )
            .map_err(|e| (-32603, e.to_string()))?;
            let text = serde_json::to_string(&res).unwrap_or_default();
            Ok(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": text
                }]
            }))
        }
        _ => Err((-32002, format!("unknown resource: {uri}"))),
    }
}

fn get_prompt(params: Value) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| (-32602, "missing prompt name".to_string()))?;
    if name != "review_patch" {
        return Err((-32602, format!("unknown prompt: {name}")));
    }
    let base = params
        .get("arguments")
        .and_then(|a| a.get("base"))
        .and_then(|v| v.as_str());
    let base_note = match base {
        Some(b) => format!(" against base ref `{b}`"),
        None => String::new(),
    };
    Ok(json!({
        "description": "Review changed symbols and changed lines before committing.",
        "messages": [{
            "role": "user",
            "content": {
                "type": "text",
                "text": format!(
                    "Review the current patch{base_note}: 1) Call `changed_symbols` (or read `lintbird://changed-symbols`) instead of loading whole files. 2) Call `lint_patch` to check changed lines for secrets, conflict markers, and risky patterns. 3) Use `impact_radius` before modifying any shared signature."
                )
            }
        }]
    }))
}

pub fn serve_stdio(root: &Path) -> ExitCode {
    let jail = match WorkspaceJail::open(root) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("lintbird mcp: {e}");
            return ExitCode::from(1);
        }
    };

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();

    for line_res in reader.lines() {
        let Ok(line) = line_res else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: JsonRpcReq = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                });
                let _ = writeln!(writer, "{resp}");
                let _ = writer.flush();
                continue;
            }
        };

        let _ = req.jsonrpc.as_deref();
        let Some(id) = req.id else {
            continue;
        };

        let reply = match req.method.as_str() {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false },
                        "prompts": { "listChanged": false }
                    },
                    "serverInfo": { "name": "lintbird", "version": env!("CARGO_PKG_VERSION") }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
            "tools/list" => json!({ "jsonrpc": "2.0", "id": id, "result": tool_definitions() }),
            "tools/call" => {
                let res = call_tool(&jail, req.params.unwrap_or_else(|| json!({})));
                json!({ "jsonrpc": "2.0", "id": id, "result": res })
            }
            "resources/list" => {
                json!({ "jsonrpc": "2.0", "id": id, "result": resource_definitions() })
            }
            "resources/read" => match read_resource(&jail, req.params.unwrap_or_else(|| json!({}))) {
                Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
                Err((code, msg)) => {
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } })
                }
            },
            "prompts/list" => json!({ "jsonrpc": "2.0", "id": id, "result": prompt_definitions() }),
            "prompts/get" => match get_prompt(req.params.unwrap_or_else(|| json!({}))) {
                Ok(res) => json!({ "jsonrpc": "2.0", "id": id, "result": res }),
                Err((code, msg)) => {
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } })
                }
            },
            other => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("method not found: {other}") }
            }),
        };

        if writeln!(writer, "{reply}").is_err() || writer.flush().is_err() {
            break;
        }
    }

    ExitCode::SUCCESS
}
