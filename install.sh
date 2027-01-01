#!/bin/sh
# Install agent-lint and agent-lint-mcp from GitHub releases.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/Rajkoli145/agent-lint/main/install.sh | sh
#   sh install.sh [--version X.Y.Z] [--repo OWNER/NAME] [--dir DIR]
#
# Environment:
#   AGENT_LINT_REPO        GitHub repository (OWNER/NAME). Default: Rajkoli145/agent-lint
#   AGENT_LINT_VERSION     Release version without the leading "v". Default: latest
#   AGENT_LINT_INSTALL_DIR Install folder. Default: $HOME/.local/bin
#   AGENT_LINT_BASE_URL    Override the release download base URL (for testing)

set -eu

REPO="${AGENT_LINT_REPO:-Rajkoli145/agent-lint}"
VERSION="${AGENT_LINT_VERSION:-}"
INSTALL_DIR="${AGENT_LINT_INSTALL_DIR:-$HOME/.local/bin}"
BASE_URL="${AGENT_LINT_BASE_URL:-}"

usage() {
    cat <<'EOF'
Install agent-lint and agent-lint-mcp from GitHub releases.

Usage: install.sh [--version X.Y.Z] [--repo OWNER/NAME] [--dir DIR] [--help]

Options:
  --version X.Y.Z   Install this version (default: latest release)
  --repo OWNER/NAME GitHub repository (default: $AGENT_LINT_REPO or Rajkoli145/agent-lint)
  --dir DIR         Install folder (default: ~/.local/bin)
  --help            Show this help
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --version)
            [ $# -ge 2 ] || { echo "install.sh: --version needs a value" >&2; exit 1; }
            VERSION="$2"
            shift 2
            ;;
        --repo)
            [ $# -ge 2 ] || { echo "install.sh: --repo needs a value" >&2; exit 1; }
            REPO="$2"
            shift 2
            ;;
        --dir)
            [ $# -ge 2 ] || { echo "install.sh: --dir needs a value" >&2; exit 1; }
            INSTALL_DIR="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "install.sh: unknown option: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
done

if [ -z "$BASE_URL" ]; then
    case "$REPO" in
        ""|OWNER/*)
            echo "install.sh: set AGENT_LINT_REPO (or pass --repo OWNER/NAME) to your GitHub repository." >&2
            echo "Example: AGENT_LINT_REPO=my-name/agent-lint sh install.sh" >&2
            exit 1
            ;;
    esac
fi

os=$(uname -s)
arch=$(uname -m)
case "$os:$arch" in
    Darwin:arm64)
        asset="agent-lint-macos-arm64.tar.gz"
        ;;
    Linux:x86_64|Linux:amd64)
        asset="agent-lint-linux-x86_64.tar.gz"
        ;;
    Linux:aarch64|Linux:arm64)
        asset="agent-lint-linux-arm64.tar.gz"
        ;;
    *)
        echo "install.sh: unsupported platform: $os $arch" >&2
        echo "Supported: macOS arm64, Linux x86_64, Linux arm64." >&2
        exit 1
        ;;
esac

if [ -n "$BASE_URL" ]; then
    base="${BASE_URL%/}"
elif [ -n "$VERSION" ]; then
    ver="${VERSION#v}"
    base="https://github.com/$REPO/releases/download/v$ver"
else
    base="https://github.com/$REPO/releases/latest/download"
fi

tmp=$(mktemp -d "${TMPDIR:-/tmp}/agent-lint.XXXXXX")
cleanup() {
    rc=$?
    rm -rf "$tmp" || :
    exit "$rc"
}
trap cleanup EXIT HUP INT TERM

echo "Downloading $asset ..."
curl -fsSL "$base/$asset" -o "$tmp/$asset"

echo "Downloading SHA256SUMS.txt ..."
curl -fsSL "$base/SHA256SUMS.txt" -o "$tmp/SHA256SUMS.txt"

(
    cd "$tmp" || exit 1
    grep "  $asset\$" SHA256SUMS.txt > archive.sha256 || {
        echo "install.sh: checksum for $asset was not found" >&2
        exit 1
    }
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum -c archive.sha256
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 -c archive.sha256
    else
        echo "install.sh: sha256sum or shasum is required" >&2
        exit 1
    fi
)

tar -xzf "$tmp/$asset" -C "$tmp"
[ -f "$tmp/agent-lint" ] || { echo "install.sh: archive has no agent-lint" >&2; exit 1; }
[ -f "$tmp/agent-lint-mcp" ] || { echo "install.sh: archive has no agent-lint-mcp" >&2; exit 1; }

mkdir -p "$INSTALL_DIR"
install -m 0755 "$tmp/agent-lint" "$INSTALL_DIR/agent-lint"
install -m 0755 "$tmp/agent-lint-mcp" "$INSTALL_DIR/agent-lint-mcp"

echo "Installed agent-lint and agent-lint-mcp to $INSTALL_DIR"
case ":$PATH:" in
    *":$INSTALL_DIR:"*)
        ;;
    *)
        echo "Add this folder to your PATH:"
        echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
        ;;
esac
echo "Try: $INSTALL_DIR/agent-lint --help"
echo "MCP server: $INSTALL_DIR/agent-lint-mcp (or $INSTALL_DIR/agent-lint mcp)"
