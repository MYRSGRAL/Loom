use super::{CompareRng, CompareWriter};
use loom_terrain_particles::Mesh;
use loom_terrain_particles::primitives::{Primitive, VoxelModel};
use std::io::{self, Write};

type VoxelCase<'a> = (&'a str, [usize; 3], &'a [u32], &'a [u8], f32);

pub(super) fn write(
    writer: &mut CompareWriter<impl Write>,
    rng: &mut CompareRng,
) -> io::Result<()> {
    let mut mesh = Mesh::default();
    let shapes = [
        ("box", Primitive::Box),
        ("card", Primitive::Card),
        ("plane", Primitive::Plane),
        ("grid-min", Primitive::CardGrid { cells: isize::MIN }),
        ("grid-small", Primitive::CardGrid { cells: 2 }),
        ("grid-default", Primitive::CardGrid { cells: 40 }),
        ("grid-max", Primitive::CardGrid { cells: 128 }),
        ("grid-clamped", Primitive::CardGrid { cells: isize::MAX }),
        (
            "sphere-default",
            Primitive::Sphere {
                segments: 24,
                rings: 16,
            },
        ),
        (
            "sphere-min",
            Primitive::Sphere {
                segments: 3,
                rings: 2,
            },
        ),
        (
            "sphere-seam",
            Primitive::Sphere {
                segments: 4,
                rings: 2,
            },
        ),
        (
            "sphere-max",
            Primitive::Sphere {
                segments: 256,
                rings: 256,
            },
        ),
        (
            "sphere-segments-low",
            Primitive::Sphere {
                segments: 2,
                rings: 2,
            },
        ),
        (
            "sphere-segments-high",
            Primitive::Sphere {
                segments: 257,
                rings: 2,
            },
        ),
        (
            "sphere-rings-low",
            Primitive::Sphere {
                segments: 3,
                rings: 1,
            },
        ),
        (
            "sphere-rings-high",
            Primitive::Sphere {
                segments: 3,
                rings: 257,
            },
        ),
        ("cylinder-default", Primitive::Cylinder { segments: 24 }),
        ("cylinder-min", Primitive::Cylinder { segments: 3 }),
        ("cylinder-seam", Primitive::Cylinder { segments: 4 }),
        ("cylinder-max", Primitive::Cylinder { segments: 256 }),
        ("cylinder-empty-low", Primitive::Cylinder { segments: 2 }),
        ("cylinder-empty-high", Primitive::Cylinder { segments: 257 }),
    ];
    for (name, shape) in shapes {
        write_mesh(writer, name, shape, &mut mesh)?;
    }

    let palette = [0, 0x89ab_cdef, 0x0012_3456];
    let full_palette =
        std::array::from_fn::<_, 64, _>(|index| (index as u32).wrapping_mul(0x9e37_79b1));
    let voxel_cases: &[VoxelCase<'_>] = &[
        ("voxels-plain", [2, 1, 2], &palette, b"ABAB", 1.0),
        ("voxels-rle", [2, 2, 2], &palette, b"0A2B3CBA", f32::NAN),
        ("voxels-transparent", [1, 1, 1], &palette[..1], b"A", 0.0),
        ("voxels-dangling-run", [1, 1, 1], &palette, b"B2", 100.0),
        ("voxels-short", [1, 1, 2], &palette, b"B", 1.0),
        ("voxels-empty", [1, 1, 1], &palette, b"", 1.0),
        ("voxels-run-too-long", [1, 1, 1], &palette, b"2B", 1.0),
        (
            "voxels-saturated-run",
            [4, 1, 1],
            &palette,
            b"9999999999999999999999999999999B",
            1.0,
        ),
        (
            "voxels-byte-limit",
            [1, 1, 1],
            &palette,
            b"0000001B",
            f32::from_bits(1),
        ),
        (
            "voxels-too-many-bytes",
            [1, 1, 1],
            &palette,
            b"00000001B",
            1.0,
        ),
        ("voxels-max-grid", [64, 64, 64], &palette, b"262144B", 101.0),
        ("voxels-zero-size", [1, 0, 1], &palette, b"B", 1.0),
        ("voxels-side-too-long", [65, 1, 1], &palette, b"65B", 1.0),
        ("voxels-empty-palette", [1, 1, 1], &[], b"A", 1.0),
        ("voxels-too-many-colors", [1, 1, 1], &[0; 65], b"A", 1.0),
        (
            "voxels-last-palette-code",
            [2, 1, 1],
            &full_palette,
            b"2\x7f",
            f32::INFINITY,
        ),
        (
            "voxels-punctuation-code",
            [1, 1, 1],
            &full_palette,
            b"[",
            -1.0,
        ),
        ("voxels-index-too-large", [1, 1, 1], &palette, b"D", 1.0),
        ("voxels-space", [2, 1, 1], &palette, b"A B", 1.0),
        (
            "voxels-non-ascii",
            [1, 1, 1],
            &full_palette,
            "é".as_bytes(),
            1.0,
        ),
        (
            "voxels-invalid-utf8",
            [1, 1, 1],
            &full_palette,
            b"\x80",
            1.0,
        ),
        (
            "voxels-negative-zero-scale",
            [1, 1, 1],
            &palette,
            b"C",
            -0.0,
        ),
        (
            "voxels-negative-infinite-scale",
            [1, 1, 1],
            &palette,
            b"C",
            f32::NEG_INFINITY,
        ),
    ];
    for &(name, size, palette, grid, scale) in voxel_cases {
        write_voxels(
            writer,
            name,
            VoxelModel::decode(size, palette, grid, scale).as_ref(),
        )?;
    }
    let raw = VoxelModel::from_cells([1, 2, 2], vec![63, 1, 0, 32], full_palette.to_vec(), 0.25);
    write_voxels(writer, "voxels-raw", Some(&raw))?;
    let invalid = VoxelModel::from_cells([1, 1, 1], vec![64], full_palette.to_vec(), 1.0);
    write_voxels(writer, "voxels-raw-invalid", Some(&invalid))?;

    for case in 0..16 {
        let segments = (3 + rng.next_u32() % 254) as isize;
        let rings = (2 + rng.next_u32() % 31) as isize;
        let cells = (rng.next_u32() % 29) as isize - 3;
        write_mesh(
            writer,
            &format!("random-{case}.sphere"),
            Primitive::Sphere { segments, rings },
            &mut mesh,
        )?;
        write_mesh(
            writer,
            &format!("random-{case}.cylinder"),
            Primitive::Cylinder { segments },
            &mut mesh,
        )?;
        write_mesh(
            writer,
            &format!("random-{case}.grid"),
            Primitive::CardGrid { cells },
            &mut mesh,
        )?;

        let size = std::array::from_fn(|_| (1 + rng.next_u32() % 8) as usize);
        let palette = std::array::from_fn::<_, 64, _>(|_| rng.next_u32());
        let scale = rng.unit_f32() * 120.0;
        let mut grid = String::new();
        let mut remaining = size.into_iter().product::<usize>();
        while remaining != 0 {
            let run = ((1 + rng.next_u32() % 12) as usize).min(remaining);
            let code = b'A' + (rng.next_u32() % 63) as u8;
            if run > 1 {
                grid.push_str(&run.to_string());
            }
            grid.push(char::from(code));
            remaining -= run;
        }
        write_voxels(
            writer,
            &format!("random-{case}.voxels"),
            VoxelModel::decode(size, &palette, grid.as_bytes(), scale).as_ref(),
        )?;
    }
    Ok(())
}

