use loom_terrain_particles::Error;
use loom_terrain_particles::particles::{
    self, Batch, Bounds, Card, Frame, Grid, HEIGHT_COUNT, HEIGHT_SIDE, MAX_PARTICLES, MAX_SYSTEMS,
    Particle, Spec, System,
};

const FRAME_WORDS: usize = 11;
const SYSTEM_WORDS: usize = 60;
const CARD_WORDS: usize = 13;
const PARALLEL_PARTICLES: usize = 8192;

pub(crate) fn fill(op: u32, input: &[u32], samples: &[f32], output: &mut [u32]) -> bool {
    match op {
        200 => step(input, samples, output),
        201..=202 | 208 => inspect(op, input, samples, output),
        203 if samples.is_empty() => update_grid(input, output),
        204 if samples.is_empty() => grid_layout(input, output),
        205 => rebuild_grid(input, samples, output),
        206 => grid_height(input, samples, output),
        207 if samples.is_empty() => rng(input, output),
        209 if samples.is_empty() => bounds(input, output),
        210 if samples.is_empty() => pack(input, output),
        _ => None,
    }
    .is_some()
}

fn double(low: u32, high: u32) -> f64 {
    f64::from_bits(u64::from(low) | (u64::from(high) << 32))
}

fn frame(words: &[u32; FRAME_WORDS]) -> Frame {
    let &[lo, hi, ex, ey, ez, rx, ry, rz, ux, uy, uz] = words;
    Frame {
        time: double(lo, hi),
        eye: [ex, ey, ez].map(f32::from_bits),
        right: [rx, ry, rz].map(f32::from_bits),
        up: [ux, uy, uz].map(f32::from_bits),
        budget: MAX_PARTICLES,
    }
}

fn system(words: &[u32; SYSTEM_WORDS], budget: usize) -> Result<System, Error> {
    let (vectors, integer_words) = words.split_at(48);
    let (vectors, _) = vectors.as_chunks::<4>();
    let (integer_vectors, _) = integer_words.as_chunks::<4>();
    let values = std::array::from_fn(|index| vectors[index].map(f32::from_bits));
    let mut counts = integer_vectors[2];
    if counts[1] as usize > MAX_PARTICLES {
        return Err(Error::InvalidDimensions);
    }
    counts[1] = counts[1].min(budget as u32);
    System::from_gpu(values, integer_vectors[0], integer_vectors[1], counts)
}

fn heights(samples: &[f32]) -> Option<&[f32]> {
    (!samples.is_empty()).then_some(samples)
}

fn step(input: &[u32], samples: &[f32], output: &mut [u32]) -> Option<()> {
    let (head, words) = input.split_first_chunk::<FRAME_WORDS>()?;
    let (rows, rem) = words.as_chunks::<SYSTEM_WORDS>();
    if !rem.is_empty() || rows.len() > MAX_SYSTEMS {
        return None;
    }
    let mut systems = Vec::with_capacity(rows.len());
    let mut remaining = MAX_PARTICLES;
    for row in rows {
        let count = row[SYSTEM_WORDS - 3] as usize;
        if remaining == 0 {
            break;
        }
        if count == 0 {
            continue;
        }
        match system(row, remaining) {
            Ok(system) => systems.push(system),
            Err(Error::InvalidData) => {}
            Err(_) => return None,
        }
        remaining = remaining.saturating_sub(count);
    }
    let batch = Batch::new(&systems, &frame(head), heights(samples)).ok()?;
    let parallel = !samples.is_empty() && batch.len() >= PARALLEL_PARTICLES;
    write_cards(&batch, 0..batch.len(), output, parallel)
}

fn write_cards(
    batch: &Batch<'_>,
    range: std::ops::Range<usize>,
    output: &mut [u32],
    parallel: bool,
) -> Option<()> {
    let (count, output) = output.split_first_mut()?;
    let (rows, _) = output.as_chunks_mut::<CARD_WORDS>();
    if rows.len() < batch.card_capacity(range.clone()).ok()? {
        return None;
    }
    let written = if parallel {
        let middle = range.start + range.len() / 2;
        let split = batch.card_capacity(range.start..middle).ok()?;
        let (left, right) = rows.split_at_mut_checked(split)?;
        let (first, last) = super::together(
            || write_range(batch, range.start..middle, left),
            || write_range(batch, middle..range.end, right),
        );
        let (first, last) = (first?, last?);
        rows.copy_within(split..split + last, first);
        first + last
    } else {
        write_range(batch, range, rows)?
    };
    *count = u32::try_from(written).ok()?;
    Some(())
}

