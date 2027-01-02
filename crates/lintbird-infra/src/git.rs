use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use ignore::WalkBuilder;

use crate::jail::{format_rel_display, WorkspaceJail};
use crate::InfraError;

#[derive(Debug, Clone)]
pub struct GitLines {
    pub lines: Vec<u64>,
    pub untracked: bool,
}

#[derive(Debug, Clone)]
pub struct ChangedFile {
    pub rel_path: PathBuf,
    pub display_path: String,
    pub lines: Vec<u64>,
    pub untracked: bool,
}

pub fn validate_git_ref(r: &str) -> Result<(), InfraError> {
    if r.is_empty()
        || r.starts_with('-')
        || r.chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\0')
    {
        return Err(InfraError::InvalidGitRef(r.to_string()));
    }
    Ok(())
}

fn run_git(dir: &Path, args: &[&str]) -> Result<std::process::Output, InfraError> {
    Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .map_err(|e| InfraError::Git(format!("cannot run git: {e}")))
}

fn parse_hunk_line(line: &str, out: &mut BTreeSet<u64>) {
    let Some(rest) = line.strip_prefix("@@ ") else {
        return;
    };
    let Some(plus_part) = rest.split(' ').nth(1) else {
        return;
    };
    let Some(spec) = plus_part.strip_prefix('+') else {
        return;
    };
    let mut segs = spec.split(',');
    let start = segs
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let count = segs
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(1);
    if start == 0 || count == 0 {
        return;
    }
    for ln in start..(start + count) {
        out.insert(ln);
    }
}

fn collect_hunks(patch: &str, out: &mut BTreeSet<u64>) {
    for line in patch.lines() {
        parse_hunk_line(line.trim_end_matches('\r'), out);
    }
}

fn collect_multi_file_hunks(patch: &str, per_file: &mut BTreeMap<String, BTreeSet<u64>>) {
    let mut cur_file: Option<String> = None;
    for raw in patch.lines() {
        let line = raw.trim_end_matches('\r');
        if let Some(rhs) = line.strip_prefix("+++ ") {
            let rhs = rhs.trim();
            if rhs == "/dev/null" {
                cur_file = None;
            } else if let Some(stripped) = rhs.strip_prefix("b/") {
                cur_file = Some(stripped.to_string());
            } else {
                cur_file = Some(rhs.to_string());
            }
            continue;
        }
        if line.starts_with("@@ ")
            && let Some(ref f) = cur_file
        {
            let set = per_file.entry(f.clone()).or_default();
            parse_hunk_line(line, set);
        }
    }
}

fn resolve_diff_base(dir: &Path, base: &str) -> Result<String, InfraError> {
    validate_git_ref(base)?;
    let out = run_git(dir, &["merge-base", "--end-of-options", base, "HEAD"])?;
    if out.status.success() {
        let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !sha.is_empty() {
            validate_git_ref(&sha)?;
            return Ok(sha);
        }
    }
    Ok(base.to_string())
}

fn parse_porcelain_path(line: &str) -> (&str, String) {
    if line.len() < 4 {
        return ("", String::new());
    }
    let status = &line[0..2];
    let rest = &line[3..];
    let path_part = match rest.find(" -> ") {
        Some(idx) => &rest[idx + 4..],
        None => rest,
    };
    let clean = path_part.trim().trim_matches('"').to_string();
    (status, clean)
}

pub fn changed_lines(
    jail: &WorkspaceJail,
    rel: &Path,
    base: Option<&str>,
) -> Result<GitLines, InfraError> {
    changed_lines_with(jail, rel, base, false)
}

