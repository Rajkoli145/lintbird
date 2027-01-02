#![forbid(unsafe_code)]

pub mod ast;
pub mod git;
pub mod jail;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum InfraError {
    #[error("path escapes workspace root `{root}`: {path}")]
    PathEscape { root: String, path: String },
    #[error("cannot access path `{path}`: {detail}")]
    Io { path: String, detail: String },
    #[error("file `{path}` exceeds max size cap ({limit} bytes)")]
    FileTooLarge { path: String, limit: u64 },
    #[error("file `{path}` appears to be binary or invalid UTF-8")]
    BinaryOrInvalidUtf8 { path: String },
    #[error("git error: {0}")]
    Git(String),
    #[error("invalid git ref `{0}`")]
    InvalidGitRef(String),
    #[error("bridge error: {0}")]
    Bridge(#[from] lintbird_bridge::BridgeError),
}
