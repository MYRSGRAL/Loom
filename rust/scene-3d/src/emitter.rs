use super::*;
const STEP: f32 = 1. / 60.;
impl Trust {
    pub fn particles(self) -> usize {
        match self {
            Self::Untrusted => 1000,
            Self::User => 4000,
            Self::App => 8000,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Keys {
    times: Vec<f32>,
    segments: Vec<(V4, V4)>,
}
impl Keys {
    pub fn new(data: &[(f32, V4)]) -> Option<Self> {
        let mut times = Vec::new();
        let mut segments = Vec::new();
        let mut last = 0.;
        let mut value = data.first()?.1;
        for (i, &(t, v)) in data.iter().take(16).enumerate() {
            let t = scalar(t.into(), 0.).clamp(0., 1.).max(last);
            let slope = if i > 0 && t > last {
                sub(v, value).map(|n| n / (t - last))
            } else {
                [0.; 4]
            };
            segments.push((sub(value, scale(slope, last)), slope));
            times.push(t);
            value = v;
            last = t
        }
        segments.push((value, [0.; 4]));
        Some(Self { times, segments })
    }
    pub fn times(&self) -> &[f32] {
        &self.times
    }
    pub fn at(&self, t: f32) -> V4 {
        let (a, b) = self.segments[self.times.partition_point(|x| *x <= t)];
        add(a, scale(b, t))
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Field {
    at: V,
    axis: Option<V>,
    strength: f32,
    half: Option<V>,
}
impl Field {
    pub fn new(kind: &str, at: V, axis: V, strength: f32, size: Option<V>) -> Option<Self> {
        let axis = match kind {
            "radial" => None,
            "vortex" => Some(if length(axis) > 1e-4 {
                normalized(axis)
            } else {
                [0., 1., 0.]
            }),
            _ => return None,
        };
        Some(Self {
            at,
            axis,
            strength: scalar(strength.into(), 1.).clamp(-10000., 10000.),
            half: size.map(|v| scale(v.map(f32::abs), 0.5)),
        })
    }
    pub fn acceleration(self, p: V) -> V {
        let d = sub(p, self.at);
        if self
            .half
            .is_some_and(|h| d.iter().zip(h).any(|(n, m)| n.abs() > m))
        {
            return [0.; 3];
        }
        if let Some(axis) = self.axis {
            let v = cross(axis, d);
            let l = length(v);
            if l > 1e-6 {
                scale(v, self.strength * length(d) / l)
            } else {
                [0.; 3]
            }
        } else {
            let q = dot(d, d).max(0.01);
            scale(d, self.strength / (q * q.sqrt()))
        }
    }
}
#[derive(Clone, Debug)]
pub struct EmitterSpec {
    pub image: String,
    pub frames: [i32; 2],
    pub fps: f32,
    pub rate: f32,
    pub life: [f32; 2],
    pub velocity: [f32; 2],
    pub direction: Option<V>,
    pub across: Option<[V; 2]>,
    pub spread: f32,
    pub area: V,
    pub volume: bool,
    pub gravity: V,
    pub fields: Vec<Field>,
    pub size: [f32; 2],
    pub color: u32,
    pub variation: V4,
    pub size_curve: Option<Keys>,
    pub color_curve: Option<Keys>,
    pub opacity_curve: Option<Keys>,
    pub intensity: [f32; 2],
    pub angle: [f32; 2],
    pub stretch: f32,
    pub facing: Option<V>,
    pub additive: bool,
    pub warm_up: f32,
    pub speed: f32,
    pub seed: u32,
}
impl Default for EmitterSpec {
    fn default() -> Self {
        Self {
            image: String::new(),
            frames: [1; 2],
            fps: 0.,
            rate: 10.,
            life: [1.; 2],
            velocity: [1.; 2],
            direction: Some([0., 1., 0.]),
            across: None,
            spread: 0.,
            area: [0.; 3],
            volume: false,
            gravity: [0.; 3],
            fields: vec![],
            size: [0.1; 2],
            color: u32::MAX,
            variation: [0.; 4],
            size_curve: None,
            opacity_curve: None,
            color_curve: None,
            intensity: [1.; 2],
            angle: [0.; 2],
            stretch: 0.,
            facing: None,
            additive: false,
            warm_up: 0.,
            speed: 1.,
            seed: 1,
        }
    }
}
fn bounded(x: f32, default: f32, min: f32, max: f32) -> f32 {
    scalar(x.into(), default).clamp(min, max)
}
impl EmitterSpec {
    fn admitted(&self) -> Self {
        let mut s = Self {
            image: self.image.chars().take(200).collect(),
            fields: self.fields.iter().take(4).copied().collect(),
            frames: self.frames,
            fps: self.fps,
            rate: self.rate,
            life: self.life,
            velocity: self.velocity,
            direction: self.direction,
            across: self.across,
            spread: self.spread,
            area: self.area,
            volume: self.volume,
            gravity: self.gravity,
            size: self.size,
            color: self.color,
            variation: self.variation,
            size_curve: self.size_curve.clone(),
            color_curve: self.color_curve.clone(),
            opacity_curve: self.opacity_curve.clone(),
            intensity: self.intensity,
            angle: self.angle,
            stretch: self.stretch,
            facing: self.facing,
            additive: self.additive,
            warm_up: self.warm_up,
            speed: self.speed,
            seed: self.seed,
        };
        s.frames = s.frames.map(|v| v.clamp(1, 64));
        s.fps = bounded(s.fps, 0., 0., 120.);
        s.rate = bounded(s.rate, 10., 0., 10000.);
        s.life = s.life.map(|x| bounded(x, 1., 0.02, 60.));
        s.velocity = s.velocity.map(|x| bounded(x, 1., -1000., 1000.));
        s.direction = s.direction.map(|v| v.map(|x| bounded(x, 0., -100., 100.)));
        s.spread = bounded(s.spread, 0., 0., 180.) * PI / 180.;
        s.area = s.area.map(|x| bounded(x.abs(), 0., 0., 1000.));
        s.gravity = s.gravity.map(|x| bounded(x, 0., -100., 100.));
        s.size = s.size.map(|x| bounded(x, 0.1, 0., 100.));
        s.intensity = s.intensity.map(|x| bounded(x, 1., 0., 100.));
        s.angle = s.angle.map(|x| bounded(x, 0., -3600., 3600.) * (PI / 180.));
        for range in [
            &mut s.life,
            &mut s.velocity,
            &mut s.size,
            &mut s.intensity,
            &mut s.angle,
        ] {
            if range[0] > range[1] {
                range.swap(0, 1)
            }
        }
        s.stretch = bounded(s.stretch, 0., 0., 10.);
        s.facing = s.facing.filter(|v| length(*v) > 1e-4).map(normalized);
        s.warm_up = bounded(s.warm_up, 0., 0., 30.);
        s.speed = bounded(s.speed, 1., 0., 20.);
        s
    }
    pub fn instance(&self, p: Particle) -> Instance {
        let t = p.age / p.life;
        let mut color = p.color;
        if let Some(c) = &self.color_curve {
            color = mul(color, c.at(t))
        }
        if let Some(c) = &self.opacity_curve {
            color[3] *= c.at(t)[0]
        }
        color[3] = color[3].clamp(0., 1.);
        let mut place = point(p.position);
        place[3] = (p.size * self.size_curve.as_ref().map_or(1., |c| c.at(t)[0])).max(0.);
        let mut motion = point(scale(p.velocity, self.stretch));
        motion[3] = p.angle;
        let [x, y] = self.frames.map(|i| i.clamp(1, 64) as f32);
        let frame = if x * y > 1. {
            p.age * self.fps % (x * y)
        } else {
            0.
        };
        Instance {
            place,
            motion,
            color,
            extra: [frame, x, y, 0.],
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Instance {
    pub place: V4,
    pub motion: V4,
    pub color: V4,
    pub extra: V4,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub position: V,
    pub velocity: V,
    pub color: V4,
    pub age: f32,
    pub life: f32,
    pub size: f32,
    pub angle: f32,
}
impl Particle {
    fn drift(&mut self, t: f32) {
        self.position = add(self.position, scale(self.velocity, t));
        self.age += t
    }
}
struct Random(u64);
impl Random {
    fn new(seed: u32) -> Self {
        Self(
            (seed as u64)
                .wrapping_mul(0x9e3779b97f4a7c15)
                .wrapping_add(0x2545f4914f6cdd1d),
        )
    }
    fn unit(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((((self.0 >> 33) ^ (self.0 >> 14)) as u32) >> 8) as f32 / 16777216.
    }
    fn range(&mut self, [a, b]: [f32; 2]) -> f32 {
        if a == b { a } else { a + (b - a) * self.unit() }
    }
    fn offset<const N: usize>(&mut self) -> [f32; N] {
        std::array::from_fn(|_| self.unit() - 0.5)
    }
}
pub fn varied([r, g, b, a]: V4, delta: V4) -> V4 {
    if delta == [0.; 4] {
        return [r, g, b, a];
    }
    let high = r.max(g).max(b);
    let range = high - r.min(g).min(b);
    let h = if range <= 0. {
        0.
    } else if high == r {
        (g - b) / range
    } else if high == g {
        2. + (b - r) / range
    } else {
        4. + (r - g) / range
    };
    let h = h / 6. + delta[0];
    let h = h - h.floor();
    let s = ((if high > 0. { range / high } else { 0. }) + delta[1]).clamp(0., 1.);
    let v = (high + delta[2]).max(0.);
    let channel = |n: f32| {
        let k = (n + h * 6.) % 6.;
        v - v * s * k.min(4. - k).clamp(0., 1.)
    };
    [
        channel(5.),
        channel(3.),
        channel(1.),
        (a + delta[3]).clamp(0., 1.),
    ]
}
fn basis(d: V) -> [V; 2] {
    let l = length(d);
    if l <= 1e-6 {
        return [[0.; 3]; 2];
    }
    let n = d.map(|x| x / l);
    let a = normalized(cross(
        if n[1].abs() < 0.9 {
            [0., 1., 0.]
        } else {
            [1., 0., 0.]
        },
        n,
    ));
    [scale(a, l), scale(cross(n, a), l)]
}
pub struct Emitter {
    spec: EmitterSpec,
    particles: Vec<Particle>,
    random: Random,
    due: f32,
    warmed: bool,
    base: V4,
    axes: [V; 2],
}
impl Emitter {
    pub fn new(s: &EmitterSpec) -> Self {
        let spec = s.admitted();
        let axes = spec
            .across
            .or_else(|| spec.direction.map(basis))
            .unwrap_or_default();
        Self {
            random: Random::new(spec.seed),
            base: linear(spec.color),
            axes,
            spec,
            particles: vec![],
            due: 0.,
            warmed: false,
        }
    }
    pub fn spec(&self) -> &EmitterSpec {
        &self.spec
    }
    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }
    pub fn active(&self) -> bool {
        self.spec.speed > 0. && (self.spec.rate > 0. || !self.particles.is_empty())
    }
    pub fn update(&mut self, s: &EmitterSpec) {
        let mut new = Self::new(s);
        if self.spec.seed == s.seed {
            new.warmed = self.warmed;
            new.due = self.due;
            new.random.0 = self.random.0
        } else {
            self.particles.clear()
        }
        new.particles = std::mem::take(&mut self.particles);
        *self = new
    }
    pub fn advance(&mut self, dt: f32, world: Matrix, budget: usize) {
        let budget = budget.min(8000);
        self.particles.truncate(budget);
        if !self.warmed {
            self.warmed = true;
            for _ in 0..(self.spec.warm_up / STEP).round() as usize {
                self.step(STEP * self.spec.speed, world, budget)
            }
        }
        if dt > 0. && dt.is_finite() {
            let dt = dt.min(1.);
            let steps = (dt / STEP - 0.01).ceil().max(1.);
            for _ in 0..steps as usize {
                self.step(dt / steps * self.spec.speed, world, budget)
            }
        }
    }
    fn step(&mut self, dt: f32, world: Matrix, budget: usize) {
        if dt <= 0. {
            return;
        }
        let s = &self.spec;
        let falls = s.gravity != [0.; 3] || !s.fields.is_empty();
        self.particles.retain_mut(|p| {
            p.drift(dt);
            if p.age >= p.life {
                return false;
            }
            if falls {
                let a = s
                    .fields
                    .iter()
                    .fold(s.gravity, |a, f| add(a, f.acceleration(p.position)));
                p.velocity = add(p.velocity, scale(a, dt))
            }
            true
        });
        self.due += s.rate * dt;
        let births = self.due as usize;
        self.due -= births as f32;
        for k in 0..births.min(budget.saturating_sub(self.particles.len())) {
            let mut p = self.born(world);
            p.drift(((self.due + (births - 1 - k) as f32) / self.spec.rate.max(1e-3)).min(dt));
            self.particles.push(p)
        }
    }
    fn born(&mut self, world: Matrix) -> Particle {
        let s = &self.spec;
        let r = &mut self.random;
        let speed = r.range(s.velocity);
        let v = if let Some(d) = s.direction {
            let rise = 1. - r.unit() * (1. - s.spread.cos());
            let turn = r.unit() * 2. * PI;
            let [a, b] = self.axes;
            let out = (1. - rise * rise).max(0.).sqrt();
            scale(
                add(
                    scale(d, rise),
                    scale(add(scale(a, turn.cos()), scale(b, turn.sin())), out),
                ),
                speed,
            )
        } else {
            let x = scale(r.offset::<3>(), 2.);
            let l = (1. + dot(x, x)).sqrt();
            scale(x.map(|n| n / l), speed)
        };
        let [x, y, z] = s.area;
        let mut pos = mul(r.offset(), s.area);
        if !s.volume && x.min(y).min(z) > 0. {
            let pick = r.unit() * (y * z + x * z + x * y);
            let side = if r.unit() < 0.5 { -0.5 } else { 0.5 };
            let i = if pick < y * z {
                0
            } else if pick < y * z + x * z {
                1
            } else {
                2
            };
            pos[i] = s.area[i] * side;
        }
        let position = xyz(transform(world, point(pos)));
        let velocity = xyz(transform(world, [v[0], v[1], v[2], 0.]));
        let c = varied(self.base, mul(s.variation, r.offset()));
        let life = r.range(s.life);
        let size = r.range(s.size);
        let i = r.range(s.intensity);
        Particle {
            position,
            velocity,
            color: mul(c, [i, i, i, 1.]),
            age: 0.,
            life,
            size,
            angle: r.range(s.angle),
        }
    }
}
