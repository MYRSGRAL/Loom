use super::{CompareRng, CompareWriter};
use loom_terrain_particles::Mesh;
use loom_terrain_particles::terrain::{Brush, ColorStop, Grid, GridParams, Noise, sculpt};
use loom_terrain_particles::tiles::{
    BlockEntry, FULL_INDICES, QUAD_INDICES, STRIP_INDICES, Tile, TileEntry, TileScratch,
    append_smooth_page,
};
use std::io::{self, Write};

const STOPS: [ColorStop; 5] = [
    ColorStop {
        height: 2.0,
        color: 0x0056_4c34,
    },
    ColorStop {
        height: 8.0,
        color: 0x0051_9379,
    },
    ColorStop {
        height: 14.0,
        color: 0x0038_6945,
    },
    ColorStop {
        height: 20.0,
        color: 0x006a_7078,
    },
    ColorStop {
        height: 26.0,
        color: 0x00d6_e3e5,
    },
];

const STEEP: u32 = 0x0060_6b79;

struct Case<'a> {
    name: &'a str,
    params: GridParams<'a>,
    heights: Vec<f32>,
}

fn entry(writer: &mut CompareWriter<impl Write>, name: &str, data: TileEntry) -> io::Result<()> {
    writer.floats(&format!("{name}.lo"), data.lo)?;
    writer.floats(&format!("{name}.hi"), data.hi)?;
    writer.words(
        &format!("{name}.layout"),
        [data.triangles as u32, data.offset],
    )
}

