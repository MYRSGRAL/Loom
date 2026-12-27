use crate::number::{max, min};
use crate::{Point, Rect, SwipeLayout, SwipeMotion, icon_plays_in};

pub const FRAME_RATE: f64 = 120.;
pub const HORIZON: usize = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Row,
    Strip,
    Surface,
    Slot(usize),
    Background(usize),
    Icon(usize),
    Title(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    Position,
    Bounds,
    Opacity,
    CornerRadius,
    Transform,
    ContentScale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Point,
    Size,
    Number,
    Translation,
    Scale,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Value {
    pub kind: Kind,
    pub components: [f64; 3],
}

impl Value {
    pub fn new(kind: Kind, a: f64, b: f64) -> Self {
        Self { kind, components: [a, b, 0.] }
    }
    fn tolerance(self) -> f64 {
        match self.kind {
            Kind::Number => 0.001,
            Kind::Scale => 0.0001,
            _ => 0.02,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Track {
    pub part: Part,
    pub property: Property,
    first: Value,
    last: Value,
    origin: Value,
    count: usize,
    anchor: usize,
    constant: bool,
    scalar: bool,
    low: [f64; 3],
    high: [f64; 3],
    kept: Vec<(usize, Value)>,
}

impl Track {
    pub fn new(part: Part, property: Property, first: Value) -> Self {
        Self {
            part,
            property,
            first,
            last: first,
            origin: first,
            count: 1,
            anchor: 0,
            constant: true,
            scalar: true,
            low: [f64::NEG_INFINITY; 3],
            high: [f64::INFINITY; 3],
            kept: Vec::new(),
        }
    }
    pub fn samples(&self) -> usize {
        self.count
    }
    pub fn animates(&self) -> bool {
        !self.constant
    }
    pub fn keyframes(&self) -> impl Iterator<Item = (usize, Value)> + '_ {
        std::iter::once((0, self.first))
            .chain(self.kept.iter().copied())
            .chain(std::iter::once((self.count - 1, self.last)))
    }
    pub fn key_path(&self) -> &'static str {
        if self.scalar {
            match (self.first.kind, self.property) {
                (Kind::Point, Property::Position) => return "position.x",
                (Kind::Size, _) => return "bounds.size.width",
                (Kind::Translation, _) => return "transform.translation.x",
                _ => (),
            }
        }
        match self.property {
            Property::Position => "position",
            Property::Bounds => "bounds",
            Property::Opacity => "opacity",
            Property::CornerRadius => "cornerRadius",
            Property::Transform => "transform",
            Property::ContentScale => "sublayerTransform.scale",
        }
    }
    pub fn feed(&mut self, value: Value) {
        let step = self.count;
        self.count = self.count.saturating_add(1);
        if self.constant && value == self.first {
            self.last = value;
            return;
        }
        self.constant = false;
        self.scalar &= value.components[1..] == self.first.components[1..];
        let prev = step - 1;
        let tolerance = self.first.tolerance();
        let mut fits = true;
        for j in 0..3 {
            let origin = self.origin.components[j];
            if prev > self.anchor {
                let span = (prev - self.anchor) as f64;
                self.low[j] = max(self.low[j], (self.last.components[j] - tolerance - origin) / span);
                self.high[j] = min(self.high[j], (self.last.components[j] + tolerance - origin) / span);
            }
            let slope = (value.components[j] - origin) / (step - self.anchor) as f64;
            fits &= slope >= self.low[j] && slope <= self.high[j];
        }
        if !fits {
            self.anchor = prev;
            self.origin = self.last;
            self.kept.push((prev, self.last));
            self.low = [f64::NEG_INFINITY; 3];
            self.high = [f64::INFINITY; 3];
        }
        self.last = value;
    }
}

pub struct Scene<'a> {
    pub layout: &'a SwipeLayout,
    pub row: bool,
    pub surface: bool,
    pub strip_follows: bool,
    pub surface_follows: bool,
    pub origin: Point,
}

impl Scene<'_> {
    pub fn emit(&self, motion: &SwipeMotion, mut put: impl FnMut(Part, Property, Value)) {
        use Property::*;
        let h = self.layout.header(motion);
        let number = |v| Value::new(Kind::Number, v, 0.);
        let translation = |v| Value::new(Kind::Translation, v, 0.);
        let point = |x, y| Value::new(Kind::Point, x, y);
        let size = |r: Rect| Value::new(Kind::Size, r.width(), r.height());
        if self.row {
            put(Part::Row, Transform, translation(h.offset))
        }
        let (x, y) = if self.strip_follows {
            (h.strip.min_x() - h.offset, h.strip.min_y())
        } else {
            (self.origin.x + h.strip.min_x(), self.origin.y + h.strip.min_y())
        };
        put(Part::Strip, Position, point(x, y));
        put(Part::Strip, Bounds, size(h.strip));
        if self.surface {
            put(Part::Surface, Opacity, number(h.surface_opacity));
            if !self.surface_follows {
                put(Part::Surface, Transform, translation(h.offset))
            }
        }
        for i in 0..self.layout.buttons.len() {
            let g = self.layout.button_frame(motion, i, h.distance);
            put(Part::Slot(i), Position, point(g.slot.mid_x(), g.slot.mid_y()));
            put(Part::Slot(i), Bounds, size(g.slot));
            put(Part::Slot(i), Opacity, number(g.opacity));
            put(Part::Slot(i), ContentScale, Value::new(Kind::Scale, if g.scale >= 0.999 { 1. } else { g.scale }, 0.));
            put(Part::Background(i), Position, point(g.background.min_x(), g.background.min_y()));
            put(Part::Background(i), Bounds, size(g.background));
            put(Part::Background(i), CornerRadius, number(g.radius));
            put(Part::Icon(i), Position, point(g.icon.min_x(), g.icon.min_y()));
            put(Part::Icon(i), Bounds, size(g.icon));
            put(Part::Title(i), Position, point(g.title.min_x(), g.title.min_y()));
            put(Part::Title(i), Bounds, size(g.title));
            put(Part::Title(i), Opacity, number(g.title_opacity));
        }
    }
    pub fn simulate(&self, mut motion: SwipeMotion, horizon: usize, icons: &[usize], playing: &[bool]) -> Simulation {
        let mut tracks = Vec::new();
        self.emit(&motion, |p, k, v| tracks.push(Track::new(p, k, v)));
        let mut playing = playing.to_vec();
        let mut changes = Vec::new();
        let mut steps = 0;
        while !motion.is_at_rest() && steps < horizon.min(HORIZON) {
            motion.advance(1. / FRAME_RATE);
            steps += 1;
            let mut targets = tracks.iter_mut();
            self.emit(&motion, |_, _, v| {
                if let Some(track) = targets.next() {
                    track.feed(v)
                }
            });
            for &i in icons {
                if i >= self.layout.buttons.len() {
                    continue;
                }
                if let Some(old) = playing.get_mut(i) {
                    let next = icon_plays_in(&motion, i, self.layout, *old);
                    if next != *old {
                        *old = next;
                        changes.push((steps, i, next));
                    }
                }
            }
        }
        Simulation { motion, tracks, steps, changes }
    }
}

pub struct Simulation {
    pub motion: SwipeMotion,
    pub tracks: Vec<Track>,
    pub steps: usize,
    pub changes: Vec<(usize, usize, bool)>,
}
