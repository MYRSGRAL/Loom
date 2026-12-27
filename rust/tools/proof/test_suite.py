import argparse
import json
import subprocess
import tempfile
from collections import defaultdict
from pathlib import Path


def run(program, args):
    proc = subprocess.run([program, "test", *args], capture_output=True, timeout=600)
    return proc.returncode, proc.stdout, proc.stderr


def cases(folder):
    main = folder / "counter.loom"
    tests = folder / "counter.test.loom"
    main.write_text('state count = 1\non add(n) { count = count + n }\nText(count).id("title").onTap { count = count + 1 }\n')
    tests.write_text('''test "count" {
    expect(count == 1)
    handle("add", args: [2])
    expect(count == 3)
    expect(element("title").text == "3")
}
test "tap" { tap("title") expect(count == 2) }
test "missing" { tap("absent") }
test "comparison" { expect(count == 4) }
test "setup" { scenario("large") expect(count == 10) }
test "bad slot" { set(unknown: 5) }
test "handler" { handle("missing") }
test "state" { set(count: 5) expect(state("count") == 5) }
test "expression" { expect(count([1, 2]) == 2 && true) }
test "condition" { expect(true && count + 1 == 10) }
test "range" { advance(-1) }
test "absent value" { expect(element("absent").text == "ok") }
test "event" { expectEvent("missing") }
test "action" { expectCall("something", count: 0) }
''')
    (folder / "counter.mock.json").write_text(json.dumps({"scenarios": {"large": {"state": {"count": 10}}}}))
    yield [folder]
    yield [main]
    yield [tests]
    for name in ("TAP", "count", "setup", "unknown"):
        yield [main, "--filter", name]
    for name in ("large", "missing"):
        yield [main, "--scenario", name]
    main.write_text('''state counter = 5
func tally(a,b) = a + b + counter
func percent(amount) = str(amount) + "%"
func stateNumber() = counter
func clear() { counter = 0 }
on changeAmount(amount) { counter = amount }
Text(counter)
''')
    tests.write_text('''test "two arguments" { expect(tally(2,3)==10) }
test "read state after action" {
    handle("changeAmount", args:[11])
    expect(call("tally",[3,1])==15)
}
test "zero arguments" { expect(stateNumber() == 5) }
test "string" { expect(percent(50) == "50%") }
test "no side effects" { expect(clear() == nil) }
test "wrong arity" { expect(tally(1) == 6) }
test "handler" { expect(changeAmount() == nil) }
''')
    yield [main]
    yield [main, '--filter', 'arguments']
    yield [main, '--filter', 'state after action']
    main.write_text('''state chosen = ""
state last = ""
on key(name, modifiers, repeated) { last = name }
VStack {
    Button("One") { chosen = "one" }.id("one")
    Button("Two") { chosen = "two" }.id("two")
}
''')
    tests.write_text('''test "button" { focus("one") key("space") expect(chosen == "one") }
test "next" { focus("one") key("tab") key("return") expect(chosen == "two") }
test "previous" { focus("two") key("shift+tab") key("space") expect(chosen == "one") }
test "navigation" { key("left") expect(last == "left") key("pageDown") expect(last == "pageDown") }
test "escape" { focus("one") key("escape") key("space") expect(chosen == "") }
test "unknown key" { key("not-a-key") }
test "absent control" { focus("no") }
''')
    yield [main]
    for probe in ("button","next","previous","navigation","escape","unknown key","absent control"):
        yield [main,"--filter",probe]
    main.write_text('import time\nstate instant = -1.0\non read() { instant = time.media() }\nText(instant)\n')
    tests.write_text('test "media" { handle("read") expect(instant >= 0) }\ntest "fixed" { scenario("fixed") advance(1000) handle("read") expect(instant == 7) }\n')
    (folder / "counter.mock.json").write_text(json.dumps({"scenarios": {"fixed": {"libraries": {"time.media": 7}}}}))
    yield [main]
    yield [main, "--filter", "fixed"]
    main.write_text('import scroll\nstate shown = true\nstate appeared = 0\nstate departed = 0\non hide() { shown = false }\non move() { scroll.toOffset("scroll", 80, false) }\nVStack {\n    if shown { Text("Welcome").onAppear { appeared = appeared + 1 }.onDisappear { departed = departed + 1 } }\n    Scroll { Rect().width(30).height(800) }.height(100).id("scroll")\n}\n')
    tests.write_text('test "appear" { expect(appeared == 1) handle("hide") expect(departed == 1) }\ntest "move" { handle("move") expect(element("scroll").scrollOffset == 80) }\n')
    yield [main]
    yield [main,"--filter","move"]
    main.write_text('import theme\nstate colorKey = 0 from theme.key()\nstate updated = 0\nstate observed = -1\non change(slot) {\n    if slot == "colorKey" { updated = colorKey }\n}\nText(observed).onAppear { observed = updated }\n')
    tests.write_text('test "enter" { expect(observed == 8) expect(updated == 8) }\ntest "delay" { advance(100) expect(updated == 6) }\n')
    (folder / "counter.mock.json").write_text('{"libraries":{"theme.key":{"value":8,"publish":[{"delayMs":100,"value":6}]}}}\n')
    yield [main]
    yield [main,"--filter","enter"]
    main.write_text('''state result = []
VStack {
    Rect().frame(width: 100, height: 30).onTap { result = [x, y, rootX - x, rootY - y] }.id("point")
    Button("Disabled") { result = [1] }.disabled(true).id("disabled")
    Text("Reason").disabled(true).onTap { result = [2] }.id("reason")
    Text("Plain").id("plain")
    Text("Gone").opacity(0).id("gone")
}
''')
    tests.write_text('''test "tap point" { tap("point", x: 8, y: 3) expect(result[0] == 8 && result[1] == 3) }
test "center" { tap("point") expect(result[0] == 50 && result[1] == 15) }
test "disabled control" { tap("disabled") expect(count(result) == 0) tap("reason") expect(result == [2]) }
test "plain text" { tap("plain") }
test "transparent" { tap("gone") }
''')
    yield [main]
    for name in ("tap point", "center", "disabled control", "plain text", "transparent"):
        yield [main, "--filter", name]
    main.write_text('''state hit = ""
VStack {
    Text("zero").frame(width: 0, height: 0).id("both")
    Text("sized").id("both")
    ViewThatFits {
        Group {
            Button("wide") { hit = "wide" }.frame(minWidth: 480).id("wide")
            Button("narrow") { hit = "narrow" }.id("narrow")
        }
    }
    Text("forty two").id(42)
}
''')
    tests.write_text('''test "first sized" { expect(element("both").text == "sized") }
test "duplicate diagnosis" { tap("both") }
test "inactive alternative" { expect(!element("wide").exists) tap("narrow") expect(hit == "narrow") }
test "nameless root" { expect(element("").exists) }
test "numeric id" { expect(element("42").text == "forty two") }
''')
    yield [main]
    for name in ("first sized", "duplicate diagnosis", "inactive alternative", "nameless root", "numeric id"):
        yield [main, "--filter", name]
    main.write_text('''state selected = 0
state picks = 0
state last = []
VStack(spacing: 0) {
    Segments(titles: ["One","Two"], selected: $selected).id("segments").onTap { picks += 1 }
    Segments(titles: ["A","B"], selected: 0).id("unbound")
    Segments(titles: ["A","B"], selected: 0).disabled(true).id("disabled")
    VStack(spacing: 0) {
        Rect().frame(width: 100, height: 20).id("first")
        Rect().frame(width: 100, height: 20).id("second").onMenu { last = ["inner", x, y, segment] }
        Rect().frame(width: 100, height: 20).disabled().id("off").onMenu { last = ["off"] }
    }.onMenu { last = ["outer", x, y] }
}
''')
    tests.write_text('''test "segment write" { select("segments", 1) select("segments", 1) expect(selected == 0 && picks == 2) }
test "no binding" { select("unbound", 1) }
test "disabled segment" { select("disabled", 1) }
test "child menu" { menu("second", x: 4, y: 3) expect(last == ["inner", 4.0, 3.0, -1]) }
test "parent menu" { menu("first", x: 7, y: 9) expect(last == ["outer", 7.0, 9.0]) }
test "disabled menu" { menu("off", x: 1, y: 2) expect(last == ["outer", 1.0, 42.0]) }
''')
    yield [main]
    for name in ("segment write", "no binding", "disabled segment", "child menu", "parent menu", "disabled menu"):
        yield [main, "--filter", name]
    (folder / "badge.svg").write_text('<svg viewBox="0 0 4 4"><path d="M0 0L4 4"/></svg>')
    tests.write_text('test "icon" { expect(element("icon").exists) }')
    main.write_text('Svg("badge.svg").id("icon")')
    yield [main]
    main.write_text('Svg("missing.svg").id("icon")')
    yield [main]
    tests.write_text('test "compile" { expect(true) }')
    main.write_text('Text(unknown)\n')
    yield [main]
    tests.write_text('')
    yield [tests]
    tests.write_text('test "bad" { oops }')
    yield [tests]
    tests.unlink()
    yield [main]
    yield [folder]


