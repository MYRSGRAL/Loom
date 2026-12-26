use crate::admission::valid_f32;
use crate::math::{Quat, V3};
use crate::shapes::Geometry;
use crate::world::World;
use crate::world_types::{BodyDef, BodyType, ShapeDef};

#[derive(Clone, Copy, Debug)]
pub struct Random {
    state: u64,
}

impl Random {
    #[inline(always)]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline(always)]
    pub fn next(&mut self) -> f32 {
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.state >> 40) as f32) / ((1u32 << 24) as f32)
    }

    #[inline(always)]
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

pub struct Scenes;

impl Scenes {
    pub fn ground(w: &mut World, half_size: f32) -> i32 {
        let g = w.create_body(BodyDef::new(
            BodyType::Static,
            V3::new(0.0, -1.0, 0.0),
            Quat::IDENTITY,
        ));
        w.add_shape(
            g,
            &Geometry::Box {
                half_extents: V3::new(half_size, 1.0, half_size),
            },
            ShapeDef::default(),
        );
        g
    }

    pub fn tower(w: &mut World, height: usize, half: f32, x: f32) -> Vec<i32> {
        if height > w.def.limits.max_bodies || !valid_f32(half) || !(half > 0.0) || !valid_f32(x) {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(height);
        let geom = Geometry::Box {
            half_extents: V3::splat(half),
        };
        for i in 0..height {
            let b = w.create_body(BodyDef::new(
                BodyType::Dynamic,
                V3::new(x, half + (i as f32) * 2.0 * half, 0.0),
                Quat::IDENTITY,
            ));
            w.add_shape(b, &geom, ShapeDef::default());
            out.push(b);
        }
        out
    }

    pub fn pyramid(w: &mut World, rows: usize, half: f32) -> Vec<i32> {
        if rows > w.def.limits.max_bodies
            || rows.saturating_mul(rows + 1) / 2 > w.def.limits.max_bodies
            || !valid_f32(half)
            || !(half > 0.0)
        {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(rows * (rows + 1) / 2);
        let geom = Geometry::Box {
            half_extents: V3::splat(half),
        };
        for row in 0..rows {
            let count = rows - row;
            for i in 0..count {
                let x = ((i as f32) - ((count - 1) as f32) * 0.5) * 2.0 * half;
                let b = w.create_body(BodyDef::new(
                    BodyType::Dynamic,
                    V3::new(x, half + (row as f32) * 2.0 * half, 0.0),
                    Quat::IDENTITY,
                ));
                w.add_shape(b, &geom, ShapeDef::default());
                out.push(b);
            }
        }
        out
    }

    pub fn square_pyramid(w: &mut World, levels: usize, half: f32) -> Vec<i32> {
        if levels > 64
            || levels * (levels + 1) * (2 * levels + 1) / 6 > w.def.limits.max_bodies
            || !valid_f32(half)
            || !(half > 0.0)
        {
            return Vec::new();
        }
        let mut out = Vec::new();
        let geom = Geometry::Box {
            half_extents: V3::splat(half),
        };
        for level in 0..levels {
            let n = levels - level;
            for i in 0..n {
                for k in 0..n {
                    let x = ((i as f32) - ((n - 1) as f32) * 0.5) * 2.0 * half;
                    let z = ((k as f32) - ((n - 1) as f32) * 0.5) * 2.0 * half;
                    let b = w.create_body(BodyDef::new(
                        BodyType::Dynamic,
                        V3::new(x, half + (level as f32) * 2.0 * half, z),
                        Quat::IDENTITY,
                    ));
                    w.add_shape(b, &geom, ShapeDef::default());
                    out.push(b);
                }
            }
        }
        out
    }

    pub fn heightfield_ground(w: &mut World, cells: usize, size: f32) -> i32 {
        if cells == 0
            || cells > w.def.limits.max_triangles / 2 / cells
            || !valid_f32(size)
            || !(size > 0.0)
        {
            return w.reject_admission("Invalid heightfield dimensions or size");
        }
        let n = cells + 1;
        let mut heights = vec![0.0f32; n * n];
        for r in 0..n {
            for c in 0..n {
                heights[r * n + c] = 0.6 * ((r as f32) * 0.35).sin() * ((c as f32) * 0.3).cos();
            }
        }
        let cell = size / (cells as f32);
        let g = w.create_body(BodyDef::new(
            BodyType::Static,
            V3::new(-size * 0.5, 0.0, -size * 0.5),
            Quat::IDENTITY,
        ));
        w.add_shape(
            g,
            &Geometry::Heightfield {
                heights,
                rows: n,
                columns: n,
                cell_size: V3::new(cell, 1.0, cell),
            },
            ShapeDef::default(),
        );
        g
    }

    pub fn walls(w: &mut World, half: f32, height: f32) {
        let g = w.create_body(BodyDef::new(BodyType::Static, V3::ZERO, Quat::IDENTITY));
        let t: f32 = 0.5;
        let side_x = Geometry::Box {
            half_extents: V3::new(t, height, half),
        };
        let side_z = Geometry::Box {
            half_extents: V3::new(half, height, t),
        };
        let placements = [
            (&side_x, V3::new(half + t, height, 0.0)),
            (&side_x, V3::new(-half - t, height, 0.0)),
            (&side_z, V3::new(0.0, height, half + t)),
            (&side_z, V3::new(0.0, height, -half - t)),
        ];
        for (geom, pos) in placements {
            let mut d = ShapeDef::default();
            d.position = pos;
            w.add_shape(g, geom, d);
        }
    }

    pub fn hull_points(rng: &mut Random, radius: f32) -> Vec<V3> {
        let mut pts = Vec::with_capacity(12);
        for _ in 0..12 {
            let x = rng.range(-1.0, 1.0);
            let y = rng.range(-1.0, 1.0);
            let z = rng.range(-1.0, 1.0);
            let d = V3::new(x, y, z).norm_or_zero();
            pts.push(d * radius * rng.range(0.7, 1.0));
        }
        pts
    }

    pub fn mixed(w: &mut World, count: usize, seed: u64, area: f32) -> Vec<i32> {
        let _ = area;
        if count == 0 || count > w.def.limits.max_bodies {
            return Vec::new();
        }
        let mut rng = Random::new(seed);
        let mut out = Vec::with_capacity(count);
        let per = ((count as f32).sqrt() * 0.6).ceil() as usize;
        let spacing: f32 = 1.3;
        let mut i = 0usize;
        let mut layer = 0usize;
        while i < count {
            for x in 0..per {
                for z in 0..per {
                    if i >= count {
                        break;
                    }
                    let px = ((x as f32) - ((per - 1) as f32) * 0.5) * spacing
                        + rng.range(-0.1, 0.1);
                    let py = 1.5 + (layer as f32) * spacing;
                    let pz = ((z as f32) - ((per - 1) as f32) * 0.5) * spacing
                        + rng.range(-0.1, 0.1);
                    let angle = rng.range(0.0, 3.0);
                    let ax = rng.range(-1.0, 1.0);
                    let ay = rng.range(-1.0, 1.0);
                    let az = rng.range(-1.0, 1.0);
                    let axis = (V3::new(ax, ay, az) + V3::new(0.0, 0.01, 0.0)).norm_or_zero();
                    let q = Quat::from_axis_angle(angle, axis);
                    let b = w.create_body(BodyDef::new(BodyType::Dynamic, V3::new(px, py, pz), q));
                    match i % 4 {
                        0 => {
                            let hx = rng.range(0.25, 0.5);
                            let hy = rng.range(0.25, 0.5);
                            let hz = rng.range(0.25, 0.5);
                            w.add_shape(
                                b,
                                &Geometry::Box {
                                    half_extents: V3::new(hx, hy, hz),
                                },
                                ShapeDef::default(),
                            );
                        }
                        1 => {
                            let radius = rng.range(0.25, 0.5);
                            w.add_shape(b, &Geometry::Sphere { radius }, ShapeDef::default());
                        }
                        2 => {
                            let half_height = rng.range(0.15, 0.3);
                            let radius = rng.range(0.2, 0.3);
                            w.add_shape(
                                b,
                                &Geometry::Capsule {
                                    half_height,
                                    radius,
                                },
                                ShapeDef::default(),
                            );
                        }
                        _ => {
                            let radius = rng.range(0.35, 0.5);
                            let points = Self::hull_points(&mut rng, radius);
                            w.add_shape(b, &Geometry::Hull { points }, ShapeDef::default());
                        }
                    }
                    out.push(b);
                    i += 1;
                }
            }
            layer += 1;
        }
        out
    }
}
