use crate::{Error, Mesh, Vertex};

const WHITE: u32 = u32::MAX;
const SWIFT_PI: f32 = std::f32::consts::PI.next_down();
const MAX_SEGMENTS: isize = 256;
const MAX_RINGS: isize = 256;
const MAX_CARD_CELLS: isize = 128;
const MAX_PALETTE: usize = 64;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Primitive {
    Box,
    Card,
    CardGrid { cells: isize },
    Plane,
    Sphere { segments: isize, rings: isize },
    Cylinder { segments: isize },
}

impl Primitive {
    pub fn build(&self, out: &mut Mesh) -> Result<(), Error> {
        out.vertices.clear();
        out.indices.clear();
        out.lo = [0.0; 3];
        out.hi = [0.0; 3];
        match *self {
            Self::Box => build_box(out)?,
            Self::Card => {
                reserve_quads(out, 1);
                card_quad(out, -0.5, 0.5, -0.5, 0.5)?;
            }
            Self::CardGrid { cells } => {
                build_card_grid(cells.clamp(1, MAX_CARD_CELLS) as usize, out)?
            }
            Self::Plane => {
                reserve_quads(out, 1);
                out.quad(
                    [
                        [-0.5, 0.0, 0.5],
                        [0.5, 0.0, 0.5],
                        [0.5, 0.0, -0.5],
                        [-0.5, 0.0, -0.5],
                    ],
                    [0.0, 1.0, 0.0],
                    [WHITE; 4],
                    false,
                )?;
            }
            Self::Sphere { segments, rings }
                if (3..=MAX_SEGMENTS).contains(&segments) && (2..=MAX_RINGS).contains(&rings) =>
            {
                build_sphere(segments as u32, rings as u32, out);
            }
            Self::Cylinder { segments } if (3..=MAX_SEGMENTS).contains(&segments) => {
                build_cylinder(segments as u32, out);
            }
            Self::Sphere { .. } | Self::Cylinder { .. } => {}
        }
        out.compute_bounds();
        Ok(())
    }
}

fn reserve_quads(out: &mut Mesh, quads: usize) {
    out.vertices.reserve(quads * 4);
    out.indices.reserve(quads * 6);
}

fn build_box(out: &mut Mesh) -> Result<(), Error> {
    let faces = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    reserve_quads(out, faces.len());
    for (normal, u, v) in faces {
        let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|(x, y)| {
            std::array::from_fn(|axis| normal[axis] * 0.5 + u[axis] * x + v[axis] * y)
        });
        out.quad(corners, normal, [WHITE; 4], false)?;
    }
    Ok(())
}

fn card_quad(out: &mut Mesh, x0: f32, x1: f32, y0: f32, y1: f32) -> Result<(), Error> {
    out.quad(
        [[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]],
        [0.0, 0.0, 1.0],
        [WHITE; 4],
        false,
    )
}

fn build_card_grid(cells: usize, out: &mut Mesh) -> Result<(), Error> {
    reserve_quads(out, cells * cells);
    let step = 1.0 / cells as f32;
    for row in 0..cells {
        let y0 = -0.5 + row as f32 * step;
        let y1 = y0 + step;
        for column in 0..cells {
            let x0 = -0.5 + column as f32 * step;
            card_quad(out, x0, x0 + step, y0, y1)?;
        }
    }
    Ok(())
}

