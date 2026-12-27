import argparse
import itertools
import os
from pathlib import Path
import random
import shutil
import struct
import subprocess
import sys

here = Path(__file__).resolve().parent
crate = here.parents[1]
loom = crate.parents[1]
parser = argparse.ArgumentParser(description="Compare the moving-mask fields and alpha samples with LoomCore")
parser.add_argument("out", type=Path)
parser.add_argument("--reuse-modules", action="store_true")
parser.add_argument("--reuse-reference", action="store_true")
args = parser.parse_args()
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=True)
scratch = out / "ink-swift"


def swift(command, name):
    if os.environ.get("FW_SANDBOX"):
        sys.path.insert(0, str(Path(shutil.which("fw")).resolve().parent))
        from fwlib import build, slots
        build.heavy(slots.current(), list(map(str, command)), name, cwd=loom)
    else:
        subprocess.run(command, check=True, cwd=loom)


if not args.reuse_modules and not args.reuse_reference:
    swift(["env", "LOOM_PORTABLE=1", "swift", "build", "--target", "LoomCore", "--scratch-path",
           scratch, "-c", "release", "-j", "5"], "ink-reference")
if not args.reuse_reference:
    main = out / "main.swift"
    shutil.copyfile(here / "reference.txt", main)
    release = scratch / "release"
    modules = release / "Modules"
    objects = sorted(release.glob("*.build/*.o"))
    products = scratch / "out/Products/Release"
    if (products / "LoomCore.swiftmodule").exists():
        modules = products
        objects = sorted(products.glob("*.o"))
    swift(["swiftc", "-O", "-I", modules, main, *objects, "-lz", "-o", out / "mask-reference"], "ink-link")
target = out / "target"
subprocess.run(["cargo", "build", "--release", "--offline", "-j", "5", "--manifest-path", crate / "Cargo.toml",
                "--example", "mask-compare"], check=True, env=dict(os.environ, CARGO_TARGET_DIR=str(target)))


def corpus():
    rng = random.Random(487)
    edge = [-0., 0., -1., 1., 1e-308, 1e308, float("inf"), -float("inf"), float("nan")]
    for name in ["shimmer", "thinking", "pending", "circle"]:
        defaults = [137., -0.71875, 45.125, 0., 0.72, 1.1]
        for index, value in itertools.product(range(6), edge):
            row = defaults.copy()
            row[index] = value
            yield name, row
        for scale in [1, 2]:
            for x in range(137 * scale):
                yield name, [137., 0.79, (x + 0.5) / scale, 80., 0.6, 1.]
        for _ in range(1000):
            yield name, [rng.uniform(-5, 3500), rng.uniform(-400, 400), rng.uniform(-500, 3500),
                         rng.uniform(-10, 2000), rng.uniform(-1, 2), rng.uniform(-1, 70)]


rows = [name + " " + " ".join(struct.pack(">d", n).hex() for n in values) for name, values in corpus()]
inputs = ("\n".join(rows) + "\n").encode()
bins = [out / "mask-reference", target / "release/examples/mask-compare"]
outputs = [subprocess.run([exe], input=inputs, stdout=subprocess.PIPE, check=True).stdout.splitlines() for exe in bins]
for i, (row, expected, actual) in enumerate(itertools.zip_longest(rows, *outputs)):
    if row is None or expected is None or expected != actual:
        sys.exit(f"case {i} {row}\nSwift {expected}\nRust {actual}")
print(f"{len(rows)} mask cases, {sum(len(row.split()) for row in outputs[0] if row != b'-')} binary64 words equal")