fn write_range(
    batch: &Batch<'_>,
    range: std::ops::Range<usize>,
    rows: &mut [[u32; CARD_WORDS]],
) -> Option<usize> {
    let mut rows = rows.iter_mut();
    let mut count_cards = 0;
    batch
        .for_each_card(range, |card| {
            if let Some(output) = rows.next() {
                write_card(card, output);
                count_cards += 1;
            }
        })
        .ok()?;
    Some(count_cards)
}

fn write_card(card: Card, output: &mut [u32; CARD_WORDS]) {
    let [cx, cy, cz] = card.centre.map(f32::to_bits);
    let [ax, ay, az] = card.across.map(f32::to_bits);
    let [lx, ly, lz] = card.along.map(f32::to_bits);
    let [r, g, b] = card.color.map(f32::to_bits);
    let flags =
        u32::from(card.code) | (u32::from(card.is_narrow) << 8) | (u32::from(card.is_lit) << 9);
    *output = [cx, cy, cz, ax, ay, az, lx, ly, lz, r, g, b, flags];
}

fn inspect(op: u32, input: &[u32], samples: &[f32], output: &mut [u32]) -> Option<()> {
    let (head, words) = input.split_first_chunk::<FRAME_WORDS>()?;
    let (&index, words) = words.split_first()?;
    let (words, tail) = words.split_first_chunk::<SYSTEM_WORDS>()?;
    let systems = [system(words, MAX_PARTICLES).ok()?];
    let batch = Batch::new(&systems, &frame(head), heights(samples)).ok()?;
    let index = index as usize;
    match (op, tail) {
        (201, []) => write_cards(&batch, index..index.checked_add(1)?, output, false),
        (202, []) => {
            let state = batch.particle(index).ok()?;
            let [x, y, z] = state.start.map(f32::to_bits);
            let [vx, vy, vz] = state.velocity.map(f32::to_bits);
            output.get_mut(..10)?.copy_from_slice(&[
                state.hash,
                state.life.to_bits(),
                state.age.to_bits(),
                x,
                y,
                z,
                vx,
                vy,
                vz,
                state.phase.to_bits(),
            ]);
            Some(())
        }
        (208, &[hash, life, age, x, y, z, vx, vy, vz, phase, probe_age]) => {
            let particle = Particle {
                hash,
                life: f32::from_bits(life),
                age: f32::from_bits(age),
                start: [x, y, z].map(f32::from_bits),
                velocity: [vx, vy, vz].map(f32::from_bits),
                phase: f32::from_bits(phase),
            };
            let (landing, position, velocity) = batch
                .probe(index, &particle, f32::from_bits(probe_age))
                .ok()?;
            let [x, y, z] = position.map(f32::to_bits);
            let [vx, vy, vz] = velocity.map(f32::to_bits);
            output.get_mut(..7)?.copy_from_slice(&[
                landing.unwrap_or(-1.0).to_bits(),
                x,
                y,
                z,
                vx,
                vy,
                vz,
            ]);
            Some(())
        }
        _ => None,
    }
}

fn update_grid(input: &[u32], output: &mut [u32]) -> Option<()> {
    let &[x, z, extent, cell, low, high, ref past @ ..] = input else {
        return None;
    };
    let previous = match past {
        [] => None,
        &[x, z, low, high] => Some(([x, z].map(f32::from_bits), double(low, high))),
        _ => return None,
    };
    let grid = Grid {
        origin: [0.0; 2],
        cell: f32::from_bits(cell),
    };
    let update = grid
        .update_cell(
            [x, z].map(f32::from_bits),
            f32::from_bits(extent),
            double(low, high),
            previous,
        )
        .ok()?;
    *output.first_mut()? = update.unwrap_or(0.0).to_bits();
    Some(())
}

