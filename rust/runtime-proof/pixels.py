import argparse
import gzip
import json
import os
import shutil
import struct
import subprocess
import tempfile
import threading
from contextlib import ExitStack, contextmanager
from pathlib import Path


@contextmanager
def capture(command, timeout, env, source=None):
    with tempfile.TemporaryFile() as errors:
        process = subprocess.Popen(command, stdin=source or subprocess.DEVNULL, stdout=subprocess.PIPE,
                                   stderr=errors, env=env)
        timer = threading.Timer(timeout, process.kill)
        timer.start()
        try:
            yield process.stdout
            if process.wait() != 0:
                raise ValueError(f"{command[0].name} capture failed")
        except (ValueError, OSError) as exc:
            if process.poll() is not None:
                errors.seek(0)
                detail = errors.read(1024).decode(errors="replace").strip()
                if detail:
                    raise ValueError(f"{exc}: {detail}") from exc
            raise
        finally:
            timer.cancel()
            process.kill()
            process.stdout.close()
            process.wait()
            timer.join()


def read(stream, count, side):
    data = stream.read(count)
    if len(data) != count:
        raise ValueError(f"incomplete {side} pixel stream")
    return data


def compare(left, right, steps, scale, sizes):
    for step in range(steps):
        frames = []
        for side, stream in (("Swift", left), ("Rust", right)):
            magic, index, factor, width, height = struct.unpack("<4sIIII", read(stream, 20, side))
            if magic != b"LPX1" or index != step or factor != scale:
                raise ValueError(f"{side} frame header at step {step}")
            if not (0 < width <= 8192 and 0 < height <= 8192 and width * height <= 16777216):
                raise ValueError(f"{side} dimensions at step {step}: {width}x{height}")
            frames.append((width, height))
        if frames[0] != frames[1]:
            return dict(status="different", step=step, swiftSize=frames[0], rustSize=frames[1])
        width, height = frames[0]
        if scale == 1:
            sizes.append((width, height))
        elif step < len(sizes) and any(abs(a - 2 * b) > 1 for a, b in zip(frames[0], sizes[step])):
            raise ValueError(f"inconsistent 2x dimensions at step {step}")
        for y in range(0, height, 32):
            length = min(32, height - y) * width * 4
            a, b = read(left, length, "Swift"), read(right, length, "Rust")
            if a != b:
                pos = next(i for i in range(length) if a[i] != b[i]) // 4
                offset = pos * 4
                return dict(status="different", step=step, x=pos % width, y=y + pos // width,
                            swiftRGBA=list(a[offset:offset+4]), rustRGBA=list(b[offset:offset+4]))
    if left.read(1) or right.read(1):
        raise ValueError("extra pixel frames")
    return dict(status="equal", steps=steps)


def page(row, swift, rust, timeout, corpus):
    bundle = Path(row["bundle"])
    result = dict(page=row["page"], bundle=str(bundle), status="unavailable")
    if not row["recorded"]:
        return dict(result, error=row.get("error", "bundle was not recorded"))
    try:
        steps = int((bundle / "steps").read_text())
        scripts = json.loads((bundle / "script.json").read_text())["scripts"]
        if not 0 < steps == sum(1 + len(s["steps"]) for s in scripts):
            raise ValueError("invalid expected frame count")
    except (OSError, ValueError, KeyError) as exc:
        return dict(result, error=str(exc))
    directory = corpus / "projection" / bundle.name
    profile = corpus / "telegram/profile"
    env = dict(os.environ, TZ="UTC", LC_ALL="C", SWIFT_DETERMINISTIC_HASHING="1")
    if profile.parent in Path(row["page"]).parents or "/Devkit/desktop/fixtures/" in row["page"]:
        env["LOOM_PROOF_PROFILE"] = str(profile)
        env["LOOM_PROOF_STRINGS"] = str(directory.parent / "strings")
    if (directory / "clusters").is_file():
        env["LOOM_PROOF_CLUSTERS"] = str(directory / "clusters")
    sizes = []
    for scale in (1, 2):
        try:
            with ExitStack() as stack:
                source = stack.enter_context(tempfile.TemporaryFile())
                with gzip.open(directory / "steps.gz", "rb") as archive:
                    shutil.copyfileobj(archive, source)
                source.seek(0)
                right = stack.enter_context(capture([rust, bundle, directory / "hosts", str(scale)], timeout, env, source))
                left = stack.enter_context(capture([swift, "pixels", bundle, str(scale)], timeout, env))
                outcome = compare(left, right, steps, scale, sizes)
                if outcome["status"] == "different":
                    raise Difference(outcome)
            result[str(scale)] = outcome
        except Difference as exc:
            result[str(scale)] = exc.args[0]
        except (OSError, EOFError, ValueError) as exc:
            result[str(scale)] = dict(status="unavailable", error=str(exc))
    statuses = {result[s]["status"] for s in ("1", "2")}
    result["status"] = "different" if "different" in statuses else "equal" if statuses == {"equal"} else "unavailable"
    return result


class Difference(Exception):
    pass


def main():
    parser = argparse.ArgumentParser()
    for name in ("manifest", "swift", "rust", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--timeout", type=int, default=240)
    args = parser.parse_args()
    if args.swift.samefile(args.rust):
        parser.error("the pixel proof requires independent Swift and Rust executables")
    counts = dict(equal=0, different=0, unavailable=0)
    with args.manifest.open() as rows, args.output.open("x", buffering=1) as output:
        for line in rows:
            result = page(json.loads(line), args.swift.resolve(), args.rust.resolve(), args.timeout, args.manifest.resolve().parent)
            print(json.dumps(result, ensure_ascii=False), file=output)
            counts[result["status"]] += 1
    print(f'{counts["equal"]}/{sum(counts.values())} pages equal in pixels at 1x and 2x, '
          f'{counts["different"]} different, {counts["unavailable"]} unavailable')
    return 0 if counts["equal"] and not (counts["different"] or counts["unavailable"]) else 1


if __name__ == "__main__":
    raise SystemExit(main())
