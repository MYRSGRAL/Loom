#![forbid(unsafe_code)]

use std::sync::{Arc, RwLock};

use loom_physics::admission::{MAX_WORKERS, valid_v3};
use loom_physics::heightfield::HeightSamples;
use loom_physics::limits::Limits;
use loom_physics::math::{F4, Quat, Transform, V3};
use loom_physics::shapes::Geometry;
use loom_physics::world::World;
use loom_physics::world_types::{
    BodyDef, BodyType, ContactEvent, JointDef, JointType, QueryShape, ShapeDef, WorldDef,
};

struct FuzzRandom {
    state: u64,
}

const EXTREMES: [f32; 25] = [
    0.0,
    -0.0,
    1.0,
    -1.0,
    0.5,
    1e-7,
    -1e-7,
    1e-30,
    f32::from_bits(1),
    f32::MIN_POSITIVE,
    1e6,
    -1e6,
    1e12,
    -1e12,
    1.1e12,
    1e13,
    -1e20,
    1e30,
    f32::MAX,
    -f32::MAX,
    f32::INFINITY,
    f32::NEG_INFINITY,
    f32::NAN,
    -f32::NAN,
    f32::from_bits(0x7FA0_0000),
];

impl FuzzRandom {
    fn new(seed: u64) -> Self {
        Self {
            state: seed
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(0x2545_F491_4F6C_DD1D),
        }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        let span = (hi - lo) as u64 + 1;
        lo + (self.next() % span) as i64
    }

    fn chance(&mut self, percent: i64) -> bool {
        self.int(0, 99) < percent
    }

    fn float(&mut self) -> f32 {
        if self.chance(70) {
            return (((self.next() % 40_001) as f64) / 1000.0 - 20.0) as f32;
        }
        let idx = self.int(0, (EXTREMES.len() - 1) as i64) as usize;
        EXTREMES[idx]
    }

    fn positive(&mut self) -> f32 {
        if self.chance(80) {
            (((self.next() % 5000 + 1) as f64) / 1000.0) as f32
        } else {
            self.float()
        }
    }

    fn vector(&mut self) -> V3 {
        if self.chance(85) {
            V3::new(self.float(), self.float(), self.float())
        } else {
            V3::splat(self.float())
        }
    }

    fn small_vector(&mut self) -> V3 {
        if self.chance(90) {
            V3::new(
                self.int(-50, 50) as f32 / 10.0,
                self.int(-50, 50) as f32 / 10.0,
                self.int(-50, 50) as f32 / 10.0,
            )
        } else {
            self.vector()
        }
    }

    fn quaternion(&mut self) -> Quat {
        if self.chance(80) {
            let angle = self.int(0, 628) as f32 / 100.0;
            let axis = V3::new(1.0, self.int(-5, 5) as f32, 0.5).normalize();
            Quat::from_axis_angle(angle, axis)
        } else {
            Quat::from_f4(F4::new(
                self.float(),
                self.float(),
                self.float(),
                self.float(),
            ))
        }
    }