fn grid_layout(input: &[u32], output: &mut [u32]) -> Option<()> {
    let &[x, z, cell] = input else { return None };
    let grid = Grid::centered([x, z].map(f32::from_bits), f32::from_bits(cell)).ok()?;
    let [x, z] = grid.origin.map(f32::to_bits);
    output.get_mut(..3)?.copy_from_slice(&[x, z, cell]);
    for (axis, values) in grid.sample_axes().into_iter().enumerate() {
        let start = 3 + axis * HEIGHT_SIDE;
        output
            .get_mut(start..start + HEIGHT_SIDE)?
            .copy_from_slice(&values.map(f32::to_bits));
    }
    Some(())
}

fn grid(words: &[u32; 3]) -> Grid {
    let [x, z, cell] = words.map(f32::from_bits);
    Grid {
        origin: [x, z],
        cell,
    }
}

fn rebuild_grid(input: &[u32], samples: &[f32], output: &mut [u32]) -> Option<()> {
    let (head, words) = input.split_first_chunk::<3>()?;
    let (items, rem) = words.as_chunks::<6>();
    if !rem.is_empty() {
        return None;
    }
    let heights = grid(head)
        .rebuild_samples(
            samples,
            items.iter().map(|words| {
                let [lx, ly, lz, hx, hy, hz] = words.map(f32::from_bits);
                Bounds {
                    lo: [lx, ly, lz],
                    hi: [hx, hy, hz],
                }
            }),
        )
        .ok()?;
    output
        .get_mut(..HEIGHT_COUNT)?
        .copy_from_slice(&heights.map(f32::to_bits));
    Some(())
}

fn grid_height(input: &[u32], samples: &[f32], output: &mut [u32]) -> Option<()> {
    let (head, &[x, z]) = input.split_first_chunk::<3>()? else {
        return None;
    };
    let height = grid(head)
        .height_at(
            samples.try_into().ok()?,
            f32::from_bits(x),
            f32::from_bits(z),
        )
        .ok()?;
    *output.first_mut()? = height.to_bits();
    Some(())
}

fn rng(input: &[u32], output: &mut [u32]) -> Option<()> {
    *output.first_mut()? = match *input {
        [0, index, seed] => particles::hash(index as usize, seed),
        [1, hash, salt] => particles::random(hash, salt).to_bits(),
        _ => return None,
    };
    Some(())
}

fn bounds(input: &[u32], output: &mut [u32]) -> Option<()> {
    let (&follow, words) = input.split_first()?;
    let &[
        cx,
        cy,
        cz,
        wx,
        wy,
        wz,
        ax,
        ay,
        az,
        lx,
        ly,
        lz,
        hx,
        hy,
        hz,
        gx,
        gy,
        gz,
        wind,
        wander,
        life_lo,
        life_hi,
        size_lo,
        size_hi,
    ] = words
    else {
        return None;
    };
    let spec = Spec {
        follow_camera: follow != 0,
        area: [ax, ay, az].map(f32::from_bits),
        velocity_low: [lx, ly, lz].map(f32::from_bits),
        velocity_high: [hx, hy, hz].map(f32::from_bits),
        gravity: [gx, gy, gz].map(f32::from_bits),
        wind: f32::from_bits(wind),
        wander: f32::from_bits(wander),
        life: [life_lo, life_hi].map(f32::from_bits),
        size: [size_lo, size_hi].map(f32::from_bits),
        ..Spec::default()
    };
    let bounds = spec
        .bounds(
            [cx, cy, cz].map(f32::from_bits),
            [wx, wy, wz].map(f32::from_bits),
        )
        .ok()?;
    output
        .get_mut(..3)?
        .copy_from_slice(&bounds.lo.map(f32::to_bits));
    output
        .get_mut(3..6)?
        .copy_from_slice(&bounds.hi.map(f32::to_bits));
    Some(())
}

