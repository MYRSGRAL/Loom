use crate::list::GradientPicture;

pub type Ink = [f64; 4];
pub const MAX_INKS: usize = 97;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Order {
    Inward,
    Outward,
    Apart,
}

pub fn mix(from: Ink, to: Ink, t: f64) -> Ink {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t)
}

pub fn count(radius: f64, inks: impl IntoIterator<Item = Ink>) -> usize {
    let mut previous = None::<Ink>;
    let mut translucent = false;
    let mut changes = [0.; 4];
    for ink in inks {
        translucent |= ink[3] < 1.;
        if let Some(old) = previous {
            let fade = ink[3] - old[3];
            for i in 0..3 {
                let turn = ink[i] - old[i];
                changes[i] += (turn * old[3] + old[i] * fade)
                    .abs()
                    .max((turn * ink[3] + ink[i] * fade).abs());
            }
            changes[3] += fade.abs();
        }
        previous = Some(ink);
    }
    let steps = (changes.into_iter().fold(0., f64::max) * 255. / 4.).ceil();
    let smooth = (radius / 3.).max(radius.min(steps)).clamp(16., 96.).ceil();
    if translucent {
        smooth.min(steps.max(8.)) as usize
    } else {
        smooth as usize
    }
}

pub fn overlays(inks: impl IntoIterator<Item = Ink>, out: &mut [Ink]) -> bool {
    let whole = |v: f64| (v.clamp(0., 1.) * 255.).round() / 255.;
    let mut below = [0.; 4];
    for (i, ink) in inks.into_iter().enumerate() {
        let Some(layer) = out.get_mut(i) else {
            return false;
        };
        let a = if below[3] >= 1. || ink[3] >= 1. {
            whole(ink[3])
        } else {
            whole((ink[3] - below[3]) / (1. - below[3]))
        };
        let rest = 1. - a;
        for c in 0..4 {
            let goal = if c == 3 { ink[3] } else { ink[c] * ink[3] };
            let part = if c == 3 {
                1.
            } else if a > 0. {
                whole((goal - below[c] * rest) / a)
            } else {
                0.
            };
            layer[c] = if c == 3 { a } else { part };
            below[c] = part * a + below[c] * rest;
            if (below[c] - goal).abs() >= 0.012 {
                return false;
            }
        }
    }
    true
}

pub fn rings(
    stops: &[(f64, Ink)],
    radius: f64,
    out: &mut [Ink; MAX_INKS],
) -> Option<(Order, usize)> {
    let first = *stops.first()?;
    let last = stops.last()?.1;
    let sample = |at: f64| {
        let mut low = first;
        for &(t, color) in stops {
            if t >= at {
                return if t > low.0 {
                    mix(low.1, color, ((at - low.0) / (t - low.0)).clamp(0., 1.))
                } else {
                    color
                };
            }
            low = (t, color);
        }
        last
    };
    let fill = |out: &mut [Ink], n: usize| {
        for (i, value) in out[..n].iter_mut().enumerate() {
            *value = sample((i as f64 + 0.5) / n as f64);
        }
        out[n] = last;
    };
    let n = count(radius, stops.iter().map(|s| s.1));
    let mut raw = [[0.; 4]; MAX_INKS];
    fill(&mut raw, n);
    if overlays(raw[..=n].iter().rev().copied(), out) {
        return Some((Order::Inward, n));
    }
    if overlays(raw[..=n].iter().copied(), out) {
        return Some((Order::Outward, n));
    }
    let n = n.max(24);
    fill(out, n);
    Some((Order::Apart, n))
}

impl GradientPicture {
    pub fn contained_ellipse(self) -> bool {
        let Some([rx, ry]) = self.radius else {
            return false;
        };
        let f = self.shape.frame;
        let (w, h) = (rx * f.width, ry * f.height);
        let (x, y) = (self.center[0] * f.width, self.center[1] * f.height);
        if x - w < -0.01 || y - h < -0.01 || x + w > f.width + 0.01 || y + h > f.height + 0.01 {
            return false;
        }
        for (i, (cx, cy)) in [
            (x, y),
            (f.width - x, y),
            (f.width - x, f.height - y),
            (x, f.height - y),
        ]
        .into_iter()
        .enumerate()
        {
            let r = f64::from(self.shape.radii[i]).min(f.width.min(f.height) / 2.);
            if r <= 0. {
                continue;
            }
            let covers = |a: f64, b: f64| ((a - cx) / w).hypot((b - cy) / h) < 0.999;
            if cx < r && cy < r && cx > 0. && cy > 0. && (r - cx).hypot(r - cy) > r {
                return false;
            }
            if covers(0., 0.)
                || (0..=8).any(|step| {
                    let t = f64::from(step) * std::f64::consts::PI / 16.;
                    covers(r * (1. - t.cos()), r * (1. - t.sin()))
                })
            {
                return false;
            }
        }
        true
    }
}
