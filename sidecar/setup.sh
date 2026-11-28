#!/usr/bin/env bash
# Sets up the painter sidecar: installs uv if needed, creates the Python
# environment (PyTorch with CUDA 12.8, diffusers) and downloads the models
# (about 2.7 GB with the default base model; pass --all for every base model).
#
#   sidecar/setup.sh [--all]
set -euo pipefail
cd "$(dirname "$0")"

UV="$(command -v uv || true)"
if [ -z "$UV" ] && [ -x "$HOME/.local/bin/uv" ]; then UV="$HOME/.local/bin/uv"; fi
if [ -z "$UV" ]; then
  echo "Installing uv into ~/.local/bin"
  curl -LsSf https://astral.sh/uv/install.sh | env UV_NO_MODIFY_PATH=1 sh
  UV="$HOME/.local/bin/uv"
fi

echo "Creating the Python environment"
"$UV" sync
echo "Downloading models"
"$UV" run python fetch_models.py "$@"
echo "Done. The game starts the painter by itself when you open Your People."
