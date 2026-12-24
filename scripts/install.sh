#!/bin/sh
# POSIX shell installer for nasa-wallpaper (Linux & macOS).
#
# Usage:
#   curl -fsSL https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.sh | sh
#   curl -fsSL https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.sh | sh -s -- --version v2.1.3 --dir "$HOME/.local/bin"
#   curl -fsSL https://github.com/solarisin/nasa-wallpaper/releases/latest/download/install.sh | sh -s -- --uninstall

set -eu

REPO="${REPO:-solarisin/nasa-wallpaper}"
VERSION="${VERSION:-latest}"
INSTALL_DIR="${INSTALL_DIR:-$HOME/.local/bin}"
BASE_URL="${BASE_URL:-}"
UNINSTALL=0
BIN_NAME="nasa-wallpaper"

usage() {
    cat <<EOF
Usage: install.sh [OPTIONS]

Options:
  --version <tag>    Release tag to install (default: latest)
  --dir <path>       Installation directory (default: \$HOME/.local/bin)
  --base-url <url>   Override download base URL (for mirrors or local testing)
  --uninstall        Remove installed nasa-wallpaper binary
  -h, --help         Show this help message

Environment variables:
  VERSION, INSTALL_DIR, BASE_URL
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            [ "$#" -ge 2 ] || { echo "Error: --version requires a value" >&2; exit 1; }
            VERSION="$2"
            shift 2
            ;;
        --dir)
            [ "$#" -ge 2 ] || { echo "Error: --dir requires a value" >&2; exit 1; }
            INSTALL_DIR="$2"
            shift 2
            ;;
        --base-url)
            [ "$#" -ge 2 ] || { echo "Error: --base-url requires a value" >&2; exit 1; }
            BASE_URL="$2"
            shift 2
            ;;
        --uninstall)
            UNINSTALL=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Error: unknown option '$1'" >&2
            usage >&2
            exit 1
            ;;
    esac
done

if [ "$UNINSTALL" -eq 1 ]; then
    TARGET="$INSTALL_DIR/$BIN_NAME"
    if [ -f "$TARGET" ]; then
        rm -f "$TARGET"
        echo "Removed $TARGET."
    else
        echo "$TARGET is not installed."
    fi
    exit 0
fi

detect_asset() {
    OS="$(uname -s)"
    ARCH="$(uname -m)"

    case "$OS" in
        Linux)
            case "$ARCH" in
                x86_64|amd64)
                    echo "nasa-wallpaper-Linux-x86_64-gnu.tar.gz"
                    ;;
                aarch64|arm64)
                    echo "nasa-wallpaper-Linux-aarch64-gnu.tar.gz"
                    ;;
                armv7l|armv6l|arm)
                    echo "nasa-wallpaper-Linux-arm-gnu.tar.gz"
                    ;;
                i686|i386)
                    echo "nasa-wallpaper-Linux-i686-gnu.tar.gz"
                    ;;
                *)
                    echo "Error: unsupported Linux architecture '$ARCH'. You can install via Cargo: cargo install nasa-wallpaper" >&2
                    exit 1
                    ;;
            esac
            ;;
        Darwin)
            case "$ARCH" in
                x86_64)
                    echo "nasa-wallpaper-Darwin-x86_64.tar.gz"
                    ;;
                arm64|aarch64)
                    echo "nasa-wallpaper-Darwin-aarch64.tar.gz"
                    ;;
                *)
                    echo "Error: unsupported macOS architecture '$ARCH'. You can install via Cargo: cargo install nasa-wallpaper" >&2
                    exit 1
                    ;;
            esac
            ;;
        *)
            echo "Error: unsupported operating system '$OS'. You can install via Cargo: cargo install nasa-wallpaper" >&2
            exit 1
            ;;
    esac
}

