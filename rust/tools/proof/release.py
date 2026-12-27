import argparse
import json
import os
from pathlib import Path
import platform
import re
import statistics
import subprocess


def measure(swift, rust, destination, args, runs, stream=None):
    programs = dict(swift=swift, rust=rust)
    observations = {name: [] for name in programs}
    reference = None
    env = dict(os.environ, SWIFT_DETERMINISTIC_HASHING="1")
    for i in range(runs):
        for name in list(programs)[::1 if i % 2 == 0 else -1]:
            p = subprocess.run(["/usr/bin/time", "-l", programs[name], *args], capture_output=True, env=env, input=stream)
            elapsed = re.search(rb"(?m)^\s*(\d+\.\d+) real", p.stderr)
            rss = re.search(rb"(\d+)  maximum resident", p.stderr)
            if not elapsed or not rss:
                raise RuntimeError(p.stderr[:1024])
            output = (p.returncode, p.stdout, p.stderr[:elapsed.start()])
            if reference is None:
                reference = output
            if reference != output or p.returncode:
                raise RuntimeError(f"transcript mismatch or failed command, {name} run {i + 1}")
            observations[name].append([float(elapsed[1]), int(rss[1])])
    result = dict(args=args, output_bytes=len(reference[1]), platform=f"{platform.system()} {platform.machine()}",
                  columns=["wall_s", "maximum_rss_bytes"], **observations)
    if stream is not None:
        result["input_bytes"] = len(stream)
    Path(destination).write_text(json.dumps(result, indent=2) + "\n")
    print({name: [statistics.median(column) for column in zip(*values)] for name, values in observations.items()})


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("swift")
    parser.add_argument("rust")
    parser.add_argument("destination")
    parser.add_argument("args", nargs=argparse.REMAINDER)
    measure(**vars(parser.parse_args()))
