import json
import subprocess
from pathlib import Path

here = Path(__file__).resolve().parent
include = here / "../../../Devkit/desktop/Sources/CLoomHost/include"
built = subprocess.run("clang -c -w host.c -Iinclude -o /dev/stdout | nm -gU -", shell=True, cwd=include / "..", capture_output=True, text=True, check=True)
dump = subprocess.run(["clang", "-Xclang", "-ast-dump=json", "-fsyntax-only", include / "loom_host.h"], capture_output=True, check=True)
stubs = {}
for node in json.loads(dump.stdout)["inner"]:
    name = node.get("name", "")
    if node["kind"] != "FunctionDecl" or f" _{name}\n" in built.stdout or node.get("storageClass") == "static" or not name.startswith("loom_"):
        continue
    stubs[name] = node["type"]["qualType"].split("(")[0].strip().replace("_Nullable", "").replace("_Nonnull", "")
out = ['#include "loom_host.h"', "#include <string.h>", ""]
for at, (name, kind) in enumerate(sorted(stubs.items())):
    body = "" if kind == "void" else f"{kind} out; memset(&out, {int(name.startswith('loom_group_'))}, sizeof out); return out; "
    out.append(f'{kind} stub_{at}(void) __asm__("_{name}");')
    out.append(f"{kind} stub_{at}(void) {{ {body}}}")
(here / "Sources/CLoomStubs/stubs.c").write_text("\n".join(out) + "\n")
print(len(stubs), "functions")
