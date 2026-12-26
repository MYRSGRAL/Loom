import argparse
import json
import re
import shutil
from pathlib import Path


def prepare(package, profile):
    manifest = profile / "profile.json"
    metadata = json.loads(manifest.read_text())
    source = (package / "TelegramModules.swift").read_text()
    names = json.loads(re.search(r"let names = (\[.*?\])", source).group(1))
    folder = profile / "modules"
    folder.mkdir(exist_ok=True)
    metadata["modules"] = {}
    for name in names:
        file = folder / (name + ".loom")
        shutil.copyfile(package / "Resources" / "modules" / file.name, file)
        metadata["modules"]["telegram:" + name] = "modules/" + file.name
    manifest.write_text(json.dumps(metadata, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("package", type=Path)
    parser.add_argument("profile", type=Path)
    args = parser.parse_args()
    prepare(args.package, args.profile)
