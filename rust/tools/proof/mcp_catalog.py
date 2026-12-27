import argparse
import json
import os
from pathlib import Path
import re
import subprocess


def load(root, program):
    client = root / "LoomDeveloperClient"
    bridge = root / "LoomDeveloperBridge"
    source = (client / "DeveloperMCP.swift").read_text()
    instructions = json.loads(re.search('static let instructions = (".*")', source).group(1))
    versions = json.loads(re.search(r'static let versions = (\[.*?\])', source).group(1))
    tools = json.loads((client / "Tools.json").read_text())
    requests = [{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": versions[0]}},
                {"jsonrpc": "2.0", "id": 2, "method": "tools/list"}]
    output = subprocess.run([program, "mcp"], input="".join(json.dumps(r) + "\n" for r in requests),
                            text=True, env=dict(os.environ, SWIFT_DETERMINISTIC_HASHING="1"),
                            capture_output=True, check=True, timeout=20).stdout.splitlines()
    reply = output[-1]
    if json.loads(output[0])["result"]["instructions"] != instructions:
        raise ValueError("the Swift server and source instructions differ")
    start = re.search(r'"tools"\s*:\s*(?=\[)', reply).end()
    definitions, length = json.JSONDecoder().raw_decode(reply[start:])
    described = {entry["name"].removeprefix("loom_"): entry["description"] for entry in definitions}
    if definitions != json.loads(reply)["result"]["tools"] or described != tools:
        raise ValueError("the Swift server and the source catalog differ")
    arguments = json.loads((bridge / "Arguments.json").read_text())
    for entry in definitions:
        method = entry["name"].removeprefix("loom_")
        schema = entry["inputSchema"]
        required = arguments[method]["required"]
        optional = arguments[method]["optional"]
        if schema["required"] != required or set(schema["properties"]) != set(required + optional):
            raise ValueError(f"the Swift server and source arguments differ for {method}")
    return ({"instructions": instructions, "versions": versions,
             "arguments": arguments, "tools": sorted(tools)},
            reply[start:start + length])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("sources", type=Path)
    parser.add_argument("swift")
    args = parser.parse_args()
    resources = Path(__file__).resolve().parent.parent / "resources"
    catalog, schemas = load(args.sources, args.swift)
    (resources / "mcp.json").write_text(json.dumps(catalog, ensure_ascii=False, sort_keys=True, indent=2) + "\n")
    (resources / "mcp-tools.json").write_text(schemas + "\n")
