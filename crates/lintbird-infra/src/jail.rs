use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use cap_std::ambient_authority;
use cap_std::fs::Dir;
use lintbird_bridge::LintConfigDto;

use crate::InfraError;

pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
const BINARY_PROBE_BYTES: usize = 8192;

pub struct WorkspaceJail {
    root_dir: Dir,
    root_canon: PathBuf,
    display_root: PathBuf,
}

impl WorkspaceJail {
    pub fn open(root: &Path) -> Result<Self, InfraError> {
        let root_canon = root.canonicalize().map_err(|e| InfraError::Io {
            path: root.display().to_string(),
            detail: e.to_string(),
        })?;
        let root_dir =
            Dir::open_ambient_dir(&root_canon, ambient_authority()).map_err(|e| InfraError::Io {
                path: root.display().to_string(),
                detail: e.to_string(),
            })?;
        Ok(Self {
            root_dir,
            root_canon,
            display_root: root.to_path_buf(),
        })
    }

    pub fn root_canon(&self) -> &Path {
        &self.root_canon
    }

    pub fn display_root(&self) -> &Path {
        &self.display_root
    }

    /// Resolve `target` into a workspace-relative path strictly inside `root_canon`.
    /// Rejects `..` escapes, out-of-root absolute paths, and symlinks pointing outside.
    pub fn resolve_rel(&self, target: &Path) -> Result<PathBuf, InfraError> {
        let joined = if target.is_absolute() {
            target.to_path_buf()
        } else {
            self.root_canon.join(target)
        };
        let canon = joined.canonicalize().map_err(|e| InfraError::Io {
            path: target.display().to_string(),
            detail: e.to_string(),
        })?;
        let rel = canon
            .strip_prefix(&self.root_canon)
            .map_err(|_| InfraError::PathEscape {
                root: self.root_canon.display().to_string(),
                path: target.display().to_string(),
            })?;
        Ok(rel.to_path_buf())
    }

    pub fn is_dir(&self, rel: &Path) -> bool {
        if rel.as_os_str().is_empty() {
            return true;
        }
        self.root_dir
            .metadata(rel)
            .map(|m| m.is_dir())
            .unwrap_or(false)
    }

    pub fn exists(&self, rel: &Path) -> bool {
        self.root_dir.exists(rel)
    }

    /// Resolve a potentially non-existent file path inside `root_canon` by
    /// canonicalizing its parent directory and verifying the leaf name.
    pub fn resolve_new_rel(&self, target: &Path) -> Result<PathBuf, InfraError> {
        if self.exists(target)
            || target
                .file_name()
                .is_none()
        {
            return self.resolve_rel(target);
        }
        let joined = if target.is_absolute() {
            target.to_path_buf()
        } else {
            self.root_canon.join(target)
        };
        let parent = joined.parent().ok_or_else(|| InfraError::PathEscape {
            root: self.root_canon.display().to_string(),
            path: target.display().to_string(),
        })?;
        let leaf = joined
            .file_name()
            .ok_or_else(|| InfraError::Io {
                path: target.display().to_string(),
                detail: "invalid file name".to_string(),
            })?;
        if leaf == "." || leaf == ".." {
            return Err(InfraError::PathEscape {
                root: self.root_canon.display().to_string(),
                path: target.display().to_string(),
            });
        }
        let parent_canon = parent.canonicalize().map_err(|e| InfraError::Io {
            path: target.display().to_string(),
            detail: e.to_string(),
        })?;
        let parent_rel = parent_canon
            .strip_prefix(&self.root_canon)
            .map_err(|_| InfraError::PathEscape {
                root: self.root_canon.display().to_string(),
                path: target.display().to_string(),
            })?;
        let rel = if parent_rel.as_os_str().is_empty() {
            PathBuf::from(leaf)
        } else {
            parent_rel.join(leaf)
        };
        // Reject dangling symlink pointing outside root
        if let Ok(meta) = self.root_dir.symlink_metadata(&rel)
            && meta.is_symlink()
        {
            return self.resolve_rel(target);
        }
        Ok(rel)
    }

