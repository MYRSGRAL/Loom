use super::{CompareRng, CompareWriter};
use loom_terrain_particles::rules::{self, Area, CellRates, ColorKeyframe};
use std::io::{self, Write};

fn words(bits: u64) -> [u32; 2] {
    [bits as u32, (bits >> 32) as u32]
}

fn doubles(
    writer: &mut CompareWriter<impl Write>,
    name: &str,
    values: impl IntoIterator<Item = f64>,
) -> io::Result<()> {
    writer.words(
        name,
        values
            .into_iter()
            .flat_map(|value| words(value.to_bits()))
            .collect::<Vec<_>>(),
    )
}

fn write_times(
    writer: &mut CompareWriter<impl Write>,
    name: &str,
    times: &[f64],
    queries: &[f64],
) -> io::Result<()> {
    let mut even = vec![0.0; times.len()];
    rules::even_times(&mut even);
    doubles(writer, &format!("{name}.even"), even)?;
    let mut normalized = times.to_vec();
    rules::normalized_times(&mut normalized);
    doubles(
        writer,
        &format!("{name}.normalized"),
        normalized.iter().copied(),
    )?;
    for (mode, input) in [("raw", times), ("normalized", normalized.as_slice())] {
        let float_times: Vec<_> = input.iter().map(|&time| time as f32).collect();
        for (index, &progress) in queries.iter().enumerate() {
            let double = rules::segment(input, progress).map(|(from, to, fraction)| {
                let [low, high] = words(fraction.to_bits());
                [from as u32, to as u32, low, high]
            });
            writer.words(
                &format!("{name}.{mode}.double.{index}"),
                double.iter().flatten().copied().collect::<Vec<_>>(),
            )?;
            let float = rules::segment_f32(&float_times, progress as f32)
                .map(|(from, to, fraction)| [from as u32, to as u32, fraction.to_bits()]);
            writer.words(
                &format!("{name}.{mode}.float.{index}"),
                float.iter().flatten().copied().collect::<Vec<_>>(),
            )?;
        }
    }
    Ok(())
}

fn rgba(packed: u32) -> [f64; 4] {
    [24, 16, 8, 0].map(|shift| f64::from((packed >> shift) & 255) / 255.0)
}

fn write_frames(
    writer: &mut CompareWriter<impl Write>,
    name: &str,
    packed: &[u32],
    times: Option<&[f64]>,
    lifetime: f64,
) -> io::Result<()> {
    let mut frames: Vec<_> = packed
        .iter()
        .map(|&color| ColorKeyframe {
            time: 0.0,
            rgba: rgba(color),
        })
        .collect();
    let valid = rules::prepare_keyframes(&mut frames, times).is_ok();
    writer.word(&format!("{name}.valid"), u32::from(valid))?;
    if !valid {
        frames.clear();
    }
    doubles(
        writer,
        &format!("{name}.frames"),
        frames
            .iter()
            .flat_map(|frame| [frame.time].into_iter().chain(frame.rgba)),
    )?;
    let fade = rules::fade(&frames, lifetime);
    for (label, frame) in [
        ("start", fade.map(|(start, _)| start)),
        ("speed", fade.and_then(|(_, speed)| speed)),
    ] {
        doubles(
            writer,
            &format!("{name}.{label}"),
            frame
                .into_iter()
                .flat_map(|frame| [frame.time].into_iter().chain(frame.rgba)),
        )?;
    }
    Ok(())
}

fn write_cells(
    writer: &mut CompareWriter<impl Write>,
    name: &str,
    cells: &mut [CellRates],
    max_life: f64,
    cell_limit: usize,
    burst: Option<f64>,
) -> io::Result<()> {
    let span = |cell: &CellRates| cell.lifetime + cell.lifetime_range;
    doubles(
        writer,
        &format!("{name}.double"),
        [rules::cell_rate_scale(cells, 81.25, span)],
    )?;
    writer.floats(
        &format!("{name}.float"),
        [rules::cell_rate_scale_f32(cells, 81.25, span)],
    )?;
    let mut bounded = cells.to_vec();
    for cell in &mut bounded {
        cell.bound_life(max_life);
    }
    let values = |cell: &CellRates| [cell.birth_rate, cell.lifetime, cell.lifetime_range];
    doubles(
        writer,
        &format!("{name}.bounded"),
        bounded.iter().flat_map(values),
    )?;
    let configured = rules::configure_cells(
        cells,
        12.5,
        81.25,
        Some(cell_limit),
        Some(max_life),
        burst,
        span,
    );
    doubles(
        writer,
        &format!("{name}.configured"),
        configured.iter().flat_map(values),
    )
}