fn build_sphere(segments: u32, rings: u32, out: &mut Mesh) {
    let row = segments + 1;
    out.vertices.reserve((row * (rings + 1)) as usize);
    out.indices.reserve((rings * segments * 6) as usize);
    let mut angles = [(0.0, 0.0); MAX_SEGMENTS as usize + 1];
    let angles = &mut angles[..row as usize];
    for (segment, angle) in angles.iter_mut().enumerate() {
        *angle = (segment as f32 / segments as f32 * 2.0 * SWIFT_PI).sin_cos();
    }
    for ring in 0..=rings {
        let (sin_phi, cos_phi) = (ring as f32 / rings as f32 * SWIFT_PI).sin_cos();
        out.vertices
            .extend(angles.iter().map(|&(sin_theta, cos_theta)| {
                let normal = [sin_phi * cos_theta, cos_phi, sin_phi * sin_theta];
                Vertex::new(normal.map(|value| value * 0.5), normal, WHITE)
            }));
    }
    for ring in 0..rings {
        for segment in 0..segments {
            let a = ring * row + segment;
            let b = a + row;
            out.indices.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
    }
}

fn build_cylinder(segments: u32, out: &mut Mesh) {
    let side_count = (segments + 1) * 2;
    out.vertices.reserve((side_count * 2 + 2) as usize);
    out.indices.reserve((segments * 12) as usize);
    for segment in 0..=segments {
        let (sin_theta, cos_theta) = (segment as f32 / segments as f32 * 2.0 * SWIFT_PI).sin_cos();
        let normal = Vertex::pack_normal([cos_theta, 0.0, sin_theta]);
        let x = cos_theta * 0.5;
        let z = sin_theta * 0.5;
        out.vertices.extend([
            Vertex::from_packed([x, -0.5, z], normal, WHITE),
            Vertex::from_packed([x, 0.5, z], normal, WHITE),
        ]);
    }
    for segment in 0..segments {
        let a = segment * 2;
        out.indices.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
    }
    for (y, [first, second]) in [(0.5, [2, 1]), (-0.5, [1, 2])] {
        let center = out.vertices.len() as u32;
        let normal = Vertex::pack_normal([0.0, y * 2.0, 0.0]);
        out.vertices
            .push(Vertex::from_packed([0.0, y, 0.0], normal, WHITE));
        for index in (0..side_count as usize).step_by(2) {
            let [x, _, z] = out.vertices[index].position;
            out.vertices
                .push(Vertex::from_packed([x, y, z], normal, WHITE));
        }
        for segment in 0..segments {
            let edge = center + segment;
            out.indices.extend([center, edge + first, edge + second]);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoxelModel {
    size: [usize; 3],
    cells: Vec<u8>,
    palette: Vec<u32>,
    scale: f32,
}

impl VoxelModel {
    pub const MAX_SIDE: usize = 64;

    pub fn decode(size: [usize; 3], palette: &[u32], grid: &[u8], scale: f32) -> Option<Self> {
        let total = Self::cell_count(size)?;
        if !(1..=MAX_PALETTE).contains(&palette.len()) || grid.len() > total * 8 {
            return None;
        }
        let mut cells = Vec::with_capacity(total);
        let mut run = 0;
        for &symbol in grid {
            match symbol {
                b'0'..=b'9' => {
                    run = (run * 10 + usize::from(symbol - b'0')).min(total + 1);
                }
                b'A'..=0x7f => {
                    let index = symbol - b'A';
                    let end = cells.len() + run.max(1);
                    if usize::from(index) >= palette.len() || end > total {
                        return None;
                    }
                    cells.resize(end, index);
                    run = 0;
                }
                _ => return None,
            }
        }
        if cells.len() != total {
            return None;
        }
        let palette = palette
            .iter()
            .map(|color| color.swap_bytes() >> 8 | 0xff00_0000)
            .collect();
        Some(Self {
            size,
            cells,
            palette,
            scale: Self::valid_scale(scale),
        })
    }

    pub fn from_cells(size: [usize; 3], cells: Vec<u8>, palette: Vec<u32>, scale: f32) -> Self {
        if Self::cell_count(size) != Some(cells.len())
            || !(1..=MAX_PALETTE).contains(&palette.len())
            || cells.iter().any(|&cell| usize::from(cell) >= palette.len())
        {
            return Self {
                size: [0; 3],
                cells: Vec::new(),
                palette: Vec::new(),
                scale: 1.0,
            };
        }
        Self {
            size,
            cells,
            palette,
            scale: Self::valid_scale(scale),
        }
    }

    pub fn size(&self) -> [usize; 3] {
        self.size
    }

    pub fn cells(&self) -> &[u8] {
        &self.cells
    }

    pub fn palette(&self) -> &[u32] {
        &self.palette
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn at(&self, x: isize, y: isize, z: isize) -> u8 {
        let [sx, sy, sz] = self.size;
        let (x, y, z) = (x as usize, y as usize, z as usize);
        if x < sx && y < sy && z < sz {
            self.cells[x + sx * (z + sz * y)]
        } else {
            0
        }
    }

    fn cell_count(size: [usize; 3]) -> Option<usize> {
        size.into_iter()
            .all(|side| (1..=Self::MAX_SIDE).contains(&side))
            .then(|| size.into_iter().product())
    }

    fn valid_scale(scale: f32) -> f32 {
        if scale > 0.0 && scale <= 100.0 {
            scale
        } else {
            1.0 / 16.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Error, Mesh, Primitive, VoxelModel};

    #[test]
    fn primitives_card_grid_preserves_order_and_reuses_allocation() -> Result<(), Error> {
        let mut out = Mesh::default();
        Primitive::CardGrid { cells: isize::MAX }.build(&mut out)?;
        assert_eq!(out.vertices.len(), 128 * 128 * 4);
        assert_eq!(out.triangles(), 128 * 128 * 2);
        let capacities = (out.vertices.capacity(), out.indices.capacity());

        Primitive::CardGrid { cells: 2 }.build(&mut out)?;
        assert_eq!(out.vertices[4].position, [0.0, -0.5, 0.0]);
        assert_eq!(out.vertices[8].position, [-0.5, 0.0, 0.0]);
        assert_eq!(&out.indices[..12], &[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
        assert_eq!(out.lo, [-0.5, -0.5, 0.0]);
        assert_eq!(out.hi, [0.5, 0.5, 0.0]);

        Primitive::CardGrid { cells: isize::MIN }.build(&mut out)?;
        let mut card = Mesh::default();
        Primitive::Card.build(&mut card)?;
        assert_eq!(out, card);
        assert_eq!(
            (out.vertices.capacity(), out.indices.capacity()),
            capacities
        );
        Ok(())
    }

    #[test]
    fn primitives_round_meshes_keep_seams_and_reset_on_invalid_parameters() -> Result<(), Error> {
        let mut out = Mesh::default();
        Primitive::Sphere {
            segments: 4,
            rings: 2,
        }
        .build(&mut out)?;
        assert_eq!(out.vertices.len(), 15);
        assert_eq!(out.triangles(), 16);
        assert_eq!(&out.indices[..6], &[0, 1, 5, 1, 6, 5]);
        assert!(out.vertices[9].position[2].abs() < 1e-6);

        Primitive::Cylinder { segments: 4 }.build(&mut out)?;
        assert_eq!(out.vertices.len(), 22);
        assert_eq!(out.triangles(), 16);
        assert_eq!(&out.indices[24..27], &[10, 12, 11]);
        assert_eq!(&out.indices[36..39], &[16, 17, 18]);
        assert_eq!(out.vertices[10].normal, 0x7f00);
        assert_eq!(out.vertices[16].normal, 0x8100);
        assert!(out.vertices[8].position[2].abs() < 1e-6);
        assert!(out.is_valid_for_upload());

        Primitive::Sphere {
            segments: 257,
            rings: 2,
        }
        .build(&mut out)?;
        assert_eq!(out, Mesh::default());
        Ok(())
    }

    #[test]
    fn primitives_voxels_preserve_cell_order_palette_and_scale() -> Result<(), &'static str> {
        let model = VoxelModel::decode(
            [2, 2, 2],
            &[0, 0x9912_3456, 0x0080_0201],
            b"0A2B3CBA",
            f32::NAN,
        )
        .ok_or("ожидалась сетка из восьми ячеек")?;
        assert_eq!(model.size(), [2, 2, 2]);
        assert_eq!(model.cells(), &[0, 1, 1, 2, 2, 2, 1, 0]);
        assert_eq!(model.palette(), &[0xff00_0000, 0xff56_3412, 0xff01_0280]);
        assert_eq!(model.scale(), 1.0 / 16.0);
        assert_eq!(
            (model.at(1, 0, 0), model.at(0, 1, 0), model.at(0, 0, 1)),
            (1, 2, 1)
        );
        assert_eq!((model.at(-1, 0, 0), model.at(2, 0, 0)), (0, 0));
        Ok(())
    }

    #[test]
    fn primitives_voxel_rle_validates_sizes_symbols_and_runs() -> Result<(), &'static str> {
        let palette = [0, 0x00ff_0000];
        for grid in [b"".as_slice(), b"C", b" A", b"2B", b"00000000B", b"\x80"] {
            assert!(VoxelModel::decode([1, 1, 1], &palette, grid, 1.0).is_none());
        }
        assert!(VoxelModel::decode([65, 1, 1], &palette, b"65B", 1.0).is_none());
        assert!(VoxelModel::decode([usize::MAX, 1, 1], &palette, b"B", 1.0).is_none());
        assert!(VoxelModel::decode([1, 1, 1], &[], b"A", 1.0).is_none());
        assert!(VoxelModel::decode([1, 1, 1], &[0; 65], b"A", 1.0).is_none());
        assert!(
            VoxelModel::decode(
                [4, 1, 1],
                &palette,
                b"9999999999999999999999999999999B",
                1.0
            )
            .is_none()
        );
        let model = VoxelModel::decode([1, 1, 1], &palette, b"B2", 100.0)
            .ok_or("ожидалась заполненная сетка")?;
        assert_eq!(model.cells(), &[1]);
        assert_eq!(model.scale(), 100.0);
        Ok(())
    }

    #[test]
    fn primitives_raw_voxels_preserve_palette_and_reject_invalid_cells() {
        let palette = (0..64).map(|value| value | 0x1234_5600).collect::<Vec<_>>();
        let model = VoxelModel::from_cells([1, 1, 1], vec![63], palette, 0.0);
        assert_eq!(model.at(0, 0, 0), 63);
        assert_eq!(model.palette()[63], 0x1234_563f);
        assert_eq!(model.scale(), 1.0 / 16.0);

        let model = VoxelModel::from_cells([1, 1, 1], vec![1], vec![0], 0.0);
        assert_eq!(model.size(), [0; 3]);
        assert!(model.cells().is_empty());
        assert!(model.palette().is_empty());
        assert_eq!(model.scale(), 1.0);
        assert_eq!(model.at(0, 0, 0), 0);
    }
}
