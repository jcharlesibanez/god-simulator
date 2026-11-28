"""Downloads the image models the painter sidecar needs into sidecar/models/.

Only the half-precision (fp16) weights are fetched, about 2.9 GB per base
model plus the ControlNet. Run it through uv so it uses the sidecar's
environment:

    uv run --project sidecar python sidecar/fetch_models.py            # the default base model
    uv run --project sidecar python sidecar/fetch_models.py --all      # every base model listed below

Files already downloaded are skipped, so it is safe to run again.
"""

import argparse
from pathlib import Path

from huggingface_hub import snapshot_download

HERE = Path(__file__).resolve().parent
MODELS = HERE / "models"

# Base models: Stable Diffusion 1.5 checkpoints in diffusers format. Every one
# works with the same SD 1.5 ControlNet. The first is the default.
BASES = {
    # Stable Diffusion 1.5 itself (CreativeML OpenRAIL-M licence).
    "sd15": "stable-diffusion-v1-5/stable-diffusion-v1-5",
    # DreamShaper 8: a community fine-tune of SD 1.5 that draws illustrations
    # far better than the original (same licence).
    "dreamshaper8": "Lykon/dreamshaper-8",
}
DEFAULT_BASE = "dreamshaper8"

# ControlNet 1.1 "scribble": steers SD 1.5 to follow rough hand-drawn lines (OpenRAIL).
CONTROLNET = "lllyasviel/control_v11p_sd15_scribble"

# Only the fp16 weights and configs; the safety checker is left out (it's
# disabled in the painter, and the drawings are the player's own creatures).
BASE_FILES = [
    "model_index.json",
    "scheduler/*",
    "tokenizer/*",
    "feature_extractor/*",
    "text_encoder/config.json",
    "text_encoder/model.fp16.safetensors",
    "unet/config.json",
    "unet/diffusion_pytorch_model.fp16.safetensors",
    "vae/config.json",
    "vae/diffusion_pytorch_model.fp16.safetensors",
]
CONTROLNET_FILES = ["config.json", "diffusion_pytorch_model.fp16.safetensors"]


def local_dir(repo: str) -> Path:
    """Where a repository is stored: models/<owner>--<name>."""
    return MODELS / repo.replace("/", "--")


def fetch(repo: str, patterns: list[str]) -> Path:
    target = local_dir(repo)
    print(f"Fetching {repo} → {target}", flush=True)
    snapshot_download(repo, allow_patterns=patterns, local_dir=target)
    return target


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--base", choices=sorted(BASES), default=DEFAULT_BASE, help="base model to fetch")
    ap.add_argument("--all", action="store_true", help="fetch every base model")
    args = ap.parse_args()
    bases = list(BASES) if args.all else [args.base]
    for b in bases:
        fetch(BASES[b], BASE_FILES)
    fetch(CONTROLNET, CONTROLNET_FILES)
    print("All models present.", flush=True)


if __name__ == "__main__":
    main()
