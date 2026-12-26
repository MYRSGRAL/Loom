#![forbid(unsafe_code)]

use std::fmt::Write as _;
use std::io::{self, BufWriter, Write};

use loom_physics::math::{Quat, Transform, V3};
use loom_physics::scenes::{Random, Scenes};
use loom_physics::shapes::Geometry;
use loom_physics::world::World;
use loom_physics::world_types::{
    BodyDef, BodyType, ContactEvent, JointDef, JointType, QueryShape, ShapeDef,
};

const DT: f32 = 1.0 / 60.0;
const SUBSTEPS: usize = 4;

fn fmt_hex(v: f32, out: &mut String) {
    let _ = write!(out, "{:08x}", v.to_bits());
}

fn fmt_v3_sp(v: V3, out: &mut String) {
    fmt_hex(v.x, out);
    out.push(' ');
    fmt_hex(v.y, out);
    out.push(' ');
    fmt_hex(v.z, out);
}

fn fmt_q_sp(q: Quat, out: &mut String) {
    fmt_hex(q.x, out);
    out.push(' ');
    fmt_hex(q.y, out);
    out.push(' ');
    fmt_hex(q.z, out);
    out.push(' ');
    fmt_hex(q.w, out);
}

fn make_quat(angle: f32, ax: f32, ay: f32, az: f32) -> Quat {
    let axis = V3::new(ax, ay, az).norm_or_zero();
    Quat::from_axis_angle(angle, axis)
}

fn new_world() -> World {
    let mut w = World::default();
    let mut def = w.def;
    def.workers = 1;
    w.set_def(def);
    w.watchdog.enabled = false;
    w
}

fn write_scene_init(
    out: &mut impl Write,
    name: &str,
    w: &World,
    tracked: &[i32],
) -> io::Result<()> {
    writeln!(out, "SCENE {}", name)?;
    writeln!(
        out,
        "INIT bodies={} joints={} tracked={}",
        w.body_count,
        w.joint_count,
        tracked.len()
    )
}

fn append_event(
    buf: &mut String,
    kind: &str,
    e: ContactEvent,
    impulse: Option<f32>,
) {
    let _ = write!(
        buf,
        "EV {} {} {} {} {} ",
        kind, e.shape_a, e.shape_b, e.body_a, e.body_b
    );
    fmt_v3_sp(e.point, buf);
    buf.push(' ');
    fmt_v3_sp(e.normal, buf);
    buf.push(' ');
    fmt_hex(e.speed, buf);
    if let Some(imp) = impulse {
        buf.push(' ');
        fmt_hex(imp, buf);
    }
    buf.push('\n');
}

fn write_step_state(
    out: &mut impl Write,
    step: usize,
    w: &World,
    tracked: &[i32],
    emit_events: bool,
) -> io::Result<()> {
    let mut buf = String::with_capacity(256 + tracked.len() * 140);
    let _ = writeln!(
        buf,
        "STEP {} awake={} sleeping={} contacts={} touching={} begin={} end={} sbegin={} send={}",
        step,
        w.awake_body_count,
        if w.is_sleeping() { 1 } else { 0 },
        w.contact_count(),
        w.touching_contact_count(),
        w.begin_contact_events().len(),
        w.end_contact_events().len(),
        w.sensor_begin_events().len(),
        w.sensor_end_events().len(),
    );
    for &b in tracked {
        let _ = write!(buf, "B {} {} ", b, if w.is_awake(b) { 1 } else { 0 });
        fmt_v3_sp(w.position(b), &mut buf);
        buf.push(' ');
        fmt_q_sp(w.rotation(b), &mut buf);
        buf.push(' ');
        fmt_v3_sp(w.linear_velocity(b), &mut buf);
        buf.push(' ');
        fmt_v3_sp(w.angular_velocity(b), &mut buf);
        buf.push('\n');
    }
    if emit_events {
        for &e in w.begin_contact_events() {
            append_event(&mut buf, "B", e, Some(w.contact_impulse(e)));
        }
        for &e in w.end_contact_events() {
            append_event(&mut buf, "E", e, None);
        }
        for &e in w.sensor_begin_events() {
            append_event(&mut buf, "SB", e, None);
        }
        for &e in w.sensor_end_events() {
            append_event(&mut buf, "SE", e, None);
        }
    }
    out.write_all(buf.as_bytes())
}

