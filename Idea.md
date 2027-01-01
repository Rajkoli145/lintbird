Project Idea: agent-lint

One-Line Summary

A single, tiny helper program built with Blood that lets AI coding tools find exact code snippets, check edited lines for mistakes, and preview clean formatting without reading whole files or breaking comments.

The Problem

When AI coding tools edit a project, three annoying things happen:

- **Wasted memory:** To find one small function, the AI often opens entire 500-line files, filling up its working memory quickly.
- **Noisy error checks:** Running a full-project checker floods the AI with old warnings from files it never touched.
- **Risky auto-fixes:** Formatting tools can wipe out helpful comments or overwrite files before anyone checks the change.

The Solution

`agent-lint` sits next to the AI coding tool and gives it three focused actions:

1. **Find code (`search_symbols`):** The AI asks for a function or symbol by name and sets a size limit. The tool returns only the file path, line numbers, and that short block of code.
2. **Spot mistakes (`lint_patch`):** After the AI edits code, the tool checks only the changed lines and returns a short list of exact line numbers and rule names to fix.
3. **Preview cleanups (`format_diff`):** The tool tidies up spacing and config files (like TOML and YAML) while keeping comments intact. By default, it only returns a before-and-after preview and saves nothing to disk until explicitly told to apply.

How People Use It

- **Plugged straight into an AI tool (MCP):** Connects over standard input/output (or local HTTP) so AI assistants can call the three actions directly and receive neat, structured replies.
- **Run in a terminal (CLI):** Developers and automated build checks run the exact same program with normal terminal commands and optional JSON output.

Why Build It in Blood

- **One file to install:** Compiles to a single native program with no Python, Node, or extra runtime required.
- **Clear safety rules:** Blood requires code to declare what it is allowed to touch (using `needs` and `fails`). Searching and checking only get read access, so they cannot accidentally overwrite project files.
- **Ready-made building blocks:** Blood includes built-in packages for MCP (`mcp`), JSON-RPC (`jsonrpc`), syntax parsing (`tree_sitter`), file walking (`walk`), git (`git`), config files (`toml`, `yaml`, `jsonschema`), and previews (`diff`).
- **Easy offline testing:** Tests can swap in a fake in-memory folder instead of touching real files on disk.

First Version Scope (MVP)

Keep version 1 small so it is easy to finish and test:

- Support local terminal connection (`stdio`) first before adding local HTTP.
- Start with `search_symbols` for one or two languages plus comment-preserving TOML previews in `format_diff`.
- Add `lint_patch` for staged or modified git files once the first two actions feel solid.

Caveats to Keep in Mind

Blood is still pre-alpha, meaning language details can change before version 1.0 and Windows support is experimental. Treat `agent-lint` as a fast local developer experiment first, and stick to local `stdio` unless you specifically configure TLS libraries for network mode.