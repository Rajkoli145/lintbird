<div align="center">
  <img src="site/assets/mascot.png" alt="Linty, a round teal bird with a cream face and orange scarf holding a magnifying glass" width="190">
  <h1>lintbird</h1>
  <p><strong>A tiny inspector for AI coding tools.</strong><br>Find symbols across a repo, lint only changed lines, trace touched symbols, and preview comment-safe formatting.</p>
  <p>
    <a href="https://github.com/Rajkoli145/lintbird/releases"><img alt="Release" src="https://img.shields.io/github/v/release/Rajkoli145/lintbird?color=0e5e57&label=release"></a>
    <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-e35d2b"></a>
    <a href="https://rajkoli145.github.io/lintbird/"><img alt="Website" src="https://img.shields.io/badge/website-live-0e5e57"></a>
  </p>
  <p>
    <a href="https://rajkoli145.github.io/lintbird/">Website</a> ·
    <a href="https://github.com/Rajkoli145/lintbird/releases">Releases</a> ·
    <a href="CONTRIBUTING.md">Contributing</a> ·
    <a href="CODE_OF_CONDUCT.md">Code of Conduct</a>
  </p>
</div>

---

`lintbird` sits next to an AI coding tool and delivers context-saving AST inspection, changed-line guardrails, safe AST editing, and comment-safe formatting over both CLI and MCP stdio.

- **Skeleton & AST Intelligence:** `file_outline` (signatures + spans without bodies), `search_symbols`, `impact_radius` (AST call/import/type references), `context_slice` (error `file:line` -> enclosing function + related types), and token-savings telemetry.
- **Changed-Line & Pre-Commit Guardrails:** `lint_patch` (`--staged`, `--base`, `--max-files`/`--max-lines` drift guard, `--output sarif|github`, pure-Blood `secret_leak` + risky-pattern rules), `hook` pre-commit check, and `changed_symbols`.
- **Safe Edits & Formatting:** AST-anchored `edit_symbol` and comment-safe `format_diff` (TOML, JSON, YAML), both preview-first and writing via `cap-std` only when `apply: true`.

Built as a **hybrid Rust + Blood** native binary: **Rust** owns the security sandbox (`cap-std` workspace jail), safe Git runner, Tree-sitter AST parsing, and CLI/MCP stdio transports, while **Blood** (`blood-core/`, `caps: []`) powers the pure, effect-verified domain core linked statically via C ABI. Compiles to small native binaries for macOS arm64, Linux x86_64, and Linux arm64 with zero runtime dependencies.

## Install

### One-line script (recommended)

Install `lintbird` + `lintbird-mcp` and configure your current project's `.mcp.json` in one command:

```sh
curl -fsSL https://raw.githubusercontent.com/Rajkoli145/lintbird/main/install.sh | sh -s -- --init
```

From a local clone (builds release binaries if needed, installs into `~/.local/bin`, and configures `.mcp.json` in the current directory):

```sh
sh /path/to/lintbird/install.sh --local --init
```

Or install binaries globally once, then initialize any project with:

```sh
lintbird init              # writes .mcp.json (preserves existing servers)
lintbird init --client all --hook   # also writes .cursor/mcp.json + .git/hooks/pre-commit
```

Options:

```sh
# Use another folder
LINTBIRD_INSTALL_DIR="$HOME/bin" sh install.sh

# Pin a version or pass flags
sh install.sh --version 0.3.0 --dir "$HOME/.local/bin" --init --client all --hook
```

### GitHub release archive

