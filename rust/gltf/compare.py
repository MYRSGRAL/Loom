import argparse
import base64
import json
import os
from pathlib import Path
import struct
import subprocess
import time

parser = argparse.ArgumentParser(description="Compare the GLTF container, store and decoded accessors against Swift.")
parser.add_argument("out", type=Path)
parser.add_argument("--seed", type=int, default=403)
parser.add_argument("--iterations",type=int,default=4096)
parser.add_argument("--seconds",type=int)
parser.add_argument("--first",type=int,default=0)
parser.add_argument("--stage",choices=["buffers","scene","static","animated","textures","payload"],default="buffers")
args = parser.parse_args()
out = args.out.resolve()
pkg = Path(__file__).resolve().parent
suffix = ".exe" if os.name=="nt" else ""
swift = out/("swift-reference"+suffix)
rust = out/"target/release/examples"/("buffers_compare"+suffix)
subprocess.run(["cargo","build","-j","6","--release","--manifest-path",pkg/"Cargo.toml","--example","buffers_compare","--target-dir",out/"target"],check=True)
compared = accepted = 0

def compare(rows):
    global compared,accepted
    data = b"\n".join(rows)+b"\n"
    try:
        reference = subprocess.check_output([swift,args.stage],input=data).splitlines()
        candidate = subprocess.check_output([rust,args.stage],input=data)
    except subprocess.CalledProcessError:
        (out/"failed-batch.txt").write_bytes(data)
        raise
    if len(reference)!=len(rows)*3:
        raise RuntimeError("incomplete Swift batch")
    offset = 0
    for i,expected in enumerate(reference):
        kind,size = struct.unpack_from("<BQ",candidate,offset)
        offset += 9
        actual = candidate[offset:offset+size]
        tag = 0
        if expected.startswith(b"!"):
            error,_,expected = expected.partition(b" ")
            tag = [b"",b"!notGLTF",b"!malformed",b"!limitExceeded",b"!unsupported"].index(error)
        expected = base64.b64decode(expected,validate=True)
        if actual!=expected or len(actual)!=size or kind!=tag:
            (out/"difference.glb").write_bytes(base64.b64decode(rows[i//3]))
            (out/"swift.bytes").write_bytes(expected)
            (out/"rust.bytes").write_bytes(actual)
            pos = next((k for k,(x,y) in enumerate(zip(actual,expected)) if x!=y),min(len(actual),len(expected)))
            raise SystemExit(f"comparison {compared} differs at byte {pos}, tags {tag} {kind}, saved in {out}")
        offset += size
        compared += 1
        accepted += tag==0
    if offset!=len(candidate):
        raise RuntimeError("extra Rust output")

def fixtures():
    seeds=subprocess.check_output([swift,"seeds"]).splitlines()
    if args.stage=="textures":
        import random
        rng=random.Random(390)
        case=json.loads(base64.b64decode(seeds[2]))
        case["textures"]=[dict(source=0)]
        case["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]=dict(index=0)
        def textured(data):
            case["images"]=[dict(uri="data:application/octet-stream;base64,"+base64.b64encode(data).decode())]
            for mode in ("BLEND","OPAQUE"):
                case["materials"][0]["alphaMode"]=mode
                yield base64.b64encode(json.dumps(case).encode())
        import re
        sample=(pkg.parents[1]/"Tests/LoomGLTFTests/GLTFKTX2Tests.swift").read_text()
        for value in re.findall(r'ktx: "([^"]+)"',sample):
            image=base64.b64decode(value)
            yield from textured(image)
        sample=(pkg.parents[1]/"Tests/LoomGLTFTests/GLTFWebPTests.swift").read_text()
        for value in re.findall(r'webp: "([^"]+)"',sample):
            image=base64.b64decode(value)
            yield from textured(image)
        sample=(pkg.parents[1]/"Tests/LoomGLTFTests/GLTFJPEGTests.swift").read_text()
        for value in re.findall(r'jpeg: "([^"]+)"',sample):
            yield from textured(base64.b64decode(value))
        for codec in (71,74,77,80,83,98):
            for size in (1,4,11,48):
                header=bytearray(148)
                for pos,value in [(4,124),(12,size),(16,size),(76,32),(80,4),(128,codec),(132,3),(140,1)]:
                    struct.pack_into("<I",header,pos,value)
                header[:4]=b"DDS "
                header[84:88]=b"DX10"
                count=((size+3)//4)**2
                data=bytearray(rng.randbytes(count*(8 if codec in (71,80) else 16)))
                if codec==98:
                    for j in range(count):
                        data[j*16]=(data[j*16] | 1) << (j%8) & 255
                yield from textured(header+data)
                yield from textured(header+data[:-1])
        return
    if args.stage=="animated":
        yield seeds[0]
        draco=base64.b64decode(seeds[4])
        assert b'"NORMAL":2,"POSITION":0' in draco
        damaged=bytearray(draco)
        damaged[damaged.index(b"DRACO")+30]^=32
        yield base64.b64encode(damaged)
        yield base64.b64encode(draco.replace(b'"NORMAL":2,"POSITION":0',b'"NORMAL":2,"POSITION":2'))
        for mode in ("STEP","LINEAR","CUBICSPLINE"):
            for count in (1,2,4,6):
                for normals in (False,True):
                    case=json.loads(base64.b64decode(seeds[2]))
                    primitive=case["meshes"][0]["primitives"][0]
                    if normals:
                        primitive["attributes"]["NORMAL"]=0
                    primitive["targets"]=[dict(POSITION=0,NORMAL=0)]*count
                    def scalars(numbers):
                        data=struct.pack("<"+"f"*len(numbers),*numbers)
                        case["buffers"].append(dict(byteLength=len(data),uri="data:application/octet-stream;base64,"+base64.b64encode(data).decode()))
                        case["bufferViews"].append(dict(buffer=len(case["buffers"])-1,byteLength=len(data)))
                        case["accessors"].append(dict(bufferView=len(case["bufferViews"])-1,componentType=5126,count=len(numbers),type="SCALAR"))
                        return len(case["accessors"])-1
                    sam=dict(input=scalars([0,0.33,1]),output=scalars([i*0.125-1.3 for i in range(count*(9 if mode=="CUBICSPLINE" else 3))]),interpolation=mode)
                    case["animations"]=[dict(samplers=[sam],channels=[dict(sampler=0,target=dict(node=1,path="weights"))])]
                    for w in ([],[0.5],[10,0,0.8],[-1001]):
                        case["nodes"][1]["weights"]=w
                        yield base64.b64encode(json.dumps(case).encode())
        return
    if args.stage=="static":
        for seed in (1,2,3,5):
            yield seeds[seed]
        glb=base64.b64decode(seeds[5])
        size=struct.unpack_from("<I",glb,12)[0]
        painted=json.loads(glb[20:20+size])
        for normal in (None,0,1):
            for shade in (None,0,1):
                for gloss in (None,0,1):
                    for strength in (0,0.625,1):
                        material={"pbrMetallicRoughness":{}}
                        painted["materials"][0]=material
                        if normal is not None:
                            material["normalTexture"]=dict(index=normal,scale=0.33)
                        if shade is not None:
                            material["occlusionTexture"]=dict(index=shade,strength=strength)
                        if gloss is not None:
                            material["pbrMetallicRoughness"]["metallicRoughnessTexture"]=dict(index=gloss)
                        yield base64.b64encode(json.dumps(painted).encode())
        case=json.loads(base64.b64decode(seeds[2]))
        for i in range(100):
            case["nodes"][0]["rotation"]=[i*0.136,0.1,1.1,-1]
            case["nodes"][1]["translation"]=[i,-2.1,4]
            case["nodes"][1]["scale"]=[i/14,-i/19,1]
            case["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"]=[i/100,0.3,0.8,1]
            yield base64.b64encode(json.dumps(case).encode())
        for mode in range(8):
            for attr in ("POSITION","NORMAL","TEXCOORD_0","_CARD","COLOR_0"):
                for n in (0,1,2,3):
                    case=json.loads(base64.b64decode(seeds[2]))
                    primitive=case["meshes"][0]["primitives"][0]
                    primitive["mode"]=mode
                    primitive["attributes"][attr]=n
                    yield base64.b64encode(json.dumps(case).encode())
        return
    yield from seeds
    if args.stage=="payload":
        return
    if args.stage=="scene":
        def encoded(**fields):
            return base64.b64encode(json.dumps(dict(asset=dict(version="2.0"),**fields)).encode())
        for n in (0,1,2,255,256,257,258,1024):
            nodes = [dict(children=[i+1]) for i in range(n)]+[{}]
            yield encoded(nodes=nodes)
            nodes[-1]=dict(children=[0])
            yield encoded(nodes=nodes)
        for field in ("translation","scale","rotation","matrix","weights","children","skin","mesh"):
            for value in (False,None,-1,1,[],[2],[1,2,3],[0,0,0,0],[1e39]*3):
                yield encoded(nodes=[{field:value}])
        for i in range(64):
            node=dict(scale=[0.2,1.2,-3],translation=[1.25,1e-4,0],rotation=[i/84,1/3,-0.257,0.5],name="\x07x/名前")
            yield encoded(nodes=[dict(children=[1],**node),node])
            yield encoded(nodes=[dict(matrix=[1,0,0,0,0,0.2,i/84,0,0,-0.3,1,0,4,5,6,1])])
        return
    for typ in (5120,5121,5122,5123,5124,5125,5126):
        for shape in ("SCALAR","VEC2","VEC3","VEC4","MAT2","MAT3","MAT4"):
            for stride in (0,4,8,12,16,64):
                for normalized in (True,False):
                    b = bytes(range(256))
                    view = dict(buffer=0,byteLength=len(b))
                    if stride:
                        view["byteStride"] = stride
                    a = dict(bufferView=0,componentType=typ,type=shape,count=4,normalized=normalized)
                    value = dict(asset=dict(version="2.0"),buffers=[dict(byteLength=len(b),uri="data:;base64,"+base64.b64encode(b).decode())],bufferViews=[view],accessors=[a])
                    for index in (None,0,2,3,4,250):
                        if index is not None:
                            a["sparse"] = dict(count=2,indices=dict(bufferView=0,componentType=5121,byteOffset=index),values=dict(bufferView=0,byteOffset=5))
                        yield base64.b64encode(json.dumps(value).encode())

batch = []
for row in fixtures():
    batch.append(row)
    if len(batch)==64:
        compare(batch)
        batch = []
if batch:
    compare(batch)
start = last = time.monotonic()
index = args.first
while args.stage not in ("static","animated","textures"):
    count = 32
    if args.seconds is None:
        count = min(count,args.first+args.iterations-index)
        if count<=0:
            break
    elif time.monotonic()-start>=args.seconds:
        break
    rows = subprocess.check_output([swift,str(args.seed),str(index),str(count)]).splitlines()
    if len(rows)!=count:
        raise RuntimeError("incomplete generator batch")
    compare(rows)
    index += count
    now = time.monotonic()
    if now-last>=60:
        print(f"{now-start:.1f}s next {index}, {compared} comparisons",flush=True)
        last = now
print(f"{time.monotonic()-start:.1f}s seed {args.seed} iterations [{args.first}, {index})")
print(f"{compared} comparisons, {accepted} decoded, {compared-accepted} refused, zero differences")
