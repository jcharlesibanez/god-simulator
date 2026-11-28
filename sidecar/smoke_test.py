"""End-to-end check of the painter: starts it, draws a simple biped sketch,
asks for portraits, and writes the sketch and results as PNGs.

    uv run --project sidecar python sidecar/smoke_test.py OUT_DIR ["description"] [--base dreamshaper8] [--follow 0.9]
"""

import argparse
import base64
import io
import json
import subprocess
import sys
import time
import urllib.request
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
PORT = 7871


def sketch() -> Image.Image:
    """A rough upright creature: big head, long arms, a tail, as a player might draw it."""
    img = Image.new("L", (512, 512), 255)
    d = ImageDraw.Draw(img)
    w = 6
    d.ellipse((206, 70, 306, 160), outline=0, width=w)  # head
    d.ellipse((232, 100, 246, 114), outline=0, width=3)  # eye
    d.line((300, 120, 330, 130, 300, 140), fill=0, width=w)  # snout
    d.ellipse((196, 160, 316, 330), outline=0, width=w)  # body
    d.line((206, 190, 150, 270, 140, 330), fill=0, width=w)  # left arm
    d.line((306, 190, 360, 260, 372, 320), fill=0, width=w)  # right arm
    d.line((226, 320, 210, 400, 200, 460, 170, 470), fill=0, width=w)  # left leg
    d.line((286, 320, 300, 400, 310, 460, 340, 470), fill=0, width=w)  # right leg
    d.line((200, 290, 130, 330, 90, 300), fill=0, width=w)  # tail
    return img


def get(path: str) -> dict:
    with urllib.request.urlopen(f"http://127.0.0.1:{PORT}{path}", timeout=5) as r:
        return json.loads(r.read())


def post(path: str, obj: dict, timeout: float = 600) -> dict:
    req = urllib.request.Request(f"http://127.0.0.1:{PORT}{path}", data=json.dumps(obj).encode(), headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read())


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("out")
    ap.add_argument("description", nargs="?", default="a furry upright creature with long arms and a tail")
    ap.add_argument("--base", default="dreamshaper8")
    ap.add_argument("--follow", type=float, default=0.9)
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    s = sketch()
    s.save(out / "sketch.png")
    buf = io.BytesIO()
    s.save(buf, format="PNG")

    proc = subprocess.Popen([sys.executable, str(HERE / "painter.py"), "--port", str(PORT), "--base", args.base])
    try:
        t0 = time.time()
        while True:
            time.sleep(1)
            try:
                h = get("/health")
            except OSError:
                continue
            if h["state"] == "ready":
                break
            if h["state"] == "error":
                sys.exit(f"painter failed: {h['message']}")
        print(f"ready after {time.time() - t0:.1f}s on {h['device']}")
        for run in range(2):  # the second run shows the warm speed
            r = post("/generate", {"sketch": base64.b64encode(buf.getvalue()).decode(), "description": args.description, "follow": args.follow, "seed": 1234, "count": 4, "steps": 20})
            print(f"run {run}: {len(r['images'])} images in {r['seconds']:.1f}s")
        for k, b in enumerate(r["images"]):
            Image.open(io.BytesIO(base64.b64decode(b))).save(out / f"{args.base}-{k}.png")
    finally:
        try:
            post("/shutdown", {}, timeout=5)
        except OSError:
            pass
        proc.wait(timeout=30)


if __name__ == "__main__":
    main()
