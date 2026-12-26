#![forbid(unsafe_code)]

use loom_terrain_particles::Mesh;

mod particles;
pub(crate) mod primitives;
pub(crate) mod rig;
pub(crate) mod rules;
pub(crate) mod terrain;

fn together<T: Send>(first: impl FnOnce() -> T, mut second: impl FnMut() -> T + Send) -> (T, T) {
    let (a, b) = std::thread::scope(|scope| {
        let task = std::thread::Builder::new().spawn_scoped(scope, &mut second);
        (first(), task.ok().map(|worker| worker.join()))
    });
    let b = match b {
        Some(Ok(value)) => value,
        Some(Err(panic)) => std::panic::resume_unwind(panic),
        None => second(),
    };
    (a, b)
}

pub(crate) fn fill(op: u32, input: &[u32], samples: &[f32], output: &mut [u32]) -> bool {
    match op {
        0..100 => terrain::fill(op, input, samples, output),
        200..300 => particles::fill(op, input, samples, output),
        300..400 => rig::fill(op, input, samples, output),
        _ => false,
    }
}

pub(crate) fn words(
    op: u32,
    input: Option<&[u32]>,
    samples: Option<&[f32]>,
    original: Option<&[f32]>,
) -> crate::LoomBridgeAnswer {
    crate::bytes(|| {
        let (input, samples, original) = (input?, samples?, original?);
        let words = match op {
            0..100 => terrain::words(op, input, samples, original),
            100..200 if original.is_empty() => primitives::words(op, input, samples),
            _ => None,
        }?;
        to_bytes(words)
    })
}

pub(crate) fn voxels(input: Option<&[u32]>, bytes: Option<&[u8]>) -> crate::LoomBridgeAnswer {
    crate::bytes(|| to_bytes(primitives::voxel_model(input?, bytes?)?))
}

fn to_bytes(words: Vec<u32>) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(words.len().checked_mul(4)?).ok()?;
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    Some(bytes)
}

pub(crate) fn make(op: u32, input: Option<&[u32]>) -> crate::LoomBridgeAnswer {
    match input {
        Some(words) => rig::make(op, words),
        None => crate::LoomBridgeAnswer {
            id: 0,
            length: 0,
            state: crate::REFUSED,
        },
    }
}

fn mesh_words(mesh: &Mesh) -> Option<Vec<u32>> {
    let vertices = u32::try_from(mesh.vertices.len()).ok()?;
    let indices = u32::try_from(mesh.indices.len()).ok()?;
    let length = mesh
        .vertices
        .len()
        .checked_mul(5)?
        .checked_add(mesh.indices.len())?
        .checked_add(8)?;
    let mut words = Vec::new();
    words.try_reserve_exact(length).ok()?;
    words.extend([vertices, indices]);
    words.extend(mesh.lo.map(f32::to_bits));
    words.extend(mesh.hi.map(f32::to_bits));
    for vertex in &mesh.vertices {
        words.extend(vertex.position.map(f32::to_bits));
        words.extend([vertex.normal, vertex.color]);
    }
    words.extend_from_slice(&mesh.indices);
    Some(words)
}
