use super::mesh_words;
use loom_terrain_particles::Mesh;
use loom_terrain_particles::primitives::{Primitive, VoxelModel};

pub(crate) fn words(op: u32, input: &[u32], samples: &[f32]) -> Option<Vec<u32>> {
    if !samples.is_empty() {
        return None;
    }
    let primitive = match (op, input) {
        (100, []) => Primitive::Box,
        (101, []) => Primitive::Card,
        (102, [cells]) => Primitive::CardGrid {
            cells: isize::try_from(*cells).unwrap_or(isize::MAX),
        },
        (103, []) => Primitive::Plane,
        (104, [segments, rings]) => Primitive::Sphere {
            segments: isize::try_from(*segments).ok()?,
            rings: isize::try_from(*rings).ok()?,
        },
        (105, [segments]) => Primitive::Cylinder {
            segments: isize::try_from(*segments).ok()?,
        },
        _ => return None,
    };
    let mut mesh = Mesh::default();
    primitive.build(&mut mesh).ok()?;
    mesh_words(&mesh)
}

pub(crate) fn voxel_model(input: &[u32], bytes: &[u8]) -> Option<Vec<u32>> {
    let [sx, sy, sz, scale, palette @ ..] = input else {
        return None;
    };
    let model = VoxelModel::decode(
        [*sx as usize, *sy as usize, *sz as usize],
        palette,
        bytes,
        f32::from_bits(*scale),
    )?;
    let mut output = Vec::with_capacity(1 + palette.len() + model.cells().len().div_ceil(4));
    output.push(model.scale().to_bits());
    output.extend_from_slice(model.palette());
    output.extend(model.cells().chunks(4).map(|chunk| {
        let mut bytes = [0; 4];
        bytes[..chunk.len()].copy_from_slice(chunk);
        u32::from_le_bytes(bytes)
    }));
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::{Mesh, Primitive, mesh_words, voxel_model, words};

    #[test]
    fn primitives_match_the_mesh_wire_format() {
        for (op, input, primitive) in [
            (100, [].as_slice(), Primitive::Box),
            (101, [].as_slice(), Primitive::Card),
            (102, &[0], Primitive::CardGrid { cells: 1 }),
            (103, &[], Primitive::Plane),
            (
                104,
                &[4, 2],
                Primitive::Sphere {
                    segments: 4,
                    rings: 2,
                },
            ),
            (105, &[256], Primitive::Cylinder { segments: 256 }),
        ] {
            let mut mesh = Mesh::default();
            primitive.build(&mut mesh).expect("primitive mesh");
            let output = words(op, input, &[]).expect("mesh output");
            assert_eq!(Some(output), mesh_words(&mesh));
        }
        assert!(words(100, &[0], &[]).is_none());
        assert!(words(104, &[24], &[]).is_none());
        assert!(words(105, &[24], &[1.0]).is_none());
        assert_eq!(words(105, &[2], &[]), mesh_words(&Mesh::default()));
    }

    #[test]
    fn primitives_voxel_model_preserves_palette_scale_and_partial_cell_words() {
        let input = [5, 1, 1, f32::NAN.to_bits(), 0, 0x8912_3456, 0x0080_0201];
        assert_eq!(
            voxel_model(&input, b"A2BCB2"),
            Some(vec![
                (1.0_f32 / 16.0).to_bits(),
                0xff00_0000,
                0xff56_3412,
                0xff01_0280,
                0x0201_0100,
                1,
            ]),
        );
        assert!(voxel_model(&input, b"5D").is_none());
        assert!(voxel_model(&input, b"6B").is_none());
        assert!(voxel_model(&input, b"4B").is_none());
        assert!(voxel_model(&[1, 1, 1], b"B").is_none());
    }
}
