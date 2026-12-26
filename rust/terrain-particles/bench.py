import argparse
import json
import re
import subprocess
import sys
from pathlib import Path
from statistics import median
from typing import TypedDict

WORKLOADS = (
    "terrain",
    "terrain-parallel",
    "particles-collision",
    "particles-control",
    "particles-obstacles",
)


class Report(TypedDict):
    samples: int
    threads: int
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
    threads: object = measurement.get("threads")
    if type(threads) is not int or not 1 <= threads <= 4:
        raise ValueError(f"{workload}: неверное значение threads")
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
    terrain = workload.startswith("terrain")
    extra_fields = ("height_samples", "packed_words", "triangles") if terrain else ("splash_cards",)
    numeric_fields = ("count", "payload_bytes", *extra_fields)
    if set(result) != {"checksum", *numeric_fields}:
        raise ValueError(f"{workload}: неверные поля результата")
    for key in numeric_fields:
        value: object = result.get(key)
        if type(value) is not int or value < (0 if key == "splash_cards" else 1):
            raise ValueError(f"{workload}: неверное значение {key}")
    checksum: object = result.get("checksum")
    if not isinstance(checksum, str) or not re.fullmatch(r"[0-9a-f]{16}", checksum):
        raise ValueError(f"{workload}: неверная контрольная сумма")

    ordered = sorted(timings)
    return Report(
        samples=samples,
        threads=threads,
        median_ms=median(ordered) / 1_000_000,
        p95_ms=ordered[(95 * samples + 99) // 100 - 1] / 1_000_000,
        max_ms=ordered[-1] / 1_000_000,
        peak_rss_kib=rss,
        result=result,
    )


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Сводка замеров Release по независимым процессам.",
        epilog=(
            "LOOM_BENCH_THREADS (1, 2 или 4) задаёт лимит потоков только для Rust. "
            "В Swift лимит равен 4 для terrain-parallel и 1 для остальных нагрузок. "
            "В Rust действуют те же значения по умолчанию. Поле threads показывает лимит "
            "одновременных задач с учётом числа страниц рельефа. "
            "Если threads различается, замеры относятся к режимам с разным параллелизмом. "
            "Для последовательного сравнения выберите terrain или нагрузку частиц и задайте "
            "LOOM_BENCH_THREADS=1."
        ),
    )
    parser.add_argument("binary", type=Path, help="исполняемый файл бенчмарка")
    parser.add_argument(
        "--against", type=Path, help="эталонный файл для сверки результата нагрузки"
    )
    parser.add_argument("--warmup", type=int, default=3, help="прогревов на нагрузку")
    parser.add_argument("--samples", type=int, default=21, help="замеров на нагрузку")
    parser.add_argument("--workload", choices=WORKLOADS, help="одна выбранная нагрузка")
    args = parser.parse_args()
    if not 0 <= args.warmup <= 1000 or not 1 <= args.samples <= 10_000:
        parser.error("допустимо 0–1000 прогревов и 1–10000 замеров")

    binary = args.binary.resolve()
    reference_binary = args.against.resolve() if args.against else None
    workloads = (args.workload,) if args.workload else WORKLOADS
    try:
        reports: dict[str, Report] = {}
        references: dict[str, Report] = {}
        for workload in workloads:
            report = run(binary, workload, args.warmup, args.samples)
            if reference_binary is not None:
                reference = run(reference_binary, workload, args.warmup, args.samples)
                if report["result"] != reference["result"]:
                    raise ValueError(
                        f"{workload}: результаты различаются\n"
                        f"  {binary}: {report['result']}\n"
                        f"  {reference_binary}: {reference['result']}"
                    )
                references[workload] = reference
            reports[workload] = report
        flat = reports.get("particles-collision")
        if args.workload == "particles-obstacles":
            flat = run(binary, "particles-collision", 0, 1)
        obstacles = reports.get("particles-obstacles")
        if flat and obstacles and flat["result"]["checksum"] == obstacles["result"]["checksum"]:
            raise ValueError("particles-obstacles: контрольная сумма совпала с плоской сеткой")
    except subprocess.CalledProcessError as error:
        print(f"{error}\n{error.stderr.rstrip()}", file=sys.stderr)
        return 1
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        return 1

    output: dict[str, int | Report | dict[str, Report]] = {"warmup": args.warmup, **reports}
    if references:
        output["reference"] = references
    print(json.dumps(output, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
