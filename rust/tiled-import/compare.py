import argparse
import base64
import gzip
import json
import os
from pathlib import Path
import struct
import subprocess
import time
import zlib

parser = argparse.ArgumentParser(description="Run LoomGame admission mutations against both Tiled readers.")
parser.add_argument("out", type=Path)
parser.add_argument("--iterations",type=int,default=20000)
parser.add_argument("--seconds",type=int)
parser.add_argument("--first",type=int,default=0)
parser.add_argument("--save-inputs",type=Path)
parser.add_argument("--replay",type=Path)
args = parser.parse_args()
out = args.out.resolve()
pkg = Path(__file__).resolve().parent
suffix = ".exe" if os.name=="nt" else ""
swift = out/("swift-reference"+suffix)
rust = out/"target/release/examples"/("tiled_compare"+suffix)
if not args.replay:
    subprocess.run(["cargo","build","-j","6","--release","--manifest-path",pkg/"Cargo.toml","--example","tiled_compare","--target-dir",out/"target"],check=True)
else:
    rust = out/("rust-reference"+suffix)
archive = gzip.open(args.save_inputs,"wb") if args.save_inputs else None
compared = accepted = 0

def compare(rows):
    global compared,accepted
    data = b"\n".join(rows)+b"\n"
    if archive:
        archive.write(data)
    try:
        reference = subprocess.check_output([swift],input=data).splitlines()
        candidate = subprocess.check_output([rust],input=data)
    except subprocess.CalledProcessError:
        (out/"failed-batch.txt").write_bytes(data)
        raise
    if len(reference)!=len(rows):
        raise RuntimeError("incomplete Swift batch")
    offset = 0
    for row,expected in zip(rows,reference):
        size, = struct.unpack_from("<Q",candidate,offset)
        offset += 8
        actual = candidate[offset:offset+size]
        expected = base64.b64decode(expected,validate=True)
        if actual!=expected or len(actual)!=size:
            (out/"difference.txt").write_bytes(row+b"\n")
            (out/"swift.bytes").write_bytes(expected)
            (out/"rust.bytes").write_bytes(actual)
            i = next((i for i,(x,y) in enumerate(zip(actual,expected)) if x!=y),min(len(actual),len(expected)))
            raise SystemExit(f"comparison {compared} differs at byte {i}, saved in {out}")
        offset += size
        compared += 1
        accepted += expected[0]
    if offset!=len(candidate):
        raise RuntimeError("extra Rust output")

def fixtures():
    def encoded(value):
        return base64.b64encode(json.dumps(value,ensure_ascii=False).encode())
    def tilemap(**fields):
        return encoded(dict(width=2,height=1,tilewidth=16,tileheight=16,**fields))
    for raw in (b"",b"{}",b"[]",b"null",b'{"width":true}',b'{"a":1,}',b'{"width":1,"height":1,"tilewidth":1,"tileheight":1}'):
        yield base64.b64encode(raw)
    for token in (b"-9223372036854775808.5e-92233720368547758088", b"-NaN", b"NaN", b"-11e3002", b"1e309", b"-1e99999", b"-1e309"):
        yield base64.b64encode(b'{"width":1,"data":[' + token + b']}')
    yield tilemap()
    for key in ("compression","parallaxx","opacity","visible","data","properties","name"):
        for value in (None,1.5,"true","x",[],{},[0,1]):
            layer = dict(type="tilelayer",data=[0,1])
            layer[key] = value
            yield tilemap(layers=[layer])
    layer = dict(type="tilelayer",data=[2,0x80000001],properties={"collides":False})
    for _ in range(10):
        yield tilemap(layers=[layer])
        layer = dict(type="group",name="g",opacity=0.75,offsetx=3.125,layers=[layer])
    for compression,raw in [("",bytes(range(8))),("gzip",gzip.compress(bytes(range(8)))),("zlib",zlib.compress(bytes(range(8)))),("zstd",bytes.fromhex("28b52ffd2008410000")+bytes(range(8)))]:
        for length in range(len(raw)+1):
            yield tilemap(layers=[dict(type="tilelayer",encoding="base64",compression=compression,data=base64.b64encode(raw[:length]).decode())])
    for path in ("../tiles/a.tsj","a.tsj","./../tiles/a.tsj","../../a.tsj","/tiles/a.tsj","a:box","../tiles/a.png"):
        tiled = tilemap(tilesets=[dict(firstgid=1,source=path)])
        yield tiled
        for asset in ({},dict(tilewidth=16,tileheight=16,image="../art/t.png"),dict(tilewidth=16,tileheight=16,tiles=[dict(id=1),dict(id=1)])):
            yield tiled+b" "+encoded(asset)
    for obj in [dict(ellipse=True),{},dict(polygon=[dict(x=x,y=y) for x,y in [(0,0),(8,0),(8,3),(3,3),(3,8),(0,8)]]),dict(polygon=[dict(x=x,y=y) for x,y in [(0,0),(8,8),(8,0),(0,8)]])]:
        for preserve in (True,False):
            for angle in (0,30,90,-180,270,360):
                shape = dict(x=2,y=3,width=12,height=11,rotation=angle,**obj)
                tile = dict(id=0,objectgroup=dict(objects=[shape]),properties=dict(preserveConcavity=preserve))
                yield tilemap(tilesets=[dict(firstgid=1,tiles=[tile])])
    for align in ("center","top","topleft","bottomright","left","right","bottom",None):
        obj = dict(name="root",gid=1,x=2,y=6,width=4,height=8,properties=[dict(name="tint",type="color",value="#80ff0000"),dict(name="v",value=3.125)])
        yield tilemap(tilesets=[dict(firstgid=1,objectalignment=align)],layers=[dict(type="objectgroup",offsetx=1.25,objects=[obj])])

def batches(rows):
    batch = []
    for row in rows:
        batch.append(row.strip())
        if len(batch)==128:
            compare(batch)
            batch = []
    if batch:
        compare(batch)

if args.replay:
    with gzip.open(args.replay,"rb") as stream:
        batches(stream)
else:
    batches(fixtures())
    start = last = time.monotonic()
    index = args.first
    while True:
        count = 256
        if args.seconds is None:
            count = min(count,args.first+args.iterations-index)
            if count<=0:
                break
        elif time.monotonic()-start>=args.seconds:
            break
        rows = subprocess.check_output([swift,str(index),str(count)]).splitlines()
        if len(rows)!=count:
            raise RuntimeError("incomplete admission generator batch")
        compare(rows)
        index += count
        now = time.monotonic()
        if now-last>=60:
            print(f"{now-start:.1f}s next {index}, {compared} comparisons",flush=True)
            last = now
    print(f"{time.monotonic()-start:.1f}s iterations [{args.first}, {index})")
if archive:
    archive.close()
print(f"{compared} comparisons, {accepted} parsed, {compared-accepted} refused, zero differences")
