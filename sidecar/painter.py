"""The painter: a small local HTTP server that turns a species sketch into
naturalist field-guide portraits with Stable Diffusion 1.5 + ControlNet Scribble.

The game starts it on demand (see crates/game/src/painter.rs) and talks to it
over 127.0.0.1 only. It never contacts the internet: the models are read from
sidecar/models/ (fetch them first with fetch_models.py).

    uv run --project sidecar python sidecar/painter.py --port 7861

Endpoints (JSON in and out):

    GET  /health    {"state": "loading" | "ready" | "error", "message": ..., "device": ..., "base": ...}
    POST /generate  {"sketch": <base64 PNG>, "description": str, "follow": 0.3-1.5,
                     "seed": int, "count": 1-4, "steps": int}
                 -> {"images": [<base64 PNG, 512x512>], "seconds": float}
    POST /shutdown  stops the server
"""

import argparse
import base64
import io
import json
import os
import sys
import threading
import time
import traceback
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

from PIL import Image, ImageFilter, ImageOps

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from fetch_models import BASES, CONTROLNET, DEFAULT_BASE, local_dir  # noqa: E402

SIZE = 512  # SD 1.5's native resolution

# The field-guide look. The player's description goes first, so it carries the most weight.
STYLE = (
    "full body, naturalist field guide illustration, watercolour and ink, fine pen linework, "
    "soft washes, plain cream paper background, isolated, centered"
)
NEGATIVE = (
    "photo, photograph, 3d render, cgi, text, letters, words, caption, label, watermark, "
    "signature, frame, border, circle, ornament, two creatures, crowd, scenery, landscape, trees, ground, "
    "blurry, lowres, jpeg artifacts, deformed, cropped"
)
DEFAULT_SUBJECT = "a strange intelligent creature"


class Painter:
    """Loads the pipeline in the background and runs one generation at a time."""

    def __init__(self, base: str):
        self.base = base
        self.state = "loading"
        self.message = "Starting"
        self.device = "?"
        self.pipe = None
        # One generation at a time: the GPU can't run two batches at once anyway.
        self.lock = threading.Lock()
        threading.Thread(target=self._load, daemon=True).start()

    def _load(self) -> None:
        try:
            self.message = "Importing PyTorch"
            import torch
            from diffusers import ControlNetModel, StableDiffusionControlNetPipeline, UniPCMultistepScheduler

            if torch.cuda.is_available():
                self.device = torch.cuda.get_device_name(0)
                device, dtype = "cuda", torch.float16
            else:
                # Works, but expect minutes per image instead of seconds.
                self.device = "CPU"
                device, dtype = "cpu", torch.float32

            base_dir = local_dir(BASES[self.base])
            cn_dir = local_dir(CONTROLNET)
            if not (base_dir / "model_index.json").exists() or not (cn_dir / "config.json").exists():
                raise RuntimeError("models are missing: run sidecar/setup.sh (or fetch_models.py)")

            self.message = "Loading ControlNet Scribble"
            controlnet = ControlNetModel.from_pretrained(cn_dir, torch_dtype=dtype, variant="fp16")
            self.message = "Loading Stable Diffusion"
            pipe = StableDiffusionControlNetPipeline.from_pretrained(
                base_dir,
                controlnet=controlnet,
                torch_dtype=dtype,
                variant="fp16",
                safety_checker=None,
                requires_safety_checker=False,
            )
            # UniPC gives clean results in ~20 steps.
            pipe.scheduler = UniPCMultistepScheduler.from_config(pipe.scheduler.config)
            pipe.set_progress_bar_config(disable=True)
            pipe.to(device)
            self.torch = torch
            self.pipe = pipe
            self.state = "ready"
            self.message = "Ready"
            print(f"painter: ready on {self.device} ({self.base})", flush=True)
        except Exception as e:  # report any failure through /health
            traceback.print_exc()
            self.state = "error"
            self.message = str(e)

    def generate(self, sketch_png: bytes, description: str, follow: float, seed: int, count: int, steps: int) -> list[bytes]:
        if self.pipe is None:
            raise RuntimeError(f"not ready: {self.message}")
        control = prepare_sketch(sketch_png)
        subject = description.strip() or DEFAULT_SUBJECT
        prompt = f"a single {subject}, {STYLE}" if not subject.lower().startswith(("a ", "an ")) else f"{subject}, {STYLE}"
        torch = self.torch
        with self.lock:
            # One generator per image, so image k with seed s is reproducible on its own.
            gens = [torch.Generator(device=self.pipe.device).manual_seed(seed + k) for k in range(count)]
            kwargs = dict(
                num_inference_steps=steps,
                guidance_scale=7.5,
                controlnet_conditioning_scale=follow,
                width=SIZE,
                height=SIZE,
            )
            try:
                out = self.pipe(
                    [prompt] * count, negative_prompt=[NEGATIVE] * count, image=[control] * count, generator=gens, **kwargs
                ).images
            except torch.cuda.OutOfMemoryError:
                # Not enough video memory for a batch: one image at a time.
                torch.cuda.empty_cache()
                out = [self.pipe(prompt, negative_prompt=NEGATIVE, image=control, generator=g, **kwargs).images[0] for g in gens]
        result = []
        for img in out:
            buf = io.BytesIO()
            img.save(buf, format="PNG")
            result.append(buf.getvalue())
        return result


