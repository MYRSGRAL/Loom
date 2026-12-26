use super::*;

struct Wrap(i64, i64);
impl Wrap {
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let a = r.number(4)? as i32;
        let b = r.number(4)? as i32;
        if a > b {
            return Err(damaged());
        }
        Ok(Self(a.into(), b.into()))
    }
    fn apply(&self, p: i32, d: i32) -> i32 {
        let n = i64::from(p).clamp(self.0, self.1) + i64::from(d);
        let span = 1 + self.1 - self.0;
        (if n > self.1 {
            n - span
        } else if n < self.0 {
            n + span
        } else {
            n
        }) as i32
    }
}
pub(super) struct Oct(i64);
impl Oct {
    pub fn new(bits: usize) -> Result<Self> {
        if !(2..=30).contains(&bits) {
            return Err(damaged());
        }
        Ok(Self((1 << (bits - 1)) - 1))
    }
    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let largest = r.number(4)?;
        r.number(4)?;
        Self::new((32 - largest.leading_zeros()) as usize)
    }
    pub fn normal(&self, [s, t]: [i32; 2]) -> [f32; 3] {
        let scale = 2. / (2 * self.0) as f32;
        let mut y = s as f32 * scale - 1.;
        let mut z = t as f32 * scale - 1.;
        let x = 1. - y.abs() - z.abs();
        let fold = (-x).max(0.);
        y += if y < 0. { fold } else { -fold };
        z += if z < 0. { fold } else { -fold };
        let sq = x * x + y * y + z * z;
        if sq < 1e-6 {
            return [0.; 3];
        }
        let factor = 1. / sq.sqrt();
        [x * factor, y * factor, z * factor]
    }
    fn invert(&self, [s, t]: [i64; 2]) -> [i64; 2] {
        let [a, b] = if s >= 0 && t >= 0 {
            [1, 1]
        } else if s <= 0 && t <= 0 {
            [-1, -1]
        } else {
            [s.signum(), t.signum()]
        };
        let [x, y] = [a * self.0, b * self.0];
        let k = if a == b { -1 } else { 1 };
        [(x + k * (2 * t - y)) / 2, (y + k * (2 * s - x)) / 2]
    }
    fn apply(&self, p: [i64; 2], d: [i32; 2]) -> [i32; 2] {
        let mut q = p.map(|v| v - self.0);
        let outside = q[0].abs() + q[1].abs() > self.0;
        if outside {
            q = self.invert(q)
        }
        let [s, t] = q;
        let turns = if s == 0 {
            if t == 0 {
                0
            } else if t > 0 {
                3
            } else {
                1
            }
        } else if s > 0 {
            if t >= 0 { 2 } else { 1 }
        } else if t <= 0 {
            0
        } else {
            3
        };
        let turn = |[x, y]: [i64; 2], n| match n {
            1 => [y, -x],
            2 => [-x, -y],
            3 => [-y, x],
            _ => [x, y],
        };
        q = turn(q, turns);
        for i in 0..2 {
            q[i] += i64::from(d[i]);
            if q[i].abs() > self.0 {
                q[i] -= q[i].signum() * (2 * self.0 + 1)
            }
        }
        q = turn(q, 4 - turns);
        if outside {
            q = self.invert(q)
        }
        q.map(|v| (v + self.0) as i32)
    }
    fn point(&self, [x, y, z]: [i64; 3]) -> [i64; 2] {
        let end = self.0 * 2;
        let [s, t] = if x < 0 {
            [
                if y < 0 { z.abs() } else { end - z.abs() },
                if z < 0 { y.abs() } else { end - y.abs() },
            ]
        } else {
            [y + self.0, z + self.0]
        };
        if (s == 0 && (t == 0 || t == end)) || (s == end && t == 0) {
            [end, end]
        } else if (s == 0 && t > self.0) || (s == end && t < self.0) {
            [s, end - t]
        } else if (t == end && s < self.0) || (t == 0 && s > self.0) {
            [end - s, t]
        } else {
            [s, t]
        }
    }
}
pub(super) struct Positions {
    pub surface: Arc<Surface>,
    pub values: Arc<[i32]>,
}
type V = [i64; 3];
impl Positions {
    fn at(&self, c: u32) -> V {
        let j = self.surface.entry(c) * 3;
        std::array::from_fn(|k| self.values[j + k].into())
    }
}
pub(super) fn integers(
    r: &mut Reader<'_>,
    count: usize,
    components: usize,
    surface: Option<&Surface>,
    positions: Option<&Positions>,
) -> Result<Vec<i32>> {
    let scheme = r.byte()? as i8;
    let transform = if scheme == -2 { 0 } else { r.byte()? };
    let symbols = if r.byte()? > 0 {
        r.symbols(count, components)?
    } else {
        let size = r.byte()?;
        if !(1..=4).contains(&size) {
            return Err(damaged());
        }
        (0..count).map(|_| r.number(size)).collect::<Result<_>>()?
    };
    let mut v: Vec<i32> = symbols
        .into_iter()
        .map(|s| {
            if transform == 3 {
                s as i32
            } else {
                (s >> 1) as i32 ^ -((s & 1) as i32)
            }
        })
        .collect();
    if !matches!(transform, 0 | 1) && !(transform == 3 && components == 2) {
        return Err(Unsupported(format!(
            "Draco prediction transform {transform} is not supported"
        )));
    }
    match (scheme, transform) {
        (-2, _) => {}
        (0, 1) => {
            let w = Wrap::read(r)?;
            for j in 0..v.len() {
                v[j] = w.apply(if j < components { 0 } else { v[j - components] }, v[j])
            }
        }
        (0, 3) => {
            let oct = Oct::read(r)?;
            let mut last = [0; 2];
            for pair in v.as_chunks_mut::<2>().0 {
                *pair = oct.apply(last, *pair);
                last = pair.map(i64::from)
            }
        }
        (1 | 4 | 5, 1) | (6, 3) => {
            let s = surface.ok_or_else(damaged)?;
            match scheme {
                1 | 4 => s.predict(&mut v, components, r, scheme == 4)?,
                5 => s.texture(&mut v, components, r, positions.ok_or_else(damaged)?)?,
                _ => s.normals(&mut v, r, positions.ok_or_else(damaged)?)?,
            }
        }
        _ => {
            return Err(Unsupported(format!(
                "Draco prediction {scheme} is not supported"
            )));
        }
    }
    Ok(v)
}
impl Surface {
    fn predict(
        &self,
        v: &mut [i32],
        n: usize,
        r: &mut Reader<'_>,
        constrained: bool,
    ) -> Result<()> {
        let mut creases = Vec::new();
        if constrained {
            for _ in 0..4 {
                let count = r.count()?;
                let flags = if count > 0 { Some(r.flags()?) } else { None };
                creases.push((count, flags))
            }
        }
        let w = Wrap::read(r)?;
        for (entry, &start) in self.corners.iter().enumerate() {
            let mut found = [[0; 3]; 4];
            let mut len = 0;
            let mut c = start;
            let mut left = true;
            while c != NONE && len < 4 {
                let far = self.t.opposite(c);
                if far != NONE {
                    let p = [far, next(far), prev(far)].map(|j| self.entry(j));
                    if p.iter().all(|&i| i < entry) {
                        found[len] = p.map(|i| i * n);
                        len += 1
                    }
                }
                if !constrained {
                    break;
                }
                c = if left {
                    self.t.left(c)
                } else {
                    self.t.right(c)
                };
                if c == start {
                    break;
                }
                if left && c == NONE {
                    left = false;
                    c = self.t.right(start)
                }
            }
            let mut pred = [0i32; 16];
            let mut used = 0;
            for &[a, b, d] in &found[..len] {
                if constrained {
                    let (left, flags) = &mut creases[len - 1];
                    *left = left.checked_sub(1).ok_or_else(damaged)?;
                    if flags.as_mut().ok_or_else(damaged)?.next() {
                        continue;
                    }
                }
                used += 1;
                for j in 0..n {
                    pred[j] = pred[j]
                        .wrapping_add(v[b + j])
                        .wrapping_add(v[d + j])
                        .wrapping_sub(v[a + j])
                }
            }
            for j in 0..n {
                let i = entry * n + j;
                let p = if used > 0 {
                    pred[j] / used
                } else if entry > 0 {
                    v[i - n]
                } else {
                    0
                };
                v[i] = w.apply(p, v[i])
            }
        }
        Ok(())
    }
    fn texture(
        &self,
        v: &mut [i32],
        components: usize,
        r: &mut Reader<'_>,
        pos: &Positions,
    ) -> Result<()> {
        let count = r.number(4)? as usize;
        if components != 2 || count > self.corners.len() {
            return Err(damaged());
        }
        let mut flags = r.flags()?;
        let mut turn = true;
        let mut turns: Vec<_> = (0..count)
            .map(|_| {
                turn ^= !flags.next();
                turn
            })
            .collect();
        let w = Wrap::read(r)?;
        let values = v.as_chunks_mut::<2>().0;
        for (i, &c) in self.corners.iter().enumerate() {
            let n = self.entry(next(c));
            let p = self.entry(prev(c));
            let mut pred = if n < i {
                values[n]
            } else if i > 0 {
                values[i - 1]
            } else {
                [0; 2]
            };
            if n < i
                && p < i
                && values[n] != values[p]
                && let Some([length, along, height]) =
                    projection(pos.at(c), pos.at(next(c)), pos.at(prev(c)))
            {
                let h = if turns.pop().ok_or_else(damaged)? {
                    height
                } else {
                    -height
                };
                let [x, y] = values[n].map(i64::from);
                let [a, b] = values[p].map(i64::from);
                let u = a - x;
                let z = b - y;
                let calc = |o: i64, s: i64, t: i64| {
                    (o.wrapping_mul(length)
                        .wrapping_add(s.wrapping_mul(along))
                        .wrapping_add(t.wrapping_mul(h))
                        / length) as i32
                };
                pred = [calc(x, u, z), calc(y, z, -u)];
            }
            values[i] = std::array::from_fn(|j| w.apply(pred[j], values[i][j]))
        }
        Ok(())
    }
    fn normals(&self, v: &mut [i32], r: &mut Reader<'_>, pos: &Positions) -> Result<()> {
        let oct = Oct::read(r)?;
        let mut flips = r.flags()?;
        let mut areas = vec![[0i64; 3]; self.corners.len()];
        for c in (0..self.t.vertices.len() as u32).step_by(3) {
            let [a, b, d] = [c, c + 1, c + 2].map(|k| pos.at(k));
            let whole = area(a, b, d);
            for (corner, n, p) in [(c, b, d), (c + 1, d, a), (c + 2, a, b)] {
                let i = self.entry(corner);
                let delta = if pos.surface.split {
                    area(pos.at(self.corners[i]), n, p)
                } else {
                    whole
                };
                areas[i] = std::array::from_fn(|j| areas[i][j].wrapping_add(delta[j]))
            }
        }
        for (pair, mut normal) in v.as_chunks_mut::<2>().0.iter_mut().zip(areas) {
            let magnitude = |v: V| {
                v.into_iter()
                    .map(i64::unsigned_abs)
                    .fold(0u64, u64::wrapping_add) as i64
            };
            let sum = magnitude(normal);
            if sum > 1 << 29 {
                normal = normal.map(|n| n / (sum >> 29))
            }
            let sum = magnitude(normal);
            let mut canonical = if sum > 0 {
                let [x, y, _] = normal.map(|n| i64::from((n.wrapping_mul(oct.0) / sum) as i32));
                let z = oct.0 - x.abs() - y.abs();
                [x, y, if normal[2] >= 0 { z } else { -z }]
            } else {
                [oct.0, 0, 0]
            };
            if flips.next() {
                canonical = canonical.map(|n| -n)
            }
            *pair = oct.apply(oct.point(canonical), *pair)
        }
        Ok(())
    }
}
fn area(a: V, b: V, c: V) -> V {
    let [x, y] = [b, c].map(|v| [v[0] - a[0], v[1] - a[1], v[2] - a[2]]);
    std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        x[j].wrapping_mul(y[k])
            .wrapping_sub(x[k].wrapping_mul(y[j]))
    })
}
fn projection(a: V, b: V, c: V) -> Option<V> {
    let dot = |x: V, y: V| (0..3).fold(0i64, |acc, i| acc.wrapping_add(x[i].wrapping_mul(y[i])));
    let edge = std::array::from_fn(|i| c[i] - b[i]);
    let side = std::array::from_fn(|i| a[i] - b[i]);
    let length = dot(edge, edge);
    if length <= 0 {
        return None;
    }
    let along = dot(side, edge);
    let foot = std::array::from_fn(|i| side[i].wrapping_sub(edge[i].wrapping_mul(along) / length));
    let height = (dot(foot, foot).wrapping_mul(length) as u64).isqrt();
    Some([length, along, height as i64])
}
