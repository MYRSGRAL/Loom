use super::{frame::Writer, input::{integer, number}};
use loom_runtime::{display::{PinBounds, PinLayer}, session::Input};

fn bounds(input: Input<'_>) -> Option<PinBounds> {
    let Input::List(fields) = input else { return None };
    let [start, end, height, line] = fields else { return None };
    Some(PinBounds { start: number(*start)?, end: number(*end)?, height: number(*height)?, line: number(*line)? })
}

pub(super) fn motion(end: Input<'_>, old: Input<'_>, from: Input<'_>, to: Input<'_>, out: &mut Writer) -> Option<()> {
    let optional = |value| match value { Input::Null => Some(None), value => number(value).map(Some) };
    let mut frames = Vec::new();
    bounds(end)?.motion(bounds(old)?, optional(from)?, optional(to)?, |t, y| frames.push((t, y)));
    out.count(frames.len())?;
    for (time, y) in frames { out.floats(&[time, y])?; }
    Some(())
}

pub(super) fn resolve(viewport: f64, origin: f64, specs: &[Input<'_>], out: &mut Writer) -> Option<()> {
    let layers = specs.iter().map(|spec| {
        if matches!(spec, Input::Null) { return Some(PinLayer::default()) }
        let Input::List(fields) = *spec else { return None };
        let [start, end, last_height, first, target, Input::Bool(before), Input::Bool(lower), level, top, bottom, height, line] = fields else { return None };
        let bounds = PinBounds { start: number(*top)?, end: number(*bottom)?, height: number(*height)?, line: number(*line)? };
        Some(PinLayer::resolve(number(*start)?, number(*end)?, number(*last_height)?, origin, viewport,
            integer(*first)?, integer(*target)?, *before, *lower, integer(*level)?, bounds).unwrap_or_default())
    }).collect::<Option<Vec<_>>>()?;
    let mut leaders = vec![0; layers.len()];
    out.count(layers.len())?;
    for layer in &layers {
        out.byte((layer.edge != 0).into())?;
        if layer.edge == 0 { continue }
        let b = layer.bounds;
        out.floats(&[b.start, b.end, b.height, b.line])?;
        let count = layer.leaders(&layers, &mut leaders);
        out.count(count)?;
        for &leader in &leaders[..count] { out.count(leader)?; }
    }
    Some(())
}
