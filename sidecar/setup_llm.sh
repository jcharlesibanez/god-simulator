#!/usr/bin/env bash
# Sets up the scribe: a private copy of Ollama (the local language-model
# server) in sidecar/ollama, plus the model the game uses to name things and
# write the chronicle. Nothing is installed system-wide and no sudo is needed.
#
#   sidecar/setup_llm.sh [model]      # default model: qwen3:8b (about 5 GB)
#
# Downloads: Ollama itself (~1.7 GB, mostly GPU libraries) and the model.
# The game starts this Ollama by itself (on port 11435, so it never clashes
# with a system-wide Ollama on the usual 11434) whenever civilizations exist.
set -euo pipefail
cd "$(dirname "$0")"

MODEL="${1:-qwen3:8b}"
DIR="$PWD/ollama"
PORT=11435
mkdir -p "$DIR/models"

if [ ! -x "$DIR/bin/ollama" ]; then
  echo "Finding the latest Ollama release"
  URL="$(curl -fsSL https://api.github.com/repos/ollama/ollama/releases/latest \
    | grep -o 'https://[^"]*/ollama-linux-amd64\.tar\.zst' | head -n1)"
  if [ -z "$URL" ]; then
    echo "Couldn't find an Ollama download for linux-amd64" >&2
    exit 1
  fi
  echo "Downloading $URL"
  curl -fL --progress-bar "$URL" -o "$DIR/ollama.tar.zst"
  echo "Unpacking"
  tar --zstd -xf "$DIR/ollama.tar.zst" -C "$DIR"
  rm -f "$DIR/ollama.tar.zst"
fi

echo "Starting a temporary Ollama to download $MODEL"
export OLLAMA_HOST="127.0.0.1:$PORT"
export OLLAMA_MODELS="$DIR/models"
"$DIR/bin/ollama" serve >"$DIR/setup.log" 2>&1 &
SERVER=$!
# Stop the temporary server however this script ends.
trap 'kill $SERVER 2>/dev/null || true' EXIT
for _ in $(seq 1 60); do
  if curl -fs "http://$OLLAMA_HOST/api/version" >/dev/null; then break; fi
  sleep 0.5
done
"$DIR/bin/ollama" pull "$MODEL"
echo "Done. The game starts the scribe by itself once your people settle."
