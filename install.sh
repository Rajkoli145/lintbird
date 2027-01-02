#!/bin/sh
# Install lintbird and lintbird-mcp from GitHub releases or a local checkout,
# and optionally configure MCP in the current project (`--init`).
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/Rajkoli145/lintbird/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/Rajkoli145/lintbird/main/install.sh | sh -s -- --init
#   sh /path/to/lintbird/install.sh --local --init
#
# Environment:
#   LINTBIRD_REPO        GitHub repository (OWNER/NAME). Default: Rajkoli145/lintbird
#   LINTBIRD_VERSION     Release version without the leading "v". Default: latest
#   LINTBIRD_INSTALL_DIR Install folder. Default: $HOME/.local/bin
#   LINTBIRD_BASE_URL    Override the release download base URL (for testing)

set -eu

REPO="${LINTBIRD_REPO:-Rajkoli145/lintbird}"
VERSION="${LINTBIRD_VERSION:-}"
INSTALL_DIR="${LINTBIRD_INSTALL_DIR:-$HOME/.local/bin}"
BASE_URL="${LINTBIRD_BASE_URL:-}"
LOCAL_MODE=0
DO_INIT=0
INIT_CLIENT="mcp"
INIT_HOOK=0

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" 2>/dev/null && pwd || pwd)

usage() {
    cat <<'EOF'
Install lintbird and lintbird-mcp from GitHub releases or a local build.

Usage: install.sh [options]

Options:
  --local               Install from local repo build (builds release if needed)
  --init                Configure .mcp.json in the current project directory
  --client KIND         MCP config target for --init: mcp | cursor | all (default: mcp)
  --hook                Also install .git/hooks/pre-commit when using --init
  --version X.Y.Z       Install this version (default: latest release)
  --repo OWNER/NAME     GitHub repository (default: $LINTBIRD_REPO or Rajkoli145/lintbird)
  --dir DIR             Install folder (default: ~/.local/bin)
  --help                Show this help
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --local)
            LOCAL_MODE=1
            shift
            ;;
        --init)
            DO_INIT=1
            shift
            ;;
        --client)
            [ $# -ge 2 ] || { echo "install.sh: --client needs a value" >&2; exit 1; }
            INIT_CLIENT="$2"
            shift 2
            ;;
        --hook)
            INIT_HOOK=1
            shift
            ;;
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

mkdir -p "$INSTALL_DIR"

if [ "$LOCAL_MODE" -eq 1 ]; then
    REL_DIR="$SCRIPT_DIR/target/release"
    if [ ! -x "$REL_DIR/lintbird" ] || [ ! -x "$REL_DIR/lintbird-mcp" ]; then
        echo "Building release binaries in $SCRIPT_DIR ..."
        (cd "$SCRIPT_DIR" && cargo build --release --bin lintbird --bin lintbird-mcp)
    fi
    install -m 0755 "$REL_DIR/lintbird" "$INSTALL_DIR/lintbird"
    install -m 0755 "$REL_DIR/lintbird-mcp" "$INSTALL_DIR/lintbird-mcp"
    echo "Installed local lintbird and lintbird-mcp to $INSTALL_DIR"
else
    if [ -z "$BASE_URL" ]; then
        case "$REPO" in
            ""|OWNER/*)
                echo "install.sh: set LINTBIRD_REPO (or pass --repo OWNER/NAME) to your GitHub repository." >&2
                exit 1
                ;;
        esac
    fi

    os=$(uname -s)
    arch=$(uname -m)
    case "$os:$arch" in
        Darwin:arm64)
            asset="lintbird-macos-arm64.tar.gz"
            ;;
        Linux:x86_64|Linux:amd64)
            asset="lintbird-linux-x86_64.tar.gz"
            ;;
        Linux:aarch64|Linux:arm64)
            asset="lintbird-linux-arm64.tar.gz"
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

    tmp=$(mktemp -d "${TMPDIR:-/tmp}/lintbird.XXXXXX")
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
    [ -f "$tmp/lintbird" ] || { echo "install.sh: archive has no lintbird" >&2; exit 1; }
    [ -f "$tmp/lintbird-mcp" ] || { echo "install.sh: archive has no lintbird-mcp" >&2; exit 1; }

    install -m 0755 "$tmp/lintbird" "$INSTALL_DIR/lintbird"
    install -m 0755 "$tmp/lintbird-mcp" "$INSTALL_DIR/lintbird-mcp"
    echo "Installed lintbird and lintbird-mcp to $INSTALL_DIR"
fi

if [ "$DO_INIT" -eq 1 ]; then
    if [ "$INIT_HOOK" -eq 1 ]; then
        "$INSTALL_DIR/lintbird" init --client "$INIT_CLIENT" --hook
    else
        "$INSTALL_DIR/lintbird" init --client "$INIT_CLIENT"
    fi
fi

case ":$PATH:" in
    *":$INSTALL_DIR:"*)
        ;;
    *)
        echo "Add this folder to your PATH:"
        echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
        ;;
esac
echo "Try: $INSTALL_DIR/lintbird --help"
echo "MCP server: $INSTALL_DIR/lintbird-mcp (or $INSTALL_DIR/lintbird mcp)"