def compare(swift, rust, folder):
    total = same = 0
    for args in cases(folder):
        for flags in ([], ["--json"]):
            a, b = [run(binary, args + flags) for binary in (swift, rust)]
            total += 1
            same += a == b
            if a != b:
                n = next((i for i, (x, y) in enumerate(zip(a[1], b[1])) if x != y), 0)
                print(total, str(a[1][n:n+90] or a[2][:90]), str(b[1][n:n+90] or b[2][:90]))
    print(f"{same}/{total} equal test transcripts")
    return same == total


def differences(left, right):
    def by_file(data):
        files = defaultdict(list)
        for test in json.loads(data)["tests"]:
            key = Path(test["file"])
            if test["name"].endswith(" did not run, the screen does not compile"):
                key = key.with_name(test["name"].removesuffix(" did not run, the screen does not compile"))
            files[key].append(test)
        return files
    a, b = by_file(left), by_file(right)
    files = set(a) | set(b)
    same = sum(a[p] == b[p] for p in files)
    tests = sum(x == y for p in files for x, y in zip(a[p], b[p]))
    print(f"{same}/{len(files)} equal file results, {tests}/{sum(len(v) for v in a.values())} equal test records at the same position within a file")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("swift")
    parser.add_argument("rust")
    parser.add_argument("--corpus", type=Path)
    parser.add_argument("--profile", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        ok = compare(args.swift, args.rust, Path(tmp).resolve())
    if args.corpus:
        flags = [args.corpus, "--json"] + (["--profile", args.profile] if args.profile else [])
        a, b = [run(binary, flags) for binary in (args.swift, args.rust)]
        differences(a[1], b[1])
        ok &= a == b
    raise SystemExit(not ok)
