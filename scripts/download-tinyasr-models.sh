#!/usr/bin/env bash
# download-tinyasr-models.sh - Download and decompress TinyASR models into the XDG dir.
set -euo pipefail

BASE_URL="https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models"
MODELS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/linux-speaker/models"

FORCE=0

usage() {
    cat <<EOF
download-tinyasr-models.sh - Download TinyASR models for linux-speaker

Usage: scripts/download-tinyasr-models.sh [--force|--help]

  (default)  Download and decompress missing models (~38 MB compressed, ~43 MB uncompressed).
  --force    Re-download and overwrite models that already exist.
  --help     Show this help.

Destination directory:
  $MODELS_DIR

Downloaded files:
  - en-es-it-pt.tzf.gz -> en-es-it-pt.tzf
  - silero_vad.onnx.gz -> silero_vad.onnx
  - tinylid.bin.gz -> tinylid.bin
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --force) FORCE=1 ;;
        --help|-h) usage; exit 0 ;;
        *)
            echo "Error: unknown option: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
    shift
done

for cmd in curl gzip; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "Error: required command not found: $cmd" >&2
        exit 1
    fi
done

mkdir -p "$MODELS_DIR"

TMP_FILES=()
cleanup() {
    for f in "${TMP_FILES[@]+"${TMP_FILES[@]}"}"; do
        rm -f "$f"
    done
}
trap cleanup EXIT

download_and_extract() {
    local archive_name="$1"
    local target_name="$2"
    local url="$BASE_URL/$archive_name"
    local target_path="$MODELS_DIR/$target_name"
    local gz_part="$MODELS_DIR/${archive_name}.part"
    local out_part="$MODELS_DIR/${target_name}.part"

    if [ "$FORCE" -eq 0 ] && [ -s "$target_path" ]; then
        echo "Already present, skipping: $target_path"
        return 0
    fi

    TMP_FILES+=("$gz_part" "$out_part")

    echo "Downloading: $archive_name ..."
    curl -fL "$url" -o "$gz_part"

    echo "Decompressing: $target_name ..."
    gzip -dc "$gz_part" > "$out_part"

    if [ ! -s "$out_part" ]; then
        echo "Error: decompressed file is empty: $out_part" >&2
        exit 1
    fi

    mv -f "$out_part" "$target_path"
    rm -f "$gz_part"
    echo "Ready: $target_path"
}

download_and_extract "en-es-it-pt.tzf.gz" "en-es-it-pt.tzf"
download_and_extract "silero_vad.onnx.gz" "silero_vad.onnx"
download_and_extract "tinylid.bin.gz" "tinylid.bin"

cat <<EOF

TinyASR models ready in:
  - $MODELS_DIR/en-es-it-pt.tzf
  - $MODELS_DIR/silero_vad.onnx
  - $MODELS_DIR/tinylid.bin

TinyASR with automatic language detection is already the default (`stt_backend = "tinyasr"`,
`tinyasr_lang = "auto"`). To customize them, edit ~/.config/linux-speaker/config.toml.
EOF