def prepare_sketch(png: bytes) -> Image.Image:
    """Dark lines on a light background (any size) → the 512×512 white-on-black
    scribble image ControlNet Scribble was trained on."""
    img = Image.open(io.BytesIO(png)).convert("L")
    # Fit inside a square, padding with white, so the creature isn't stretched.
    img = ImageOps.pad(img, (SIZE, SIZE), color=255, method=Image.Resampling.LANCZOS)
    # Threshold into lines, then thicken them a touch (thin lines get ignored).
    lines = img.point(lambda v: 255 if v < 160 else 0)
    lines = lines.filter(ImageFilter.MaxFilter(3))
    return lines.convert("RGB")


def make_handler(painter: Painter):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, fmt, *args):  # keep the game's log quiet
            pass

        def _send(self, code: int, obj: dict) -> None:
            body = json.dumps(obj).encode()
            self.send_response(code)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            if self.path == "/health":
                self._send(200, {"state": painter.state, "message": painter.message, "device": painter.device, "base": painter.base})
            else:
                self._send(404, {"error": "not found"})

        def do_POST(self):
            if self.path == "/shutdown":
                self._send(200, {"ok": True})
                threading.Thread(target=self.server.shutdown, daemon=True).start()
                return
            if self.path != "/generate":
                self._send(404, {"error": "not found"})
                return
            try:
                length = int(self.headers.get("Content-Length", "0"))
                req = json.loads(self.rfile.read(length))
                sketch = base64.b64decode(req["sketch"])
                count = max(1, min(4, int(req.get("count", 4))))
                steps = max(8, min(40, int(req.get("steps", 20))))
                follow = max(0.2, min(1.6, float(req.get("follow", 0.9))))
                seed = int(req.get("seed", 0)) & 0x7FFF_FFFF
                start = time.time()
                images = painter.generate(sketch, str(req.get("description", "")), follow, seed, count, steps)
                self._send(200, {
                    "images": [base64.b64encode(b).decode() for b in images],
                    "seconds": time.time() - start,
                })
            except Exception as e:
                traceback.print_exc()
                self._send(500, {"error": str(e)})

    return Handler


def watch_parent(pid: int, server: ThreadingHTTPServer) -> None:
    """Shut down when the game that started us is gone (so no orphan holds the GPU)."""
    while True:
        time.sleep(2.0)
        try:
            os.kill(pid, 0)  # signal 0 only checks that the process exists
        except OSError:
            print("painter: game exited, shutting down", flush=True)
            server.shutdown()
            return


def main() -> None:
    ap = argparse.ArgumentParser(description="God Simulator painter sidecar")
    ap.add_argument("--port", type=int, default=7861)
    ap.add_argument("--base", choices=sorted(BASES), default=os.environ.get("GOD_SIM_PAINTER_BASE", DEFAULT_BASE))
    ap.add_argument("--parent-pid", type=int, default=0, help="exit when this process exits")
    args = ap.parse_args()
    painter = Painter(args.base)
    server = ThreadingHTTPServer(("127.0.0.1", args.port), make_handler(painter))
    if args.parent_pid:
        threading.Thread(target=watch_parent, args=(args.parent_pid, server), daemon=True).start()
    print(f"painter: listening on 127.0.0.1:{args.port}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