impl Case<'_> {
    fn write(
        mut self,
        writer: &mut CompareWriter<impl Write>,
        scratch: &mut TileScratch,
    ) -> io::Result<()> {
        writer.floats(
            &format!("{}.heights", self.name),
            self.heights.iter().copied(),
        )?;
        let grid = Grid::new(self.params, &self.heights).map_err(io::Error::other)?;
        let [ox, oz] = self.params.origin();
        let cell = self.params.cell;
        let (w, d) = (self.params.width as f32, self.params.depth as f32);
        for (index, [u, v]) in [
            [0.0, 0.0],
            [1.0, 1.0],
            [0.125, 0.0625],
            [0.75, 0.875],
            [0.5, 0.5],
            [1.125, 0.5],
            [-0.125, 0.5],
            [f32::INFINITY, 0.0],
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("{}.surface-{index}", self.name);
            if let Some(sample) = grid.surface(ox + u * w * cell, oz + v * d * cell) {
                writer.floats(
                    &name,
                    [
                        sample.height,
                        sample.normal[0],
                        sample.normal[1],
                        sample.normal[2],
                    ],
                )?;
            } else {
                writer.words(&name, [])?;
            }
        }
        let mut mesh = Mesh::default();
        let mut words = Vec::new();
        for chunk in 0..grid.chunk_count() {
            let tile = Tile::new(&grid, chunk).map_err(io::Error::other)?;
            let name = format!("{}.tile-{chunk}", self.name);
            let mut halo = Vec::new();
            for z in tile.z().start as i32 - 1..=tile.z().end as i32 + 1 {
                for x in tile.x().start as i32 - 1..=tile.x().end as i32 + 1 {
                    halo.extend(tile.halo_height(x, z));
                }
            }
            writer.floats(&format!("{name}.halo"), halo)?;
            tile.mesh(scratch, &mut mesh).map_err(io::Error::other)?;
            writer.mesh(&format!("{name}.mesh"), &mesh)?;
            words.clear();
            let data = if self.params.blocks {
                match tile
                    .block_entry(scratch, &mut words, &mut mesh)
                    .map_err(io::Error::other)?
                {
                    BlockEntry::Mesh(data) | BlockEntry::Packed(data) => data,
                }
            } else {
                tile.append_smooth(scratch, &mut words)
                    .map_err(io::Error::other)?
            };
            entry(writer, &format!("{name}.packed"), data)?;
            writer.words(&format!("{name}.words"), words.iter().copied())?;
        }
        let original = self.heights.clone();
        let mut dirty = Vec::new();
        let mut edits = Vec::new();
        let strokes = [
            ([0.0, 0.0], 1.5, 0.03125, false),
            ([0.125, 0.0], 2.5, -0.75, false),
            ([1.0, -0.25], 2.25, 1.25, true),
            ([ox, oz], 0.125, 4096.0, false),
            ([0.0, 0.0], 0.0, 0.625, false),
            ([100_000.0, -100_000.0], 1.5, 1.25, false),
        ]
        .into_iter()
        .map(|(center, radius, amount, transformed)| {
            let [x, z] = center;
            let (scale_x, scale_y, scale_z, shift_x, shift_z) = if transformed {
                (2.0, 0.5, 0.25, 0.25, 0.5)
            } else {
                (1.0, 1.0, 1.0, 0.0, 0.0)
            };
            Brush {
                center,
                radius,
                amount,
                scale_y,
                local_min: [
                    (x - radius - shift_x) / scale_x,
                    (z - radius - shift_z) / scale_z,
                ],
                local_max: [
                    (x + radius - shift_x) / scale_x,
                    (z + radius - shift_z) / scale_z,
                ],
                world_x: [scale_x, 0.0, 0.0, shift_x],
                world_z: [0.0, 0.0, scale_z, shift_z],
            }
        });
        let seam_strokes = (self.name == "seams")
            .then_some([
                Brush {
                    center: [0.0, -0.25],
                    radius: 2.25,
                    amount: 0.375,
                    scale_y: 0.5,
                    local_min: [-1.5, -4.0],
                    local_max: [0.75, 5.0],
                    world_x: [0.0, 0.0, -0.5, 0.25],
                    world_z: [2.0, 0.0, 0.0, 0.5],
                },
                Brush {
                    center: [4.8125, 11.375],
                    radius: 1.125,
                    amount: -0.625,
                    scale_y: 2.0,
                    local_min: [-2.0625, 9.75],
                    local_max: [1.3125, 12.0],
                    world_x: [1.0, 0.0, 0.5, -0.25],
                    world_z: [0.0, 0.0, 1.0, 0.5],
                },
            ])
            .into_iter()
            .flatten();
        for (index, brush) in strokes.chain(seam_strokes).enumerate() {
            sculpt(self.params, &mut self.heights, brush, &mut dirty).map_err(io::Error::other)?;
            let name = format!("{}.sculpt-{index}", self.name);
            writer.words(
                &format!("{name}.dirty"),
                dirty.iter().map(|&chunk| chunk as u32),
            )?;
            writer.floats(&format!("{name}.heights"), self.heights.iter().copied())?;
            let grid = Grid::new(self.params, &self.heights).map_err(io::Error::other)?;
            for &chunk in &dirty {
                let tile = Tile::new(&grid, chunk).map_err(io::Error::other)?;
                if tile.full_smooth() {
                    words.clear();
                    words.extend([101, 201]);
                    let data = tile
                        .append_smooth(scratch, &mut words)
                        .map_err(io::Error::other)?;
                    edits.clear();
                    edits.push(301);
                    tile.append_edit(&original, 0x4455, &words, data.offset as usize, &mut edits)
                        .map_err(io::Error::other)?;
                    writer.words(&format!("{name}.tile-{chunk}.edits"), edits.iter().copied())?;
                }
            }
        }
        Ok(())
    }
}

fn height_samples(noise: Noise, width: usize, depth: usize, cell: f32) -> io::Result<Vec<f32>> {
    let mut heights = vec![0.0; (width + 1) * (depth + 1)];
    noise
        .heights(width, depth, cell, &mut heights)
        .map_err(io::Error::other)?;
    Ok(heights)
}

fn params(
    width: usize,
    depth: usize,
    cell: f32,
    step: f32,
    blocks: bool,
    colors: bool,
) -> GridParams<'static> {
    GridParams {
        width,
        depth,
        cell,
        step,
        blocks,
        stops: if colors { &STOPS } else { &[] },
        steep: colors.then_some(STEEP),
    }
}

