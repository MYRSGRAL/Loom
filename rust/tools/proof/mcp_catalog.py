import argparse
import json
import re
from pathlib import Path


def load(root):
    client = root / "LoomDeveloperClient"
    bridge = root / "LoomDeveloperBridge"
    source = (client / "DeveloperMCP.swift").read_text()
    instructions = json.loads(re.search('static let instructions = (".*")', source).group(1))
    versions = json.loads(re.search(r'static let versions = (\[.*?\])', source).group(1))
    return {"instructions": instructions, "versions": versions,
            "arguments": json.loads((bridge / "Arguments.json").read_text()),
            "fields": json.loads((client / "Fields.json").read_text()),
            "tools": json.loads((client / "Tools.json").read_text())}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("sources", type=Path)
    args = parser.parse_args()
    path = Path(__file__).resolve().parent.parent / "resources" / "mcp.json"
    path.write_text(json.dumps(load(args.sources), ensure_ascii=False, sort_keys=True, indent=2) + "\n")
