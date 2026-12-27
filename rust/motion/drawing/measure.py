import re
import subprocess
import sys
from pathlib import Path

out = Path(sys.argv[1]).resolve()
binaries = {"Swift": out / "swift-drawing", "Rust": out / "rust/release/examples/swipe_drawing"}
digest = None
for trial in range(5):
    for engine in (["Swift", "Rust"] if trial % 2 == 0 else ["Rust", "Swift"]):
        result = subprocess.run(["/usr/bin/time", "-l", binaries[engine], "--bench"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=True)
        if digest is None:
            digest = result.stdout
        if digest != result.stdout:
            sys.exit(f"benchmark checksum differs on {engine} trial {trial+1}")
        seconds = re.search(r"([\d.]+) real", result.stderr)[1]
        rss = re.search(r"(\d+)\s+maximum resident set size", result.stderr)[1]
        print(trial + 1, engine, seconds, rss, flush=True)
