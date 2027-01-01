#!/usr/bin/env bash
# download-tinyasr-models.sh - Scarica e decomprime i modelli TinyASR nella dir XDG.
set -euo pipefail

BASE_URL="https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models"
MODELS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/linux-speaker/models"

FORCE=0

usage() {
    cat <<EOF
download-tinyasr-models.sh - Scarica i modelli TinyASR per linux-speaker

Uso: scripts/download-tinyasr-models.sh [--force|--help]

  (default)  Scarica e decomprime i modelli mancanti (~38 MB compressi, ~43 MB decompressi).
  --force    Riscarica e sovrascrive anche i modelli gia presenti.
  --help     Mostra questa guida.

Directory destinazione:
  $MODELS_DIR

File scaricati:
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
            echo "Errore: opzione sconosciuta: $1" >&2
            usage >&2
            exit 1
            ;;
    esac
    shift
done

for cmd in curl gzip; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "Errore: comando richiesto non trovato: $cmd" >&2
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
        echo "Gia presente, salto: $target_path"
        return 0
    fi

    TMP_FILES+=("$gz_part" "$out_part")

    echo "Download in corso: $archive_name ..."
    curl -fL "$url" -o "$gz_part"

    echo "Decompressione in corso: $target_name ..."
    gzip -dc "$gz_part" > "$out_part"

    if [ ! -s "$out_part" ]; then
        echo "Errore: file decompresso vuoto: $out_part" >&2
        exit 1
    fi

    mv -f "$out_part" "$target_path"
    rm -f "$gz_part"
    echo "Pronto: $target_path"
}

download_and_extract "en-es-it-pt.tzf.gz" "en-es-it-pt.tzf"
download_and_extract "silero_vad.onnx.gz" "silero_vad.onnx"
download_and_extract "tinylid.bin.gz" "tinylid.bin"

cat <<EOF

Modelli TinyASR pronti in:
  - $MODELS_DIR/en-es-it-pt.tzf
  - $MODELS_DIR/silero_vad.onnx
  - $MODELS_DIR/tinylid.bin

TinyASR con rilevamento lingua automatico e gia il default (`stt_backend = "tinyasr"`,
`tinyasr_lang = "auto"`). Per personalizzarli modifica ~/.config/linux-speaker/config.toml.
EOF
