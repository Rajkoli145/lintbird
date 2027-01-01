<div align="center">
  <img src="site/assets/mascot.png" alt="Linty, a round teal bird with a cream face and orange scarf holding a magnifying glass" width="190">
  <h1>agent-lint</h1>
  <p><strong>A tiny helper for AI coding tools.</strong><br>Find one symbol, lint only changed lines, and preview comment-safe formatting.</p>
  <p>
    <a href="https://github.com/Rajkoli145/agent-lint/releases"><img alt="Release" src="https://img.shields.io/github/v/release/Rajkoli145/agent-lint?color=0e5e57&label=release"></a>
    <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-e35d2b"></a>
    <a href="https://rajkoli145.github.io/agent-lint/"><img alt="Website" src="https://img.shields.io/badge/website-live-0e5e57"></a>
  </p>
  <p>
    <a href="https://rajkoli145.github.io/agent-lint/">Website</a> ·
    <a href="https://github.com/Rajkoli145/agent-lint/releases">Releases</a> ·
    <a href="CONTRIBUTING.md">Contributing</a> ·
    <a href="CODE_OF_CONDUCT.md">Code of Conduct</a>
  </p>
</div>

---

`agent-lint` sits next to an AI coding tool and does three small jobs well. It runs as a command-line tool and as an MCP stdio server. Both use the same core functions.

- **Find one symbol** without loading a whole file into the agent context.
- **Lint only changed lines** so old warnings from untouched code stay quiet.
- **Preview formatting** that keeps comments, and write only when told to apply.

