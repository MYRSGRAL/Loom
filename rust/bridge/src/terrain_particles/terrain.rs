use loom_terrain_particles::Mesh;
use loom_terrain_particles::terrain::{
    Brush, ColorStop, Grid, GridParams, MAX_COLOR_STOPS, Noise, sculpt_changes,
};
use loom_terrain_particles::tiles::{
    BlockEntry, FULL_INDICES, QUAD_INDICES, SMOOTH_WORD_COUNT, STRIP_INDICES, Tile, TileEntry,
    TileScratch,
};

const ENTRY_WORDS: usize = 8;
const MESH_ENTRY_WORDS: usize = ENTRY_WORDS + 2;
const MAX_PAGE_TILES: usize = 32;
const PARALLEL_SAMPLES: usize = 256 * 256;

struct TerrainInput {
    width: usize,
    depth: usize,
    cell: f32,
    step: f32,
    flags: u32,
    steep: u32,
    stops: [ColorStop; MAX_COLOR_STOPS],
    stop_count: usize,
}

impl TerrainInput {
    fn decode(input: &[u32]) -> Option<(Self, &[u32])> {
        let (&[width, depth, cell, step, flags, steep, stop_count], rest) =
            input.split_first_chunk()?;
        let stop_count = stop_count as usize;
        if stop_count > MAX_COLOR_STOPS || flags > 3 {
            return None;
        }
        let (encoded, rest) = rest.split_at_checked(stop_count * 2)?;
        let mut stops = [ColorStop {
            height: 0.0,
            color: 0,
        }; MAX_COLOR_STOPS];
        for (stop, pair) in stops.iter_mut().zip(encoded.as_chunks::<2>().0) {
            *stop = ColorStop {
                height: f32::from_bits(pair[0]),
                color: pair[1],
            };
        }
        Some((
            Self {
                width: width as usize,
                depth: depth as usize,
                cell: f32::from_bits(cell),
                step: f32::from_bits(step),
                flags,
                steep,
                stops,
                stop_count,
            },
            rest,
        ))
    }

    fn params(&self) -> GridParams<'_> {
        GridParams {
            width: self.width,
            depth: self.depth,
            cell: self.cell,
            step: self.step,
            blocks: self.flags & 1 != 0,
            stops: &self.stops[..self.stop_count],
            steep: (self.flags & 2 != 0).then_some(self.steep),
        }
    }
}

fn noise(input: &[u32]) -> Option<(Noise, &[u32])> {
    let (&[seed, amplitude, scale, octaves], args) = input.split_first_chunk()?;
    Some((
        Noise {
            seed,
            amplitude: f32::from_bits(amplitude),
            scale: f32::from_bits(scale),
            octaves: octaves as usize,
        },
        args,
    ))
}

fn entry_words(entry: TileEntry) -> [u32; ENTRY_WORDS] {
    let [x0, y0, z0] = entry.lo.map(f32::to_bits);
    let [x1, y1, z1] = entry.hi.map(f32::to_bits);
    [x0, y0, z0, x1, y1, z1, entry.triangles as u32, entry.offset]
}

pub(crate) fn fill_floats(op: u32, input: &[u32], output: &mut [f32]) -> bool {
    if op != 1 {
        return false;
    }
    let Some((noise, [width, depth, cell])) = noise(input) else {
        return false;
    };
    let (width, depth, cell) = (*width as usize, *depth as usize, f32::from_bits(*cell));
    if output.len() <= PARALLEL_SAMPLES {
        return noise.heights(width, depth, cell, output).is_ok();
    }
    if width > loom_terrain_particles::terrain::MAX_CELLS
        || depth > loom_terrain_particles::terrain::MAX_CELLS
        || output.len() != (width + 1) * (depth + 1)
    {
        return false;
    }
    let middle = depth.div_ceil(2);
    let (top, bottom) = output.split_at_mut((width + 1) * middle);
    let (a, b) = super::together(
        || noise.heights_rows(width, depth, cell, 0..middle, top),
        || noise.heights_rows(width, depth, cell, middle..depth + 1, bottom),
    );
    a.is_ok() && b.is_ok()
}

