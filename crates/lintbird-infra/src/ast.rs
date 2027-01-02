use std::collections::BTreeSet;
use std::path::Path;

use lintbird_bridge::{ChangedSymbol, OutlineSymbol, ScoredSymbol, SymbolMatch};
use serde::Serialize;
use tree_sitter::{Language, Node, Parser, Tree};

use crate::InfraError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AstLanguage {
    Rust,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Go,
}

impl AstLanguage {
    pub fn from_path(path: &str) -> Option<Self> {
        let ext = Path::new(path)
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())?;
        match ext.as_str() {
            "rs" => Some(Self::Rust),
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "js" | "jsx" | "mjs" | "cjs" => Some(Self::JavaScript),
            "py" | "pyi" => Some(Self::Python),
            "go" => Some(Self::Go),
            _ => None,
        }
    }

    fn ts_language(self) -> Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::Go => tree_sitter_go::LANGUAGE.into(),
        }
    }
}

struct RawSymbol {
    kind: String,
    name: String,
    signature: String,
    start_line: u64,
    end_line: u64,
}

fn node_text<'a>(node: Node<'_>, src: &'a str) -> &'a str {
    &src[node.start_byte()..node.end_byte()]
}

fn first_line_signature(src: &str, start_line: u64) -> String {
    let raw = src
        .lines()
        .nth((start_line - 1) as usize)
        .unwrap_or("")
        .trim_end_matches('\r')
        .trim();
    if raw.ends_with('{') && raw.len() > 1 {
        raw[..raw.len() - 1].trim().to_string()
    } else {
        raw.to_string()
    }
}

