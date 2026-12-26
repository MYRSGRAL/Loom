import argparse
from pathlib import Path
import tempfile
from release import measure


def fixture(folder):
    (folder / "page.loom").write_text('meta width = 300\nmeta height = 200\nScroll {\n    VStack(spacing: 0) {\n        for item in range(300) key item {\n            HStack { Text(str(item)).height(24) }.id("row-" + str(item))\n        }\n    }\n}.id("scroll")\n')
    steps = ['test "scroll and inspect" {']
    for start in range(0, 280, 8):
        steps.append(f'    scroll(id: "scroll", to: {start * 24})')
        for row in range(start, start + 8):
            steps.append(f'    expect(element("row-{row}").text == "{row}")')
    steps.append("}")
    (folder / "page.test.loom").write_text("\n".join(steps) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("swift")
    parser.add_argument("rust")
    parser.add_argument("destination")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as directory:
        fixture(Path(directory))
        measure(options.swift, options.rust, options.destination, ["test", directory, "--json"], 7)
