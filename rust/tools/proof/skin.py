import argparse
import json
import subprocess
import tempfile
from pathlib import Path


def run(binary, args):
    p = subprocess.run([binary, "skin-check", *args], capture_output=True, timeout=90)
    return p.returncode, p.stdout, p.stderr


def cases(folder):
    base = dict(id="proof", name="Proof", author="Test", version="1.0.0",
                minimumBuild=0, maximumBuild=200, minimumLoom=9, maximumLoom=10)
    file = folder / "example.tgskin"
    for args in [[], ["--user"], ["--build", "bad"], ["--bad"], ["first", "second"]]:
        yield args
    def write(body):
        file.write_text(json.dumps(body))
        return [file, "--build", "40"]
    for body in [{}, {"manifest": {}}, {"manifest": base, "formatVersion": 9}, {"x": 1}, {"manifest": base}]:
        yield write(body)
    for patch in [dict(id="Bad"), dict(id="builtin"), dict(id="components"), dict(author=""), dict(name="x\n"),
                  dict(platform="linux"), dict(minimumBuild=42), dict(maximumLoom=8), dict(version=0),
                  dict(version="0.0.0"), dict(version="1.3.0"), dict(extends="../bad"), dict(extends="absent"),
                  dict(contracts=dict(Missing=1)), dict(contracts=dict(Button=1))]:
        yield write(dict(manifest=base | patch))
    styles = [
        {"tokens": {"unknown": 2}}, {"tokens": {"navigationDepth": 9}}, {"tokens": {"navigationDepth": 8}},
        {"titlebar": {"style": "other"}}, {"fontFamily": "unknown"}, {"motion": {"curve": "other"}},
        {"motion": {"header": 600, "sectionShift": 400}}, {"motion": {"sectionShift": 401}},
        {"motion": {"drag": 1}}, {"bubbleTail": "wrong"}, {"sidebarWidth": 481}, {"foldersWidth": 47},
        {"settingsOrder": ["a"]}, {"glass": "wrong"}, {"chatHeader": {"layout": "other"}},
        {"composer": {"panels": "wrong"}}, {"chatListButtons": "other"}, {"modal": "full"},
        {"tabBar": "other"}, {"menu": {"radius": 17}}, {"menu": {"night": {"icon": "red"}}},
        {"toast": {"fadeIn": 1001}}, {"scrollbar": {"fade": 1001}},
        {"wallpaper": {"day": {"colors": ["#123456"], "rotation": 360}}},
        {"day": {"text": "#AABBCCDD"}}, {"day": {"toast": "#00112233"}},
        {"palette": {"night": {"not_a_color": "#123456"}}},
        {"presentations": {"demo": {"kind": "layer", "width": 239}}}, {"presentations": {"*": "modal"}},
        {"presentations": {"demo": {"kind": "modal", "top": [50, 1, 120], "dim": "#22334455"}}},
    ]
    styles += [{"motion": {"menuHide": "150"}}, {"fontFamily": 1},
               {"titlebar": {"style": "filled", "unread": "yes"}},
               {"day": {"text": 1}}, {"motion": {"duration": False}}]
    for style in styles:
        yield write(dict(manifest=base, style=style))
    for patch in [dict(theme=dict(icons=dict(alert="bad"))), dict(assets={"a": dict(width=1, height=1, rgba="YQ==")}),
                  dict(screens={"demo": 'Text("demo")'}), dict(screens={"demo": 'Text("demo")'}, slots={"wrong": "demo"}),
                  dict(screens={"demo": "Button()"}, replacements={"demo": "Text(1)"}),
                  dict(screens={"demo": "Text("}), dict(screens={"auth.key": 'Text("demo")'}),
                  dict(screens={"demo.loomb": "Text(1)"}), dict(screens={"demo": 'TextField("demo")'}),
                  dict(components={"Missing": "bad"}), dict(components={"Button": "bad"}),
                  dict(icons={"bad/name": "svg"}), dict(icons={"a": "\0"}), dict(icons={"b": "a"*32769})]:
        yield write(dict(manifest=base, **patch))
    split = folder / "base"
    split.mkdir()
    (split / "manifest.json").write_text(json.dumps(base | dict(id="base", formatVersion=2)))
    yield [split, "--build", "40"]
    (split / "palette.json").write_text(json.dumps({"loom": {"text": {"day": "#112233"}}}))
    yield write(dict(manifest=base | dict(extends="base"))) + ["--user"]
    yield [split, "--build", "40", "--emit", folder / "ignored"]
    (split / "skin.json").write_text("{}")
    yield [split, "--build", "40"]


def compare(swift, rust, skins):
    total = same = 0
    with tempfile.TemporaryDirectory() as folder:
        for args in cases(Path(folder).resolve()):
            a, b = run(swift, args), run(rust, args)
            total += 1
            same += a == b
            if a != b:
                print(total, str(a)[:240], str(b)[:240])
    print(f"{same}/{total} equal skin transcripts")
    if skins:
        for path in sorted(skins.glob("*/manifest.json")):
            for flags in ([], ["--user"]):
                a, b = [run(binary, [path.parent, *flags]) for binary in (swift, rust)]
                total += 1
                same += a == b
                print(path.parent.name, flags, a == b, str(a)[:120], str(b)[:180])
    return same == total


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("swift")
    parser.add_argument("rust")
    parser.add_argument("--skins", type=Path)
    args = parser.parse_args()
    raise SystemExit(not compare(args.swift, args.rust, args.skins))
