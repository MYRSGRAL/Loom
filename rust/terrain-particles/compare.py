import argparse
import os
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import BinaryIO

HERE = Path(__file__).resolve().parent
DOMAINS = ("smoke", "terrain", "primitives", "particles", "rules", "rig")
SWIFT_MODULES = (
    "Loom3D",
    "Loom3DPhysics",
    "LoomCore",
    "LoomCoreAnimation",
    "LoomDeformables",
    "LoomGame",
    "LoomGeometry",
    "LoomLayoutPlans",
    "LoomModelPayload",
    "LoomNavigation",
    "LoomPortableSIMD",
    "LoomSIMD",
    "LoomSpelling",
    "LoomUI",
    "LoomWireBytes",
    "LoomWorkers",
    "Loom2DAtomics",
)
HEADER = struct.Struct("<HI")
WORD = struct.Struct("<I")
CHUNK_WORDS = 256 * 1024
EXECUTABLE_SUFFIX = ".exe" if os.name == "nt" else ""
OBJECT_SUFFIXES = (".obj", ".o") if os.name == "nt" else (".o", ".obj")


def build_rust(build: Path) -> Path:
    configured_target = os.environ.get("CARGO_TARGET_DIR")
    target = Path(configured_target).resolve() if configured_target else build / "target"
    subprocess.run(
        [
            "cargo",
            "build",
            "--manifest-path",
            HERE.parent / "Cargo.toml",
            "--offline",
            "--locked",
            "--release",
            "--package",
            "loom-terrain-particles",
            "--example",
            "compare",
            "--target-dir",
            target,
        ],
        check=True,
    )
    return target / "release" / "examples" / f"compare{EXECUTABLE_SUFFIX}"


def swift_objects(products: Path, module: str) -> list[Path]:
    for suffix in OBJECT_SUFFIXES:
        combined = products / f"{module}{suffix}"
        if combined.is_file():
            return [combined]
    return sorted(
        path
        for path in (products / f"{module}.build").glob("*")
        if path.suffix in OBJECT_SUFFIXES and path.is_file()
    )


def swift_module_map(products: Path) -> Path:
    swiftpm = products / "Loom2DAtomics.build" / "module.modulemap"
    if swiftpm.is_file():
        return swiftpm
    intermediates = products.parent.parent / "Intermediates.noindex"
    platform = products.name.partition("-")[2] or "macosx"
    candidate = intermediates / f"GeneratedModuleMaps-{platform}" / "Loom2DAtomics.modulemap"
    if candidate.is_file():
        return candidate
    maps = sorted(intermediates.glob("GeneratedModuleMaps*/Loom2DAtomics.modulemap"))
    if len(maps) == 1:
        return maps[0]
    raise ValueError("укажите путь к Loom2DAtomics.modulemap через --swift-module-map")


def build_swift(tree: Path, products: Path, module_map: Path | None, build: Path) -> Path:
    if not (tree / "Package.swift").is_file():
        raise ValueError(f"{tree} не содержит Package.swift Loom")
    module_map = module_map or swift_module_map(products)
    if not module_map.is_file():
        raise ValueError(f"не найдена карта модулей Swift {module_map}")
    objects = []
    for module in SWIFT_MODULES:
        module_objects = swift_objects(products, module)
        if not module_objects:
            raise ValueError(f"не найдены объекты Swift для {module} в {products}")
        objects.extend(module_objects)
    if sys.platform == "darwin":
        for module in ("LoomAtomic", "LoomCoreAnimationCA", "LoomGlassHosting"):
            objects.extend(swift_objects(products, module))
    modules_dir = products / "Modules"
    modules = ["-I", modules_dir] if modules_dir.is_dir() else []
    cache = build / "modules"
    output = build / f"swift-compare{EXECUTABLE_SUFFIX}"
    sources = ["main", "Terrain", "Primitives", "Particles", "Rules", "Rig"]
    subprocess.run(
        [
            os.environ.get("SWIFTC", "swiftc"),
            "-O",
            "-whole-module-optimization",
            "-I",
            products,
            *modules,
            "-package-name",
            "Loom",
            "-module-cache-path",
            cache,
            "-Xcc",
            f"-fmodule-map-file={module_map}",
            *(HERE / "reference" / f"{name}.swift" for name in sources),
            *objects,
            "-o",
            output,
        ],
        cwd=tree,
        check=True,
    )
    return output


def capture(binary: Path, args: list[str], output: BinaryIO, label: str) -> None:
    process = subprocess.run(
        [binary, *args], check=False, stdout=output, stderr=subprocess.PIPE, timeout=120
    )
    if process.returncode:
        stderr = process.stderr.decode("utf-8", errors="replace").strip()
        raise ValueError(f"{label} завершился с кодом {process.returncode}\n{stderr}".rstrip())
    output.seek(0)


def read_exact(stream: BinaryIO, size: int, label: str) -> bytes:
    data = stream.read(size)
    if len(data) != size:
        raise ValueError(f"{label}: неожиданный конец потока")
    return data


def read_field(stream: BinaryIO, label: str) -> tuple[str, int] | None:
    name_size, count = HEADER.unpack(read_exact(stream, HEADER.size, label))
    if not name_size:
        if count or stream.read(1):
            raise ValueError(f"{label}: повреждён конец потока")
        return None
    return read_exact(stream, name_size, label).decode("utf-8"), count


