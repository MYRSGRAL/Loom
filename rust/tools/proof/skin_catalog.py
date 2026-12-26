import argparse
import json
import re
from pathlib import Path


def extract(root):
    contract = (root / "LoomCompilerXPC/Sources/LoomCompilerContract/LoomSkin.swift").read_text()
    contracts = json.loads((root / "LoomTelegram/Sources/LoomTelegram/Resources/contracts.json").read_text())["contracts"]
    source = (root / "LoomTelegram/Sources/LoomTelegram/Prelude.swift").read_text()
    protected = source.split("private static let protected = [")[1].split("]")[0]
    resources = root / "LoomTelegram/Sources/LoomTelegram/Resources"
    libraries = json.loads((resources / "TelegramLibraries.json").read_text())
    headers = {}
    for path in [resources / "prelude.loom", *sorted((resources / "families").glob("*.loom"))]:
        for name, args in re.findall(r"^component (\w+)\((.*?)\)\s*\{", path.read_text(), re.M | re.S):
            headers[name] = args
    for name, item in contracts.items():
        headers.setdefault(item.get("component", name), ", ".join(item["parameters"]))
    catalog = {"library": next(item for item in libraries if item["name"] == "skin"),
               "headers": headers,"locked": re.findall(r'"([^"]+)"', protected),
               "aliases": {k: v["component"] for k, v in contracts.items() if "component" in v},
               "versions": {k: v["version"] for k, v in contracts.items()},
               "protected": sorted(k for k, v in contracts.items() if v.get("protected"))}
    for key in ("ranges", "menuRanges", "scrollbarRanges", "toastRanges", "motionRanges"):
        values = contract.split("static let " + key + " = [")[1].split("]")[0]
        items = re.findall(r'"([^"]+)": (-?\d+)\.\.\.(-?\d+)', values)
        assert len(items) == values.count("...")
        catalog[key] = {k: [int(lo), int(hi)] for k, lo, hi in items}
    for key in ("roles", "paletteKeys", "translucentThemeKeys", "fontFamilies"):
        values = contract.split("static let " + key + ": Set<String> = [")[1].split("]")[0]
        catalog[key] = sorted(re.findall(r'"([^"]+)"', values))
    return catalog


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("packages", type=Path)
    args = parser.parse_args()
    path = Path(__file__).resolve().parent.parent / "resources" / "skin.json"
    path.write_text(json.dumps(extract(args.packages), sort_keys=True, separators=(",", ":")) + "\n")