pub(super) fn write(
    writer: &mut CompareWriter<impl Write>,
    rng: &mut CompareRng,
) -> io::Result<()> {
    writer.words("index-full", FULL_INDICES)?;
    writer.words("index-strip", STRIP_INDICES.map(u32::from))?;
    writer.words("index-quad", QUAD_INDICES.map(u32::from))?;
    let mut scratch = TileScratch::default();
    let noise = Noise {
        seed: 93,
        amplitude: 28.0,
        scale: 37.0,
        octaves: 5,
    };
    for (index, noise) in [
        noise,
        Noise {
            seed: u32::MAX,
            amplitude: 1.0,
            scale: 0.01,
            octaves: 8,
        },
        Noise {
            seed: 0x8000_0000,
            amplitude: 1024.0,
            scale: 65_536.0,
            octaves: 1,
        },
        Noise {
            seed: 0,
            amplitude: 0.0,
            scale: 2.0,
            octaves: 4,
        },
    ]
    .into_iter()
    .enumerate()
    {
        let mut heights = Vec::new();
        for (x, z) in [
            (0.0, 0.0),
            (-1.25, 2.25),
            (16.5, -37.75),
            (1024.0, 512.0),
            (0.25, 0.125),
        ] {
            heights.push(noise.height(x, z).map_err(io::Error::other)?);
        }
        writer.floats(&format!("noise-{index}.point"), heights)?;
        let mut heights = vec![0.0; 7 * 10];
        for (start, end) in [(0, 1), (1, 4), (4, 10)] {
            noise
                .heights_rows(6, 9, 0.75, start..end, &mut heights[start * 7..end * 7])
                .map_err(io::Error::other)?;
        }
        writer.floats(&format!("noise-{index}.rows"), heights)?;
    }
    for (name, width, depth, cell, step, blocks, colors) in [
        ("flat-minimal", 1, 1, 100.0, 0.01, true, false),
        ("signed-zeros", 1, 1, 1.0, 0.5, false, false),
        ("thin-x", 1, 37, 0.3, 0.5, false, true),
        ("thin-z", 37, 1, 0.01, 0.3, true, true),
        ("plateau", 32, 32, 0.75, 0.5, true, true),
        ("seams", 65, 35, 0.75, 0.5, false, true),
        ("block-seams", 63, 67, 1.0, 0.5, true, true),
    ] {
        let params = params(width, depth, cell, step, blocks, colors);
        let heights = match name {
            "flat-minimal" => vec![1.0; 4],
            "signed-zeros" => vec![-0.0, 0.0, -0.0, 0.0],
            "plateau" => (0..(width + 1) * (depth + 1))
                .map(|index| {
                    if (7..25).contains(&(index % (width + 1)))
                        && (9..22).contains(&(index / (width + 1)))
                    {
                        5.0
                    } else {
                        3.0
                    }
                })
                .collect(),
            _ => height_samples(noise, width, depth, cell)?,
        };
        Case {
            name,
            params,
            heights,
        }
        .write(writer, &mut scratch)?;
    }
    for index in 0..12 {
        let width = 1 + (rng.next_u32() % 39) as usize;
        let depth = 1 + (rng.next_u32() % 36) as usize;
        let cell = 0.125 + rng.unit_f32() * 1.5;
        let step = 0.125 + rng.unit_f32();
        let heights = (0..(width + 1) * (depth + 1))
            .map(|_| {
                if index % 3 == 0 {
                    ((rng.next_u32() % 17) as f32 - 4.0) * 0.5
                } else {
                    rng.unit_f32() * 35.0 - 4.0
                }
            })
            .collect();
        let params = params(width, depth, cell, step, index % 2 == 0, index % 4 != 0);
        Case {
            name: &format!("random-{index}"),
            params,
            heights,
        }
        .write(writer, &mut scratch)?;
    }
    let heights = height_samples(noise, 512, 512, 0.75)?;
    writer.floats("heavy.heights", heights.iter().copied())?;
    let grid =
        Grid::new(params(512, 512, 0.75, 0.5, false, true), &heights).map_err(io::Error::other)?;
    let mut words = Vec::new();
    let mut entries = Vec::new();
    for start in (0..grid.chunk_count()).step_by(16) {
        words.clear();
        entries.clear();
        append_smooth_page(
            &grid,
            start..start + 16,
            &mut scratch,
            &mut words,
            &mut entries,
        )
        .map_err(io::Error::other)?;
        writer.words(
            &format!("heavy.page-{}.words", start / 16),
            words.iter().copied(),
        )?;
        for (index, &data) in entries.iter().enumerate() {
            entry(writer, &format!("heavy.tile-{}", start + index), data)?;
        }
    }
    Ok(())
}
