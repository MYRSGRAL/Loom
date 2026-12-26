use super::*;
type XY = [f64; 2];
type D4 = [f64; 4];
#[derive(Clone, Copy)]
pub struct Panel {
    pub size: XY,
    pub width: f32,
    pub frame: D4,
    pub view: Matrix,
    pub world: Matrix,
    pub centre: V,
    pub eye: V,
    pub shown: bool,
    pub depth: u8,
    pub mode: u8,
}
#[derive(Clone, Copy)]
pub struct Placement {
    pub matrix: Matrix,
    pub visible: bool,
    pub depth: f32,
    pub behind: bool,
    pub texture: bool,
}
impl Panel {
    pub fn place(self, occluded: impl FnOnce(V, f32) -> bool) -> Placement {
        let [w, h] = self.size.map(|n| n.max(1.) as f32);
        let [x, y, fw, fh] = self.frame;
        let units = if self.width > 0. {
            self.width / fw.max(1.) as f32
        } else {
            0.01
        };
        let viewport = [
            [w / 2., 0., 0., 0.],
            [0., -h / 2., 0., 0.],
            [0., 0., 0.001, 0.],
            [
                w / 2. - (x + fw / 2.) as f32,
                h / 2. - (y + fh / 2.) as f32,
                0.,
                1.,
            ],
        ];
        let mut local = IDENTITY;
        local[0][0] = units;
        local[1][1] = -units;
        local[2][2] = units;
        let matrix = multiply(multiply(multiply(viewport, self.view), self.world), local);
        let corners = multiply(self.view, self.world);
        let a = fw as f32 / 2. * units;
        let b = fh as f32 / 2. * units;
        let visible = self.shown
            && self.size.iter().all(|n| *n > 0.)
            && [[-a, -b], [a, -b], [-a, b], [a, b]]
                .iter()
                .all(|&[x, y]| transform(corners, [x, y, 0., 1.])[3] > 1e-3);
        let depth = length(sub(self.centre, self.eye));
        let behind = match self.depth {
            1 => false,
            2 => true,
            _ => visible && occluded(self.centre, depth),
        };
        Placement {
            matrix,
            visible,
            depth,
            behind,
            texture: self.mode == 1,
        }
    }
}
impl Placement {
    pub fn hittable(self) -> bool {
        self.visible && !self.behind
    }
    pub fn sort<T>(panels: &mut [(T, Self)]) {
        panels.sort_by(|a, b| b.1.depth.total_cmp(&a.1.depth))
    }
}
pub struct Slots {
    front: f64,
    back: f64,
}
impl Default for Slots {
    fn default() -> Self {
        Self {
            front: 1.,
            back: -1000.,
        }
    }
}
impl Slots {
    pub fn next(&mut self, behind: bool) -> f64 {
        let v = if behind {
            &mut self.back
        } else {
            &mut self.front
        };
        let result = *v;
        *v += 1.;
        result
    }
}
pub struct PanelProjection {
    across: D4,
    down: D4,
    origin: D4,
}
impl PanelProjection {
    pub fn new(m: Matrix, [x, y, w, h]: D4) -> Self {
        let [a, b, _, c] = m.map(|v| v.map(f64::from));
        let moved = |[i, j, k, l]: D4| [i + (x + w / 2.) * l, j + (y + h / 2.) * l, k, l];
        Self {
            across: moved(a),
            down: moved(b),
            origin: moved(std::array::from_fn(|i| {
                c[i] - a[i] * (w / 2.) - b[i] * (h / 2.)
            })),
        }
    }
    fn image(&self, [x, y]: XY) -> D4 {
        std::array::from_fn(|i| self.across[i] * x + self.down[i] * y + self.origin[i])
    }
    pub fn project(&self, p: XY) -> Option<(XY, f64)> {
        let [x, y, _, w] = self.image(p);
        (w > 1e-6).then(|| ([x / w, y / w], w))
    }
    pub fn depth(&self, p: XY) -> f64 {
        let [_, _, z, w] = self.image(p);
        z / w
    }
    fn derivatives(&self, [x, y]: XY) -> D4 {
        let (u, v) = (self.across, self.down);
        [
            u[0] - x * u[3],
            u[1] - y * u[3],
            v[0] - x * v[3],
            v[1] - y * v[3],
        ]
    }
    pub fn unproject(&self, p: XY) -> Option<XY> {
        let [a, b, c, d] = self.derivatives(p);
        let [x, y, _, w] = self.origin;
        let (e, f, area) = (p[0] * w - x, p[1] * w - y, a * d - b * c);
        if area.abs() <= 1e-12 {
            return None;
        }
        let q = [(e * d - c * f) / area, (a * f - e * b) / area];
        (q.into_iter().all(f64::is_finite) && self.image(q)[3] > 1e-6).then_some(q)
    }
    pub fn tangent(&self, p: XY) -> Option<[f64; 6]> {
        let (q, w) = self.project(p)?;
        let [a, b, c, d] = self.derivatives(q).map(|v| v / w);
        ([a, b, c, d].into_iter().all(f64::is_finite) && (a * d - b * c).abs() > 1e-12).then(|| {
            [
                a,
                b,
                c,
                d,
                q[0] - a * p[0] - c * p[1],
                q[1] - b * p[0] - d * p[1],
            ]
        })
    }
}