pub(super) fn write(
    writer: &mut CompareWriter<impl Write>,
    rng: &mut CompareRng,
) -> io::Result<()> {
    for (index, id) in ["", "particle", "\0line\n", "Круг🐈", "é", "e\u{301}"]
        .into_iter()
        .enumerate()
    {
        writer.words(&format!("seed.{index}"), words(rules::seed(id.as_bytes())))?;
    }
    let edge = [
        f64::NEG_INFINITY,
        -f64::MAX,
        -1.0,
        -0.0,
        0.0,
        f64::from_bits(1),
        0.01,
        0.02,
        0.25,
        1.0,
        f64::MAX,
        f64::INFINITY,
        f64::NAN,
    ];
    for (index, value) in edge.into_iter().enumerate() {
        let name = format!("scalar.{index}");
        doubles(
            writer,
            &format!("{name}.coordinate"),
            rules::coordinate(value),
        )?;
        doubles(writer, &format!("{name}.duration"), rules::duration(value))?;
        doubles(
            writer,
            &format!("{name}.radians"),
            [rules::radians(rules::coordinate(value).unwrap_or(-90.0))],
        )?;
        for (index, limit) in [
            f64::NEG_INFINITY,
            -0.0,
            0.01,
            0.5,
            2.0,
            f64::INFINITY,
            f64::NAN,
        ]
        .into_iter()
        .enumerate()
        {
            doubles(
                writer,
                &format!("{name}.burst.{index}"),
                rules::burst_duration(value, limit),
            )?;
            if limit != f64::NEG_INFINITY || value.is_finite() && (value as f32).is_finite() {
                doubles(
                    writer,
                    &format!("{name}.rate.double.{index}"),
                    [rules::rate_scale(value, limit)],
                )?;
                writer.floats(
                    &format!("{name}.rate.float.{index}"),
                    [rules::rate_scale_f32(value as f32, limit as f32)],
                )?;
            }
        }
    }
    let queries = [-0.5, -0.0, 0.25, 0.5, 0.625, 1.0, 2.0, f64::NAN];
    for (index, times) in [
        &[][..],
        &[0.0][..],
        &[-0.0, 0.25, 0.25, 1.0][..],
        &[f64::NAN, f64::NEG_INFINITY, 0.25, f64::INFINITY, 0.5][..],
        &[0.5, -0.25, 0.25, 1.25][..],
    ]
    .into_iter()
    .enumerate()
    {
        write_times(writer, &format!("times.edge.{index}"), times, &queries)?;
    }
    let colors = [
        0x0022_cc00,
        0xff00_0080,
        0x4455_6600,
        0x0000_ff80,
        0xaa00_0000,
    ];
    let times = [0.0, 0.25, f64::NAN, 0.75, f64::INFINITY];
    for (index, (colors, times, life)) in [
        (&[][..], None, 2.0),
        (&colors[..1], None, 2.0),
        (&colors[..], Some(&times[..]), 2.123_456_789),
        (&colors[..], Some(&times[..1]), 0.001),
        (&colors[1..4], Some(&[0.5, 0.5, 0.5][..]), 2.0),
        (&[0x3322_0000; 64][..], None, 2.0),
        (&[0x3322_0000; 65][..], None, 2.0),
    ]
    .into_iter()
    .enumerate()
    {
        write_frames(
            writer,
            &format!("keyframes.edge.{index}"),
            colors,
            times,
            life,
        )?;
    }
    let mut cell_edges = [
        CellRates {
            birth_rate: 0.0,
            lifetime: 0.0,
            lifetime_range: -0.0,
        },
        CellRates {
            birth_rate: 500.0,
            lifetime: 14.0,
            lifetime_range: 1.25,
        },
        CellRates {
            birth_rate: -2.0,
            lifetime: -10.0,
            lifetime_range: 3.5,
        },
        CellRates {
            birth_rate: 1.0,
            lifetime: -0.0,
            lifetime_range: -2.5,
        },
    ];
    write_cells(writer, "cells.edge.0", &mut [], 2.0, 0, None)?;
    write_cells(
        writer,
        "cells.edge.1",
        &mut cell_edges,
        2.123_455_566,
        10,
        Some(0.0),
    )?;
    let area = Area::new(
        [200.0, 100.0],
        [
            Some(f64::NEG_INFINITY),
            Some(f64::NAN),
            Some(f64::INFINITY),
            None,
        ],
    );
    doubles(
        writer,
        "area.edge",
        area.center.into_iter().chain(area.size),
    )?;

    for index in 0..96 {
        let count = (rng.next_u32() % 17) as usize;
        let times: Vec<_> = (0..count)
            .map(|_| f64::from(rng.unit_f32()) * 1.5 - 0.25)
            .collect();
        let query = f64::from(rng.unit_f32());
        write_times(writer, &format!("times.random.{index}"), &times, &[query])?;
        let colors: Vec<_> = (0..count)
            .map(|_| {
                let packed = rng.next_u32();
                if packed & 0x100 == 0 {
                    packed & !0xff
                } else {
                    packed
                }
            })
            .collect();
        let lifetime = f64::from(rng.unit_f32()) * 3.0;
        write_frames(
            writer,
            &format!("keyframes.random.{index}"),
            &colors,
            Some(&times),
            lifetime,
        )?;
        let mut cells: Vec<_> = (0..count)
            .map(|_| CellRates {
                birth_rate: f64::from(rng.unit_f32()) * 250.0 - 20.0,
                lifetime: f64::from(rng.unit_f32()) * 18.0 - 2.0,
                lifetime_range: f64::from(rng.unit_f32()) * 9.0 - 1.0,
            })
            .collect();
        let burst = (index % 2 == 0).then_some(query);
        write_cells(
            writer,
            &format!("cells.random.{index}"),
            &mut cells,
            lifetime,
            count / 2 + 1,
            burst,
        )?;
        let name = format!("area.random.{index}");
        let area = Area::new(
            [200.0, 100.0],
            [Some(query), Some(lifetime), None, Some(-0.0)],
        );
        doubles(writer, &name, area.center.into_iter().chain(area.size))?;
        doubles(
            writer,
            &format!("{name}.circle"),
            area.circle(query * 3.0, lifetime),
        )?;
    }
    Ok(())
}