pub fn changed_lines_with(
    jail: &WorkspaceJail,
    rel: &Path,
    base: Option<&str>,
    staged_only: bool,
) -> Result<GitLines, InfraError> {
    let dir = jail.root_canon();
    let rel_str = format_rel_display(rel);

    let st = run_git(dir, &["status", "--porcelain", "--", &rel_str])?;
    if !st.status.success() {
        return Err(InfraError::Git(format!(
            "not a git repository for: {rel_str}"
        )));
    }
    let st_out = String::from_utf8_lossy(&st.stdout);
    if !staged_only && st_out.starts_with("??") {
        return Ok(GitLines {
            lines: Vec::new(),
            untracked: true,
        });
    }

    let mut seen = BTreeSet::new();
    if staged_only {
        let staged = run_git(dir, &["diff", "--cached", "--unified=0", "--", &rel_str])?;
        collect_hunks(&String::from_utf8_lossy(&staged.stdout), &mut seen);
    } else if let Some(base_ref) = base {
        let rev = resolve_diff_base(dir, base_ref)?;
        let diff = run_git(
            dir,
            &["diff", "--unified=0", "--end-of-options", &rev, "--", &rel_str],
        )?;
        if !diff.status.success() {
            return Err(InfraError::Git(format!("invalid git base ref: {base_ref}")));
        }
        collect_hunks(&String::from_utf8_lossy(&diff.stdout), &mut seen);
    } else {
        let unstaged = run_git(dir, &["diff", "--unified=0", "--", &rel_str])?;
        collect_hunks(&String::from_utf8_lossy(&unstaged.stdout), &mut seen);

        let staged = run_git(dir, &["diff", "--cached", "--unified=0", "--", &rel_str])?;
        collect_hunks(&String::from_utf8_lossy(&staged.stdout), &mut seen);
    }

    Ok(GitLines {
        lines: seen.into_iter().collect(),
        untracked: false,
    })
}

pub fn changed_files(
    jail: &WorkspaceJail,
    dir_rel: &Path,
    base: Option<&str>,
) -> Result<Vec<ChangedFile>, InfraError> {
    changed_files_with(jail, dir_rel, base, false)
}

pub fn changed_files_with(
    jail: &WorkspaceJail,
    dir_rel: &Path,
    base: Option<&str>,
    staged_only: bool,
) -> Result<Vec<ChangedFile>, InfraError> {
    let target_dir = if dir_rel.as_os_str().is_empty() {
        jail.root_canon().to_path_buf()
    } else {
        jail.root_canon().join(dir_rel)
    };

    let pfx_out = run_git(&target_dir, &["rev-parse", "--show-prefix"])?;
    if !pfx_out.status.success() {
        return Err(InfraError::Git(format!(
            "not a git repository for: {}",
            format_rel_display(dir_rel)
        )));
    }
    let prefix = String::from_utf8_lossy(&pfx_out.stdout)
        .trim()
        .to_string();

    let mut untracked = BTreeSet::new();
    if !staged_only {
        let st = run_git(&target_dir, &["status", "--porcelain", "-uall", "--", "."])?;
        if st.status.success() {
            let text = String::from_utf8_lossy(&st.stdout);
            for raw in text.lines() {
                let line = raw.trim_end_matches('\r');
                let (status, repo_rel) = parse_porcelain_path(line);
                if status == "??" && !repo_rel.is_empty() {
                    let rel = if !prefix.is_empty() && repo_rel.starts_with(&prefix) {
                        repo_rel[prefix.len()..].to_string()
                    } else {
                        repo_rel
                    };
                    untracked.insert(rel);
                }
            }
        }
    }

    let mut per_file: BTreeMap<String, BTreeSet<u64>> = BTreeMap::new();
    if staged_only {
        let staged = run_git(
            &target_dir,
            &["diff", "--cached", "--unified=0", "--relative", "--", "."],
        )?;
        collect_multi_file_hunks(&String::from_utf8_lossy(&staged.stdout), &mut per_file);
    } else if let Some(base_ref) = base {
        let rev = resolve_diff_base(&target_dir, base_ref)?;
        let diff = run_git(
            &target_dir,
            &[
                "diff",
                "--unified=0",
                "--relative",
                "--end-of-options",
                &rev,
                "--",
                ".",
            ],
        )?;
        if !diff.status.success() {
            return Err(InfraError::Git(format!("invalid git base ref: {base_ref}")));
        }
        collect_multi_file_hunks(&String::from_utf8_lossy(&diff.stdout), &mut per_file);
    } else {
        let unstaged = run_git(&target_dir, &["diff", "--unified=0", "--relative", "--", "."])?;
        collect_multi_file_hunks(&String::from_utf8_lossy(&unstaged.stdout), &mut per_file);

        let staged = run_git(
            &target_dir,
            &["diff", "--cached", "--unified=0", "--relative", "--", "."],
        )?;
        collect_multi_file_hunks(&String::from_utf8_lossy(&staged.stdout), &mut per_file);
    }

    let mut all_names = BTreeSet::new();
    for k in per_file.keys() {
        all_names.insert(k.clone());
    }
    for u in &untracked {
        all_names.insert(u.clone());
    }

    let mut out = Vec::new();
    for rel_str in all_names {
        let candidate = if dir_rel.as_os_str().is_empty() {
            PathBuf::from(&rel_str)
        } else {
            dir_rel.join(&rel_str)
        };
        let Ok(jailed_rel) = jail.resolve_rel(&candidate) else {
            continue;
        };
        if jail.is_dir(&jailed_rel) {
            continue;
        }
        let lines = per_file
            .get(&rel_str)
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default();
        out.push(ChangedFile {
            display_path: format_rel_display(&jailed_rel),
            rel_path: jailed_rel,
            lines,
            untracked: untracked.contains(&rel_str),
        });
    }
    Ok(out)
}