pub(crate) fn fill(op: u32, input: &[u32], samples: &[f32], output: &mut [u32]) -> bool {
    fill_output(op, input, samples, output).is_some()
}

fn fill_output(op: u32, input: &[u32], samples: &[f32], output: &mut [u32]) -> Option<()> {
    if op == 0 {
        let (noise, args) = noise(input)?;
        let ([x, z], [height]) = (args, output) else {
            return None;
        };
        *height = noise
            .height(f32::from_bits(*x), f32::from_bits(*z))
            .ok()?
            .to_bits();
        return Some(());
    }

    let (input, args) = TerrainInput::decode(input)?;
    let params = input.params();
    if let (3, [h, up], [color]) = (op, args, &mut *output) {
        let grid = Grid::borrow_samples(
            GridParams {
                width: 1,
                depth: 1,
                ..params
            },
            &[0.0; 4],
        )
        .ok()?;
        *color = grid.color(f32::from_bits(*h), f32::from_bits(*up));
        return Some(());
    }

    let grid = Grid::borrow_samples(params, samples).ok()?;
    match (op, args) {
        (2, [x, z]) => {
            let surface = grid.surface(f32::from_bits(*x), f32::from_bits(*z))?;
            let [nx, ny, nz] = surface.normal.map(f32::to_bits);
            let output: &mut [u32; 4] = output.try_into().ok()?;
            *output = [surface.height.to_bits(), nx, ny, nz];
        }
        (9, indices) if indices.len() <= MAX_PAGE_TILES => {
            let count = indices.len();
            let (words, entries) = output.split_at_mut_checked(count * SMOOTH_WORD_COUNT)?;
            if entries.len() != count * ENTRY_WORDS {
                return None;
            }
            let mut scratch = TileScratch::default();
            for (index, ((&chunk, words), entry)) in indices
                .iter()
                .zip(words.as_chunks_mut::<SMOOTH_WORD_COUNT>().0)
                .zip(entries.as_chunks_mut::<ENTRY_WORDS>().0)
                .enumerate()
            {
                let tile = Tile::new(&grid, chunk as usize).ok()?;
                if !tile.full_smooth() {
                    return None;
                }
                let mut bounds = tile.write_smooth(&mut scratch, words).ok()?;
                bounds.offset = (index * SMOOTH_WORD_COUNT) as u32;
                entry.copy_from_slice(&entry_words(bounds));
            }
        }
        (10, [chunk]) => {
            let tile = Tile::new(&grid, *chunk as usize).ok()?;
            let (words, entry) = output.split_at_mut_checked(tile.smooth_word_count())?;
            let entry: &mut [u32; ENTRY_WORDS] = entry.try_into().ok()?;
            let bounds = tile.write_smooth(&mut TileScratch::default(), words).ok()?;
            *entry = entry_words(bounds);
        }
        _ => return None,
    }
    Some(())
}

fn sculpt_words(params: GridParams<'_>, samples: &[f32], args: &[u32]) -> Option<Vec<u32>> {
    let brush: [u32; 17] = args.try_into().ok()?;
    let [
        x,
        z,
        radius,
        amount,
        scale_y,
        min_x,
        min_z,
        max_x,
        max_z,
        xx,
        xy,
        xz,
        xw,
        zx,
        zy,
        zz,
        zw,
    ] = brush.map(f32::from_bits);
    let mut dirty = Vec::new();
    let mut words = vec![0];
    sculpt_changes(
        params,
        samples,
        Brush {
            center: [x, z],
            radius,
            amount,
            scale_y,
            local_min: [min_x, min_z],
            local_max: [max_x, max_z],
            world_x: [xx, xy, xz, xw],
            world_z: [zx, zy, zz, zw],
        },
        &mut dirty,
        |index, height| {
            words.extend([index as u32, height.to_bits()]);
        },
    )
    .ok()?;
    words[0] = dirty.len() as u32;
    words.extend(dirty.into_iter().map(|index| index as u32));
    Some(words)
}

