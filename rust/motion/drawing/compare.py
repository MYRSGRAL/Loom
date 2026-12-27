import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
crate = here.parent
sources = crate.parents[1] / "Sources"
out = Path(sys.argv[1]).resolve()
out.mkdir(parents=True, exist_ok=True)
def source(path):
    return re.sub(r"^import Loom\w+\n", "", (sources / path).read_text(), flags=re.M)

def declaration(path, start):
    text = source(path).split(start, 1)[1]
    return start + text.split("\n}", 1)[0] + "\n}\n"

reference = out / "main.swift"
rate = next(line for line in source("LoomCore/SwipeRun.swift").splitlines() if "static let frameRate =" in line)
reference.write_text("import Foundation\nimport CoreGraphics\n" +
    declaration("LoomCore/MetalGlassControls.swift", "public struct MetalGlassSpring:") +
    source("LoomCore/SwipeMotion.swift") + "\nenum LoomSwipeRun {\n" + rate + "\n}\n" +
    source("LoomUI/Portable/SwipeScene.swift") + (here / "swipe.swift.in").read_text())
swift = out / "swift-drawing"
command = ["swiftc", "-O", "-whole-module-optimization", reference, "-o", swift]
if os.getenv("FW_LANE"):
    sys.path.insert(0, str(Path(shutil.which("fw")).resolve().parent))
    from fwlib import build, slots
    build.heavy(slots.current(), command, "drawing-reference", cwd=out)
else:
    subprocess.run(command, check=True)
subprocess.run(["cargo", "build", "--offline", "--release", "-j", "5", "--example", "swipe_drawing", "--target-dir", out / "rust"], cwd=crate, check=True)
swift_rows, rust_rows = [subprocess.check_output([path]).splitlines() for path in [swift, out/"rust/release/examples/swipe_drawing"]]
from itertools import zip_longest
for line, (a,b) in enumerate(zip_longest(swift_rows, rust_rows),1):
    if a != b:
        sys.exit(f"row {line}: Swift {a}, Rust {b}")
print(f"{len(swift_rows)} identical rows for 96 swipe simulations")
