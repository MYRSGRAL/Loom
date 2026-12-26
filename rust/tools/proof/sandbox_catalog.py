import argparse
import json
import re
from pathlib import Path


def extract(path):
    source = path.read_text()
    tables = {}
    for key in ("views", "overlayViews", "widgetViews", "foregroundViews", "materials"):
        values = source.split("static let " + key + ": [String] = [")[1].split("]")[0]
        tables[key] = re.findall(r'"([^"]+)"', values)
    blocked = []
    for name, kinds, props, profiles, reason in re.findall(
            r'Blocked\(name: "(.*?)", kinds: \[(.*?)\], props: \[(.*?)\], profiles: \[(.*?)\],\s+reason: "(.*?)"\)', source):
        blocked.append(dict(name=name, reason=reason, kinds=re.findall(r'\.(\w+)', kinds),
                            props=re.findall(r'\.(\w+)', props), profiles=re.findall(r'\.(\w+)', profiles)))
    assert len(blocked) == source.count('Blocked(name:')
    return dict(tables, blocked=blocked)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    args = parser.parse_args()
    path = Path(__file__).resolve().parent.parent / "resources" / "sandbox.json"
    path.write_text(json.dumps(extract(args.source), ensure_ascii=False, indent=2) + "\n")
