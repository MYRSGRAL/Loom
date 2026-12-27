import argparse
import tempfile
from pathlib import Path

from check import result
from diagnostics import dialogue


def compare(swift, rust, root):
    source = root / "main.loom"
    icons = root / "icons"
    icons.mkdir()
    (icons / "check.svg").write_text('<svg viewBox="0 0 4 4"><script/><path d="M0 0L4 4" stroke="currentColor"/></svg>')
    (icons / "invalid.svg").write_bytes(b"\xff")
    sprites = Path(__file__).resolve().parents[3] / "Tests/Fixtures/aseprite"
    (icons / "sprite.ase").write_bytes((sprites / "tags3.aseprite").read_bytes())
    (icons / "broken.ase").write_bytes(b"invalid sprite")
    (root / "badge.loom").write_text('component Badge() { Svg("icons/check.svg") }')
    sheet = 'spritesheet hero(aseprite: "icons/sprite.ase")\nSprite("hero")'
    cases = [
        'Svg("icons/check.svg").color(.accent)',
        'Svg("missing.svg")',
        'Svg("../secret.svg")',
        'Svg("icons/invalid.svg")',
        'state x = "a.svg"\nSvg(x)',
        'Svg("""<svg><rect></svg>""")',
        'Svg("""<html/>""")',
        'import "./badge.loom"\nBadge()',
        sheet,
        sheet.replace("sprite.ase", "broken.ase"),
    ]
    equal = total = 0
    for number, case in enumerate(cases):
        source.write_text(case)
        for flags in ([], ["--json"], ["--fix", "--dry-run"], ["--fix", "--dry-run", "--json"]):
            args = [source, *flags]
            total += 1
            if result(swift, args) == result(rust, args):
                equal += 1
            else:
                print("check differs", number, flags)
    print(f"{equal}/{total} equal check transcripts")
    file_cases = [case for case in cases if not case.startswith("import")]
    left, right = [dialogue(program, source.as_uri(), file_cases) for program in (swift, rust)]
    print(f"language server full transcript equal: {left == right}")
    return equal == total and left == right


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("swift")
    parser.add_argument("rust")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        raise SystemExit(not compare(args.swift, args.rust, Path(folder).resolve()))