fn run_prelude(out: &mut impl Write) -> io::Result<()> {
    let quats = [
        ("qz", make_quat(0.35, 0.0, 0.0, 1.0)),
        ("q3a", make_quat(0.55, 1.0, 2.0, 1.0)),
        ("q3b", make_quat(-0.4, 0.0, 1.0, 2.0)),
        ("qrot", make_quat(0.42, 0.3, -0.5, 0.8)),
    ];
    let mut buf = String::new();
    for (name, q) in quats {
        let _ = write!(buf, "QUAT {} ", name);
        fmt_q_sp(q, &mut buf);
        buf.push('\n');
    }
    out.write_all(buf.as_bytes())
}

fn run_mixed(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();
    Scenes::ground(&mut w, 30.0);
    Scenes::walls(&mut w, 13.0, 6.0);
    let bodies = Scenes::mixed(&mut w, 64, 7, 12.0);
    write_scene_init(out, "mixed_boxes_spheres_capsules_hulls", &w, &bodies)?;
    for step in 1..=120 {
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &bodies, false)?;
    }
    Ok(())
}

fn run_heightfield_mixed(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();
    let _ = Scenes::heightfield_ground(&mut w, 24, 30.0);
    Scenes::walls(&mut w, 12.0, 6.0);
    let bodies = Scenes::mixed(&mut w, 48, 13, 12.0);
    write_scene_init(out, "heightfield_mixed", &w, &bodies)?;
    for step in 1..=120 {
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &bodies, false)?;
    }
    Ok(())
}

fn run_tower_sleep(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();
    Scenes::ground(&mut w, 50.0);
    let bodies = Scenes::tower(&mut w, 8, 0.5, 0.0);
    write_scene_init(out, "tower_sleep", &w, &bodies)?;
    for step in 1..=240 {
        if step == 160 {
            w.apply_linear_impulse(bodies[7], V3::new(0.25, 0.0, 0.125), None);
        }
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &bodies, false)?;
    }
    Ok(())
}

fn run_pyramid(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();
    Scenes::ground(&mut w, 50.0);
    let bodies = Scenes::pyramid(&mut w, 6, 0.5);
    write_scene_init(out, "pyramid", &w, &bodies)?;
    for step in 1..=180 {
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &bodies, false)?;
    }
    Ok(())
}

