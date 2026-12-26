use super::{Scene, Shape, Surface};
use gpui::{Bounds, Pixels};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Damage {
    None,
    Full,
    Pixels {
        left: u32,
        top: u32,
        right: u32,
        bottom: u32,
    },
}

fn differing<'a, T: PartialEq>(before: &'a [T], after: &'a [T]) -> (&'a [T], &'a [T]) {
    let prefix = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    let before = &before[prefix..];
    let after = &after[prefix..];
    let suffix = before
        .iter()
        .rev()
        .zip(after.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (
        &before[..before.len() - suffix],
        &after[..after.len() - suffix],
    )
}

pub(super) fn changed(old: &Scene, new: &Scene, surface: Surface) -> Damage {
    if old == new {
        return Damage::None;
    }
    let before = old.items();
    let after = new.items();
    if old.stops() != new.stops()
        || before.iter().chain(after).any(|item| {
            !matches!(
                item.shape,
                Shape::Specks(..)
                    | Shape::Quad(..)
                    | Shape::Shadow(..)
                    | Shape::Image(..)
                    | Shape::Text(..)
            )
        })
    {
        return Damage::Full;
    }
    let (before, after) = differing(before, after);
    let mut region: Option<Bounds<Pixels>> = None;
    let mut include = |bounds: Bounds<Pixels>, clip| {
        let bounds = bounds.intersect(&clip);
        if !bounds.is_empty() {
            region = Some(region.map_or(bounds, |r| r.union(&bounds)));
        }
    };
    let painted = |bounds| super::super::as_painted(bounds, surface.scale);
    if let ([a], [b]) = (before, after)
        && a.clip == b.clip
        && let (Shape::Specks(old), Shape::Specks(new)) = (&a.shape, &b.shape)
    {
        let (old, new) = differing(old, new);
        for speck in old.iter().chain(new) {
            include(painted(speck.bounds()), a.clip);
        }
    } else {
        for item in before.iter().chain(after) {
            match &item.shape {
                Shape::Quad(bounds, ..) => include(painted(*bounds), item.clip),
                Shape::Image(draw) => include(draw.bounds, item.clip),
                Shape::Shadow(..) => match super::super::layer::drawn(item) {
                    Some(b) => include(b, item.clip),
                    None => return Damage::Full,
                },
                Shape::Specks(values) => {
                    for speck in values {
                        include(painted(speck.bounds()), item.clip);
                    }
                }
                _ => return Damage::Full,
            }
        }
    }
    let Some(region) = region else {
        return Damage::None;
    };
    let device = |point| f64::from(f32::from(point)) * f64::from(surface.scale);
    let low = |point| (device(point).floor() - 1.).max(0.) as u32;
    let high = |point, size: f32| {
        (device(point).ceil() + 1.).min(f64::from((size * surface.scale).ceil())) as u32
    };
    Damage::Pixels {
        left: low(region.left()),
        top: low(region.top()),
        right: high(region.right(), surface.width),
        bottom: high(region.bottom(), surface.height),
    }
}