fn pack(input: &[u32], output: &mut [u32]) -> Option<()> {
    let mut glyphs = [0; 16];
    let codes = glyphs.get_mut(..input.len())?;
    for (glyph, &word) in codes.iter_mut().zip(input) {
        *glyph = u8::try_from(word).ok()?;
    }
    output
        .get_mut(..4)?
        .copy_from_slice(&particles::pack_glyphs(codes));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(frame: Frame) -> Vec<u32> {
        let time = frame.time.to_bits();
        let mut words = vec![time as u32, (time >> 32) as u32];
        words.extend(
            [frame.eye, frame.right, frame.up]
                .concat()
                .into_iter()
                .map(f32::to_bits),
        );
        words
    }

    fn gpu(spec: &Spec<'_>, grid: Option<Grid>) -> [u32; SYSTEM_WORDS] {
        fn rgba([x, y, z]: [f32; 3], w: f32) -> [f32; 4] {
            [x, y, z, w]
        }
        fn color(color: u32) -> [f32; 3] {
            [0, 8, 16].map(|shift| ((color >> shift) & 255) as f32 / 255.0)
        }
        let span = if spec.follow_camera {
            spec.area[0].max(spec.area[2])
        } else {
            0.0
        };
        let height = grid.map_or([0.0, 0.0, 1.0, 0.0], |grid| {
            [grid.origin[0], grid.origin[1], grid.cell, 1.0]
        });
        let vectors = [
            [0.0, 7.0, 0.0, f32::from(spec.follow_camera)],
            rgba(spec.area, span),
            rgba(spec.velocity_low, spec.drag),
            rgba(spec.velocity_high, 0.0),
            rgba(spec.gravity, spec.wander),
            [spec.life[0], spec.life[1], spec.cycle[0], spec.cycle[1]],
            [spec.size[0], spec.size[1], spec.stretch, spec.far_fade],
            rgba(color(spec.color_start), f32::from(spec.lit)),
            rgba(color(spec.color_end), spec.bounce),
            [
                spec.spin[0],
                spec.spin[1],
                spec.splash_size,
                spec.splash_life,
            ],
            height,
            [0.0; 4],
        ];
        let mut words = [0; SYSTEM_WORDS];
        for (word, value) in words.iter_mut().zip(vectors.into_iter().flatten()) {
            *word = value.to_bits();
        }
        words[48..52].copy_from_slice(&particles::pack_glyphs(spec.glyphs));
        words[52..56].copy_from_slice(&particles::pack_glyphs(spec.splash_glyphs));
        words[56..].copy_from_slice(&[
            spec.glyphs.len().min(16) as u32,
            spec.count as u32,
            (spec.splash_glyphs.len().min(16) as u32) << 8 | spec.splash_count as u32,
            spec.seed,
        ]);
        words
    }

    #[test]
    fn particles_frame_writes_rank_order_and_preserves_every_card_word() {
        let specs = [
            Spec {
                count: 768,
                glyphs: b"|!i",
                color_start: 0xffab_cdef,
                color_end: 0xff65_4321,
                velocity_low: [-1.0, -8.0, -0.5],
                velocity_high: [1.0, -4.0, 0.5],
                gravity: [0.0, -9.81, 0.0],
                drag: 0.35,
                wander: 0.2,
                collide: true,
                splash_count: 3,
                splash_glyphs: b".,'",
                splash_life: 0.35,
                stretch: 0.12,
                far_fade: 0.7,
                bounce: 0.25,
                lit: false,
                seed: 0x5326_a80d,
                ..Spec::default()
            },
            Spec {
                count: 512,
                seed: 12345,
                glyphs: b"+",
                follow_camera: true,
                spin: [-2.0, 4.0],
                ..Spec::default()
            },
        ];
        let grid = Grid::centered([0.0; 2], 0.75).unwrap();
        let heights = grid
            .rebuild_samples(
                &[0.0; HEIGHT_COUNT],
                [Bounds {
                    lo: [-6.0, -2.0, -4.0],
                    hi: [1.0, 3.75, 4.0],
                }],
            )
            .unwrap();
        let frame = Frame {
            time: 4096.0 + 37.25,
            eye: [0.0, 9.0, 18.0],
            ..Frame::default()
        };
        let grids = [Some(grid), None];
        let systems = std::array::from_fn::<_, 2, _>(|index| {
            System::prepare(&specs[index], [0.0, 7.0, 0.0], [0.0; 3], grids[index]).unwrap()
        });
        let mut expected = Vec::new();
        particles::step(&systems, &frame, Some(&heights), &mut expected).unwrap();
        let mut input = packet(frame);
        for (spec, grid) in specs.iter().zip(grids) {
            input.extend(gpu(spec, grid));
        }
        let batch = Batch::new(&systems, &frame, Some(&heights)).unwrap();
        let limit = batch.card_capacity(0..batch.len()).unwrap();
        let mut output = vec![u32::MAX; 1 + limit * CARD_WORDS];
        assert!(fill(200, &input, &heights, &mut output));
        assert_eq!(output[0] as usize, expected.len());
        assert!(
            expected
                .iter()
                .any(|card| !card.is_lit && b".,'".contains(&card.code))
        );
        assert!(expected.iter().any(|card| !card.is_lit && card.is_narrow));
        assert!(expected.iter().any(|card| card.is_lit && card.code == b'+'));
        for (index, card) in expected.iter().enumerate() {
            let start = 1 + index * CARD_WORDS;
            for (offset, value) in [card.centre, card.across, card.along, card.color]
                .into_iter()
                .flatten()
                .enumerate()
            {
                assert_eq!(output[start + offset], value.to_bits());
            }
            assert_eq!(output[start + 12] & 255, u32::from(card.code));
            assert_eq!(output[start + 12] & 256 != 0, card.is_narrow);
            assert_eq!(output[start + 12] & 512 != 0, card.is_lit);
        }
        assert!(
            output[1 + expected.len() * CARD_WORDS..]
                .iter()
                .all(|word| *word == u32::MAX)
        );
    }

    #[test]
    fn parallel_step_compacts_unequal_outputs_in_system_order() {
        let frame = Frame {
            time: 4096.25,
            ..Frame::default()
        };
        let grid = Grid::centered([0.0; 2], 0.75).unwrap();
        let heights = [0.0; HEIGHT_COUNT];
        let mut input = packet(frame);
        let mut systems = Vec::new();
        for (index, count) in [2000, 9001, 2000].into_iter().enumerate() {
            let spec = Spec {
                seed: index as u32 + 1,
                count,
                collide: index != 2,
                splash_count: if index == 1 { 3 } else { 0 },
                velocity_low: [-1.0, -8.0, -0.5],
                velocity_high: [1.0, -4.0, 0.5],
                lit: index != 1,
                ..Spec::default()
            };
            let row = gpu(&spec, spec.collide.then_some(grid));
            systems.push(system(&row, MAX_PARTICLES).unwrap());
            input.extend(row);
        }
        let batch = Batch::new(&systems, &frame, Some(&heights)).unwrap();
        let range = 0..batch.len();
        let mut expected = Vec::new();
        batch.step_range(range.clone(), &mut expected).unwrap();
        let mut output = vec![0; 1 + CARD_WORDS * batch.card_capacity(range).unwrap()];
        assert!(fill(200, &input, &heights, &mut output));
        assert_eq!(output[0] as usize, expected.len());
        for (card, words) in expected
            .into_iter()
            .zip(output[1..].as_chunks::<CARD_WORDS>().0)
        {
            let mut reference = [0; CARD_WORDS];
            write_card(card, &mut reference);
            assert_eq!(*words, reference);
        }
    }

    #[test]
    fn particles_frame_rejects_bad_buffer_lengths_and_bad_count() {
        let mut input = packet(Frame::default());
        let spec = Spec {
            count: 2,
            ..Spec::default()
        };
        input.extend(gpu(&spec, None));
        let mut short = [99; 1 + CARD_WORDS];
        assert!(!fill(200, &input, &[], &mut short));
        assert_eq!(short, [99; 1 + CARD_WORDS]);
        let mut output = [0; 1 + 2 * CARD_WORDS];
        assert!(!fill(200, &input[..input.len() - 1], &[], &mut output));
        assert!(!fill(200, &input, &[0.0], &mut output));
        input[FRAME_WORDS + 57] = MAX_PARTICLES as u32 + 1;
        assert!(!fill(200, &input, &[], &mut output));
        input[FRAME_WORDS + 57] = 2;
        input[1] = 0x7ff8_0000;
        assert!(!fill(200, &input, &[], &mut output));
    }

    #[test]
    fn particles_frame_skips_an_invalid_emitter_and_accepts_a_smaller_reused_buffer() {
        let mut input = packet(Frame::default());
        let spec = Spec {
            count: 2,
            ..Spec::default()
        };
        let valid = gpu(&spec, None);
        let mut invalid = valid;
        invalid[0] = f32::INFINITY.to_bits();
        input.extend(invalid);
        input.extend(valid);
        let mut output = [0; 1 + 4 * CARD_WORDS];
        assert!(fill(200, &input, &[], &mut output));
        assert_eq!(output[0], 2);
        assert!(fill(200, &input[..FRAME_WORDS], &[], &mut output[..1]));
        assert_eq!(output[0], 0);
    }
}