Download the archive for your platform from the [latest release](https://github.com/Rajkoli145/lintbird/releases/latest):

| Platform | Archive |
|---|---|
| macOS arm64 (15+) | `lintbird-macos-arm64.tar.gz` |
| Linux x86_64 | `lintbird-linux-x86_64.tar.gz` |
| Linux arm64 | `lintbird-linux-arm64.tar.gz` |

Extract it, move both files to a folder on your `PATH`, and make them executable:

```sh
tar -xzf lintbird-macos-arm64.tar.gz
mkdir -p ~/.local/bin
install -m 0755 lintbird lintbird-mcp ~/.local/bin/
```

### npm and npx

The npm wrapper in `package.json` and `npm/` downloads the matching release archive on first run, verifies `SHA256SUMS.txt`, and caches the binaries in `~/.cache/lintbird`. After the maintainer runs `npm publish --access public`:

```sh
# Run without installing
npx lintbird search lint_lines core.blood --max-lines 5

# Or install both commands globally
npm install -g lintbird
lintbird --help
lintbird-mcp
```

### Build from source

You need Rust (stable), Blood 0.0.30 on your `PATH`, and Clang 16 or newer.

```sh
git clone https://github.com/Rajkoli145/lintbird.git
cd lintbird
cargo build --release --bin lintbird --bin lintbird-mcp
```

(`crates/lintbird-bridge/build.rs` compiles `blood-core/` to a static library and links it into both binaries.)

## What it does

### `search_symbols`

Find symbol definitions in a file or directory (default `.`) and return compact blocks with `kind`, `name`, `signature`, `start_line`, and `end_line`.

```sh
lintbird search lint_lines core.blood --max-lines 5 --json
lintbird search handle src/ --kind fn --ext rs,ts --json
```

- Supports Rust, Blood, JavaScript, TypeScript (including `export const foo = (...) =>`), Python (`def`, `async def`, `class`), Go (including receiver methods), and C/C++/Java.
- Skips definitions inside block comments and multiline strings, and ranks exact, `Type.method` dot-suffix, prefix/substring, and fuzzy matches (`--exact` disables fuzzy matching).
- Honors `.gitignore` inside Git repositories when searching directories.

### `file_outline`, `impact_radius`, and `context_slice`

Map a file's skeleton, trace symbol blast radius, or jump straight from a compiler error `file:line` to its enclosing function and related types:

```sh
lintbird outline crates/lintbird-app/src/lib.rs --json
lintbird refs lint_lines . --json
lintbird slice crates/lintbird-app/src/lib.rs:42 --json
```

All context-extraction commands return `telemetry` (`file_lines`, `returned_lines`, `estimated_tokens_saved`).

### `edit_symbol`

Replace an unambiguous symbol block anchored by AST/Blood spans (preview diff by default; `--apply` writes atomically inside the `--root` jail):

```sh
lintbird edit helper app.rs --from-file new_helper.rs
lintbird edit helper app.rs --from-file new_helper.rs --apply
```

### `lint_patch` & `hook`

Check only the lines you changed. Pass a file or directory (default `.`), `--staged` for pre-commit index changes, `--base <ref>`, `--max-files` / `--max-lines` drift warnings, `--output sarif|github|json|text`, or run `lintbird hook` for staged lint + format checks.

```sh
# Changed lines from git status / git diff for one file
lintbird lint core_tests.blood --json

# Staged pre-commit check + SARIF / GitHub Actions annotations
lintbird lint . --staged --output sarif
lintbird lint . --base main --output github
lintbird hook
```

Rules:

| Rule | Severity | What it flags |
|---|---|---|
| `secret_leak` | `error` | `AKIA...`, `ghp_`/`github_pat_`, `sk-...`, `xoxb-`..., `PRIVATE KEY` headers |
| `conflict_marker` | `error` | Unresolved `<<<<<<<`, `=======`, or `>>>>>>>` markers |
| `rust_unwrap` | `warning` | Newly added `.unwrap()` / `.expect()` in `.rs` files |
| `python_bare_except` | `warning` | Bare `except:` in `.py` files |
| `ts_unsafe_any` | `warning` | `@ts-ignore`, `@ts-nocheck`, `: any`, `as any` in `.ts`/`.tsx` files |
| `trailing_whitespace` | `warning` | Spaces or tabs at the end of a line (CRLF-safe) |
| `tab_indent` | `warning` | Leading tabs in indentation |
| `mixed_indent` | `warning` | Leading indentation mixing spaces and tabs |
| `debug_leftover` | `warning` | `dbg!(`, `console.log(`, `breakpoint()`, `pdb.set_trace()` |
| `long_line` | `warning` | Lines longer than 120 characters (counted by Unicode chars, configurable) |
| `todo_marker` | `info` | Word-boundary `TODO`, `FIXME`, `HACK`, or `XXX` markers |
| `missing_final_newline` | `info` | Missing trailing newline when the last line was edited |

#### Configuration (`.lintbird.toml`)

Optional `.lintbird.toml` in the project root (discovered upward):

```toml
max_line_length = 100
disable = ["todo_marker"]
ignore = ["vendor/", "dist/"]

[severity]
long_line = "info"
```

### `changed_symbols`

Intersect Git-changed lines (worktree, staged, untracked, or `--base <ref>`) with symbol definitions in a file or repository:

```sh
lintbird changed . --base main --json
```

### `format_diff`

Preview formatting for **TOML**, **JSON**, and **YAML**. Returns `format`, `changed`, `comments_preserved`, `warnings`, `before`, `after`, and a multi-hunk unified `diff`. Writes to disk only when `--apply` / `apply: true` is passed.

```sh
# Preview only
lintbird format settings.toml
lintbird format config.json --check
cat data.json | lintbird format - --format json

# Write the formatted file
lintbird format settings.toml --apply
```

For YAML files that contain `#` comments, `lintbird` keeps comments intact and normalizes whitespace unless `--allow-comment-loss` (`allow_comment_loss: true`) is passed.

## CLI reference

```text
lintbird search <query> [path] [--max-lines N] [--max-results N] [--kind K] [--exact] [--ext a,b] [--json]
lintbird lint [path] [--lines 1,2,3] [--base REF] [--fix] [--apply] [--rule R] [--ignore-rule R] [--max-line-length N] [--json]
lintbird format [path|-] [--apply] [--check] [--stdin] [--format toml|json|yaml] [--allow-comment-loss] [--json]
lintbird changed [path] [--base REF] [--max-lines N] [--max-results N] [--json]
lintbird mcp
lintbird --version
```

All commands accept `--json`. Exit codes: `0` success/clean, `1` lint findings or `--check` / format failure, `2` usage or Git error.

## MCP server

Start the server with `lintbird-mcp` or `lintbird mcp`. It speaks MCP over stdin/stdout. Add it to your MCP client config:

```json
{
  "mcpServers": {
    "lintbird": {
      "command": "/full/path/to/lintbird-mcp"
    }
  }
}
```

Or use the single CLI binary:

```json
{
  "mcpServers": {
    "lintbird": {
      "command": "/full/path/to/lintbird",
      "args": ["mcp"]
    }
  }
}
```

### MCP tools, resources, and prompts

| Tool | Arguments | Result |
|---|---|---|
| `search_symbols` | `query`, optional `path`, `max_lines`, `max_results`, `kind`, `exact`, `exts[]` | `path`, `count`, `matches[]`, `telemetry` |
| `file_outline` | `path`, optional `kind` | `path`, `count`, `symbols[]` (signatures + line spans), `telemetry` |
| `impact_radius` | `query`, optional `path`, `max_results`, `exts[]` | `query`, `path`, `count`, `references[]` (`call`, `import`, `type`, `reference`) |
| `context_slice` | `path`, `line`, optional `max_lines` | `enclosing`, `related_types[]`, `telemetry` |
| `edit_symbol` | `path`, `symbol`, `replacement`, optional `kind`, `apply` | `start_line`, `end_line`, `changed`, `applied`, `diff` |
| `lint_patch` | optional `path`, `lines[]`, `base`, `staged`, `fix`, `apply`, `rules[]`, `ignore_rules[]`, `max_line_length`, `max_files`, `max_lines` | `file`, `count`, `warnings[]`, `issues[]`, `files[]`, `fixes[]` |
| `format_diff` | `path`, optional `apply` (default `false`), `format`, `allow_comment_loss` | `format`, `changed`, `comments_preserved`, `warnings[]`, `before`, `after`, `diff` |
| `changed_symbols` | optional `path`, `base`, `staged`, `max_lines`, `max_results` | `path`, `count`, `symbols[]`, `telemetry` |

- **MCP Resources:** `lintbird://changed-files` and `lintbird://changed-symbols` (read-only JSON snapshots).
- **MCP Prompt:** `review_patch` (optional `base`).

## How it works

| Path | Purpose |
|---|---|
| `blood-core/` (`caps: []`) | Pure Blood domain core: `lint_lines_with`, `fix_lines_preview`, TOML/JSON/YAML format preview, LCS multi-hunk diff, Blood symbol & fuzzy ranker, and `@export` C ABI (`ffi.blood`). Zero Fs/Process/Net/Unsafe. |
| `crates/lintbird-bridge/` | Audited C ABI FFI bridge linking `liblintbird_core.a` with caller-owned UTF-8 JSON buffers (sole crate permitting `unsafe`). |
| `crates/lintbird-infra/` | Security & host adapters (`#![forbid(unsafe_code)]`): `cap-std` workspace path/symlink jail, 4 MiB + binary guards, `--end-of-options` Git runner, `.gitignore` walker, and `tree-sitter` AST parser. |
| `crates/lintbird-app/` | Shared application services (`search`, `lint`, `changed_symbols`, `format`). |
| `crates/lintbird-cli/` | Thin `lintbird` CLI (`--root`, exit codes 0/1/2) and `lintbird-mcp` stdio server. |
| `site/` | Static showcase site, deployed to GitHub Pages. |
| `npm/` | Launcher with SHA-256 verification for `npx lintbird` and `npx lintbird-mcp`. |
| `install.sh` | Release downloader and installer. |

## Development and tests

```sh
cd blood-core && blood check && blood test && blood lint
cd .. && cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

The end-to-end tests build `.blood/lintbird` and `.blood/lintbird-mcp` if needed, run real CLI commands and an MCP handshake + tool calls over stdio, and verify exit codes and JSON responses. See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, coding guidelines, and the release process.

To preview the website locally:

```sh
python3 -m http.server 8000 --directory site
```

Then open <http://127.0.0.1:8000>.

## Contributing

Contributions are welcome: bug reports, new lint rules, language support, docs, and website fixes. Read [CONTRIBUTING.md](CONTRIBUTING.md) before you open a pull request. All participation follows the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

[MIT](LICENSE) © 2027 Raj Koli 145.

Mascot: Linty the lint bird, an original bird mascot inspired by the friendly animal mascots of open source languages.
