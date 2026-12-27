import argparse
import json
import subprocess
from pathlib import Path
from threading import Timer
from lsp import frame, unpack


def dialogue(program, uri="untitled:live.loom", sources=None):
    doc = {"uri": uri}
    if sources is None:
        sources = ['Text("a")', 'Text(missing)', 'Text("fixed")', 'VStack {', 'Text("🙂")']
    requests = [{"id": 1, "method": "initialize"},
                {"method":"textDocument/didOpen","params":{"textDocument":dict(doc,text=sources[0],version=1)}}]
    for version, source in enumerate(sources[1:], 2):
        requests.append({"method":"textDocument/didChange","params":{"textDocument":dict(doc,version=version),"contentChanges":[{"text":source}]}})
    requests.append({"id": 2, "method": "shutdown"})
    with subprocess.Popen([program,"lsp"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE) as proc:
        timer = Timer(30, proc.kill)
        timer.start()
        replies = []
        try:
            for request in requests:
                proc.stdin.write(frame(request))
                proc.stdin.flush()
                header = proc.stdout.readline()
                if not header.startswith(b"Content-Length:"):
                    raise ValueError(f"missing frame after {request['method']}")
                size = int(header.split(b":")[1])
                replies.append(header + proc.stdout.read(2 + size))
            rest, err = proc.communicate(frame({"method":"exit"}))
            return replies, rest, err, proc.returncode
        finally:
            timer.cancel()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for key in ("swift","rust","diff"):
        parser.add_argument(key,type=Path)
    args = parser.parse_args()
    left,right = dialogue(args.swift),dialogue(args.rust)
    pairs = list(zip(left[0],right[0],strict=True))
    with args.diff.open("w") as log:
        for x,y in pairs:
            if x!=y:
                log.write(json.dumps([unpack(x),unpack(y)]) + "\n")
    print(f"{sum(x==y for x,y in pairs)}/{len(pairs)} byte-identical replies, {sum(unpack(x)==unpack(y) for x,y in pairs)}/{len(pairs)} decoded, full transcript {left==right}")
    raise SystemExit(left!=right)