def compare(swift: BinaryIO, rust: BinaryIO, expected: tuple[str, ...]) -> tuple[int, int]:
    for stream, label in ((swift, "Swift"), (rust, "Rust")):
        if read_exact(stream, 4, label) != b"LTP1":
            raise ValueError(f"{label}: неверная версия протокола")
    seen: set[str] = set()
    domains: list[str] = []
    total = 0
    while True:
        left = read_field(swift, "Swift")
        right = read_field(rust, "Rust")
        if left is None and right is None:
            break
        if left is None:
            raise ValueError(f"в Swift пропущено поле {right}")
        if right is None:
            raise ValueError(f"в Rust пропущено поле {left}")
        name, count = left
        if name != right[0]:
            raise ValueError(f"ожидалось поле {name} по Swift, получено {right[0]} по Rust")
        if count != right[1]:
            raise ValueError(f"{name}: длина Swift {count}, Rust {right[1]}")
        domain, _, field = name.partition(".")
        if name in seen or domain not in expected or not field:
            raise ValueError(f"{name}: повторное или недопустимое поле")
        if not domains or domain != domains[-1]:
            domains.append(domain)
        seen.add(name)
        total += count
        for offset in range(0, count, CHUNK_WORDS):
            size = min(count - offset, CHUNK_WORDS) * WORD.size
            swift_bytes = read_exact(swift, size, f"Swift {name}")
            rust_bytes = read_exact(rust, size, f"Rust {name}")
            if swift_bytes != rust_bytes:
                pairs = zip(
                    WORD.iter_unpack(swift_bytes), WORD.iter_unpack(rust_bytes), strict=True
                )
                for index, ((swift_word,), (rust_word,)) in enumerate(pairs, offset):
                    if swift_word != rust_word:
                        raise ValueError(
                            f"{name}[{index}]: Swift 0x{swift_word:08x}, Rust 0x{rust_word:08x}"
                        )
    if tuple(domains) != expected:
        raise ValueError(f"ожидался порядок {', '.join(expected)}, получено {', '.join(domains)}")
    return len(seen), total


def save_reference(stream: BinaryIO, destination: Path) -> None:
    stream.seek(0)
    with tempfile.TemporaryDirectory(dir=destination.parent, prefix=".compare-save-") as directory:
        staged = Path(directory) / "reference.ltp1"
        with staged.open("xb") as saved:
            shutil.copyfileobj(stream, saved, CHUNK_WORDS * WORD.size)
            saved.flush()
            os.fsync(saved.fileno())
        os.link(staged, destination)


def main() -> int:
    parser = argparse.ArgumentParser(description="Сравнить полные результаты Swift и Rust.")
    reference = parser.add_mutually_exclusive_group(required=True)
    reference.add_argument("--swift", type=Path, help="готовый Swift-драйвер")
    reference.add_argument(
        "--swift-products",
        type=Path,
        help="каталог объектов Release из той же рабочей копии Loom, собранных с поддержкой "
        "@testable (например, swift test -c release)",
    )
    reference.add_argument(
        "--replay",
        type=Path,
        metavar="PATH",
        help="повторить сравнение без Swift с тем же --domain. Используйте эталон, полученный "
        "на той же платформе и с той же версией математической библиотеки (libm). "
        "После изменения исходников Swift сохраните эталон заново",
    )
    parser.add_argument(
        "--save", type=Path, metavar="PATH", help="сохранить сверенный поток Swift в новый файл"
    )
    parser.add_argument("--swift-tree", type=Path, help="рабочая копия Loom для сборки Swift")
    parser.add_argument("--swift-module-map", type=Path, help="путь к Loom2DAtomics.modulemap")
    parser.add_argument("--rust", type=Path, help="готовый Rust-драйвер")
    parser.add_argument("--build-dir", type=Path, help="повторно используемый каталог сборки")
    parser.add_argument("--domain", choices=DOMAINS, help="проверить один домен")
    args = parser.parse_args()
    if args.replay and args.save:
        parser.error("--save несовместим с --replay")
    domains = (args.domain,) if args.domain else DOMAINS
    selection = ["--domain", args.domain] if args.domain else []
    try:
        work = args.build_dir.resolve() if args.build_dir else None
        if work:
            work.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=work, prefix="compare-") as temporary:
            build = work or Path(temporary)
            swift = None
            if not args.replay:
                swift = (
                    args.swift.resolve()
                    if args.swift
                    else build_swift(
                        (args.swift_tree or HERE.parents[1]).resolve(),
                        args.swift_products.resolve(),
                        args.swift_module_map.resolve() if args.swift_module_map else None,
                        build,
                    )
                )
            rust = args.rust.resolve() if args.rust else build_rust(build)
            with (
                (
                    args.replay.open("rb") if args.replay else tempfile.TemporaryFile(dir=temporary)
                ) as swift_out,
                tempfile.TemporaryFile(dir=temporary) as rust_out,
            ):
                if swift is not None:
                    capture(swift, selection, swift_out, "Swift")
                capture(rust, selection, rust_out, "Rust")
                fields, words = compare(swift_out, rust_out, domains)
                if args.save:
                    save_reference(swift_out, args.save)
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(error, file=sys.stderr)
        return 1
    print(f"Совпали все поля ({fields}) и 32-битные слова ({words})")
    if args.replay:
        print(f"Сравнение с файлом Swift {args.replay}")
    elif args.save:
        print(f"Эталон Swift сохранён в {args.save}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
