This is a hybrid Rust + Blood project (`Cargo.toml` + `crates/` + `blood-core/`).
- `blood-core/` is a capability-zero Blood package (`caps: []`). Run `cd blood-core && blood check && blood test && blood lint` after editing `.blood` files.
- `crates/` is a Rust workspace (`#![forbid(unsafe_code)]` everywhere except `lintbird-bridge`). Run `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` after edits.