fn sparse_page(grid: &Grid<'_>, args: &[u32], original: &[f32]) -> Option<Vec<u32>> {
    let pairs = args.as_chunks::<2>();
    let count = pairs.0.len();
    if !pairs.1.is_empty() || count == 0 || count > MAX_PAGE_TILES {
        return None;
    }
    let mut scratch = TileScratch::default();
    let mut packed = Vec::with_capacity(count * (SMOOTH_WORD_COUNT + ENTRY_WORDS) + 1);
    let mut edits = Vec::new();
    let mut full_entries = Vec::with_capacity(count * ENTRY_WORDS);
    let mut edit_entries = Vec::with_capacity(count * ENTRY_WORDS);
    for &[chunk, source] in pairs.0 {
        let tile = Tile::new(grid, chunk as usize).ok()?;
        if !tile.full_smooth() {
            return None;
        }
        let entry = tile.append_smooth(&mut scratch, &mut packed).ok()?;
        full_entries.extend(entry_words(entry));
        if source != u32::MAX {
            let offset = edits.len() as u32;
            tile.append_edit(original, source, &packed, entry.offset as usize, &mut edits)
                .ok()?;
            edit_entries.extend(entry_words(TileEntry { offset, ..entry }));
        }
    }
    if edit_entries.len() == full_entries.len() && edits.len() < packed.len() * 3 / 4 {
        edits.extend(edit_entries);
        edits.push(1);
        Some(edits)
    } else {
        packed.extend(full_entries);
        packed.push(0);
        Some(packed)
    }
}

fn mesh_entries(grid: &Grid<'_>, blocks: bool, indices: &[u32]) -> Option<Vec<u32>> {
    if indices.len() > MAX_PAGE_TILES {
        return None;
    }
    let mut scratch = TileScratch::default();
    let mut mesh = Mesh::default();
    let mut output = vec![0; indices.len() * MESH_ENTRY_WORDS];
    for (&index, record) in indices.iter().zip((0..).step_by(MESH_ENTRY_WORDS)) {
        let tile = Tile::new(grid, index as usize).ok()?;
        let offset = output.len();
        let (kind, entry) = if blocks {
            match tile
                .block_entry(&mut scratch, &mut output, &mut mesh)
                .ok()?
            {
                BlockEntry::Mesh(_) => (0, None),
                BlockEntry::Packed(entry) => (1, Some(entry)),
            }
        } else {
            tile.mesh(&mut scratch, &mut mesh).ok()?;
            (0, None)
        };
        let entry = match entry {
            Some(entry) => entry,
            None => {
                output.extend(super::mesh_words(&mesh)?);
                TileEntry {
                    offset: offset as u32,
                    ..TileEntry::default()
                }
            }
        };
        output[record] = kind;
        output[record + 1] = (output.len() - offset) as u32;
        output[record + 2..record + MESH_ENTRY_WORDS].copy_from_slice(&entry_words(entry));
    }
    Some(output)
}