Built in [Blood](https://blood-lang.org). It compiles to small native binaries for macOS arm64, Linux x86_64, and Linux arm64. No Node or Python runtime is needed to run it.

## Install

### One-line script (recommended)

```sh
curl -fsSL https://raw.githubusercontent.com/Rajkoli145/agent-lint/main/install.sh | sh
```

The script picks the right build for your platform, checks its SHA-256 against `SHA256SUMS.txt`, and installs `agent-lint` and `agent-lint-mcp` into `~/.local/bin`.

Options:

```sh
# Use another folder
AGENT_LINT_INSTALL_DIR="$HOME/bin" sh install.sh

# Pin a version or pass flags
sh install.sh --version 0.1.0 --dir "$HOME/.local/bin"
```

### GitHub release archive

Download the archive for your platform from the [latest release](https://github.com/Rajkoli145/agent-lint/releases/latest):

| Platform | Archive |
|---|---|
| macOS arm64 (15+) | `agent-lint-macos-arm64.tar.gz` |
| Linux x86_64 | `agent-lint-linux-x86_64.tar.gz` |
| Linux arm64 | `agent-lint-linux-arm64.tar.gz` |

Extract it, move both files to a folder on your `PATH`, and make them executable:

```sh
tar -xzf agent-lint-macos-arm64.tar.gz
mkdir -p ~/.local/bin
install -m 0755 agent-lint agent-lint-mcp ~/.local/bin/
```

### npm and npx

The npm wrapper in `package.json` and `npm/` downloads the matching release archive on first run and caches the binaries in `~/.cache/agent-lint`. The package is not published to npm yet. After the maintainer runs `npm publish --access public`:

```sh
# Run without installing
npx agent-lint search lint_lines core.blood --max-lines 5

# Or install both commands globally
npm install -g agent-lint
agent-lint --help
agent-lint-mcp
```

### Build from source

You need Blood 0.0.30 on your `PATH` and Clang 16 or newer.

```sh
git clone https://github.com/Rajkoli145/agent-lint.git
cd agent-lint
blood build agent_lint.main -o agent-lint
blood build agent_lint.mcp_server.main -o agent-lint-mcp
```

## What it does

### `search_symbols`

Find a function or symbol by name and return only a short block with its path and line range.

```sh
agent-lint search lint_lines core.blood --max-lines 5 --json
```

```json
{
  "path": "core.blood",
  "count": 1,
  "matches": [
    {
      "path": "core.blood",
      "start_line": 240,
      "end_line": 242,
      "truncated": true,
      "text": "pub fn lint_lines(source: str, changed: [u64]) -> Vec<LintIssue> {..."
    }
  ]
}
```

- Supports brace languages (Rust, JavaScript, TypeScript, Go, Blood) and indentation languages (Python).
- Matches `Type.method` by its last segment.
- `--max-lines` caps the returned block. `--max-results` caps the number of matches.

### `lint_patch`

Check only the lines you changed. Pass line numbers directly with `--lines`, or leave them out and agent-lint reads staged and unstaged changed lines from Git.

```sh
# Explicit lines (1-based)
agent-lint lint core_tests.blood --lines 2,3 --json

# Changed lines from git status / git diff
agent-lint lint core_tests.blood --json
```

When `lines` is omitted:

- Staged and unstaged diff lines for that file are merged.
- An untracked file has all lines checked.
- A file outside a Git repository returns a tool error.

Rules:

| Rule | What it flags |
|---|---|
| `trailing_whitespace` | Spaces or tabs at the end of a line |
| `tab_indent` | Lines that start with a tab |
| `todo_marker` | `TODO` markers left in the code |
| `long_line` | Lines longer than 120 characters |

### `format_diff`

Preview comment-preserving TOML formatting. It returns `changed`, `before`, `after`, and `diff`. It writes to disk only when apply is true.

```sh
# Preview only
agent-lint format settings.toml

# Write the formatted file
agent-lint format settings.toml --apply
```

YAML formatting is not supported yet.

## CLI reference

```text
agent-lint search <query> <path> [--max-lines N] [--max-results N] [--json]
agent-lint lint <path> [--lines 1,2,3] [--json]
agent-lint format <path> [--apply] [--json]
agent-lint mcp
```

All commands accept `--json`. Exit codes: `0` success, `1` lint findings or a failed check, `2` usage error.

## MCP server

Start the server with `agent-lint-mcp` or `agent-lint mcp`. It speaks MCP over stdin/stdout. Add it to your MCP client config:

```json
{
  "mcpServers": {
    "agent-lint": {
      "command": "/full/path/to/agent-lint-mcp"
    }
  }
}
```

Or use the single CLI binary:

```json
{
  "mcpServers": {
    "agent-lint": {
      "command": "/full/path/to/agent-lint",
      "args": ["mcp"]
    }
  }
}
```

Once the npm package is published, use:

```json
{
  "mcpServers": {
    "agent-lint": {
      "command": "npx",
      "args": ["-y", "agent-lint-mcp"]
    }
  }
}
```

### MCP tools

| Tool | Arguments | Result |
|---|---|---|
| `search_symbols` | `query`, `path`, optional `max_lines`, optional `max_results` | `path`, `count`, `matches[]` with line range, text, truncated flag |
| `lint_patch` | `path`, optional `lines[]` | `file`, `count`, `issues[]` with line, rule, message |
| `format_diff` | `path`, optional `apply` (default `false`) | `changed`, `before`, `after`, `diff` |

## How it works

| File | Purpose |
|---|---|
| `core.blood` | Pure logic: `search_symbols`, `lint_lines`, TOML preview, diff. No disk access. |
| `git_lines.blood` | Runs local `git status` and `git diff` to find changed lines. |
| `main.blood` | CLI parsing, output, and exit codes. |
| `mcp_server.blood` | MCP stdio server and tool handlers. |
| `*_tests.blood` | Core, CLI parser, MCP server, Git lines, and end-to-end binary tests. |
| `site/` | Static showcase site, deployed to GitHub Pages. |
| `npm/` | Launcher for `npx agent-lint` and `npx agent-lint-mcp`. |
| `install.sh` | Release downloader and installer. |

The flow is short:

1. The CLI or MCP server receives one request for one file.
2. `core.blood` does the in-memory work. For `lint_patch`, `git_lines.blood` supplies changed line numbers when `lines` is omitted.
3. The caller gets a short block, a line-number issue list, or a preview diff. Only `format_diff` with `apply: true` writes to disk.

## Development and tests

```sh
blood test          # run all tests
blood check         # type and capability checks
blood lint          # lint this project
```

Run one group by name:

```sh
blood test -k "over stdio"
blood test -k "changed_lines"
blood test -k "lint_patch"
```

The end-to-end test builds `.blood/agent-lint-mcp` if needed, starts the real binary, and sends an MCP handshake plus three tool calls. See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, coding guidelines, and the release process.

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
