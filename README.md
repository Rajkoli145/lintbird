# agent-lint

A small helper tool for AI coding tools, written in Blood. It has three actions:

- `search_symbols`: find one function or symbol by name and return only a short code block.
- `lint_patch`: check only the lines that changed.
- `format_diff`: preview comment-preserving TOML formatting. It writes only when `apply` is true.

It runs as a command-line tool and as an MCP stdio server. Both use the same core functions.

## Files

| File | Purpose |
|---|---|
| `core.blood` | Pure logic: `search_symbols`, `lint_lines`, `format_toml_preview`, `unified_preview`. No disk access. |
| `git_lines.blood` | Finds changed line numbers with `git status` and `git diff`. |
| `main.blood` | Command-line interface with text and `--json` output. |
| `mcp_server.blood` | MCP stdio server with the three tools. |
| `*_tests.blood` | Tests for core, CLI parsing, MCP server, Git lines, and an end-to-end binary test. |

## Requirements

- To build: Blood 0.0.30 on your `PATH` (`~/.blood/bin`) and Clang 16+.
- To run a download: macOS 15+ arm64 or Linux x86_64/arm64. No Blood or Clang needed.
- `git` on your `PATH` only when you call `lint_patch` without `lines`.
- Node.js 18+ only for the npm/npx path.

## Release and install

Pushing a version tag starts `.github/workflows/release.yml`. It builds `agent-lint` and
`agent-lint-mcp` on macOS arm64, Linux x86_64, and Linux arm64. It packages each pair as a
`.tar.gz`, writes `SHA256SUMS.txt`, and attaches all files to the GitHub release.

```sh
git tag v0.1.0
git push origin v0.1.0
```

Install with the script:

```sh
curl -fsSL https://raw.githubusercontent.com/Rajkoli145/agent-lint/main/install.sh | sh
```

The script downloads the right archive, checks its SHA-256, and installs both binaries to
`~/.local/bin` (or `AGENT_LINT_INSTALL_DIR`). Options: `--version X.Y.Z`, `--repo OWNER/NAME`,
`--dir DIR`.

## Install with npm / npx

`package.json` and the `npm/` folder make a small npm package. The launcher downloads the release
archive for the current platform on first run and caches the two binaries in `~/.cache/agent-lint`.

The package already points to `Rajkoli145/agent-lint`. Keep `version` in `package.json` equal to
the release tag (for example `0.1.0` and `v0.1.0`). Then:

```sh
npm login
npm publish --access public
```

After publishing:

```sh
# run once without installing
npx agent-lint search lint_lines core.blood --max-lines 5

# or install the commands globally
npm install -g agent-lint
agent-lint --help
agent-lint-mcp
```

## Build

```sh
blood build agent_lint.main -o .blood/agent-lint
blood build agent_lint.mcp_server.main -o .blood/agent-lint-mcp
```

## CLI

```sh
# Find a symbol and cap the returned block
.blood/agent-lint search lint_lines core.blood --max-lines 5 --json

# Check only chosen line numbers (1-based)
.blood/agent-lint lint core_tests.blood --lines 1,2,3 --json

# Preview TOML formatting (does not write)
.blood/agent-lint format demo.toml

# Write the formatted TOML (keeps comments)
.blood/agent-lint format demo.toml --apply

# Start the MCP server on stdin/stdout
.blood/agent-lint mcp
```

## MCP server

Start it with `.blood/agent-lint-mcp` or `.blood/agent-lint mcp`. Example client config for the
built binary:

```json
{
  "mcpServers": {
    "agent-lint": {
      "command": "/absolute/path/to/agent-lint",
      "args": ["mcp"]
    }
  }
}
```

Or with npx after the npm package is published:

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

### Tools

1. `search_symbols`
   - Arguments: `query` (string), `path` (string), `max_lines` (optional), `max_results` (optional).
   - Returns: `path`, `count`, and `matches` with `start_line`, `end_line`, `truncated`, and `text`.
2. `lint_patch`
   - Arguments: `path` (string), `lines` (optional array of 1-based line numbers).
   - When `lines` is omitted, it reads staged and unstaged changed lines from Git. For an untracked file, all lines are checked.
   - Returns: `file`, `count`, and `issues` with `line`, `rule`, and `message`.
   - Rules: `trailing_whitespace`, `tab_indent`, `todo_marker`, `long_line` (more than 120 characters).
3. `format_diff`
   - Arguments: `path` (string), `apply` (optional boolean, default false).
   - Returns: `changed`, `before`, `after`, and `diff`.

## Test

Run all tests:

```sh
blood test
```

Run one test group or test by name:

```sh
blood test -k "over stdio"
blood test -k "changed_lines"
blood test -k "lint_patch"
```

Run checks and lint:

```sh
blood check
blood lint
```

The end-to-end test starts the built MCP binary, sends a real `initialize` handshake and three `tools/call` requests on stdin, and checks the JSON replies. If `.blood/agent-lint-mcp` is missing, the test builds it first.

Manual MCP smoke test:

```sh
printf '%s\n' \
'{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"smoke","version":"0.1"}}}' \
'{"jsonrpc":"2.0","method":"notifications/initialized"}' \
'{"jsonrpc":"2.0","id":2,"method":"tools/list"}' | .blood/agent-lint-mcp
```

## Limits

- Version 1 supports TOML formatting only. YAML is not supported yet.
- `format_diff` is preview by default and writes only with `apply: true`.
- `lint_patch` uses the local `git` command. A file outside a Git repository returns a tool error when `lines` is omitted.
- Blood is pre-alpha, so syntax can change before version 1.0.
