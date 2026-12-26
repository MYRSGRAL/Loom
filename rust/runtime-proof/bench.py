import argparse
import json
import os
from pathlib import Path
from statistics import median
import subprocess

from corpus import OUT, ROOT
from replay import host_environment


def measure_rust(rust, bundle, env):
    command = [rust, bundle, "measure", bundle / "hosts", bundle / "projection"]
    with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env=env) as process:
        opened = process.stdout.readline().strip()
        if not opened:
            raise RuntimeError("Rust could not open the list")
        rss = int(subprocess.check_output(["ps", "-o", "rss=", "-p", str(process.pid)])) * 1024
        remaining, _ = process.communicate("\n", timeout=60)
        if process.returncode:
            raise RuntimeError("Rust benchmark failed")
        return [opened + f"\t{rss}"] + [line + "\t0" for line in remaining.splitlines()]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--recorder", type=Path, default=OUT / "swift/release/loom-runtime-record")
    parser.add_argument("--bundles", type=Path, default=OUT / "proof/bench")
    parser.add_argument("--prepared", action="store_true")
    parser.add_argument("--rust", type=Path)
    args = parser.parse_args()
    os.environ.update(TZ="UTC", LC_ALL="C")
    folder = args.bundles
    folder.mkdir(parents=True, exist_ok=True)
    if not args.prepared:
        sources = folder / "sources"
        subprocess.run([args.recorder, "generate", sources], check=True)
        scene = ROOT / "Benchmarks/LoomLayoutBench/Scenes/Scenarios"
        for name in ("chatlist-live.loom", "kit.loom"):
            (sources / name).write_bytes((scene / name).read_bytes())
        pages = {"list": sources / "chatlist-live.loom", "game": sources / "gallery/g3d-lighting/page.loom"}
        for key, page in pages.items():
            subprocess.run([args.recorder, "prepare", page, folder / key], check=True)

    if args.rust:
        bundle = folder / "list"
        hosts = bundle / "hosts"
        hosts.write_bytes(b"")
        with (bundle / "projection").open("wb") as out:
            subprocess.run([args.recorder, "project", bundle, hosts], stdout=out, check=True)
        env = host_environment(args.recorder, bundle, bundle)

    samples = {}
    for _ in range(5):
        for page in (("list",) if args.rust else ("list", "game")):
            if args.rust:
                rows = measure_rust(args.rust, bundle, env)
            else:
                rows = subprocess.check_output([args.recorder, "bench", folder / page], text=True).splitlines()
            for row in rows:
                _, op, duration, rss = row.split("\t")
                if page == "list" and op == "open default":
                    samples.setdefault("open page RSS (MiB)", []).append(int(rss) / 1048576)
                if page == "game" and op != "frame" or page == "list" and op not in ("open default", "update", "scrollIfPresent", "idle"):
                    continue
                samples.setdefault(page + " " + op + " (ms)", []).append(int(duration) / 1e6)
    if len(samples) != (5 if args.rust else 6) or any(len(values) != 5 for values in samples.values()):
        raise ValueError("expected five observations for each operation")
    for name, values in samples.items():
        print(f"{name}: {median(values):.4f} [{min(values):.4f}, {max(values):.4f}]")
    (folder / ("rust-samples.json" if args.rust else "samples.json")).write_text(json.dumps(samples, indent=2) + "\n")


if __name__ == "__main__":
    main()