fn write_mesh(
    writer: &mut CompareWriter<impl Write>,
    name: &str,
    shape: Primitive,
    mesh: &mut Mesh,
) -> io::Result<()> {
    shape.build(mesh).map_err(io::Error::other)?;
    writer.mesh(name, mesh)?;
    writer.word(&format!("{name}.triangles"), mesh.triangles() as u32)?;
    writer.word(
        &format!("{name}.valid"),
        u32::from(mesh.is_valid_for_upload()),
    )
}

fn write_voxels(
    writer: &mut CompareWriter<impl Write>,
    name: &str,
    model: Option<&VoxelModel>,
) -> io::Result<()> {
    writer.word(&format!("{name}.present"), u32::from(model.is_some()))?;
    let Some(model) = model else {
        return Ok(());
    };
    let [sx, sy, sz] = model.size().map(|side| side as isize);
    let probes = [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [0, 0, 1],
        [sx - 1, sy - 1, sz - 1],
        [-1, 0, 0],
        [0, -1, 0],
        [0, 0, -1],
        [sx, 0, 0],
        [0, sy, 0],
        [0, 0, sz],
    ];
    writer.words(&format!("{name}.size"), [sx as u32, sy as u32, sz as u32])?;
    writer.words(
        &format!("{name}.cells"),
        model.cells().iter().copied().map(u32::from),
    )?;
    writer.words(&format!("{name}.palette"), model.palette().iter().copied())?;
    writer.floats(&format!("{name}.scale"), [model.scale()])?;
    writer.words(
        &format!("{name}.probes"),
        probes.map(|[x, y, z]| u32::from(model.at(x, y, z))),
    )
}