fn is_binary_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "ico"
            | "pdf"
            | "zip"
            | "gz"
            | "tar"
            | "xz"
            | "7z"
            | "exe"
            | "dll"
            | "so"
            | "dylib"
            | "o"
            | "a"
            | "wasm"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "mp3"
            | "mp4"
            | "mov"
            | "lockb"
    )
}

fn ext_matches(path: &Path, exts: &[String]) -> bool {
    if exts.is_empty() {
        return true;
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    exts.iter().any(|want| {
        let clean = want.trim().trim_start_matches('.').to_ascii_lowercase();
        clean == ext
    })
}

fn is_ignored_path(display: &str, ignore_patterns: &[String]) -> bool {
    ignore_patterns.iter().any(|pat| {
        !pat.is_empty()
            && (display == pat
                || display.starts_with(pat)
                || display.ends_with(pat)
                || display.contains(pat))
    })
}

/// Collect source files inside `jail` under `rel_target` honoring `.gitignore`.
pub fn collect_files(
    jail: &WorkspaceJail,
    rel_target: &Path,
    exts: &[String],
    ignore_patterns: &[String],
) -> Result<Vec<(PathBuf, String)>, InfraError> {
    if !jail.is_dir(rel_target) {
        return Ok(vec![(
            rel_target.to_path_buf(),
            format_rel_display(rel_target),
        )]);
    }

    let walk_root = if rel_target.as_os_str().is_empty() {
        jail.root_canon().to_path_buf()
    } else {
        jail.root_canon().join(rel_target)
    };

    let mut out = Vec::new();
    let walker = WalkBuilder::new(&walk_root)
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .follow_links(false)
        .build();

    for entry in walker {
        let Ok(ent) = entry else {
            continue;
        };
        let Some(ft) = ent.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let Ok(rel) = jail.resolve_rel(ent.path()) else {
            continue;
        };
        let ext = rel
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if is_binary_ext(&ext) || !ext_matches(&rel, exts) {
            continue;
        }
        let display = format_rel_display(&rel);
        if is_ignored_path(&display, ignore_patterns) {
            continue;
        }
        out.push((rel, display));
    }

    out.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_dash_prefixed_git_refs() {
        assert!(validate_git_ref("main").is_ok());
        assert!(validate_git_ref("HEAD~1").is_ok());
        assert!(validate_git_ref("--output=/tmp/evil").is_err());
        assert!(validate_git_ref("-c").is_err());
        assert!(validate_git_ref("bad ref").is_err());
    }
}