fn clean_ident(raw: &str) -> String {
    raw.trim()
        .split('<')
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

fn extract_node_info(lang: AstLanguage, node: Node<'_>, src: &str) -> Option<(String, String)> {
    let k = node.kind();
    match lang {
        AstLanguage::Rust => match k {
            "function_item" => Some((
                "fn".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "struct_item" => Some((
                "struct".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "enum_item" => Some((
                "enum".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "trait_item" => Some((
                "trait".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "impl_item" => {
                let ty = node_text(node.child_by_field_name("type")?, src);
                Some(("impl".to_string(), clean_ident(ty)))
            }
            "type_item" => Some((
                "type".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "const_item" | "static_item" => Some((
                "const".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "mod_item" => Some((
                "mod".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "macro_definition" => Some((
                "macro".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            _ => None,
        },
        AstLanguage::TypeScript | AstLanguage::Tsx | AstLanguage::JavaScript => match k {
            "function_declaration" | "generator_function_declaration" => Some((
                "fn".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "method_definition" => Some((
                "fn".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "class_declaration" => Some((
                "class".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "interface_declaration" => Some((
                "interface".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "type_alias_declaration" => Some((
                "type".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "enum_declaration" => Some((
                "enum".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "lexical_declaration" | "variable_declaration" => {
                // Capture top-level `const foo = (...) =>` or `const foo = function(...)`
                let parent_kind = node.parent().map(|p| p.kind()).unwrap_or("");
                if parent_kind != "program" && parent_kind != "export_statement" {
                    return None;
                }
                let mut cursor = node.walk();
                for child in node.children(&mut cursor) {
                    if child.kind() == "variable_declarator" {
                        let name_node = child.child_by_field_name("name")?;
                        let val_node = child.child_by_field_name("value")?;
                        let vk = val_node.kind();
                        let kind = if vk == "arrow_function" || vk == "function_expression" || vk == "function" {
                            "fn"
                        } else {
                            "const"
                        };
                        return Some((kind.to_string(), node_text(name_node, src).to_string()));
                    }
                }
                None
            }
            _ => None,
        },
        AstLanguage::Python => match k {
            "function_definition" => Some((
                "fn".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "class_definition" => Some((
                "class".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            _ => None,
        },
        AstLanguage::Go => match k {
            "function_declaration" | "method_declaration" => Some((
                "fn".to_string(),
                node_text(node.child_by_field_name("name")?, src).to_string(),
            )),
            "type_spec" => {
                let name = node_text(node.child_by_field_name("name")?, src).to_string();
                let ty_kind = node
                    .child_by_field_name("type")
                    .map(|t| t.kind())
                    .unwrap_or("");
                let kind = match ty_kind {
                    "struct_type" => "struct",
                    "interface_type" => "interface",
                    _ => "type",
                };
                Some((kind.to_string(), name))
            }
            _ => None,
        },
    }
}

fn collect_ast_symbols(lang: AstLanguage, node: Node<'_>, src: &str, out: &mut Vec<RawSymbol>) {
    if let Some((kind, name)) = extract_node_info(lang, node, src)
        && !name.is_empty()
    {
        let start_line = (node.start_position().row as u64) + 1;
        let mut end_line = (node.end_position().row as u64) + 1;
        if node.end_position().column == 0 && end_line > start_line {
            end_line -= 1;
        }
        out.push(RawSymbol {
            kind,
            name,
            signature: first_line_signature(src, start_line),
            start_line,
            end_line,
        });
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_ast_symbols(lang, child, src, out);
    }
}

fn build_block(lines: &[&str], start_line: u64, end_line: u64, max_lines: u64) -> (u64, bool, String) {
    let limit = if max_lines == 0 { 60 } else { max_lines };
    let span = end_line.saturating_sub(start_line) + 1;
    let truncated = span > limit;
    let capped_end = if truncated {
        start_line + limit - 1
    } else {
        end_line
    };
    let s_idx = (start_line - 1) as usize;
    let e_idx = (capped_end as usize).min(lines.len());
    let text = lines[s_idx..e_idx]
        .iter()
        .map(|l| l.trim_end_matches('\r'))
        .collect::<Vec<_>>()
        .join("\n");
    (capped_end, truncated, text)
}

fn score_name(full: &str, query: &str, exact: bool) -> Option<i64> {
    if query.is_empty() {
        return Some(1);
    }
    let last = full.rsplit('.').next().unwrap_or(full);
    if full == query || last == query {
        return Some(1_000_000);
    }
    if exact {
        return None;
    }
    let q_low = query.to_ascii_lowercase();
    let f_low = full.to_ascii_lowercase();
    let l_low = last.to_ascii_lowercase();
    if f_low == q_low || l_low == q_low {
        return Some(750_000);
    }
    if l_low.starts_with(&q_low) || f_low.starts_with(&q_low) {
        return Some(500_000);
    }
    if l_low.contains(&q_low) || f_low.contains(&q_low) {
        return Some(250_000);
    }
    // Ordered subsequence check as lightweight fallback
    let mut qi = q_low.chars().peekable();
    for ch in f_low.chars() {
        if qi.peek() == Some(&ch) {
            qi.next();
        }
    }
    if qi.peek().is_none() {
        Some(1_000)
    } else {
        None
    }
}

fn parse_tree(lang: AstLanguage, source: &str) -> Result<Tree, InfraError> {
    let mut parser = Parser::new();
    parser
        .set_language(&lang.ts_language())
        .map_err(|e| InfraError::Git(format!("tree-sitter init error: {e}")))?;
    parser
        .parse(source, None)
        .ok_or_else(|| InfraError::BinaryOrInvalidUtf8 {
            path: "ast".to_string(),
        })
}

fn parse_raw_ast(lang: AstLanguage, source: &str) -> Result<Vec<RawSymbol>, InfraError> {
    let tree = parse_tree(lang, source)?;
    let mut raw = Vec::new();
    collect_ast_symbols(lang, tree.root_node(), source, &mut raw);
    Ok(raw)
}

/// Search symbols using Tree-sitter AST for supported languages, delegating
/// `.blood` and other files to Blood's pure core via `lintbird-bridge`.
pub fn search_symbols(
    path: &str,
    source: &str,
    query: &str,
    max_lines: u64,
    max_results: u64,
    kind: Option<&str>,
    exact: bool,
) -> Result<Vec<ScoredSymbol>, InfraError> {
    let Some(lang) = AstLanguage::from_path(path) else {
        return Ok(lintbird_bridge::search_symbols(
            &lintbird_bridge::BloodSearchQuery {
                path,
                source,
                query,
                max_lines,
                max_results,
                kind,
                exact,
                fuzzy: !exact,
            },
        )?);
    };

    let raw = parse_raw_ast(lang, source)?;
    let lines: Vec<&str> = source.lines().collect();
    let mut scored = Vec::new();

    for sym in raw {
        if let Some(want_kind) = kind
            && !sym.kind.eq_ignore_ascii_case(want_kind)
        {
            continue;
        }
        let Some(score) = score_name(&sym.name, query, exact) else {
            continue;
        };
        let (end_line, truncated, text) = build_block(&lines, sym.start_line, sym.end_line, max_lines);
        scored.push(ScoredSymbol {
            score,
            item: SymbolMatch {
                path: path.to_string(),
                kind: sym.kind,
                name: sym.name,
                signature: sym.signature,
                start_line: sym.start_line,
                end_line,
                truncated,
                text,
            },
        });
    }

    Ok(scored)
}

/// Find symbols intersecting `changed_lines` using Tree-sitter AST when
/// supported, or Blood's pure core otherwise.
pub fn changed_symbols_in_source(
    path: &str,
    source: &str,
    changed_lines: &[u64],
    max_lines: u64,
) -> Result<Vec<ChangedSymbol>, InfraError> {
    if changed_lines.is_empty() {
        return Ok(Vec::new());
    }
    let Some(lang) = AstLanguage::from_path(path) else {
        return Ok(lintbird_bridge::changed_symbols_in_source(
            path,
            source,
            changed_lines,
            max_lines,
        )?);
    };

    let raw = parse_raw_ast(lang, source)?;
    let lines: Vec<&str> = source.lines().collect();
    let mut out = Vec::new();

    for sym in raw {
        let hits: Vec<u64> = changed_lines
            .iter()
            .copied()
            .filter(|&ln| ln >= sym.start_line && ln <= sym.end_line)
            .collect();
        if hits.is_empty() {
            continue;
        }
        let (end_line, truncated, text) = build_block(&lines, sym.start_line, sym.end_line, max_lines);
        out.push(ChangedSymbol {
            path: path.to_string(),
            kind: sym.kind,
            name: sym.name,
            signature: sym.signature,
            start_line: sym.start_line,
            end_line,
            changed_lines: hits,
            truncated,
            text,
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReferenceHit {
    pub path: String,
    pub line: u64,
    pub column: u64,
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct ContextSliceData {
    pub enclosing: SymbolMatch,
    pub related_types: Vec<SymbolMatch>,
}

/// Extract skeleton signatures and line spans (no bodies) for a file.
pub fn file_outline(
    path: &str,
    source: &str,
    kind: Option<&str>,
) -> Result<Vec<OutlineSymbol>, InfraError> {
    let Some(lang) = AstLanguage::from_path(path) else {
        return Ok(lintbird_bridge::file_outline(path, source, kind)?);
    };
    let raw = parse_raw_ast(lang, source)?;
    let mut out = Vec::new();
    for sym in raw {
        if let Some(want) = kind
            && !sym.kind.eq_ignore_ascii_case(want)
        {
            continue;
        }
        out.push(OutlineSymbol {
            kind: sym.kind,
            name: sym.name,
            signature: sym.signature,
            start_line: sym.start_line,
            end_line: sym.end_line,
        });
    }
    Ok(out)
}

fn is_skippable_ref_container(kind: &str) -> bool {
    matches!(
        kind,
        "comment" | "line_comment" | "block_comment" | "string_literal" | "raw_string_literal" | "string"
    )
}

fn is_ident_node(kind: &str) -> bool {
    matches!(
        kind,
        "identifier" | "type_identifier" | "field_identifier" | "property_identifier"
    )
}

fn is_decl_name_node(node: Node<'_>) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    let pk = parent.kind();
    let is_decl = matches!(
        pk,
        "function_item"
            | "struct_item"
            | "enum_item"
            | "trait_item"
            | "type_item"
            | "const_item"
            | "static_item"
            | "mod_item"
            | "macro_definition"
            | "function_declaration"
            | "method_definition"
            | "method_declaration"
            | "class_declaration"
            | "interface_declaration"
            | "type_alias_declaration"
            | "enum_declaration"
            | "function_definition"
            | "class_definition"
            | "type_spec"
    );
    if !is_decl {
        return false;
    }
    parent
        .child_by_field_name("name")
        .is_some_and(|n| n.id() == node.id())
}

fn classify_ref_kind(node: Node<'_>) -> &'static str {
    let mut cur = node.parent();
    while let Some(p) = cur {
        match p.kind() {
            "use_declaration"
            | "import_statement"
            | "import_from_statement"
            | "import_declaration"
            | "import_spec" => return "import",
            "call_expression" | "call" => {
                if let Some(func) = p.child_by_field_name("function")
                    && node.start_byte() >= func.start_byte()
                    && node.end_byte() <= func.end_byte()
                {
                    return "call";
                }
            }
            _ => {}
        }
        cur = p.parent();
    }
    if node.kind() == "type_identifier" {
        "type"
    } else {
        "reference"
    }
}

fn walk_refs(
    node: Node<'_>,
    src: &str,
    lines: &[&str],
    path: &str,
    query: &str,
    seen_lines: &mut BTreeSet<(u64, u64)>,
    out: &mut Vec<ReferenceHit>,
) {
    if is_skippable_ref_container(node.kind()) {
        return;
    }
    if is_ident_node(node.kind()) && node_text(node, src) == query && !is_decl_name_node(node) {
        let line = (node.start_position().row as u64) + 1;
        let col = (node.start_position().column as u64) + 1;
        if seen_lines.insert((line, col)) {
            let text = lines
                .get((line - 1) as usize)
                .map(|l| l.trim_end_matches('\r').trim().to_string())
                .unwrap_or_default();
            out.push(ReferenceHit {
                path: path.to_string(),
                line,
                column: col,
                kind: classify_ref_kind(node).to_string(),
                text,
            });
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_refs(child, src, lines, path, query, seen_lines, out);
    }
}

fn fallback_find_references(path: &str, source: &str, query: &str) -> Vec<ReferenceHit> {
    if query.is_empty() {
        return Vec::new();
    }
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    for (idx, raw) in source.lines().enumerate() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        let bytes = line.as_bytes();
        let qlen = query.len();
        let mut pos = 0;
        while pos + qlen <= bytes.len() {
            let Some(found) = line[pos..].find(query) else {
                break;
            };
            let hit = pos + found;
            let left_ok = hit == 0 || !is_ident(bytes[hit - 1]);
            let right_at = hit + qlen;
            let right_ok = right_at >= bytes.len() || !is_ident(bytes[right_at]);
            if left_ok && right_ok {
                let kind = if trimmed.starts_with("use ") || trimmed.starts_with("import ") {
                    "import"
                } else if bytes.get(right_at) == Some(&b'(') {
                    "call"
                } else {
                    "reference"
                };
                out.push(ReferenceHit {
                    path: path.to_string(),
                    line: (idx as u64) + 1,
                    column: (hit as u64) + 1,
                    kind: kind.to_string(),
                    text: trimmed.to_string(),
                });
                break;
            }
            pos = hit + 1;
        }
    }
    out
}

/// Find references/call sites/imports for `query` in `source`.
pub fn find_references(path: &str, source: &str, query: &str) -> Result<Vec<ReferenceHit>, InfraError> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let Some(lang) = AstLanguage::from_path(path) else {
        return Ok(fallback_find_references(path, source, query));
    };
    let tree = parse_tree(lang, source)?;
    let lines: Vec<&str> = source.lines().collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    walk_refs(
        tree.root_node(),
        source,
        &lines,
        path,
        query,
        &mut seen,
        &mut out,
    );
    Ok(out)
}

fn all_symbols_in_file(path: &str, source: &str) -> Result<Vec<SymbolMatch>, InfraError> {
    if let Some(lang) = AstLanguage::from_path(path) {
        let raw = parse_raw_ast(lang, source)?;
        let lines: Vec<&str> = source.lines().collect();
        return Ok(raw
            .into_iter()
            .map(|sym| {
                let (end_line, truncated, text) =
                    build_block(&lines, sym.start_line, sym.end_line, 10_000);
                SymbolMatch {
                    path: path.to_string(),
                    kind: sym.kind,
                    name: sym.name,
                    signature: sym.signature,
                    start_line: sym.start_line,
                    end_line,
                    truncated,
                    text,
                }
            })
            .collect());
    }
    let scored = lintbird_bridge::search_symbols(&lintbird_bridge::BloodSearchQuery {
        path,
        source,
        query: "",
        max_lines: 10_000,
        max_results: 10_000,
        kind: None,
        exact: false,
        fuzzy: false,
    })?;
    Ok(scored.into_iter().map(|s| s.item).collect())
}

fn cap_symbol_match(sym: SymbolMatch, lines: &[&str], max_lines: u64) -> SymbolMatch {
    let limit = if max_lines == 0 { 60 } else { max_lines };
    let (end_line, truncated, text) = build_block(lines, sym.start_line, sym.end_line, limit);
    SymbolMatch {
        path: sym.path,
        kind: sym.kind,
        name: sym.name,
        signature: sym.signature,
        start_line: sym.start_line,
        end_line,
        truncated,
        text,
    }
}

fn collect_ident_tokens(text: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            set.insert(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        set.insert(cur);
    }
    set
}

fn is_type_kind(kind: &str) -> bool {
    matches!(
        kind,
        "struct" | "enum" | "trait" | "interface" | "type" | "class"
    )
}

/// Given a 1-based `target_line` (e.g., from a compiler error), return the
/// tightest enclosing symbol plus any referenced type definitions in `source`.
pub fn context_slice(
    path: &str,
    source: &str,
    target_line: u64,
    max_lines: u64,
) -> Result<ContextSliceData, InfraError> {
    let lines: Vec<&str> = source.lines().collect();
    if lines.is_empty() || target_line == 0 || target_line > lines.len() as u64 {
        return Err(InfraError::Io {
            path: path.to_string(),
            detail: format!("line {target_line} out of range (1..={})", lines.len()),
        });
    }

    let all = all_symbols_in_file(path, source)?;
    let enclosing_opt = all
        .iter()
        .filter(|s| target_line >= s.start_line && target_line <= s.end_line)
        .min_by_key(|s| (s.end_line.saturating_sub(s.start_line), s.start_line))
        .cloned();

    let enclosing = match enclosing_opt {
        Some(sym) => sym,
        None => {
            let total = lines.len() as u64;
            let start = target_line.saturating_sub(10).max(1);
            let end = (target_line + 10).min(total);
            let (capped_end, truncated, text) = build_block(&lines, start, end, max_lines);
            return Ok(ContextSliceData {
                enclosing: SymbolMatch {
                    path: path.to_string(),
                    kind: "window".to_string(),
                    name: format!("line_{target_line}"),
                    signature: format!("{path}:{target_line}"),
                    start_line: start,
                    end_line: capped_end,
                    truncated,
                    text,
                },
                related_types: Vec::new(),
            });
        }
    };

    let tokens = collect_ident_tokens(&enclosing.text);
    let mut related_types = Vec::new();
    for sym in all {
        if sym.start_line == enclosing.start_line && sym.name == enclosing.name {
            continue;
        }
        let short = sym.name.rsplit('.').next().unwrap_or(&sym.name);
        if is_type_kind(&sym.kind) && tokens.contains(short) {
            related_types.push(cap_symbol_match(sym, &lines, max_lines));
        }
    }

    Ok(ContextSliceData {
        enclosing: cap_symbol_match(enclosing, &lines, max_lines),
        related_types,
    })
}

/// Replace an unambiguous symbol block in `source` and return
/// `(start_line, end_line, updated_source, unified_diff)`.
pub fn replace_symbol_block(
    path: &str,
    source: &str,
    symbol_name: &str,
    kind: Option<&str>,
    replacement: &str,
) -> Result<(u64, u64, String, String), InfraError> {
    let all = all_symbols_in_file(path, source)?;
    let matches: Vec<SymbolMatch> = all
        .into_iter()
        .filter(|sym| {
            let short = sym.name.rsplit('.').next().unwrap_or(&sym.name);
            let name_ok = sym.name == symbol_name || short == symbol_name;
            let kind_ok = kind
                .map(|k| sym.kind.eq_ignore_ascii_case(k))
                .unwrap_or(true);
            name_ok && kind_ok
        })
        .collect();

    if matches.is_empty() {
        return Err(InfraError::Io {
            path: path.to_string(),
            detail: format!("symbol `{symbol_name}` not found"),
        });
    }
    if matches.len() > 1 {
        return Err(InfraError::Io {
            path: path.to_string(),
            detail: format!(
                "symbol `{symbol_name}` matched {} definitions; pass --kind to disambiguate",
                matches.len()
            ),
        });
    }

    let target = &matches[0];
    let lines: Vec<&str> = source.lines().map(|l| l.trim_end_matches('\r')).collect();
    let s_idx = (target.start_line - 1) as usize;
    let e_idx = (target.end_line as usize).min(lines.len());

    let mut out_lines: Vec<String> = Vec::with_capacity(lines.len());
    for line in &lines[..s_idx] {
        out_lines.push((*line).to_string());
    }
    let clean_rep = replacement.trim_end_matches(['\r', '\n']);
    for rep_line in clean_rep.lines() {
        out_lines.push(rep_line.trim_end_matches('\r').to_string());
    }
    for line in &lines[e_idx..] {
        out_lines.push((*line).to_string());
    }

    let mut after = out_lines.join("\n");
    if source.ends_with('\n') && !after.ends_with('\n') {
        after.push('\n');
    }
    let diff = lintbird_bridge::unified_diff(path, source, &after)?;
    Ok((target.start_line, target.end_line, after, diff))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_refs_slice_and_replace_work_on_rust() {
        let src = "\
use std::fmt;

pub struct Config {
    pub limit: u64,
}

pub fn run(cfg: Config) -> u64 {
    helper(cfg.limit)
}

fn helper(v: u64) -> u64 {
    v + 1
}
";
        let outline = file_outline("app.rs", src, None).unwrap();
        assert_eq!(outline.len(), 3);
        assert_eq!(outline[0].name, "Config");
        assert_eq!(outline[1].name, "run");

        let refs = find_references("app.rs", src, "helper").unwrap();
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].line, 8);
        assert_eq!(refs[0].kind, "call");

        let slice = context_slice("app.rs", src, 8, 60).unwrap();
        assert_eq!(slice.enclosing.name, "run");
        assert_eq!(slice.related_types.len(), 1);
        assert_eq!(slice.related_types[0].name, "Config");

        let (sl, el, after, diff) = replace_symbol_block(
            "app.rs",
            src,
            "helper",
            Some("fn"),
            "fn helper(v: u64) -> u64 {\n    v + 2\n}",
        )
        .unwrap();
        assert_eq!((sl, el), (11, 13));
        assert!(after.contains("v + 2"));
        assert!(diff.contains("+    v + 2"));
    }

    #[test]
    fn tree_sitter_parses_rust_ts_python_and_go() {
        let rs = "/*\nfn fake_in_comment() {}\n*/\npub fn real_fn(x: u64) -> u64 {\n    x + 1\n}\n";
        let fake = search_symbols("a.rs", rs, "fake_in_comment", 60, 10, None, false).unwrap();
        assert!(fake.is_empty());
        let real = search_symbols("a.rs", rs, "real_fn", 60, 10, Some("fn"), true).unwrap();
        assert_eq!(real.len(), 1);
        assert_eq!(real[0].item.start_line, 4);

        let ts = "export const fetchUser = async (id: string) => {\n  return id;\n};\n";
        let t = search_symbols("api.ts", ts, "fetchUser", 60, 10, Some("fn"), true).unwrap();
        assert_eq!(t.len(), 1);

        let py = "async def fetch_data(x):\n    return x\n";
        let p = search_symbols("app.py", py, "fetch_data", 60, 10, Some("fn"), true).unwrap();
        assert_eq!(p.len(), 1);

        let go = "package p\nfunc (s *Store) Save() error { return nil }\n";
        let g = search_symbols("s.go", go, "Save", 60, 10, Some("fn"), true).unwrap();
        assert_eq!(g.len(), 1);
    }
}