fn run_joints_all_types(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();
    Scenes::ground(&mut w, 50.0);
    let mut tracked = Vec::new();
    let mut joints: Vec<(i32, JointType)> = Vec::new();

    let a0 = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(-8.0, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    let b0 = w.create_body(BodyDef::new(
        BodyType::Dynamic,
        V3::new(-8.0, 6.0, 1.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        b0,
        &Geometry::Box {
            half_extents: V3::new(0.3, 0.3, 0.3),
        },
        ShapeDef::default(),
    );
    let mut j0 = JointDef::new(JointType::Ball, a0, b0);
    j0.world_anchor = Some(V3::new(-8.0, 6.0, 0.5));
    joints.push((w.create_joint(j0), JointType::Ball));

    let b0b = w.create_body(BodyDef::new(
        BodyType::Dynamic,
        V3::new(-8.0, 6.0, 2.0),
        Quat::IDENTITY,
    ));
    w.add_shape(b0b, &Geometry::Sphere { radius: 0.3 }, ShapeDef::default());
    let mut j0b = JointDef::new(JointType::Ball, b0, b0b);
    j0b.world_anchor = Some(V3::new(-8.0, 6.0, 1.5));
    joints.push((w.create_joint(j0b), JointType::Ball));
    tracked.push(b0);
    tracked.push(b0b);

    let a1 = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(-4.0, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    let b1 = w.create_body(BodyDef::new(
        BodyType::Dynamic,
        V3::new(-4.0, 5.2, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        b1,
        &Geometry::Box {
            half_extents: V3::new(0.2, 0.8, 0.2),
        },
        ShapeDef::default(),
    );
    let mut j1 = JointDef::new(JointType::Hinge, a1, b1);
    j1.world_anchor = Some(V3::new(-4.0, 6.0, 0.0));
    j1.world_axis = Some(V3::new(0.0, 0.0, 1.0));
    j1.enable_limit = true;
    j1.lower = -0.8;
    j1.upper = 0.9;
    j1.enable_motor = true;
    j1.motor_speed = 2.0;
    j1.max_motor_force = 15.0;
    let j_hinge = w.create_joint(j1);
    joints.push((j_hinge, JointType::Hinge));
    tracked.push(b1);

    let a2 = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(0.0, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    let b2 = w.create_body(BodyDef::new(
        BodyType::Dynamic,
        V3::new(0.0, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        b2,
        &Geometry::Box {
            half_extents: V3::new(0.35, 0.35, 0.35),
        },
        ShapeDef::default(),
    );
    let mut j2 = JointDef::new(JointType::Slider, a2, b2);
    j2.world_anchor = Some(V3::new(0.0, 6.0, 0.0));
    j2.world_axis = Some(V3::new(1.0, 0.0, 0.0));
    j2.enable_limit = true;
    j2.lower = -1.2;
    j2.upper = 1.5;
    j2.enable_motor = true;
    j2.motor_speed = 1.5;
    j2.max_motor_force = 20.0;
    let j_slider = w.create_joint(j2);
    joints.push((j_slider, JointType::Slider));
    tracked.push(b2);

    let a3 = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(4.0, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    let b3 = w.create_body(BodyDef::new(
        BodyType::Dynamic,
        V3::new(4.8, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        b3,
        &Geometry::Box {
            half_extents: V3::new(0.4, 0.25, 0.25),
        },
        ShapeDef::default(),
    );
    let mut j3 = JointDef::new(JointType::Fixed, a3, b3);
    j3.world_anchor = Some(V3::new(4.4, 6.0, 0.0));
    joints.push((w.create_joint(j3), JointType::Fixed));

    let b3b = w.create_body(BodyDef::new(
        BodyType::Dynamic,
        V3::new(5.6, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        b3b,
        &Geometry::Capsule {
            half_height: 0.2,
            radius: 0.2,
        },
        ShapeDef::default(),
    );
    let mut j3b = JointDef::new(JointType::Fixed, b3, b3b);
    j3b.world_anchor = Some(V3::new(5.2, 6.0, 0.0));
    joints.push((w.create_joint(j3b), JointType::Fixed));
    tracked.push(b3);
    tracked.push(b3b);

    let a4 = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(8.0, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    let b4 = w.create_body(BodyDef::new(
        BodyType::Dynamic,
        V3::new(8.5, 4.2, 0.2),
        Quat::IDENTITY,
    ));
    w.add_shape(b4, &Geometry::Sphere { radius: 0.35 }, ShapeDef::default());
    let mut j4 = JointDef::new(JointType::Distance, a4, b4);
    j4.world_anchor = Some(V3::new(8.0, 6.0, 0.0));
    j4.world_anchor_b = Some(V3::new(8.5, 4.2, 0.2));
    j4.length = 1.5;
    j4.enable_spring = true;
    j4.hertz = 3.0;
    j4.damping_ratio = 0.25;
    joints.push((w.create_joint(j4), JointType::Distance));
    tracked.push(b4);

    let a5 = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(12.0, 6.0, 0.0),
        Quat::IDENTITY,
    ));
    let b5 = w.create_body(BodyDef::new(
        BodyType::Dynamic,
        V3::new(12.0, 5.0, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        b5,
        &Geometry::Capsule {
            half_height: 0.25,
            radius: 0.25,
        },
        ShapeDef::default(),
    );
    let mut j5 = JointDef::new(JointType::Wheel, a5, b5);
    j5.world_anchor = Some(V3::new(12.0, 5.0, 0.0));
    j5.world_axis = Some(V3::new(0.0, 1.0, 0.0));
    j5.enable_limit = true;
    j5.lower = -0.5;
    j5.upper = 0.5;
    j5.enable_spring = true;
    j5.hertz = 4.0;
    j5.damping_ratio = 0.5;
    j5.enable_motor = true;
    j5.motor_speed = 3.0;
    j5.max_motor_force = 10.0;
    joints.push((w.create_joint(j5), JointType::Wheel));
    tracked.push(b5);

    write_scene_init(out, "joints_all_types", &w, &tracked)?;
    let mut buf = String::with_capacity(512);
    for step in 1..=120 {
        if step == 60 {
            w.set_motor_speed(j_hinge, -2.5);
            w.set_motor_speed(j_slider, -2.0);
        }
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &tracked, false)?;
        buf.clear();
        for &(jid, jtype) in &joints {
            let metric = match jtype {
                JointType::Hinge => w.hinge_angle(jid),
                JointType::Slider => w.slider_translation(jid),
                _ => 0.0,
            };
            let imp = w.joint_impulse(jid);
            let _ = write!(buf, "JM {} ", jid);
            fmt_hex(metric, &mut buf);
            buf.push(' ');
            fmt_hex(imp, &mut buf);
            buf.push('\n');
        }
        out.write_all(buf.as_bytes())?;
    }
    Ok(())
}

fn trough_mesh() -> Geometry {
    let vertices = vec![
        V3::new(-6.0, 3.0, -5.0),
        V3::new(-2.0, 0.0, -5.0),
        V3::new(2.0, 0.0, -5.0),
        V3::new(6.0, 3.0, -5.0),
        V3::new(-6.0, 3.0, 0.0),
        V3::new(-2.0, 0.0, 0.0),
        V3::new(2.0, 0.0, 0.0),
        V3::new(6.0, 3.0, 0.0),
        V3::new(-6.0, 3.0, 5.0),
        V3::new(-2.0, 0.0, 5.0),
        V3::new(2.0, 0.0, 5.0),
        V3::new(6.0, 3.0, 5.0),
    ];
    let mut indices = Vec::new();
    for r in 0..2i32 {
        for c in 0..3i32 {
            let i0 = r * 4 + c;
            let i1 = i0 + 1;
            let i2 = i0 + 4;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }
    Geometry::Mesh { vertices, indices }
}

fn run_compounds_and_mesh(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();
    let mesh_body = w.create_body(BodyDef::new(BodyType::Static, V3::ZERO, Quat::IDENTITY));
    w.add_shape(mesh_body, &trough_mesh(), ShapeDef::default());

    let mut tracked = Vec::new();
    let mut rng = Random::new(99);

    for k in 0..8usize {
        let px = -3.0 + (k as f32) * 0.85;
        let py = 3.2 + (k as f32) * 0.65;
        let pz = if k % 2 == 0 { -1.2 } else { 1.2 };
        let q = make_quat(0.35 * (k as f32 + 1.0), 0.3, 1.0, -0.4);
        let b = w.create_body(BodyDef::new(BodyType::Dynamic, V3::new(px, py, pz), q));
        match k % 4 {
            0 => {
                let mut s1 = ShapeDef::default();
                s1.position = V3::new(-0.35, 0.0, 0.0);
                let mut s2 = ShapeDef::default();
                s2.position = V3::new(0.2, 0.35, 0.0);
                s2.rotation = make_quat(0.4, 0.0, 0.0, 1.0);
                w.add_shapes(
                    b,
                    &[
                        (
                            Geometry::Box {
                                half_extents: V3::new(0.45, 0.15, 0.2),
                            },
                            s1,
                        ),
                        (
                            Geometry::Box {
                                half_extents: V3::new(0.15, 0.4, 0.2),
                            },
                            s2,
                        ),
                    ],
                );
            }
            1 => {
                let mut s1 = ShapeDef::new(1.2, 0.5, 0.2, false, false);
                s1.position = V3::new(-0.55, 0.0, 0.0);
                let mut s2 = ShapeDef::new(1.2, 0.5, 0.2, false, false);
                s2.position = V3::new(0.55, 0.0, 0.0);
                let mut s3 = ShapeDef::new(0.8, 0.6, 0.1, false, false);
                s3.rotation = make_quat(1.5707964, 0.0, 0.0, 1.0);
                w.add_shape(b, &Geometry::Sphere { radius: 0.25 }, s1);
                w.add_shape(b, &Geometry::Sphere { radius: 0.25 }, s2);
                w.add_shape(
                    b,
                    &Geometry::Capsule {
                        half_height: 0.4,
                        radius: 0.12,
                    },
                    s3,
                );
            }
            2 => {
                let pts = Scenes::hull_points(&mut rng, 0.42);
                let mut s1 = ShapeDef::default();
                s1.position = V3::new(0.0, -0.25, 0.0);
                let mut s2 = ShapeDef::default();
                s2.position = V3::new(0.0, 0.3, 0.0);
                w.add_shape(
                    b,
                    &Geometry::Box {
                        half_extents: V3::new(0.35, 0.18, 0.35),
                    },
                    s1,
                );
                w.add_shape(b, &Geometry::Hull { points: pts }, s2);
            }
            _ => {
                let mut s1 = ShapeDef::new(1.5, 0.7, 0.1, false, false);
                s1.position = V3::new(0.0, 0.0, 0.0);
                let mut s2 = ShapeDef::new(0.8, 0.4, 0.3, false, false);
                s2.position = V3::new(0.0, 0.45, 0.0);
                let mut s3 = ShapeDef::new(1.0, 0.5, 0.0, false, false);
                s3.position = V3::new(0.35, -0.1, 0.2);
                s3.rotation = make_quat(0.6, 1.0, 0.0, 0.5);
                w.add_shape(
                    b,
                    &Geometry::Box {
                        half_extents: V3::new(0.28, 0.22, 0.28),
                    },
                    s1,
                );
                w.add_shape(b, &Geometry::Sphere { radius: 0.22 }, s2);
                w.add_shape(
                    b,
                    &Geometry::Capsule {
                        half_height: 0.22,
                        radius: 0.14,
                    },
                    s3,
                );
            }
        }
        tracked.push(b);
    }

    write_scene_init(out, "compounds_and_mesh", &w, &tracked)?;
    for step in 1..=120 {
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &tracked, false)?;
    }
    Ok(())
}

fn run_ccd_sweep_and_kinematic(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();
    Scenes::ground(&mut w, 50.0);

    let wall = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(4.0, 2.0, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        wall,
        &Geometry::Box {
            half_extents: V3::new(0.05, 2.0, 4.0),
        },
        ShapeDef::default(),
    );

    let mut tracked = Vec::new();

    let mut bd0 = BodyDef::new(BodyType::Dynamic, V3::new(-4.0, 1.5, -1.0), Quat::IDENTITY);
    bd0.bullet = true;
    bd0.linear_velocity = V3::new(80.0, 0.0, 0.0);
    let b0 = w.create_body(bd0);
    w.add_shape(
        b0,
        &Geometry::Sphere { radius: 0.2 },
        ShapeDef::new(2.0, 0.4, 0.5, false, false),
    );
    tracked.push(b0);

    let mut bd1 = BodyDef::new(BodyType::Dynamic, V3::new(-4.0, 1.5, 0.0), Quat::IDENTITY);
    bd1.bullet = true;
    bd1.linear_velocity = V3::new(95.0, 2.0, 0.0);
    bd1.angular_velocity = V3::new(0.0, 5.0, 3.0);
    let b1 = w.create_body(bd1);
    w.add_shape(
        b1,
        &Geometry::Box {
            half_extents: V3::new(0.2, 0.2, 0.2),
        },
        ShapeDef::new(2.0, 0.5, 0.3, false, false),
    );
    tracked.push(b1);

    let mut bd2 = BodyDef::new(BodyType::Dynamic, V3::new(-4.0, 1.5, 1.0), Quat::IDENTITY);
    bd2.bullet = true;
    bd2.linear_velocity = V3::new(70.0, 1.0, -2.0);
    let b2 = w.create_body(bd2);
    w.add_shape(
        b2,
        &Geometry::Capsule {
            half_height: 0.2,
            radius: 0.15,
        },
        ShapeDef::new(2.0, 0.4, 0.4, false, false),
    );
    tracked.push(b2);

    let kin = w.create_body(BodyDef::new(
        BodyType::Kinematic,
        V3::new(-5.0, 0.6, -5.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        kin,
        &Geometry::Box {
            half_extents: V3::new(0.4, 0.6, 1.8),
        },
        ShapeDef::default(),
    );
    tracked.push(kin);

    for i in 0..4usize {
        let bx = -2.5 + (i as f32) * 1.1;
        let bz = -5.6 + (i as f32) * 0.4;
        let b = w.create_body(BodyDef::new(
            BodyType::Dynamic,
            V3::new(bx, 0.5, bz),
            Quat::IDENTITY,
        ));
        if i % 2 == 0 {
            w.add_shape(
                b,
                &Geometry::Box {
                    half_extents: V3::new(0.4, 0.5, 0.4),
                },
                ShapeDef::default(),
            );
        } else {
            w.add_shape(b, &Geometry::Sphere { radius: 0.45 }, ShapeDef::default());
        }
        tracked.push(b);
    }

    write_scene_init(out, "ccd_sweep_and_kinematic", &w, &tracked)?;
    for step in 1..=120 {
        if step == 1 {
            w.set_linear_velocity(kin, V3::new(3.5, 0.0, 0.0));
            w.set_angular_velocity(kin, V3::new(0.0, 0.4, 0.0));
        } else if step == 41 {
            w.set_linear_velocity(kin, V3::new(-2.5, 0.0, 1.0));
            w.set_angular_velocity(kin, V3::new(0.0, -0.5, 0.0));
        } else if step == 81 {
            w.set_linear_velocity(kin, V3::ZERO);
            w.set_angular_velocity(kin, V3::ZERO);
        }
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &tracked, false)?;
    }
    Ok(())
}

fn run_sensors_and_events(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();

    let g = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(0.0, -1.0, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        g,
        &Geometry::Box {
            half_extents: V3::new(20.0, 1.0, 20.0),
        },
        ShapeDef::new(1.0, 0.6, 0.0, false, true),
    );

    let sb1 = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(0.0, 2.5, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        sb1,
        &Geometry::Box {
            half_extents: V3::new(3.0, 0.5, 3.0),
        },
        ShapeDef::new(1.0, 0.6, 0.0, true, true),
    );

    let sb2 = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(0.5, 0.8, 0.0),
        Quat::IDENTITY,
    ));
    w.add_shape(
        sb2,
        &Geometry::Sphere { radius: 1.2 },
        ShapeDef::new(1.0, 0.6, 0.0, true, true),
    );

    let mut tracked = Vec::new();
    for i in 0..6usize {
        let mut bd = BodyDef::new(
            BodyType::Dynamic,
            V3::new(-1.0 + (i as f32) * 0.45, 3.6 + (i as f32) * 0.55, -0.3 + (i as f32) * 0.12),
            make_quat(0.2 * (i as f32), 1.0, 0.5, 0.2),
        );
        bd.linear_velocity = V3::new(0.4 - (i as f32) * 0.15, -0.5, 0.1);
        let b = w.create_body(bd);
        let sd = ShapeDef::new(1.0, 0.5, 0.45, false, true);
        match i % 3 {
            0 => {
                w.add_shape(
                    b,
                    &Geometry::Box {
                        half_extents: V3::new(0.3, 0.3, 0.3),
                    },
                    sd,
                );
            }
            1 => {
                w.add_shape(b, &Geometry::Sphere { radius: 0.32 }, sd);
            }
            _ => {
                w.add_shape(
                    b,
                    &Geometry::Capsule {
                        half_height: 0.22,
                        radius: 0.18,
                    },
                    sd,
                );
            }
        }
        tracked.push(b);
    }

    write_scene_init(out, "sensors_and_events", &w, &tracked)?;
    let mut buf = String::with_capacity(2048);
    for step in 1..=120 {
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &tracked, true)?;
        buf.clear();
        w.visit_contact_impulses(|ba, bb, imp| {
            let _ = write!(buf, "CI {} {} ", ba, bb);
            fmt_hex(imp, &mut buf);
            buf.push('\n');
        });
        for &b in &tracked {
            w.visit_touching(b, |other, n, pt, imp| {
                let _ = write!(buf, "TC {} {} ", b, other);
                fmt_v3_sp(n, &mut buf);
                buf.push(' ');
                fmt_v3_sp(pt, &mut buf);
                buf.push(' ');
                fmt_hex(imp, &mut buf);
                buf.push('\n');
            });
        }
        out.write_all(buf.as_bytes())?;
    }
    Ok(())
}

fn run_queries(out: &mut impl Write) -> io::Result<()> {
    let mut w = new_world();
    let _ = Scenes::heightfield_ground(&mut w, 16, 20.0);

    let mesh_b = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(0.0, 1.5, -5.0),
        Quat::IDENTITY,
    ));
    let mut mesh_sd = ShapeDef::default();
    mesh_sd.category = 2;
    w.add_shape(mesh_b, &trough_mesh(), mesh_sd);

    let s_box = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(-4.0, 2.0, 2.0),
        make_quat(0.4, 0.0, 1.0, 0.0),
    ));
    w.add_shape(
        s_box,
        &Geometry::Box {
            half_extents: V3::new(0.8, 0.6, 0.7),
        },
        ShapeDef::default(),
    );

    let s_sph = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(-1.5, 2.2, 2.5),
        Quat::IDENTITY,
    ));
    let mut sd2 = ShapeDef::default();
    sd2.category = 2;
    w.add_shape(s_sph, &Geometry::Sphere { radius: 0.75 }, sd2);

    let s_cap = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(1.5, 2.2, 2.5),
        make_quat(0.5, 0.0, 0.0, 1.0),
    ));
    let mut sd4 = ShapeDef::default();
    sd4.category = 4;
    w.add_shape(
        s_cap,
        &Geometry::Capsule {
            half_height: 0.6,
            radius: 0.35,
        },
        sd4,
    );

    let mut rng = Random::new(321);
    let s_hull = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(4.2, 2.2, 2.2),
        make_quat(-0.35, 1.0, 0.4, 0.2),
    ));
    w.add_shape(
        s_hull,
        &Geometry::Hull {
            points: Scenes::hull_points(&mut rng, 0.8),
        },
        ShapeDef::default(),
    );

    let sensor_b = w.create_body(BodyDef::new(
        BodyType::Static,
        V3::new(0.0, 2.0, 2.5),
        Quat::IDENTITY,
    ));
    w.add_shape(
        sensor_b,
        &Geometry::Box {
            half_extents: V3::new(3.0, 1.0, 1.0),
        },
        ShapeDef::new(1.0, 0.6, 0.0, true, false),
    );

    let mut tracked = Vec::new();
    let dyn_specs = [
        (V3::new(-2.0, 5.0, 0.0), 1u32),
        (V3::new(0.0, 5.5, 0.5), 2u32),
        (V3::new(2.0, 5.2, 0.2), 4u32),
        (V3::new(0.5, 4.8, -1.5), 1u32),
    ];
    for (i, &(pos, cat)) in dyn_specs.iter().enumerate() {
        let b = w.create_body(BodyDef::new(
            BodyType::Dynamic,
            pos,
            make_quat(0.25 * (i as f32 + 1.0), 0.5, 1.0, 0.3),
        ));
        let mut sd = ShapeDef::default();
        sd.category = cat;
        match i {
            0 => {
                w.add_shape(
                    b,
                    &Geometry::Box {
                        half_extents: V3::new(0.45, 0.45, 0.45),
                    },
                    sd,
                );
            }
            1 => {
                w.add_shape(b, &Geometry::Sphere { radius: 0.45 }, sd);
            }
            2 => {
                w.add_shape(
                    b,
                    &Geometry::Capsule {
                        half_height: 0.35,
                        radius: 0.25,
                    },
                    sd,
                );
            }
            _ => {
                w.add_shape(
                    b,
                    &Geometry::Hull {
                        points: Scenes::hull_points(&mut rng, 0.5),
                    },
                    sd,
                );
            }
        }
        tracked.push(b);
    }

    let rays: [(V3, V3, u32); 10] = [
        (V3::new(-4.0, 6.0, 2.0), V3::new(-4.0, -2.0, 2.0), u32::MAX),
        (V3::new(-1.5, 6.0, 2.5), V3::new(-1.5, -2.0, 2.5), u32::MAX),
        (V3::new(1.5, 6.0, 2.5), V3::new(1.5, -2.0, 2.5), u32::MAX),
        (V3::new(4.2, 6.0, 2.2), V3::new(4.2, -2.0, 2.2), u32::MAX),
        (V3::new(0.0, 6.0, -5.0), V3::new(0.0, -2.0, -5.0), u32::MAX),
        (V3::new(0.0, 5.0, 6.0), V3::new(0.0, -3.0, 6.0), u32::MAX),
        (V3::new(-6.0, 2.2, 2.5), V3::new(6.0, 2.2, 2.5), 2),
        (V3::new(-6.0, 2.2, 2.5), V3::new(6.0, 2.2, 2.5), 4),
        (V3::new(0.0, 12.0, 0.0), V3::new(10.0, 12.0, 0.0), u32::MAX),
        (V3::new(-2.0, 6.5, 0.0), V3::new(-2.0, -2.0, 0.0), u32::MAX),
    ];

    let overlaps: [(QueryShape, Transform, u32); 6] = [
        (
            QueryShape::Sphere { radius: 2.2 },
            Transform::new(V3::new(0.0, 2.2, 2.5), Quat::IDENTITY),
            u32::MAX,
        ),
        (
            QueryShape::Box {
                half_extents: V3::new(2.5, 1.2, 1.5),
            },
            Transform::new(V3::new(-2.0, 2.0, 2.0), make_quat(0.3, 0.0, 1.0, 0.0)),
            u32::MAX,
        ),
        (
            QueryShape::Capsule {
                half_height: 1.5,
                radius: 0.8,
            },
            Transform::new(V3::new(2.0, 2.0, 2.0), make_quat(0.7, 1.0, 0.0, 0.0)),
            u32::MAX,
        ),
        (
            QueryShape::Sphere { radius: 4.0 },
            Transform::new(V3::new(0.0, 2.0, 2.0), Quat::IDENTITY),
            2,
        ),
        (
            QueryShape::Box {
                half_extents: V3::new(2.0, 2.0, 2.0),
            },
            Transform::new(V3::new(0.0, 1.0, -5.0), Quat::IDENTITY),
            u32::MAX,
        ),
        (
            QueryShape::Sphere { radius: 0.5 },
            Transform::new(V3::new(0.0, 20.0, 0.0), Quat::IDENTITY),
            u32::MAX,
        ),
    ];

    let casts: [(QueryShape, Transform, V3, u32); 6] = [
        (
            QueryShape::Sphere { radius: 0.4 },
            Transform::new(V3::new(-4.0, 5.5, 2.0), Quat::IDENTITY),
            V3::new(0.0, -7.0, 0.0),
            u32::MAX,
        ),
        (
            QueryShape::Box {
                half_extents: V3::new(0.35, 0.35, 0.35),
            },
            Transform::new(V3::new(4.2, 5.5, 2.2), make_quat(0.2, 1.0, 0.0, 0.0)),
            V3::new(0.0, -7.0, 0.0),
            u32::MAX,
        ),
        (
            QueryShape::Capsule {
                half_height: 0.3,
                radius: 0.25,
            },
            Transform::new(V3::new(0.0, 5.5, -5.0), Quat::IDENTITY),
            V3::new(0.0, -7.0, 0.0),
            u32::MAX,
        ),
        (
            QueryShape::Sphere { radius: 0.35 },
            Transform::new(V3::new(0.0, 4.0, 6.0), Quat::IDENTITY),
            V3::new(0.0, -6.0, 0.0),
            u32::MAX,
        ),
        (
            QueryShape::Sphere { radius: 0.3 },
            Transform::new(V3::new(-5.0, 2.2, 2.5), Quat::IDENTITY),
            V3::new(10.0, 0.0, 0.0),
            4,
        ),
        (
            QueryShape::Box {
                half_extents: V3::new(0.3, 0.3, 0.3),
            },
            Transform::new(V3::new(0.0, 15.0, 0.0), Quat::IDENTITY),
            V3::new(5.0, 0.0, 0.0),
            u32::MAX,
        ),
    ];

    write_scene_init(out, "queries", &w, &tracked)?;
    let mut ovl_res = Vec::new();
    let mut buf = String::with_capacity(2048);
    for step in 1..=30 {
        w.step(DT, SUBSTEPS);
        write_step_state(out, step, &w, &tracked, false)?;
        buf.clear();
        for (idx, &(from, to, mask)) in rays.iter().enumerate() {
            if let Some(hit) = w.ray_cast_closest(from, to, mask) {
                let _ = write!(buf, "RAY {} hit {} {} ", idx, hit.shape, hit.body);
                fmt_hex(hit.fraction, &mut buf);
                buf.push(' ');
                fmt_v3_sp(hit.point, &mut buf);
                buf.push(' ');
                fmt_v3_sp(hit.normal, &mut buf);
                buf.push('\n');
            } else {
                let _ = writeln!(buf, "RAY {} miss", idx);
            }
        }
        for (idx, &(shape, xf, mask)) in overlaps.iter().enumerate() {
            w.overlap(shape, xf, mask, &mut ovl_res);
            let _ = write!(buf, "OVL {} {} ", idx, ovl_res.len());
            if ovl_res.is_empty() {
                buf.push('-');
            } else {
                for (k, &s) in ovl_res.iter().enumerate() {
                    if k > 0 {
                        buf.push(',');
                    }
                    let _ = write!(buf, "{}", s);
                }
            }
            buf.push('\n');
        }
        for (idx, &(shape, xf, trans, mask)) in casts.iter().enumerate() {
            if let Some(hit) = w.shape_cast(shape, xf, trans, mask) {
                let _ = write!(buf, "SC {} hit {} {} ", idx, hit.shape, hit.body);
                fmt_hex(hit.fraction, &mut buf);
                buf.push(' ');
                fmt_v3_sp(hit.point, &mut buf);
                buf.push(' ');
                fmt_v3_sp(hit.normal, &mut buf);
                buf.push('\n');
            } else {
                let _ = writeln!(buf, "SC {} miss", idx);
            }
        }
        out.write_all(buf.as_bytes())?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let stdout = io::stdout();
    let mut out = BufWriter::with_capacity(262_144, stdout.lock());
    run_prelude(&mut out)?;
    run_mixed(&mut out)?;
    run_heightfield_mixed(&mut out)?;
    run_tower_sleep(&mut out)?;
    run_pyramid(&mut out)?;
    run_joints_all_types(&mut out)?;
    run_compounds_and_mesh(&mut out)?;
    run_ccd_sweep_and_kinematic(&mut out)?;
    run_sensors_and_events(&mut out)?;
    run_queries(&mut out)?;
    out.flush()
}
