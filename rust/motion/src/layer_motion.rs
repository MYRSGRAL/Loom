use crate::number::{max, min};
use crate::{Curve, Point, Rect, Size, transforms::Matrix};
use std::collections::{HashMap, HashSet};

pub fn axis_aligned(Matrix(m): Matrix) -> bool {
    [1, 2, 3, 4, 6, 7, 8, 9, 11].into_iter().all(|i| m[i] == 0.) && m[10] == 1. && m[15] == 1.
}
pub fn scale_axis(a: Matrix, b: Matrix) -> Option<(&'static str, f64)> {
    if !axis_aligned(a) || !axis_aligned(b) || a.0[12..15] != b.0[12..15] {
        return None;
    }
    match (a.0[0] != b.0[0], a.0[5] != b.0[5]) {
        (true, false) => Some(("transform.scale.x", a.0[0])),
        (false, true) => Some(("transform.scale.y", a.0[5])),
        _ => None,
    }
}
pub fn zoom_eligible(transform: Matrix, old: Size, new: Size) -> bool {
    axis_aligned(transform) && transform.0[0] > 0. && transform.0[5] > 0. && crate::follow::uniform(old, new, 0.02)
}

#[derive(Debug, PartialEq)]
pub struct PixelStepTrack {
    pub values: Vec<f64>,
    pub times: Vec<f64>,
}
impl PixelStepTrack {
    pub const MAXIMUM_STEPS: usize = 4096;
    pub fn new(from: f64, to: f64, scale: f64, controls: impl FnOnce() -> [f64; 4]) -> Option<Self> {
        if ![from, to, scale].iter().all(|v| v.is_finite()) {
            return None;
        }
        let scale = scale.max(1.);
        let start = (from * scale).round() / scale;
        let end = (to * scale).round() / scale;
        let step = if end > start { 1. } else { -1. } / scale;
        let count = ((end - start) / step).round();
        if !(1.0..=Self::MAXIMUM_STEPS as f64).contains(&count) {
            return None;
        }
        let count = count as usize;
        let controls = controls();
        let mut values = Vec::with_capacity(count + 1);
        let mut times = Vec::with_capacity(count + 2);
        values.push(start);
        times.push(0.);
        for index in 1..=count {
            let mid = start + step * (index as f64 - 0.5);
            times.push(Self::time(min(1., max(0., (mid - from) / (to - from))), controls));
            values.push(start + step * index as f64);
        }
        times.push(1.);
        Some(Self { values, times })
    }
    pub fn time(progress: f64, [x1, y1, x2, y2]: [f64; 4]) -> f64 {
        let cubic = |u: f64, a: f64, b: f64| 3. * a * u * (1. - u) * (1. - u) + 3. * b * u * u * (1. - u) + u * u * u;
        let (mut low, mut high) = (0., 1.);
        for _ in 0..40 {
            let u = (low + high) / 2.;
            if cubic(u, y1, y2) < progress { low = u } else { high = u }
        }
        cubic((low + high) / 2., x1, x2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchedPlace {
    pub frame: Rect,
    pub corner: f64,
    pub retiring: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchedMove {
    pub position: Point,
    pub size: Size,
    pub corner: Option<f64>,
    pub shadow_radius: Option<f64>,
    pub retire: Option<u64>,
}
impl MatchedPlace {
    pub fn movement(self, host_frame: Rect, anchor: Point, radius: f64, has_shadow_path: bool) -> MatchedMove {
        MatchedMove {
            position: Point {
                x: host_frame.min_x() + host_frame.width() * anchor.x,
                y: host_frame.min_y() + host_frame.height() * anchor.y,
            },
            size: host_frame.size,
            corner: (self.corner != radius).then_some(self.corner),
            shadow_radius: has_shadow_path
                .then_some(min(self.corner, min(host_frame.width() / 2., host_frame.height() / 2.))),
            retire: self.retiring,
        }
    }
}
pub fn matched_curve(style: Option<Curve>, seconds: f64, limit: f64, update: Option<Curve>, duration: f64) -> Curve {
    style.unwrap_or_else(|| {
        if seconds > 0. {
            Curve::named("default", min(seconds, limit), 0.)
        } else {
            update.unwrap_or_else(|| Curve::named("easeOut", duration, 0.))
        }
    })
}
#[derive(Default)]
pub struct MatchedViews {
    shown: Vec<(String, u64, MatchedPlace)>,
    before: Vec<(String, u64, MatchedPlace)>,
    left: HashMap<String, (u64, MatchedPlace)>,
    indexed: bool,
    taken: HashSet<u64>,
}
impl MatchedViews {
    pub fn begin(&mut self, leaving: bool) {
        if !leaving {
            self.taken.clear()
        }
        std::mem::swap(&mut self.shown, &mut self.before);
        self.shown.clear();
        self.left.clear();
        self.indexed = false;
    }
    pub fn note(&mut self, id: &str, link: u64, place: MatchedPlace) {
        self.shown.push((id.to_owned(), link, place))
    }
    pub fn add_left(&mut self, id: &str, link: u64, place: MatchedPlace) {
        if !id.is_empty() {
            self.before.push((id.to_owned(), link, place))
        }
    }
    pub fn take(&mut self, id: &str, attached: impl Fn(u64) -> bool) -> Option<MatchedPlace> {
        if id.is_empty() || self.before.is_empty() {
            return None;
        }
        if !self.indexed {
            for (key, link, place) in &self.before {
                if !attached(*link) {
                    self.left.insert(key.clone(), (*link, *place));
                }
            }
            self.indexed = true;
        }
        let (link, place) = self.left.remove(id)?;
        self.taken.insert(link);
        Some(place)
    }
    pub fn is_taken(&self, link: u64) -> bool {
        self.taken.contains(&link)
    }
    pub fn clear(&mut self) {
        self.before.clear();
        self.shown.clear();
        self.taken.clear();
        self.left.clear();
        self.indexed = false;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelAxis {
    PositionX,
    PositionY,
    TranslationX,
    TranslationY,
}

#[derive(Clone, Copy, PartialEq)]
struct PixelKey {
    axis: PixelAxis,
    from: f64,
    to: f64,
    scale: f64,
    curve: Curve,
}

#[derive(Default)]
pub struct PixelSteps {
    tracks: Vec<(PixelKey, std::sync::Arc<PixelStepTrack>)>,
}

pub enum PixelAction {
    Discrete(PixelAxis, std::sync::Arc<PixelStepTrack>),
    Transform(Matrix),
}

impl PixelSteps {
    pub const CACHE_LIMIT: usize = 64;

    pub fn track(
        &mut self,
        axis: PixelAxis,
        from: f64,
        to: f64,
        scale: f64,
        curve: Curve,
    ) -> Option<std::sync::Arc<PixelStepTrack>> {
        let key = PixelKey { axis, from, to, scale, curve };
        if let Some((_, track)) = self.tracks.iter().find(|(k, _)| *k == key) {
            return Some(track.clone());
        }
        let made = std::sync::Arc::new(PixelStepTrack::new(from, to, scale, || match curve.kind {
            crate::CurveKind::Bezier(points) => points,
            crate::CurveKind::Preset(p) => p.control_points().map(|n| f64::from(n as f32)),
            crate::CurveKind::Spring { .. } => [0., 0., 1., 1.],
        })?);
        if self.tracks.len() >= Self::CACHE_LIMIT {
            self.tracks.clear();
        }
        self.tracks.push((key, made.clone()));
        Some(made)
    }

    pub fn position(&mut self, from: Point, to: Point, scale: f64, curve: Curve, mut put: impl FnMut(PixelAction)) {
        if matches!(curve.kind, crate::CurveKind::Spring { .. }) {
            return;
        }
        for (axis, a, b) in [(PixelAxis::PositionX, from.x, to.x), (PixelAxis::PositionY, from.y, to.y)] {
            if let Some(t) = self.track(axis, a, b, scale, curve) {
                put(PixelAction::Discrete(axis, t))
            }
        }
    }

    pub fn transform(&mut self, from: Matrix, to: Matrix, scale: f64, curve: Curve, mut put: impl FnMut(PixelAction)) {
        if matches!(curve.kind, crate::CurveKind::Spring { .. }) {
            return;
        }
        let mut aligned = from;
        aligned.0[12..14].copy_from_slice(&to.0[12..14]);
        if aligned != to {
            put(PixelAction::Transform(from));
            return;
        }
        for (i, axis) in [(12, PixelAxis::TranslationX), (13, PixelAxis::TranslationY)] {
            if let Some(t) = self.track(axis, from.0[i], to.0[i], scale, curve) {
                put(PixelAction::Discrete(axis, t))
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct LayerGeometry {
    pub bounds: Rect,
    pub transform: bool,
    pub children_transformed: bool,
    pub placement: Placement,
}

#[derive(Clone, Copy)]
pub enum Placement {
    Model { position: Point, anchor: Point },
    Native(Rect),
}

pub fn plain_origin(chain: &[LayerGeometry], ancestor_origin: Option<Point>) -> Option<Point> {
    if ancestor_origin? != Point::default() {
        return None;
    }
    let mut origin = Point::default();
    for layer in chain {
        if layer.bounds.origin != Point::default() || layer.transform || layer.children_transformed {
            return None;
        }
        match layer.placement {
            Placement::Native(frame) => {
                origin.x += frame.min_x();
                origin.y += frame.min_y();
            }
            Placement::Model { position, anchor } => {
                origin.x += position.x - layer.bounds.width() * anchor.x;
                origin.y += position.y - layer.bounds.height() * anchor.y;
            }
        }
    }
    Some(origin)
}

pub fn mirror_sign(track: &str, layer_scale: f64, scale: f64, x: f64, y: f64) -> f64 {
    let side = match track {
        "scale" | "rotation" => 1.,
        "scaleX" => scale * x,
        "scaleY" => scale * y,
        _ => return 1.,
    };
    if (layer_scale < 0.) == (side < 0.) { 1. } else { -1. }
}
