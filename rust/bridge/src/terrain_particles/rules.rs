use loom_terrain_particles::rules::{self, CellRates, ColorKeyframe, MOST_KEYFRAMES};

pub(crate) use rules::{radians, seed};

#[repr(C)]
#[derive(Default)]
pub(crate) struct LoomParticleArea {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub(crate) fn area(width: f64, height: f64, x: f64, y: f64, w: f64, h: f64) -> LoomParticleArea {
    let area = rules::Area::new([width, height], [x, y, w, h].map(Some));
    let [x, y] = area.center;
    let [width, height] = area.size;
    LoomParticleArea {
        x,
        y,
        width,
        height,
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct LoomParticlePoint {
    x: f64,
    y: f64,
}

pub(crate) fn circle(x: f64, y: f64, width: f64, angle: f64, fraction: f64) -> LoomParticlePoint {
    let area = rules::Area {
        center: [x, y],
        size: [width, 0.0],
    };
    let [x, y] = area.circle(angle, fraction);
    LoomParticlePoint { x, y }
}

pub(crate) fn rate_scale(live: f64, limit: f64, single: bool) -> f64 {
    if single {
        f64::from(rules::rate_scale_f32(live as f32, limit as f32))
    } else {
        rules::rate_scale(live, limit)
    }
}

pub(crate) fn fraction(start: f64, end: f64, progress: f64, single: bool) -> f64 {
    if single {
        f64::from(rules::sample_fraction_f32(
            start as f32,
            end as f32,
            progress as f32,
        ))
    } else {
        rules::sample_fraction(start, end, progress)
    }
}

pub(crate) fn fill(op: u32, input: &[f64], output: &mut [f64]) -> bool {
    match (op, input, output) {
        (0, &[value], [result]) => *result = rules::duration(value).unwrap_or(0.0),
        (1, &[value, limit], [result]) => {
            *result = rules::burst_duration(value, limit).unwrap_or(0.0);
        }
        (2, &[duration, has_life, max_life, ref cells @ ..], output)
            if [0.0, 1.0].contains(&has_life)
                && cells.len() == output.len()
                && cells.len().is_multiple_of(3) =>
        {
            let max_life = (has_life == 1.0).then_some(max_life);
            for (&[birth_rate, lifetime, lifetime_range], out) in cells
                .as_chunks::<3>()
                .0
                .iter()
                .zip(output.as_chunks_mut::<3>().0)
            {
                let mut cell = CellRates {
                    birth_rate,
                    lifetime,
                    lifetime_range,
                };
                cell.clamp(duration, max_life);
                *out = [cell.birth_rate, cell.lifetime, cell.lifetime_range];
            }
        }
        (3..=5, &[limit, ref values @ ..], output) if values.len().is_multiple_of(2) => {
            return fill_rates(op, limit, values.as_chunks::<2>().0, output);
        }
        (6, [], output) => rules::even_times(output),
        (7, input, output) if input.len() == output.len() => {
            output
                .iter_mut()
                .zip(rules::normalize_times(input.iter().copied()))
                .for_each(|(out, time)| *out = time);
        }
        (8, &[has_times, ref values @ ..], output)
            if [0.0, 1.0].contains(&has_times)
                && values.len().is_multiple_of(5)
                && values.len() == output.len() =>
        {
            let frames = values.as_chunks::<5>().0;
            if frames.is_empty() || frames.len() > MOST_KEYFRAMES {
                return false;
            }
            return fill_keyframes(has_times == 1.0, frames, output.as_chunks_mut::<5>().0);
        }
        (9, &[lifetime, ref values @ ..], output)
            if !values.is_empty() && values.len().is_multiple_of(5) && output.len() == 10 =>
        {
            let frames = values.as_chunks::<5>().0.iter().map(decode_frame);
            let Some((start, speed)) = rules::fade_frames(frames, lifetime) else {
                return false;
            };
            output[..5].copy_from_slice(&encode_frame(start));
            output[5..].copy_from_slice(&speed.map_or([0.0; 5], encode_frame));
        }
        (10, &[lifetime, lifetime_range, max_life], [life, range]) => {
            let mut cell = CellRates {
                birth_rate: 0.0,
                lifetime,
                lifetime_range,
            };
            cell.bound_life(max_life);
            *life = cell.lifetime;
            *range = cell.lifetime_range;
        }
        _ => return false,
    }
    true
}

fn fill_rates(op: u32, limit: f64, cells: &[[f64; 2]], output: &mut [f64]) -> bool {
    let rates = cells.iter().map(|&[rate, span]| (rate, span));
    match (op, output) {
        (3, [scale]) => *scale = rules::cell_rate_scale_from_spans(rates, limit),
        (4, [scale]) => {
            *scale = f64::from(rules::cell_rate_scale_from_spans_f32(
                rates.map(|(rate, span)| (rate as f32, span as f32)),
                limit as f32,
            ));
        }
        (5, output) if output.len() == cells.len() => {
            let scale = rules::cell_rate_scale_from_spans(rates, limit);
            for (out, &[rate, _]) in output.iter_mut().zip(cells) {
                *out = if scale < 1.0 { rate * scale } else { rate };
            }
        }
        _ => return false,
    }
    true
}

fn decode_frame(&[time, r, g, b, a]: &[f64; 5]) -> ColorKeyframe {
    ColorKeyframe {
        time,
        rgba: [r, g, b, a],
    }
}

fn encode_frame(
    ColorKeyframe {
        time,
        rgba: [r, g, b, a],
    }: ColorKeyframe,
) -> [f64; 5] {
    [time, r, g, b, a]
}

fn fill_keyframes(has_times: bool, input: &[[f64; 5]], output: &mut [[f64; 5]]) -> bool {
    let mut frames = [ColorKeyframe {
        time: 0.0,
        rgba: [0.0; 4],
    }; MOST_KEYFRAMES];
    let mut times = [0.0; MOST_KEYFRAMES];
    let frames = &mut frames[..input.len()];
    let times = &mut times[..input.len()];
    for ((frame, time), row) in frames.iter_mut().zip(&mut *times).zip(input) {
        *frame = decode_frame(row);
        *time = frame.time;
    }
    if rules::prepare_keyframes(frames, has_times.then_some(times)).is_err() {
        return false;
    }
    for (out, &frame) in output.iter_mut().zip(frames.iter()) {
        *out = encode_frame(frame);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_clamp_cells_before_applying_the_shared_budget() {
        let mut cells = [0.0; 6];
        assert!(fill(
            2,
            &[5.0, 1.0, 2.0, 100.0, 1.0, 4.0, -5.0, 1.0, -1.0],
            &mut cells
        ));
        assert_eq!(cells, [100.0, 1.0, 1.0, 0.0, 1.0, 0.0]);
        let mut rates = [0.0; 2];
        assert!(fill(
            5,
            &[100.0, cells[0], cells[1] + cells[2], cells[3], 0.0],
            &mut rates
        ));
        assert_eq!(rates, [50.0, 0.0]);
        let unsupported = [1.0, 0.5];
        assert!(!fill(5, &unsupported, &mut rates));
        assert_eq!(rates, [50.0, 0.0]);
    }

    #[test]
    fn rules_frames_preserve_ties_and_encode_missing_fade_speed() {
        let mut frames = [0.0; 15];
        let input = [
            1.0, 0.5, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 1.0, 1.0,
        ];
        assert!(fill(8, &input, &mut frames));
        assert_eq!(&frames[5..10], &[0.5, 1.0, 0.0, 0.0, 0.0]);
        let mut fade = [1.0; 10];
        assert!(fill(9, &[&[2.0], frames.as_slice()].concat(), &mut fade));
        assert_eq!(&fade[..5], &frames[..5]);
        assert_eq!(&fade[5..], &[0.0; 5]);
    }
}