download_file() {
    URL="$1"
    DEST="$2"

    case "$URL" in
        file://*)
            SRC_PATH="${URL#file://}"
            if [ ! -f "$SRC_PATH" ]; then
                echo "Error: local file not found: $SRC_PATH" >&2
                exit 1
            fi
            cp "$SRC_PATH" "$DEST"
            return 0
            ;;
    esac

    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$URL" -o "$DEST"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$DEST" "$URL"
    else
        echo "Error: either 'curl' or 'wget' is required to download nasa-wallpaper." >&2
        exit 1
    fi
}

compute_sha256() {
    FILE="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$FILE" | awk '{print tolower($1)}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$FILE" | awk '{print tolower($1)}'
    else
        echo "Error: neither 'sha256sum' nor 'shasum' is available to verify checksums." >&2
        exit 1
    fi
}

lookup_expected_sha256() {
    SUMS_FILE="$1"
    TARGET_NAME="$2"
    awk -v target="$TARGET_NAME" '
        {
            hash = tolower($1)
            file = $2
            sub(/^\*/, "", file)
            sub(/\r$/, "", file)
            if (file == target) {
                print hash
                exit 0
            }
        }
    ' "$SUMS_FILE"
}

if ! command -v tar >/dev/null 2>&1; then
    echo "Error: 'tar' is required to extract nasa-wallpaper." >&2
    exit 1
fi

ASSET_NAME="$(detect_asset)"

if [ -z "$BASE_URL" ]; then
    if [ "$VERSION" = "latest" ]; then
        BASE_URL="https://github.com/$REPO/releases/latest/download"
    else
        BASE_URL="https://github.com/$REPO/releases/download/$VERSION"
    fi
fi
BASE_URL="${BASE_URL%/}"

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT INT TERM

ARCHIVE_PATH="$WORK_DIR/$ASSET_NAME"
SUMS_PATH="$WORK_DIR/SHA256SUMS.txt"

echo "Downloading $ASSET_NAME..."
download_file "$BASE_URL/$ASSET_NAME" "$ARCHIVE_PATH"

echo "Downloading SHA256SUMS.txt..."
download_file "$BASE_URL/SHA256SUMS.txt" "$SUMS_PATH"

EXPECTED_HASH="$(lookup_expected_sha256 "$SUMS_PATH" "$ASSET_NAME")"
if [ -z "$EXPECTED_HASH" ]; then
    echo "Error: no SHA-256 entry found for '$ASSET_NAME' in SHA256SUMS.txt." >&2
    exit 1
fi

ACTUAL_HASH="$(compute_sha256 "$ARCHIVE_PATH")"
if [ "$ACTUAL_HASH" != "$EXPECTED_HASH" ]; then
    echo "Error: SHA-256 checksum mismatch for '$ASSET_NAME'!" >&2
    echo "  Expected: $EXPECTED_HASH" >&2
    echo "  Actual:   $ACTUAL_HASH" >&2
    exit 1
fi
echo "Checksum verified ($ACTUAL_HASH)."

EXTRACT_DIR="$WORK_DIR/extract"
mkdir -p "$EXTRACT_DIR"
tar -xzf "$ARCHIVE_PATH" -C "$EXTRACT_DIR"

if [ ! -f "$EXTRACT_DIR/$BIN_NAME" ]; then
    echo "Error: expected binary '$BIN_NAME' not found in '$ASSET_NAME'." >&2
    exit 1
fi

mkdir -p "$INSTALL_DIR"
TMP_INSTALL="$INSTALL_DIR/.${BIN_NAME}.tmp.$$"
cp "$EXTRACT_DIR/$BIN_NAME" "$TMP_INSTALL"
chmod 755 "$TMP_INSTALL"
mv -f "$TMP_INSTALL" "$INSTALL_DIR/$BIN_NAME"

echo "Installed $BIN_NAME to $INSTALL_DIR/$BIN_NAME."

case ":$PATH:" in
    *":$INSTALL_DIR:"*)
        ;;
    *)
        echo ""
        echo "Note: '$INSTALL_DIR' is not in your PATH."
        echo "Add it by appending this line to your shell profile (~/.bashrc, ~/.zshrc, etc.):"
        echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
        ;;
esac
