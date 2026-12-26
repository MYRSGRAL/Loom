#![forbid(unsafe_code)]
use loom_gltf::{Error, Options, Result, read_buffers};
use loom_model_payload::Limits;
use std::io::{self, BufRead, Write};

fn evaluate(data: &[u8], options: Options) -> Result<Vec<u8>> {
    let mut store = read_buffers(data, options, None)?;
    let mut out = Vec::new();
    let mut word = |n: u32| out.extend(n.to_le_bytes());
    word(store.view_count() as u32);
    word(store.accessors().len() as u32);
    let mut room = 65536;
    for i in 0..store.accessors().len() {
        let a = store.accessors()[i];
        word(a.count() as u32);
        if a.count() > room / a.components() {
            continue;
        }
        room -= a.count() * a.components();
        for f in store.floats(i, &[a.element()], "comparison")?.iter() {
            word(f.to_bits())
        }
        if a.unsigned() {
            for n in store.uints(i, &[a.element()], "comparison")? {
                word(n)
            }
        }
    }
    Ok(out)
}
fn scene(data: &[u8], options: Options) -> Result<Vec<u8>> {
    let scene = loom_gltf::read_scene(data, options, None)?;
    let mut out = Vec::new();
    fn word(out: &mut Vec<u8>, n: usize) {
        out.extend((n as u32).to_le_bytes())
    }
    word(&mut out, scene.nodes.len());
    for i in scene.order {
        let n = &scene.nodes[i];
        for value in [
            i,
            n.parent.unwrap_or(usize::MAX),
            n.active as usize,
            n.hidden as usize,
            n.mesh.unwrap_or(usize::MAX),
            n.skin.unwrap_or(usize::MAX),
            n.instances.as_ref().map_or(0, |m| m.count),
            n.name.len(),
        ] {
            word(&mut out, value);
        }
        out.extend(n.name.as_bytes());
        for value in n
            .translation
            .into_iter()
            .chain(n.rotation)
            .chain(n.scale)
            .chain(n.global.into_iter().flatten())
        {
            out.extend(value.to_le_bytes())
        }
    }
    word(&mut out, scene.skins.len());
    for skin in scene.skins {
        word(&mut out, skin.joints.len());
        for (i, m) in skin.joints.into_iter().zip(skin.inverse_bind) {
            word(&mut out, i);
            for n in m.into_iter().flatten() {
                out.extend(n.to_le_bytes())
            }
        }
    }
    Ok(out)
}
fn main() -> io::Result<()> {
    let evaluate: fn(&[u8], Options) -> Result<Vec<u8>> = match std::env::args().nth(1).as_deref() {
        Some("scene") => scene,
        Some("textures") | Some("animated") | Some("static") | Some("payload") => {
            |data, options| loom_gltf::encoded_payload(data, options, None)
        }
        _ => evaluate,
    };
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let data =
            loom_wire_bytes::decode_base64(line?.as_bytes()).ok_or(io::ErrorKind::InvalidData)?;
        for limits in [Limits::UNTRUSTED, Limits::PLUGIN, Limits::STANDARD] {
            let (tag, body) = match evaluate(&data, limits.into()) {
                Ok(v) => (0u8, v),
                Err(Error::NotGltf) => (1, Vec::new()),
                Err(Error::Malformed(s)) => (2, s.into_bytes()),
                Err(Error::LimitExceeded(s)) => (3, s.into_bytes()),
                Err(Error::Unsupported(s)) => (4, s.into_bytes()),
            };
            stdout.write_all(&[tag])?;
            stdout.write_all(&(body.len() as u64).to_le_bytes())?;
            stdout.write_all(&body)?;
        }
    }
    stdout.flush()
}