pub(crate) fn words(op: u32, input: &[u32], samples: &[f32], original: &[f32]) -> Option<Vec<u32>> {
    if op == 5 {
        return match input {
            [0] => Some(FULL_INDICES.to_vec()),
            [1] => Some(STRIP_INDICES.iter().copied().map(u32::from).collect()),
            [2] => Some(QUAD_INDICES.iter().copied().map(u32::from).collect()),
            _ => None,
        };
    }
    let (input, args) = TerrainInput::decode(input)?;
    let params = input.params();
    if op == 4 {
        return sculpt_words(params, samples, args);
    }
    let grid = Grid::borrow_samples(params, samples).ok()?;
    match (op, args) {
        (8, [chunk]) => {
            let tile = Tile::new(&grid, *chunk as usize).ok()?;
            let mut mesh = Mesh::default();
            tile.mesh(&mut TileScratch::default(), &mut mesh).ok()?;
            super::mesh_words(&mesh)
        }
        (9, args) => sparse_page(&grid, args, original),
        (11, [chunk, source, packed @ ..]) => {
            let tile = Tile::new(&grid, *chunk as usize).ok()?;
            let mut edits = Vec::new();
            tile.append_edit(original, *source, packed, 0, &mut edits)
                .ok()?;
            Some(edits)
        }
        (12, [chunk]) => {
            let tile = Tile::new(&grid, *chunk as usize).ok()?;
            let mut ranges = Vec::new();
            tile.changed_smooth_rows(original, |range| {
                ranges.extend([range.start as u32, range.end as u32])
            })
            .ok()?;
            Some(ranges)
        }
        (13, indices) => mesh_entries(&grid, params.blocks, indices),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loom_terrain_particles::terrain::{CHUNK_SIDE, sculpt};

    #[test]
    fn height_ranges_preserve_global_rows_and_check_dimensions() {
        let args = [
            93,
            28.0_f32.to_bits(),
            37.0_f32.to_bits(),
            5,
            512,
            512,
            0.75_f32.to_bits(),
        ];
        let mut expected = vec![0.0; 513 * 513];
        noise(&args)
            .unwrap()
            .0
            .heights(512, 512, 0.75, &mut expected)
            .unwrap();
        let mut actual = vec![0.0; expected.len()];
        assert!(fill_floats(1, &args, &mut actual));
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(a, b)| a.to_bits() == b.to_bits())
        );
        assert!(!fill_floats(1, &args, &mut actual[1..]));
        let mut invalid = args;
        invalid[4] = u32::MAX;
        assert!(!fill_floats(1, &invalid, &mut actual));
    }

    fn input(width: u32, depth: u32, blocks: bool) -> Vec<u32> {
        vec![
            width,
            depth,
            1.0_f32.to_bits(),
            0.5_f32.to_bits(),
            u32::from(blocks),
            0,
            2,
            (-2.0_f32).to_bits(),
            0xff00_40c0,
            9.0_f32.to_bits(),
            0xff60_f0d0,
        ]
    }

    #[test]
    fn terrain_page_keeps_packed_words_bounds_and_offsets() {
        let header = input(64, 32, false);
        let (config, _) = TerrainInput::decode(&header).unwrap();
        let data = (0..65 * 33)
            .map(|i| (i % 23) as f32 * 0.25)
            .collect::<Vec<_>>();
        let grid = Grid::new(config.params(), &data).unwrap();
        let mut output = vec![0; 2 * (SMOOTH_WORD_COUNT + ENTRY_WORDS)];
        assert!(fill(
            9,
            &[&header[..], &[1, 0]].concat(),
            &data,
            &mut output
        ));
        let (gpu, metadata) = output.split_at(2 * SMOOTH_WORD_COUNT);
        let mut packed = Vec::new();
        let mut scratch = TileScratch::default();
        for (index, metadata) in [1, 0]
            .into_iter()
            .zip(metadata.as_chunks::<ENTRY_WORDS>().0)
        {
            let tile = Tile::new(&grid, index).unwrap();
            let entry = tile.append_smooth(&mut scratch, &mut packed).unwrap();
            assert_eq!(*metadata, entry_words(entry));
        }
        assert_eq!(gpu, packed);

        let mut standalone = vec![0; SMOOTH_WORD_COUNT + ENTRY_WORDS];
        assert!(fill(
            10,
            &[&header[..], &[1]].concat(),
            &data,
            &mut standalone
        ));
        assert_eq!(&standalone[..SMOOTH_WORD_COUNT], &gpu[..SMOOTH_WORD_COUNT]);
        assert_eq!(&standalone[SMOOTH_WORD_COUNT..], &metadata[..ENTRY_WORDS]);
    }

    #[test]
    fn terrain_sparse_page_keeps_source_and_edit_offsets() {
        let header = input(64, 32, false);
        let (config, _) = TerrainInput::decode(&header).unwrap();
        let mut data = vec![1.0; 65 * 33];
        let original = data.clone();
        data[16 * 65 + CHUNK_SIDE] += 1.0;
        let grid = Grid::new(config.params(), &data).unwrap();
        let result = words(
            9,
            &[&header[..], &[1, 675, 0, 900]].concat(),
            &data,
            &original,
        )
        .unwrap();
        assert_eq!(result.last(), Some(&1));
        let (gpu, metadata) =
            result[..result.len() - 1].split_at(result.len() - 2 * ENTRY_WORDS - 1);
        let mut edits = Vec::new();
        for ((chunk, source), metadata) in [(1, 675), (0, 900)]
            .into_iter()
            .zip(metadata.as_chunks::<ENTRY_WORDS>().0)
        {
            let tile = Tile::new(&grid, chunk).unwrap();
            let mut packed = Vec::new();
            let mut entry = tile
                .append_smooth(&mut TileScratch::default(), &mut packed)
                .unwrap();
            entry.offset = edits.len() as u32;
            tile.append_edit(&original, source, &packed, 0, &mut edits)
                .unwrap();
            assert_eq!(*metadata, entry_words(entry));
        }
        assert_eq!(gpu, edits);
        let all_changed = vec![2.0; data.len()];
        let fallback = words(
            9,
            &[&header[..], &[1, 675, 0, 900]].concat(),
            &all_changed,
            &original,
        )
        .unwrap();
        assert_eq!(fallback.last(), Some(&0));
        assert_eq!(fallback.len(), 2 * (SMOOTH_WORD_COUNT + ENTRY_WORDS) + 1);
    }

    #[test]
    fn terrain_batch_keeps_block_mesh_fallback_and_packed_quads() {
        let header = input(33, 3, true);
        let (config, _) = TerrainInput::decode(&header).unwrap();
        let data = (0..34 * 4)
            .map(|i| f32::from(u8::from(i % 34 < 32 && i % 2 == 0)))
            .collect::<Vec<_>>();
        let grid = Grid::new(config.params(), &data).unwrap();
        let result = words(13, &[&header[..], &[0, 1]].concat(), &data, &[]).unwrap();
        let mut scratch = TileScratch::default();
        for (chunk, record) in result[..2 * MESH_ENTRY_WORDS]
            .as_chunks::<MESH_ENTRY_WORDS>()
            .0
            .iter()
            .enumerate()
        {
            let tile = Tile::new(&grid, chunk).unwrap();
            let mut packed = Vec::new();
            let mut mesh = Mesh::default();
            let offset = record[MESH_ENTRY_WORDS - 1] as usize;
            let payload = &result[offset..offset + record[1] as usize];
            match tile
                .block_entry(&mut scratch, &mut packed, &mut mesh)
                .unwrap()
            {
                BlockEntry::Mesh(_) => {
                    assert_eq!((chunk, record[0]), (1, 0));
                    assert_eq!(payload, super::super::mesh_words(&mesh).unwrap());
                }
                BlockEntry::Packed(mut entry) => {
                    assert_eq!((chunk, record[0]), (0, 1));
                    entry.offset = offset as u32;
                    assert_eq!(&record[2..], entry_words(entry));
                    assert_eq!(payload, packed);
                }
            }
        }
    }

    #[test]
    fn terrain_sculpt_keeps_unquantized_edits_when_no_tile_is_dirty() {
        let header = input(33, 3, true);
        let config = TerrainInput::decode(&header).unwrap().0;
        let original = vec![0.0; 34 * 4];
        let brush = Brush {
            center: [0.0, 0.0],
            radius: 2.0,
            amount: 0.125,
            scale_y: 1.0,
            local_min: [-2.0; 2],
            local_max: [2.0; 2],
            world_x: [1.0, 0.0, 0.0, 0.0],
            world_z: [0.0, 0.0, 1.0, 0.0],
        };
        let args = [
            0.0_f32, 0.0, 2.0, 0.125, 1.0, -2.0, -2.0, 2.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
            0.0,
        ]
        .map(f32::to_bits);
        let result = words(4, &[&header[..], &args].concat(), &original, &[]).unwrap();
        assert_eq!(result[0], 0);
        let mut expected = original.clone();
        let mut dirty = Vec::new();
        sculpt(config.params(), &mut expected, brush, &mut dirty).unwrap();
        assert!(dirty.is_empty());
        let edits = expected
            .iter()
            .enumerate()
            .filter(|(_, height)| **height != 0.0)
            .flat_map(|(index, height)| [index as u32, height.to_bits()])
            .collect::<Vec<_>>();
        assert!(!edits.is_empty());
        assert_eq!(&result[1..], edits);
    }
}
