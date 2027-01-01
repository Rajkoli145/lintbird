# Contributing to agent-lint

Thanks for wanting to help. agent-lint is small on purpose, so every bug report, lint rule, language case, doc fix, and website idea counts.

## Ways to help

- Report a bug or a wrong lint result with a small file that shows the problem.
- Suggest a new lint rule or a new language for `search_symbols`.
- Improve the CLI, MCP server, release workflow, install script, or npm wrapper.
- Fix docs, the README, or the showcase site in `site/`.
- Share how you use agent-lint in your coding agent.

## Report an issue

Open an issue at <https://github.com/Rajkoli145/agent-lint/issues>. The templates ask for the details we need:

- What you ran (CLI command or MCP tool call).
- What you expected and what you saw.
- Your OS, CPU type, and how you installed agent-lint.

Small reproduction files are the most useful thing you can add.

## Set up the development tools

You need:

- Blood 0.0.30 on your `PATH`. Install it with:
  ```sh
  curl -fsSL https://blood-lang.org/install.sh | sh
  export PATH="$HOME/.blood/bin:$PATH"
  ```
- Clang 16 or newer.
- `git` for `lint_patch` tests and normal development.
- Node.js 18 or newer only if you change the npm launcher in `npm/`.

Check that Blood works:

```sh
blood --version
blood check
blood test
```

## Build

```sh
# CLI
blood build agent_lint.main -o .blood/agent-lint

# MCP server
blood build agent_lint.mcp_server.main -o .blood/agent-lint-mcp
```

The MCP build entry must be `agent_lint.mcp_server.main`, not `agent_lint.mcp_server`.

## Test

Run all tests from the project root:

```sh
blood test
```

Run one group or test by name:

```sh
blood test -k "over stdio"
blood test -k "changed_lines"
blood test -k "lint_patch"
```

Run the static checks:

```sh
blood check
blood lint
```

`e2e_tests.blood` builds `.blood/agent-lint-mcp` if it is missing, starts the real binary, sends an MCP `initialize` handshake and three `tools/call` requests, and checks the JSON replies.

Please add or update a test for every behavior change. For a UI-only site change, preview the page locally and check it at desktop and phone widths.

## Project layout

| Path | What it does |
|---|---|
| `core.blood` | Pure logic: `search_symbols`, `lint_lines`, TOML formatting preview, diff. No disk access. |
| `git_lines.blood` | Finds staged and unstaged changed line numbers with local `git`. |
| `main.blood` | CLI commands: `search`, `lint`, `format`, `mcp`. |
| `mcp_server.blood` | MCP stdio server and the three tool handlers. |
| `*_tests.blood` | Unit, Git, MCP, and end-to-end tests. |
| `install.sh` | Downloads and verifies a release into `~/.local/bin`. |
| `npm/` | npm launcher for `npx agent-lint` and `npx agent-lint-mcp`. |
| `site/` | Static showcase website deployed to GitHub Pages. |
| `.github/workflows/` | Release and website deployment workflows. |

## Code guidelines

- Keep `core.blood` pure. Pass text and data in, return data out. Disk and process access belongs in `git_lines.blood` or the entry points.
- Keep the CLI and MCP server on the same core functions so both deliver the same behavior.
- `format_diff` must stay read-only unless `apply: true` is passed.
- `lint_patch` must check only the requested or changed lines.
- Add tests next to the behavior you change. The test suites are written in Blood, not in a separate runner.
- Do not add a dependency unless the existing standard library and packages cannot do the job.
- Keep functions small and give them clear names.

### Adding a lint rule

1. Add the rule name and message in `core.blood` inside `lint_lines`.
2. Add positive and negative cases in `core_tests.blood`.
3. Add a case in `mcp_server_tests.blood` if the tool output shape changes.
4. List the rule in `README.md` and `site/index.html`.

### Changing tool arguments or results

1. Update `core.blood` and its tests.
2. Update the schema and handler in `mcp_server.blood`.
3. Update `mcp_server_tests.blood`.
4. Update the CLI parser or output in `main.blood` and `main_tests.blood`.
5. Update the README and website docs.

### Website changes

The site is plain HTML, CSS, and JavaScript in `site/`. Preview it with:

```sh
python3 -m http.server 8000 --directory site
```

Then open <http://127.0.0.1:8000>. Keep it usable without JavaScript; JavaScript only adds the copy buttons. Keep keyboard focus visible and respect reduced motion.

## Commit and pull request process

1. Fork the repo and create a branch from `main`, for example `fix/line-numbers` or `feat/python-symbols`.
2. Make one focused change per pull request.
3. Run `blood check`, `blood test`, and `blood lint` before you push.
4. Write a clear commit message that says why the change exists.
5. Open a pull request and fill in the template. Link the related issue if one exists.
6. For site changes, add a screenshot of the page at desktop and phone widths.

A maintainer will review your pull request. Small pull requests get reviewed faster. Do not add tool attribution footers or co-author lines to commits unless you really worked with another person.

## Release process (maintainers)

1. Update `version` in `package.json` and note the changes.
2. Commit, then tag and push:
   ```sh
   git tag v0.2.0
   git push origin v0.2.0
   ```
3. The Release workflow in `.github/workflows/release.yml` builds macOS arm64, Linux x86_64, and Linux arm64 archives, makes `SHA256SUMS.txt`, and attaches everything to the GitHub release.
4. The website deploys from `site/` through `.github/workflows/pages.yml` on every push to `main` that changes `site/`.
5. To publish the npm wrapper, run `npm publish --access public` from the repository root.

## Code of conduct

By taking part, you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

By contributing, you agree that your contributions are licensed under the [MIT License](LICENSE).