    pub fn ensure_dir(&self, rel: &Path) -> Result<(), InfraError> {
        if rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        }) {
            return Err(InfraError::PathEscape {
                root: self.root_canon.display().to_string(),
                path: rel.display().to_string(),
            });
        }
        self.root_dir.create_dir_all(rel).map_err(|e| InfraError::Io {
            path: rel.display().to_string(),
            detail: e.to_string(),
        })
    }

    #[cfg(unix)]
    pub fn set_executable(&self, rel: &Path) -> Result<(), InfraError> {
        use std::os::unix::fs::PermissionsExt;
        let perms = cap_std::fs::Permissions::from_std(std::fs::Permissions::from_mode(0o755));
        self.root_dir
            .set_permissions(rel, perms)
            .map_err(|e| InfraError::Io {
                path: rel.display().to_string(),
                detail: e.to_string(),
            })
    }

    #[cfg(not(unix))]
    pub fn set_executable(&self, _rel: &Path) -> Result<(), InfraError> {
        Ok(())
    }

    /// Read a UTF-8 text file through the `cap-std` directory handle, enforcing
    /// the 4 MiB size cap and NUL-byte binary rejection before allocating.
    pub fn read_text(&self, rel: &Path, display: &str) -> Result<String, InfraError> {
        let mut file = self.root_dir.open(rel).map_err(|e| InfraError::Io {
            path: display.to_string(),
            detail: e.to_string(),
        })?;
        let meta = file.metadata().map_err(|e| InfraError::Io {
            path: display.to_string(),
            detail: e.to_string(),
        })?;
        if meta.len() > MAX_FILE_BYTES {
            return Err(InfraError::FileTooLarge {
                path: display.to_string(),
                limit: MAX_FILE_BYTES,
            });
        }

        let mut buf = Vec::with_capacity(meta.len() as usize);
        file.read_to_end(&mut buf).map_err(|e| InfraError::Io {
            path: display.to_string(),
            detail: e.to_string(),
        })?;

        let probe_len = buf.len().min(BINARY_PROBE_BYTES);
        if buf[..probe_len].contains(&0u8) {
            return Err(InfraError::BinaryOrInvalidUtf8 {
                path: display.to_string(),
            });
        }

        String::from_utf8(buf).map_err(|_| InfraError::BinaryOrInvalidUtf8 {
            path: display.to_string(),
        })
    }

    /// Atomically overwrite `rel` inside the jailed `cap-std` root.
    pub fn write_text_atomic(&self, rel: &Path, content: &str, display: &str) -> Result<(), InfraError> {
        if rel.as_os_str().is_empty()
            || rel
                .components()
                .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(InfraError::PathEscape {
                root: self.root_canon.display().to_string(),
                path: display.to_string(),
            });
        }

        let parent = rel.parent().unwrap_or_else(|| Path::new(""));
        let name = rel
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| InfraError::Io {
                path: display.to_string(),
                detail: "invalid file name".to_string(),
            })?;
        let tmp_name = format!(".{name}.lintbird.{}.tmp", std::process::id());
        let tmp_rel = if parent.as_os_str().is_empty() {
            PathBuf::from(&tmp_name)
        } else {
            parent.join(&tmp_name)
        };

        let mut tmp = self.root_dir.create(&tmp_rel).map_err(|e| InfraError::Io {
            path: display.to_string(),
            detail: e.to_string(),
        })?;
        if let Err(e) = tmp.write_all(content.as_bytes()).and_then(|_| tmp.flush()) {
            let _ = self.root_dir.remove_file(&tmp_rel);
            return Err(InfraError::Io {
                path: display.to_string(),
                detail: e.to_string(),
            });
        }
        drop(tmp);

        self.root_dir
            .rename(&tmp_rel, &self.root_dir, rel)
            .map_err(|e| {
                let _ = self.root_dir.remove_file(&tmp_rel);
                InfraError::Io {
                    path: display.to_string(),
                    detail: e.to_string(),
                }
            })
    }

    /// Walk upward from `rel` stopping strictly at `self.root_dir` to load `.lintbird.toml`.
    pub fn load_config(&self, rel: &Path) -> Result<LintConfigDto, InfraError> {
        let mut cur = if self.is_dir(rel) {
            rel.to_path_buf()
        } else {
            rel.parent().unwrap_or_else(|| Path::new("")).to_path_buf()
        };

        loop {
            let candidate = if cur.as_os_str().is_empty() {
                PathBuf::from(".lintbird.toml")
            } else {
                cur.join(".lintbird.toml")
            };
            if self.root_dir.exists(&candidate) {
                let text = self.read_text(&candidate, &candidate.display().to_string())?;
                return Ok(lintbird_bridge::parse_lint_config(&text)?);
            }
            if cur.as_os_str().is_empty() {
                break;
            }
            cur = cur.parent().unwrap_or_else(|| Path::new("")).to_path_buf();
        }
        Ok(LintConfigDto::default())
    }
}

pub fn format_rel_display(rel: &Path) -> String {
    if rel.as_os_str().is_empty() {
        ".".to_string()
    } else {
        rel.to_string_lossy().replace('\\', "/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jail_blocks_parent_traversal_and_outside_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.txt"), "top-secret").unwrap();
        std::fs::write(tmp.path().join("ok.txt"), "hello\n").unwrap();

        #[cfg(unix)]
        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            tmp.path().join("escape_link"),
        )
        .unwrap();

        let jail = WorkspaceJail::open(tmp.path()).unwrap();
        let ok_rel = jail.resolve_rel(Path::new("ok.txt")).unwrap();
        assert_eq!(jail.read_text(&ok_rel, "ok.txt").unwrap(), "hello\n");

        let err = jail.resolve_rel(Path::new("../secret.txt")).unwrap_err();
        assert!(matches!(err, InfraError::PathEscape { .. } | InfraError::Io { .. }));

        let abs_err = jail.resolve_rel(&outside.path().join("secret.txt")).unwrap_err();
        assert!(matches!(abs_err, InfraError::PathEscape { .. }));

        #[cfg(unix)]
        {
            let link_err = jail.resolve_rel(Path::new("escape_link")).unwrap_err();
            assert!(matches!(link_err, InfraError::PathEscape { .. }));
        }
    }
}