    fn id(&mut self, count: usize) -> i32 {
        match self.int(0, 9) {
            0 => -1,
            1 => i32::MAX,
            2 => i32::MIN,
            3 => (count as i64 + self.int(0, 3)).clamp(i32::MIN as i64, i32::MAX as i64) as i32,
            _ => self
                .int(0, (count + 1) as i64)
                .clamp(i32::MIN as i64, i32::MAX as i64) as i32,
        }
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> Option<T> {
        if items.is_empty() {
            None
        } else {
            let idx = (self.next() as usize) % items.len();
            Some(items[idx])
        }
    }
}

fn clamp_usize(v: i64) -> usize {
    if v <= 0 {
        0
    } else {
        v as usize
    }
}

fn random_definition(r: &mut FuzzRandom) -> WorldDef {
    let mut d = WorldDef::new(if r.chance(80) {
        V3::new(0.0, -9.81, 0.0)
    } else {
        r.vector()
    });
    if r.chance(20) {
        d.contact_hertz = r.float();
    }
    if r.chance(20) {
        d.joint_hertz = r.float();
    }
    if r.chance(20) {
        d.max_linear_speed = r.float();
    }
    if r.chance(20) {
        d.workers = clamp_usize(r.int(-4, 200));
    }
    if r.chance(10) {
        d.parallel_solve_bundles = clamp_usize(r.int(-10, 600));
    }
    if r.chance(20) {
        let presets = [Limits::UNTRUSTED, Limits::USER, Limits::APP];
        d.limits = presets[r.int(0, 2) as usize];
        if r.chance(30) {
            d.limits.max_bodies = clamp_usize(r.int(-5, 40_000));
        }
        if r.chance(30) {
            d.limits.max_extent = r.float();
        }
        if r.chance(30) {
            d.limits.max_triangles = clamp_usize(r.int(-5, 300_000));
        }
        if r.chance(30) {
            d.limits.max_hull_points = clamp_usize(r.int(-5, 200));
        }
        if r.chance(30) {
            d.limits.max_restitution = r.float();
        }
    }
    d
}

fn random_geometry(r: &mut FuzzRandom) -> Geometry {
    match r.int(0, 6) {
        0 => Geometry::Sphere {
            radius: r.positive(),
        },
        1 => Geometry::Capsule {
            half_height: r.positive(),
            radius: r.positive(),
        },
        2 => Geometry::Box {
            half_extents: if r.chance(80) {
                V3::new(r.positive(), r.positive(), r.positive())
            } else {
                r.vector()
            },
        },
        3 => {
            let n = if r.chance(90) {
                r.int(0, 20)
            } else {
                r.int(0, 200)
            } as usize;
            Geometry::Hull {
                points: (0..n).map(|_| r.small_vector()).collect(),
            }
        }
        4 => {
            let v_count = r.int(0, 24) as usize;
            let vertices: Vec<V3> = (0..v_count).map(|_| r.small_vector()).collect();
            let i_count = r.int(0, 40) as usize;
            let indices: Vec<i32> = (0..i_count)
                .map(|_| {
                    let v = if r.chance(90) {
                        r.int(-1, vertices.len() as i64)
                    } else {
                        r.int(-100_000, 100_000)
                    };
                    v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
                })
                .collect();
            Geometry::Mesh { vertices, indices }
        }
        _ => {
            let rows = if r.chance(80) {
                r.int(0, 40)
            } else {
                r.int(-5, 5000)
            };
            let columns = if r.chance(80) {
                r.int(0, 40)
            } else {
                r.int(-5, 5000)
            };
            let expected = if rows > 0 && columns > 0 && rows <= 5000 && columns <= 5000 {
                rows * columns
            } else {
                0
            };
            let count = if r.chance(70) {
                expected
            } else {
                (expected + r.int(-3, 3)).max(0)
            } as usize;
            let heights: Vec<f32> = (0..count.min(4096))
                .map(|_| {
                    if r.chance(95) {
                        r.int(-20, 20) as f32 / 4.0
                    } else {
                        r.float()
                    }
                })
                .collect();
            let cell = if r.chance(80) {
                V3::new(r.positive(), r.positive(), r.positive())
            } else {
                r.vector()
            };
            Geometry::Heightfield {
                heights,
                rows: clamp_usize(rows),
                columns: clamp_usize(columns),
                cell_size: cell,
            }
        }
    }
}

fn random_shape_definition(r: &mut FuzzRandom) -> ShapeDef {
    let mut d = ShapeDef::new(
        r.positive(),
        r.positive(),
        r.positive(),
        r.chance(10),
        r.chance(50),
    );
    if r.chance(30) {
        d.position = r.small_vector();
    }
    if r.chance(30) {
        d.rotation = r.quaternion();
    }
    if r.chance(5) {
        d.position = r.vector();
    }
    d
}

fn random_body(r: &mut FuzzRandom) -> BodyDef {
    let types = [
        BodyType::Dynamic,
        BodyType::Dynamic,
        BodyType::Static,
        BodyType::Kinematic,
    ];
    let bt = types[r.int(0, 3) as usize];
    let pos = if r.chance(90) {
        r.small_vector()
    } else {
        r.vector()
    };
    let mut d = BodyDef::new(bt, pos, r.quaternion());
    if r.chance(20) {
        d.linear_velocity = r.vector();
    }
    if r.chance(20) {
        d.angular_velocity = r.vector();
    }
    if r.chance(10) {
        d.linear_damping = r.float();
    }
    if r.chance(10) {
        d.gravity_scale = r.float();
    }
    d.bullet = r.chance(10);
    d.fixed_rotation = r.chance(10);
    d
}

fn random_joint(r: &mut FuzzRandom, bodies: usize) -> JointDef {
    let types = [
        JointType::Ball,
        JointType::Hinge,
        JointType::Fixed,
        JointType::Slider,
        JointType::Distance,
        JointType::Wheel,
    ];
    let jt = types[r.int(0, (types.len() - 1) as i64) as usize];
    let mut d = JointDef::new(jt, r.id(bodies), r.id(bodies));
    if r.chance(50) {
        d.world_anchor = Some(r.small_vector());
    }
    if r.chance(20) {
        d.world_anchor_b = Some(r.vector());
    }
    if r.chance(30) {
        d.world_axis = Some(r.vector());
    }
    if r.chance(20) {
        d.local_axis_a = r.vector();
    }
    d.enable_limit = r.chance(30);
    d.lower = r.float();
    d.upper = r.float();
    d.enable_motor = r.chance(30);
    d.motor_speed = r.float();
    d.max_motor_force = r.float();
    d.enable_spring = r.chance(30);
    d.hertz = r.float();
    d.damping_ratio = r.float();
    d.length = r.float();
    d
}

fn check_body(w: &World, id: i32) {
    if id < 0 {
        return;
    }
    assert!(w.is_valid(id));
    assert!(valid_v3(w.position(id)));
}

#[test]
fn random_world_operations_stay_in_bounds() {
    let worlds = 2500usize;
    let operations = 160usize;
    let mut cases = 0usize;
    let mut created = 0usize;
    for seed in 0..worlds {
        let mut r = FuzzRandom::new(seed as u64);
        let mut w = World::new(random_definition(&mut r));
        assert!((1..=MAX_WORKERS).contains(&w.def.workers));
        assert!(w.def.limits.max_bodies <= Limits::APP.max_bodies);
        w.watchdog.enabled = false;
        let mut samples: Vec<Arc<RwLock<HeightSamples>>> = Vec::new();
        let mut shapes: Vec<i32> = Vec::new();
        let mut joints: Vec<i32> = Vec::new();
        let mut bodies = 0usize;
        for _ in 0..operations {
            cases += 1;
            match r.int(0, 29) {
                0..=4 => {
                    let def = random_body(&mut r);
                    let b = w.create_body(def);
                    if b >= 0 {
                        bodies = bodies.max((b as usize) + 1);
                        created += 1;
                    } else {
                        assert_eq!(b, -1);
                    }
                    check_body(&w, b);
                }
                5..=8 => {
                    let body = r.id(bodies);
                    let geom = random_geometry(&mut r);
                    let sdef = random_shape_definition(&mut r);
                    let s = w.add_shape(body, &geom, sdef);
                    if s >= 0 {
                        shapes.push(s);
                        assert!(w.is_valid(w.shape_body(s)));
                    } else {
                        assert_eq!(s, -1);
                    }
                }
                9 => {
                    let rows = if r.chance(80) {
                        r.int(2, 70)
                    } else {
                        r.int(-3, 3)
                    };
                    let columns = if r.chance(80) {
                        r.int(2, 70)
                    } else {
                        r.int(-3, 3)
                    };
                    let count = if rows > 0 && columns > 0 {
                        rows * columns + if r.chance(80) { 0 } else { r.int(-2, 2) }
                    } else {
                        r.int(0, 8)
                    };
                    let heights: Vec<f32> = (0..count.max(0))
                        .map(|_| {
                            if r.chance(95) {
                                r.int(-8, 8) as f32
                            } else {
                                r.float()
                            }
                        })
                        .collect();
                    let step = if r.chance(50) { 0.0 } else { r.float() };
                    let sample = Arc::new(RwLock::new(HeightSamples::new(
                        heights,
                        clamp_usize(columns),
                        clamp_usize(rows),
                        step,
                    )));
                    samples.push(Arc::clone(&sample));
                    let ranges: Option<Vec<[f32; 2]>> = if r.chance(70) {
                        None
                    } else {
                        let n = r.int(0, 12) as usize;
                        Some((0..n).map(|_| [r.float(), r.float()]).collect())
                    };
                    let cell = if r.chance(80) {
                        V3::new(r.positive(), r.positive(), r.positive())
                    } else {
                        r.vector()
                    };
                    let sdef = random_shape_definition(&mut r);
                    let body = r.id(bodies);
                    let ids =
                        w.add_heightfield(body, sample, cell, sdef, ranges.as_deref());
                    shapes.extend(ids);
                }
                10 => {
                    if let Some(sample) = samples.last() {
                        let mut guard = sample.write().unwrap();
                        let h = if r.chance(90) {
                            r.int(-8, 8) as f32
                        } else {
                            r.float()
                        };
                        let idx = if r.chance(80) {
                            r.int(0, guard.heights.len() as i64)
                        } else {
                            r.int(-10_000, 10_000)
                        };
                        if idx >= 0 {
                            guard.set_height(h, idx as usize);
                        }
                    }
                    let id = if r.chance(80) {
                        shapes.last().copied().unwrap_or(-1)
                    } else {
                        r.id(shapes.len())
                    };
                    w.refit_heightfield(id);
                }
                11 | 12 => {
                    let jdef = random_joint(&mut r, bodies);
                    let j = w.create_joint(jdef);
                    if j >= 0 {
                        joints.push(j);
                    } else {
                        assert_eq!(j, -1);
                    }
                }
                13 => {
                    let j = if r.chance(70) {
                        r.pick(&joints).unwrap_or(-1)
                    } else {
                        r.id(joints.len())
                    };
                    let _ = w.hinge_angle(j) + w.slider_translation(j) + w.joint_impulse(j);
                    let speed = r.float();
                    w.set_motor_speed(j, speed);
                    if r.chance(20) {
                        w.destroy_joint(j);
                    }
                }
                14 => {
                    let b = r.id(bodies);
                    let _ = w.body_type(b);
                    let _ = w.user_data(b);
                    let _ = w.transform(b);
                    let _ = w.rotation(b);
                    let _ = w.center(b);
                    let _ = w.mass(b);
                    let _ = w.linear_velocity(b);
                    let _ = w.angular_velocity(b);
                    let _ = w.is_awake(b);
                    let _ = w.interpolated_transform(b, r.float());
                    let _ = w.inverse_angular_mass(b, r.vector());
                }
                15 => {
                    let b = r.id(bodies);
                    let v = r.vector();
                    let av = r.vector();
                    w.set_linear_velocity(b, v);
                    w.set_angular_velocity(b, av);
                }
                16 => {
                    let b = r.id(bodies);
                    let imp = r.vector();
                    let pt = if r.chance(50) { Some(r.vector()) } else { None };
                    w.apply_linear_impulse(b, imp, pt);
                    let aimp = r.vector();
                    w.apply_angular_impulse(b, aimp);
                }
                17 => {
                    let b = r.id(bodies);
                    let f = r.vector();
                    let pt = if r.chance(50) { Some(r.vector()) } else { None };
                    w.apply_force(b, f, pt);
                    let t = r.vector();
                    w.apply_torque(b, t);
                }
                18 => {
                    let b = r.id(bodies);
                    let p = if r.chance(80) {
                        r.small_vector()
                    } else {
                        r.vector()
                    };
                    let q = r.quaternion();
                    w.set_transform(b, p, q);
                }
                19 => {
                    let b = r.id(bodies);
                    let m = if r.chance(70) { Some(r.float()) } else { None };
                    let iner = if r.chance(70) {
                        Some(r.vector())
                    } else {
                        None
                    };
                    w.set_mass(b, m, iner);
                }
                20 => {
                    let b = r.id(bodies);
                    if r.chance(50) {
                        w.wake(b);
                    } else {
                        w.sleep(b);
                    }
                    if r.chance(10) {
                        w.destroy_body(b);
                    }
                }
                21 => {
                    let s = if r.chance(70) {
                        r.pick(&shapes).unwrap_or(-1)
                    } else {
                        r.id(shapes.len())
                    };
                    let _ = w.shape_body(s);
                    let _ = w.shape_user_data(s);
                    let _ = w.is_sensor(s);
                    let _ = w.body_owning_shape(s);
                    let event = ContactEvent {
                        shape_a: s,
                        shape_b: r.id(shapes.len()),
                        body_a: r.id(bodies),
                        body_b: r.id(bodies),
                        point: r.vector(),
                        normal: r.vector(),
                        speed: r.float(),
                    };
                    let _ = w.contact_impulse(event);
                }
                22 => {
                    let from = if r.chance(80) {
                        r.small_vector()
                    } else {
                        r.vector()
                    };
                    let to = if r.chance(80) {
                        r.small_vector()
                    } else {
                        r.vector()
                    };
                    let mask = r.next() as u32;
                    let _ = w.ray_cast_closest(from, to, mask);
                }
                23 => {
                    let mut results: Vec<i32> = Vec::new();
                    let shape = match r.int(0, 2) {
                        0 => QueryShape::Sphere { radius: r.float() },
                        1 => QueryShape::Box {
                            half_extents: r.vector(),
                        },
                        _ => QueryShape::Capsule {
                            half_height: r.float(),
                            radius: r.float(),
                        },
                    };
                    let p = if r.chance(80) {
                        r.small_vector()
                    } else {
                        r.vector()
                    };
                    let q = r.quaternion();
                    let mask = r.next() as u32;
                    w.overlap(shape, Transform::new(p, q), mask, &mut results);
                    for s in results {
                        assert!(w.is_valid(w.shape_body(s)));
                    }
                }
                24 => {
                    let shape = match r.int(0, 2) {
                        0 => QueryShape::Sphere {
                            radius: r.positive(),
                        },
                        1 => QueryShape::Box {
                            half_extents: r.vector(),
                        },
                        _ => QueryShape::Capsule {
                            half_height: r.positive(),
                            radius: r.positive(),
                        },
                    };
                    let p = r.small_vector();
                    let q = r.quaternion();
                    let tr = if r.chance(80) {
                        r.small_vector()
                    } else {
                        r.vector()
                    };
                    let _ = w.shape_cast(shape, Transform::new(p, q), tr, u32::MAX);
                }
                25 => {
                    let b = r.id(bodies);
                    let mut to_destroy: Vec<i32> = Vec::new();
                    w.visit_touching(b, |other, _, _, _| {
                        if r.chance(5) {
                            to_destroy.push(other);
                        }
                    });
                    for other in to_destroy {
                        w.destroy_body(other);
                    }
                    let mut to_destroy_imp: Vec<i32> = Vec::new();
                    w.visit_contact_impulses(|a, _, _| {
                        if r.chance(5) {
                            to_destroy_imp.push(a);
                        }
                    });
                    for a in to_destroy_imp {
                        w.destroy_body(a);
                    }
                    let lim = clamp_usize(r.int(-2, 64));
                    let inc = r.chance(50);
                    let _ = w.particle_colliders(lim, inc);
                }
                26 => {
                    let mut def = w.def;
                    if r.chance(30) {
                        def.workers = clamp_usize(r.int(-10, 1000));
                    }
                    if r.chance(30) {
                        def.gravity = r.vector();
                    }
                    if r.chance(20) {
                        def.max_linear_speed = r.float();
                    }
                    if r.chance(10) {
                        def.limits.max_bodies = clamp_usize(r.int(-10, 100_000));
                    }
                    w.set_def(def);
                    assert!((1..=MAX_WORKERS).contains(&w.def.workers));
                    assert!(valid_v3(w.def.gravity));
                }
                _ => {
                    let dt = if r.chance(85) {
                        1.0 / 60.0
                    } else {
                        r.float()
                    };
                    let substeps = if r.chance(90) {
                        4
                    } else {
                        clamp_usize(r.int(-5, 100))
                    };
                    w.step(dt, substeps);
                    let mut events = Vec::new();
                    events.extend_from_slice(w.begin_contact_events());
                    events.extend_from_slice(w.end_contact_events());
                    events.extend_from_slice(w.sensor_begin_events());
                    events.extend_from_slice(w.sensor_end_events());
                    for e in events {
                        let _ = w.contact_impulse(e);
                    }
                }
            }
        }
        assert!(w.body_count <= w.def.limits.max_bodies);
    }
    assert!(cases >= 400_000);
    assert!(created > 10_000);
}

#[test]
fn rejected_admissions_report_a_reason() {
    let mut w = World::new(WorldDef::default());
    assert_eq!(
        w.create_body(BodyDef::new(
            BodyType::Dynamic,
            V3::new(f32::NAN, 0.0, 0.0),
            Quat::IDENTITY,
        )),
        -1
    );
    assert!(w.last_admission_error.is_some());
    let ground = w.create_body(BodyDef::new(BodyType::Static, V3::ZERO, Quat::IDENTITY));
    assert_eq!(
        w.add_shape(
            ground,
            &Geometry::Mesh {
                vertices: vec![V3::ZERO, V3::new(1.0, 0.0, 0.0), V3::new(0.0, 0.0, 1.0)],
                indices: vec![0, 1, 3],
            },
            ShapeDef::default(),
        ),
        -1
    );
    assert_eq!(
        w.add_shape(
            ground,
            &Geometry::Mesh {
                vertices: vec![V3::ZERO, V3::new(1.0, 0.0, 0.0), V3::new(0.0, 0.0, 1.0)],
                indices: vec![0, 1],
            },
            ShapeDef::default(),
        ),
        -1
    );
    assert_eq!(
        w.add_shape(
            ground,
            &Geometry::Heightfield {
                heights: vec![0.0, 0.0, 0.0],
                rows: 2,
                columns: 2,
                cell_size: V3::splat(1.0),
            },
            ShapeDef::default(),
        ),
        -1
    );
    assert_eq!(
        w.add_shape(
            ground,
            &Geometry::Hull {
                points: vec![
                    V3::new(f32::INFINITY, 0.0, 0.0),
                    V3::ZERO,
                    V3::new(0.0, 1.0, 0.0),
                    V3::new(0.0, 0.0, 1.0),
                ],
            },
            ShapeDef::default(),
        ),
        -1
    );
    assert!(
        w.add_shape(
            ground,
            &Geometry::Mesh {
                vertices: vec![V3::ZERO, V3::new(1.0, 0.0, 0.0), V3::new(0.0, 0.0, 1.0)],
                indices: vec![0, 1, 2],
            },
            ShapeDef::default(),
        ) >= 0
    );
    assert!(
        w.add_shape(
            ground,
            &Geometry::Heightfield {
                heights: vec![0.0, 0.0, 0.0, 0.0],
                rows: 2,
                columns: 2,
                cell_size: V3::splat(1.0),
            },
            ShapeDef::default(),
        ) >= 0
    );
    let invalid = Arc::new(RwLock::new(HeightSamples::new(
        vec![0.0, 1.0, 2.0],
        2,
        2,
        0.0,
    )));
    assert_eq!(invalid.read().unwrap().columns, 0);
    assert!(w
        .add_heightfield(ground, invalid, V3::splat(1.0), ShapeDef::default(), None)
        .is_empty());
    assert_eq!(
        w.create_joint(JointDef::new(JointType::Ball, ground, 99)),
        -1
    );
    assert_eq!(w.shape_body(i32::MAX), -1);
    assert_eq!(w.position(-5), V3::ZERO);
    let mut def = w.def;
    def.workers = 0;
    w.set_def(def);
    assert_eq!(w.def.workers, 1);
    let mut def = w.def;
    def.gravity = V3::new(f32::NAN, 0.0, 0.0);
    w.set_def(def);
    assert_eq!(w.def.gravity, WorldDef::default().gravity);
}
