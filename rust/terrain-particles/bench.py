import argparse
import json
import re
import subprocess
import sys
from pathlib import Path
from statistics import median
from typing import TypedDict

WORKLOADS = ("terrain", "terrain-parallel", "particles-collision", "particles-control")


class Report(TypedDict):
    samples: int
    median_ms: float
    p95_ms: float
    max_ms: float
    peak_rss_kib: int | None
    result: dict[str, int | str]


def run(binary: Path, workload: str, warmup: int, samples: int) -> Report:
    process = subprocess.run(
        [str(binary), workload, str(warmup), str(samples)],
        check=True,
        capture_output=True,
        text=True,
    )
    measurement: object = json.loads(process.stdout)
    if not isinstance(measurement, dict):
        raise ValueError(f"{workload}: ожидался JSON-объект")
    timings: object = measurement.get("samples_ns")
    if (
        not isinstance(timings, list)
        or len(timings) != samples
        or any(type(value) is not int or value <= 0 for value in timings)
    ):
        raise ValueError(f"{workload}: неверные значения samples_ns")
    rss: object = measurement.get("peak_rss_kib")
    if rss is not None and (type(rss) is not int or rss <= 0):
        raise ValueError(f"{workload}: неверное значение peak_rss_kib")
    result: object = measurement.get("result")
    if not isinstance(result, dict):
        raise ValueError(f"{workload}: нет результатов нагрузки")
    for key in ("count", "payload_bytes"):
        value: object = result.get(key)
        if type(value) is not int or value <= 0:
            raise ValueError(f"{workload}: неверное значение {key}")
    checksum: object = result.get("checksum")
    if not isinstance(checksum, str) or not re.fullmatch(r"[0-9a-f]{16}", checksum):
        raise ValueError(f"{workload}: неверная контрольная сумма")

    ordered = sorted(timings)
    return Report(
        samples=samples,
        median_ms=median(ordered) / 1_000_000,
        p95_ms=ordered[(95 * samples + 99) // 100 - 1] / 1_000_000,
        max_ms=ordered[-1] / 1_000_000,
        peak_rss_kib=rss,
        result=result,
    )


def main() -> int:
    parser = argparse.ArgumentParser(description="Сводка замеров Release по независимым процессам.")
    parser.add_argument("binary", type=Path, help="исполняемый файл бенчмарка")
    parser.add_argument("--warmup", type=int, default=3, help="прогревов на нагрузку")
    parser.add_argument("--samples", type=int, default=21, help="замеров на нагрузку")
    parser.add_argument("--workload", choices=WORKLOADS, help="одна выбранная нагрузка")
    args = parser.parse_args()
    if not 0 <= args.warmup <= 1000 or not 1 <= args.samples <= 10_000:
        parser.error("допустимо 0–1000 прогревов и 1–10000 замеров")

    binary = args.binary.resolve()
    workloads = (args.workload,) if args.workload else WORKLOADS
    try:
        reports = {
            workload: run(binary, workload, args.warmup, args.samples) for workload in workloads
        }
    except subprocess.CalledProcessError as error:
        print(f"{error}\n{error.stderr.rstrip()}", file=sys.stderr)
        return 1
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        return 1

    print(json.dumps({"warmup": args.warmup, **reports}, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
