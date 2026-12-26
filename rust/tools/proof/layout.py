import argparse
from pathlib import Path
import tempfile
from test_suite import run


def cases(folder):
    main = folder / 'layout.loom'
    tests = main.with_suffix('.test.loom')
    main.write_text('''meta width = 300
meta height = 200
Scroll {
    VStack(spacing: 0) {
        Rect().width(80).height(120).id("one")
        Rect().width(120).height(200).id("two")
        Rect().width(80).height(120).id("three")
    }.id("content")
}.id("scroll")
''')
    for step in ('', 'scroll(150)', 'scroll(to: 1000)', 'scroll(180) scroll(-70)', 'scroll(id: "scroll", to: 42)'):
        tests.write_text('\n'.join(f'test "{name} {prop}" {{ {step} expect(element("{name}").{prop} == "report") }}'
                                   for name in ('scroll', 'one', 'two', 'three') for prop in ('frame', 'visible', 'scrollOffset')))
        yield main
    tests.write_text('''test "scroll bounds" {
    expect(!element("three").visible)
    scroll(150)
    expect(element("three").frame.y == 170)
    expect(!element("one").visible)
    scroll(to: 2000)
    expect(element("scroll").scrollOffset == 240)
}
test "unknown" { scroll(id: "missing", to: 1) }
test "not scrollable" { scroll(2, id: "one") }
test "missing" { scroll() }
test "bad offset" { scroll(to: "unknown") }
''')
    yield main


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('swift')
    parser.add_argument('rust')
    args = parser.parse_args()
    total = equal = 0
    with tempfile.TemporaryDirectory() as tmp:
        for path in cases(Path(tmp).resolve()):
            for flags in [[], ['--json']]:
                a, b = [run(program, [path, *flags]) for program in (args.swift, args.rust)]
                total += 1
                equal += a == b
                if a != b:
                    i = next((n for n,(x,y) in enumerate(zip(a[1],b[1])) if x!=y), 0)
                    print(total, a[1][i:i+80], b[1][i:i+80])
    print(f'{equal}/{total} equal layout transcripts')
    raise SystemExit(equal != total)
