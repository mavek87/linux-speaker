#!/usr/bin/env bash
# install.sh - Install/uninstall linux-speaker into ~/.local (XDG standard).
set -euo pipefail

# Resolve the repository directory from this script's path.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_DIR="$(dirname "$SCRIPT_DIR")"

# XDG paths with fallback to ~/.local/share.
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"

BIN_SRC="$REPO_DIR/target/release/linux-speaker"
BIN_DST="$BIN_DIR/linux-speaker"
ICON_SRC="$REPO_DIR/assets/linux-speaker.svg"
ICON_DST="$DATA_HOME/icons/hicolor/scalable/apps/linux-speaker.svg"
DESKTOP_DST="$DATA_HOME/applications/linux-speaker.desktop"

usage() {
    cat <<'EOF'
install.sh - Install linux-speaker (desktop launcher included)

Usage: scripts/install.sh [--build|--uninstall|--help]

  (default)   Install binary, icon and desktop launcher into ~/.local.
              Runs cargo build --release if the binary does not exist.
  --build     Force a release rebuild before installation.
  --uninstall Remove installed files from ~/.local (does not touch config).
  --help      Show this help.
EOF
}

FORCE_BUILD=0
UNINSTALL=0

while [ $# -gt 0 ]; do
    case "$1" in
        --build) FORCE_BUILD=1 ;;
        --uninstall) UNINSTALL=1 ;;
        --help|-h) usage; exit 0 ;;
        *) echo "Error: unknown option: $1" >&2; usage >&2; exit 1 ;;
    esac
    shift
done

refresh_caches() {
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$DATA_HOME/applications" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$DATA_HOME/icons/hicolor" 2>/dev/null || true
}

if [ "$UNINSTALL" -eq 1 ]; then
    rm -f "$BIN_DST" "$ICON_DST" "$DESKTOP_DST"
    refresh_caches
    echo "Linux Speaker uninstalled from $HOME/.local (config in ~/.config/linux-speaker left untouched)."
    exit 0
fi

# Build: use the existing binary or compile (forced by --build).
if [ "$FORCE_BUILD" -eq 1 ] || [ ! -x "$BIN_SRC" ]; then
    echo "Building release..."
    (cd "$REPO_DIR" && cargo build --release)
fi

if [ ! -x "$BIN_SRC" ]; then
    echo "Error: binary not found at $BIN_SRC" >&2
    exit 1
fi

if [ ! -f "$ICON_SRC" ]; then
    echo "Error: icon not found at $ICON_SRC" >&2
    exit 1
fi

install -Dm755 "$BIN_SRC" "$BIN_DST"
install -Dm644 "$ICON_SRC" "$ICON_DST"

mkdir -p "$DATA_HOME/applications"
cat > "$DESKTOP_DST" <<EOF
[Desktop Entry]
Type=Application
Name=Linux Speaker
Comment=Local voice dictation IT/EN/ES/PT (0 MB VRAM)
Exec=$BIN_DST
Icon=linux-speaker
Terminal=false
StartupNotify=false
Categories=AudioVideo;Audio;Utility;
EOF

refresh_caches

echo "Installation complete at $BIN_DST (launcher: $DESKTOP_DST)."
