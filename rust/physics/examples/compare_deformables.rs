#![forbid(unsafe_code)]

use std::io::{self, BufWriter, Write};

use loom_physics::deformables::{
    ParticleBody, ParticleBodySpec, ParticleCollider, ParticleKind, ParticleObstacles,
    ParticleSensor, ParticleSensorTracker, ParticleSurface, ParticleSurfaces,
};
use loom_physics::math::{Quat, V3};

const STEPS: usize = 120;

fn fmt_hex(v: f32, out: &mut String) {
    use std::fmt::Write as _;
    let _ = write!(out, "{:08x}", v.to_bits());
}

fn fmt_v3(v: V3, out: &mut String) {
    fmt_hex(v.x, out);
    out.push(',');
    fmt_hex(v.y, out);
    out.push(',');
    fmt_hex(v.z, out);
}

fn fmt_v3_spaces(v: V3, out: &mut String) {
    fmt_hex(v.x, out);
    out.push(' ');
    fmt_hex(v.y, out);
    out.push(' ');
    fmt_hex(v.z, out);
}

fn make_quat(angle: f32, ax: f32, ay: f32, az: f32) -> Quat {
    let axis = V3::new(ax, ay, az).normalize();
    Quat::from_axis_angle(angle, axis)
}

fn collider(
    center: V3,
    half: V3,
    rotation: Quat,
    rounded: f32,
    category: u32,
    mask: u32,
    one_way: bool,
    is_3d: bool,
) -> ParticleCollider {
    ParticleCollider {
        center,
        half,
        rotation,
        rounded,
        category,
        mask,
        one_way,
        is_3d,
    }
}

fn write_init(w: &mut impl Write, name: &str, body: &ParticleBody) -> io::Result<()> {
    let mut line = String::with_capacity(128);
    line.push_str("SCENE ");
    line.push_str(name);
    line.push('\n');
    line.push_str("INIT radius=");
    fmt_hex(body.radius, &mut line);
    line.push_str(" rest_measure=");
    fmt_hex(body.rest_measure, &mut line);
    use std::fmt::Write as _;
    let _ = writeln!(
        line,
        " n={} edges={} tris={}",
        body.positions.len(),
        body.edges.len(),
        body.triangles.len()
    );
    w.write_all(line.as_bytes())
}

fn write_step(
    w: &mut impl Write,
    step: usize,
    body: &ParticleBody,
    grab_offset: Option<V3>,
    events: &[(String, bool)],
    rays: &[(V3, V3)],
) -> io::Result<()> {
    use std::fmt::Write as _;
    let mut buf = String::with_capacity(256 + body.positions.len() * 64);
    let intact = body.edges.iter().filter(|e| e.intact).count();
    let active_tris = body.active_triangles().len();
    let _ = write!(
        buf,
        "STEP {} sleeping={} torn={} intact={} atris={} grab=",
        step,
        if body.sleeping { 1 } else { 0 },
        body.torn,
        intact,
        active_tris
    );
    match grab_offset {
        Some(v) => fmt_v3(v, &mut buf),
        None => buf.push_str("none"),
    }
    buf.push_str(" events=");
    if events.is_empty() {
        buf.push('-');
    } else {
        for (idx, (name, entered)) in events.iter().enumerate() {
            if idx > 0 {
                buf.push(';');
            }
            buf.push(if *entered { '+' } else { '-' });
            buf.push_str(name);
        }
    }
    for (r_idx, &(origin, end)) in rays.iter().enumerate() {
        let _ = write!(buf, " ray{}=", r_idx);
        match body.raycast(origin, end) {
            Some((frac, normal)) => {
                fmt_hex(frac, &mut buf);
                buf.push(',');
                fmt_v3(normal, &mut buf);
            }
            None => buf.push_str("none"),
        }
    }
    buf.push('\n');
    for i in 0..body.positions.len() {
        let _ = write!(buf, "P {} ", i);
        fmt_v3_spaces(body.positions[i], &mut buf);
        buf.push(' ');
        fmt_v3_spaces(body.previous[i], &mut buf);
        buf.push('\n');
    }
    w.write_all(buf.as_bytes())
}

fn run_prelude(w: &mut impl Write) -> io::Result<()> {
    let quats = [
        ("qz", make_quat(0.35, 0.0, 0.0, 1.0)),
        ("q3a", make_quat(0.55, 1.0, 2.0, 1.0)),
        ("q3b", make_quat(-0.4, 0.0, 1.0, 2.0)),
        ("qrot", make_quat(0.42, 0.3, -0.5, 0.8)),
    ];
    let mut buf = String::new();
    for (name, q) in quats {
        buf.push_str("QUAT ");
        buf.push_str(name);
        buf.push(' ');
        fmt_hex(q.x, &mut buf);
        buf.push(' ');
        fmt_hex(q.y, &mut buf);
        buf.push(' ');
        fmt_hex(q.z, &mut buf);
        buf.push(' ');
        fmt_hex(q.w, &mut buf);
        buf.push('\n');
    }
    w.write_all(buf.as_bytes())
}

fn run_soft_2d(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.0, 2.2, 0.0),
        V3::new(1.2, 1.0, 0.2),
        16,
    );
    spec.pressure = 1.15;
    spec.compressibility = 0.002;
    spec.minimum_measure = 0.55;
    spec.stiffness = 0.65;
    spec.damping = 2.5;
    spec.velocity = V3::new(0.4, -0.2, 0.0);
    let mut body = ParticleBody::from_spec(spec);

    let mut partner_spec = ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.55, 0.55, 0.0),
        V3::new(0.85, 0.85, 0.2),
        12,
    );
    partner_spec.pressure = 1.05;
    partner_spec.damping = 3.0;
    let mut partner = ParticleBody::from_spec(partner_spec);

    let colliders = vec![
        collider(
            V3::new(0.0, -0.5, 0.0),
            V3::new(4.0, 0.5, 1.0),
            Quat::IDENTITY,
            0.05,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(-0.8, 0.8, 0.0),
            V3::new(1.1, 0.15, 0.6),
            make_quat(0.35, 0.0, 0.0, 1.0),
            0.08,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(0.3, 1.25, 0.0),
            V3::new(1.2, 0.1, 0.6),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            true,
            false,
        ),
        collider(
            V3::new(0.6, 0.45, 0.0),
            V3::new(0.2, 0.2, 0.5),
            Quat::IDENTITY,
            0.12,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(2.2, 1.5, 0.0),
            V3::new(0.2, 2.5, 1.0),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            false,
            false,
        ),
    ];
    let obstacles = ParticleObstacles::new(&colliders, body.radius);
    let partner_obstacles = ParticleObstacles::new(&colliders, partner.radius);

    let sensors = vec![
        ParticleSensor::new(
            10,
            "zone_upper",
            collider(
                V3::new(0.0, 1.8, 0.0),
                V3::new(2.0, 0.6, 1.0),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
        ParticleSensor::new(
            20,
            "zone_mid",
            collider(
                V3::new(0.2, 0.9, 0.0),
                V3::new(1.5, 0.5, 1.0),
                make_quat(0.25, 0.0, 0.0, 1.0),
                0.05,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
        ParticleSensor::new(
            30,
            "zone_oneway",
            collider(
                V3::new(0.3, 1.25, 0.0),
                V3::new(1.2, 0.1, 0.6),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                true,
                false,
            ),
        ),
        ParticleSensor::new(
            40,
            "zone_filtered",
            collider(
                V3::ZERO,
                V3::new(10.0, 10.0, 10.0),
                Quat::IDENTITY,
                0.0,
                4,
                4,
                false,
                false,
            ),
        ),
    ];
    let mut tracker = ParticleSensorTracker::new();
    let gravity = V3::new(0.0, -9.81, 0.0);

    write_init(w, "soft_2d", &body)?;
    for step in 1..=STEPS {
        let mut grab_offset = None;
        if step == 15 {
            grab_offset = body.begin_grab(V3::new(0.2, 2.0, 0.0), 2.0);
        } else if (16..=35).contains(&step) {
            let t = (step - 15) as f32;
            body.update_grab(Some(V3::new(0.2 + 0.04 * t, 1.6 - 0.02 * t, 0.0)));
        } else if step == 36 {
            body.update_grab(None);
        } else if step == 50 {
            body.kick(V3::new(1.5, 2.5, 0.0), false);
        } else if step == 70 {
            body.move_by(V3::new(-0.3, 0.4, 0.0));
        } else if step == 85 {
            let c = body.center();
            body.rotate(make_quat(0.4, 0.0, 0.0, 1.0), c);
        } else if step == 100 {
            body.kick(V3::new(-0.5, 1.2, 0.0), true);
        }

        let surface_list: Vec<ParticleSurface> = ParticleSurface::new(&partner).into_iter().collect();
        let surfaces = ParticleSurfaces::new(surface_list, body.radius);
        body.step_with(
            gravity,
            |pos, vel| V3::new(-0.35 * pos.y + 0.1 * vel.x, 0.25 * pos.x - 0.05 * vel.y, 0.0),
            |pt, prev, _| {
                let p = obstacles.project(pt, prev);
                surfaces.project(p)
            },
        );
        let body_surface: Vec<ParticleSurface> = ParticleSurface::new(&body).into_iter().collect();
        let body_surfaces = ParticleSurfaces::new(body_surface, partner.radius);
        partner.step_with(
            gravity,
            |_, _| V3::ZERO,
            |pt, prev, _| {
                let p = partner_obstacles.project(pt, prev);
                body_surfaces.project(p)
            },
        );

        let mut events = Vec::new();
        tracker.track(&body, &sensors, |name, entered| {
            events.push((name.to_string(), entered));
        });
        let c = body.center();
        let rays = [
            (V3::new(c.x - 1.5, c.y + 0.1, 0.0), V3::new(c.x + 1.5, c.y - 0.1, 0.0)),
            (V3::new(-3.0, 3.5, 0.0), V3::new(3.0, -0.5, 0.0)),
        ];
        write_step(w, step, &body, grab_offset, &events, &rays)?;
    }
    Ok(())
}

fn run_soft_3d(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.0, 2.3, 0.2),
        V3::new(1.1, 0.9, 1.0),
        20,
    );
    spec.is_3d = true;
    spec.pressure = 1.1;
    spec.compressibility = 0.0015;
    spec.minimum_measure = 0.55;
    spec.stiffness = 0.62;
    spec.damping = 2.2;
    spec.velocity = V3::new(0.3, -0.1, -0.25);
    let mut body = ParticleBody::from_spec(spec);

    let mut partner_spec = ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(-0.2, 0.65, 0.25),
        V3::new(0.9, 0.8, 0.9),
        20,
    );
    partner_spec.is_3d = true;
    partner_spec.pressure = 1.05;
    partner_spec.damping = 2.5;
    let mut partner = ParticleBody::from_spec(partner_spec);

    let colliders = vec![
        collider(
            V3::new(0.0, -0.4, 0.0),
            V3::new(4.0, 0.4, 4.0),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            false,
            true,
        ),
        collider(
            V3::new(0.2, 0.7, 0.1),
            V3::new(0.9, 0.2, 0.8),
            make_quat(0.55, 1.0, 2.0, 1.0),
            0.06,
            1,
            u32::MAX,
            false,
            true,
        ),
        collider(
            V3::new(-0.7, 1.1, -0.3),
            V3::new(0.5, 0.4, 0.5),
            make_quat(-0.4, 0.0, 1.0, 2.0),
            0.1,
            1,
            u32::MAX,
            false,
            true,
        ),
        collider(
            V3::new(0.0, 1.5, 0.0),
            V3::new(1.5, 0.1, 1.5),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            true,
            true,
        ),
        collider(
            V3::new(0.0, 1.5, -1.6),
            V3::new(3.0, 2.5, 0.2),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            false,
            true,
        ),
    ];
    let obstacles = ParticleObstacles::new(&colliders, body.radius);
    let partner_obstacles = ParticleObstacles::new(&colliders, partner.radius);

    let sensors = vec![
        ParticleSensor::new(
            1,
            "s3_top",
            collider(
                V3::new(0.0, 2.0, 0.0),
                V3::new(2.0, 0.6, 2.0),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                true,
            ),
        ),
        ParticleSensor::new(
            2,
            "s3_rot",
            collider(
                V3::new(0.1, 1.1, 0.1),
                V3::new(1.2, 0.5, 1.2),
                make_quat(0.42, 0.3, -0.5, 0.8),
                0.08,
                1,
                u32::MAX,
                false,
                true,
            ),
        ),
        ParticleSensor::new(
            3,
            "s3_ow",
            collider(
                V3::new(0.0, 1.5, 0.0),
                V3::new(1.5, 0.1, 1.5),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                true,
                true,
            ),
        ),
    ];
    let mut tracker = ParticleSensorTracker::new();
    let gravity = V3::new(0.0, -9.81, 0.0);

    write_init(w, "soft_3d", &body)?;
    for step in 1..=STEPS {
        let mut grab_offset = None;
        if step == 12 {
            grab_offset = body.begin_grab(V3::new(0.1, 2.2, 0.3), 2.5);
        } else if (13..=30).contains(&step) {
            let t = (step - 12) as f32;
            body.update_grab(Some(V3::new(0.1 + 0.03 * t, 2.0 - 0.04 * t, 0.3 - 0.02 * t)));
        } else if step == 31 {
            body.update_grab(None);
        } else if step == 48 {
            body.kick(V3::new(2.0, -12.0, -1.5), false);
        } else if step == 68 {
            body.move_by(V3::new(-0.2, 0.5, 0.25));
        } else if step == 82 {
            let c = body.center();
            body.rotate(make_quat(0.42, 0.3, -0.5, 0.8), c);
        } else if step == 98 {
            body.kick(V3::new(-0.6, 2.0, 0.8), true);
        }

        let surface_list: Vec<ParticleSurface> = ParticleSurface::new(&partner).into_iter().collect();
        let surfaces = ParticleSurfaces::new(surface_list, body.radius);
        body.step_with(
            gravity,
            |pos, vel| V3::new(0.2 * pos.z - 0.1 * vel.x, 0.15 * pos.x, -0.2 * pos.x + 0.05 * vel.z),
            |pt, prev, _| {
                let p = obstacles.project(pt, prev);
                surfaces.project(p)
            },
        );
        partner.step_with(
            gravity,
            |_, _| V3::ZERO,
            |pt, prev, _| partner_obstacles.project(pt, prev),
        );

        let mut events = Vec::new();
        tracker.track(&body, &sensors, |name, entered| {
            events.push((name.to_string(), entered));
        });
        let c = body.center();
        let rays = [
            (V3::new(c.x - 1.5, c.y + 0.2, c.z - 1.2), V3::new(c.x + 1.5, c.y - 0.2, c.z + 1.2)),
            (V3::new(0.0, 4.0, 2.0), V3::new(0.2, -1.0, -1.5)),
        ];
        write_step(w, step, &body, grab_offset, &events, &rays)?;
    }
    Ok(())
}

fn run_rope_tear(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Rope,
        V3::new(0.0, 2.5, 0.0),
        V3::new(2.2, 0.2, 0.2),
        12,
    );
    spec.stiffness = 0.75;
    spec.tear_ratio = 1.35;
    spec.damping = 1.5;
    spec.pinned = true;
    spec.velocity = V3::new(0.0, -1.0, 0.0);
    let mut body = ParticleBody::from_spec(spec);

    let soft_base = ParticleBody::from_spec(ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.3, 0.9, 0.0),
        V3::new(0.9, 0.9, 0.2),
        12,
    ));
    let surface_list: Vec<ParticleSurface> = ParticleSurface::new(&soft_base).into_iter().collect();
    let surfaces = ParticleSurfaces::new(surface_list, body.radius);

    let colliders = vec![
        collider(
            V3::new(0.0, -0.5, 0.0),
            V3::new(4.0, 0.5, 1.0),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(-0.3, 1.6, 0.0),
            V3::new(0.25, 0.25, 0.5),
            make_quat(0.35, 0.0, 0.0, 1.0),
            0.12,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(0.4, 1.4, 0.0),
            V3::new(1.0, 0.1, 0.5),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            true,
            false,
        ),
    ];
    let obstacles = ParticleObstacles::new(&colliders, body.radius);

    let sensors = vec![
        ParticleSensor::new(
            5,
            "rope_hi",
            collider(
                V3::new(0.0, 2.2, 0.0),
                V3::new(2.5, 0.5, 1.0),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
        ParticleSensor::new(
            6,
            "rope_lo",
            collider(
                V3::new(0.5, 0.8, 0.0),
                V3::new(2.5, 0.8, 1.0),
                make_quat(-0.2, 0.0, 0.0, 1.0),
                0.05,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
    ];
    let mut tracker = ParticleSensorTracker::new();
    let gravity = V3::new(0.0, -9.81, 0.0);

    write_init(w, "rope_tear", &body)?;
    for step in 1..=STEPS {
        let mut grab_offset = None;
        if step == 10 {
            grab_offset = body.begin_grab(V3::new(1.1, 2.4, 0.0), 3.0);
        } else if (11..=45).contains(&step) {
            let t = (step - 10) as f32;
            body.update_grab(Some(V3::new(1.1 + 0.12 * t, 2.2 - 0.1 * t, 0.0)));
        } else if step == 46 {
            body.update_grab(None);
        } else if step == 65 {
            body.kick(V3::new(-1.8, 1.5, 0.0), false);
        } else if step == 80 {
            body.move_by(V3::new(0.2, 0.3, 0.0));
        } else if step == 95 {
            let c = body.center();
            body.rotate(make_quat(0.3, 0.0, 0.0, 1.0), c);
        }

        body.step_with(
            gravity,
            |pos, vel| V3::new(0.4 * pos.y - 0.05 * vel.x, -0.1 * vel.y, 0.0),
            |pt, prev, _| {
                let p = obstacles.project(pt, prev);
                surfaces.project(p)
            },
        );

        let mut events = Vec::new();
        tracker.track(&body, &sensors, |name, entered| {
            events.push((name.to_string(), entered));
        });
        let p_mid = body.positions[body.positions.len() / 2];
        let rays = [
            (V3::new(p_mid.x, p_mid.y + 1.0, 0.0), V3::new(p_mid.x, p_mid.y - 1.0, 0.0)),
            (V3::new(-1.5, 2.6, 0.0), V3::new(2.0, 0.5, 0.0)),
        ];
        write_step(w, step, &body, grab_offset, &events, &rays)?;
    }
    Ok(())
}

fn run_chain_3d(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Chain,
        V3::new(0.0, 2.6, 0.0),
        V3::new(2.4, 0.22, 0.22),
        14,
    );
    spec.is_3d = true;
    spec.stiffness = 0.8;
    spec.tear_ratio = 1.6;
    spec.damping = 1.8;
    spec.pinned = true;
    spec.velocity = V3::new(0.2, -0.5, 0.4);
    let mut body = ParticleBody::from_spec(spec);

    let mut soft_spec = ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.2, 1.1, 0.15),
        V3::new(0.9, 0.9, 0.9),
        20,
    );
    soft_spec.is_3d = true;
    let soft_base = ParticleBody::from_spec(soft_spec);
    let surface_list: Vec<ParticleSurface> = ParticleSurface::new(&soft_base).into_iter().collect();
    let surfaces = ParticleSurfaces::new(surface_list, body.radius);

    let colliders = vec![
        collider(
            V3::new(0.0, -0.4, 0.0),
            V3::new(4.0, 0.4, 4.0),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            false,
            true,
        ),
        collider(
            V3::new(0.0, 1.5, -0.1),
            V3::new(0.7, 0.2, 0.6),
            make_quat(0.55, 1.0, 2.0, 1.0),
            0.07,
            1,
            u32::MAX,
            false,
            true,
        ),
        collider(
            V3::new(0.5, 1.8, 0.2),
            V3::new(1.0, 0.1, 1.0),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            true,
            true,
        ),
    ];
    let obstacles = ParticleObstacles::new(&colliders, body.radius);

    let sensors = vec![
        ParticleSensor::new(
            11,
            "ch_a",
            collider(
                V3::new(0.0, 2.0, 0.0),
                V3::new(2.0, 0.8, 1.5),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                true,
            ),
        ),
        ParticleSensor::new(
            12,
            "ch_b",
            collider(
                V3::new(0.4, 1.2, 0.3),
                V3::new(1.4, 0.7, 1.2),
                make_quat(0.42, 0.3, -0.5, 0.8),
                0.05,
                1,
                u32::MAX,
                false,
                true,
            ),
        ),
    ];
    let mut tracker = ParticleSensorTracker::new();
    let gravity = V3::new(0.0, -9.81, 0.0);

    write_init(w, "chain_3d", &body)?;
    for step in 1..=STEPS {
        let mut grab_offset = None;
        if step == 18 {
            grab_offset = body.begin_grab(V3::new(1.2, 2.5, 0.1), 3.0);
        } else if (19..=40).contains(&step) {
            let t = (step - 18) as f32;
            body.update_grab(Some(V3::new(1.2 + 0.08 * t, 2.3 - 0.06 * t, 0.1 + 0.07 * t)));
        } else if step == 41 {
            body.update_grab(None);
        } else if step == 60 {
            body.kick(V3::new(-1.0, 1.2, -1.8), false);
        } else if step == 78 {
            body.move_by(V3::new(0.0, 0.25, -0.2));
        } else if step == 92 {
            let c = body.center();
            body.rotate(make_quat(0.42, 0.3, -0.5, 0.8), c);
        }

        body.step_with(
            gravity,
            |pos, vel| V3::new(-0.15 * pos.z, 0.1 * pos.x - 0.05 * vel.y, 0.25 * pos.x),
            |pt, prev, _| {
                let p = obstacles.project(pt, prev);
                surfaces.project(p)
            },
        );

        let mut events = Vec::new();
        tracker.track(&body, &sensors, |name, entered| {
            events.push((name.to_string(), entered));
        });
        let p_mid = body.positions[6];
        let rays = [
            (V3::new(p_mid.x, p_mid.y + 1.0, p_mid.z - 1.0), V3::new(p_mid.x, p_mid.y - 1.0, p_mid.z + 1.0)),
            (V3::new(-1.2, 2.5, 1.5), V3::new(1.5, 0.5, -1.5)),
        ];
        write_step(w, step, &body, grab_offset, &events, &rays)?;
    }
    Ok(())
}

fn run_cloth_2d(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Cloth,
        V3::new(0.0, 2.4, 0.0),
        V3::new(1.8, 1.6, 0.2),
        25,
    );
    spec.stiffness = 0.7;
    spec.tear_ratio = 1.4;
    spec.damping = 2.0;
    spec.pinned = true;
    spec.velocity = V3::new(0.5, 0.0, 0.0);
    let mut body = ParticleBody::from_spec(spec);

    let soft_base = ParticleBody::from_spec(ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.1, 1.2, 0.0),
        V3::new(0.8, 0.8, 0.2),
        12,
    ));
    let surface_list: Vec<ParticleSurface> = ParticleSurface::new(&soft_base).into_iter().collect();
    let surfaces = ParticleSurfaces::new(surface_list, body.radius);

    let colliders = vec![
        collider(
            V3::new(0.0, -0.5, 0.0),
            V3::new(4.0, 0.5, 1.0),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(-0.5, 1.5, 0.0),
            V3::new(0.3, 0.2, 0.5),
            make_quat(0.35, 0.0, 0.0, 1.0),
            0.1,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(0.5, 1.7, 0.0),
            V3::new(0.8, 0.1, 0.5),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            true,
            false,
        ),
    ];
    let obstacles = ParticleObstacles::new(&colliders, body.radius);

    let sensors = vec![
        ParticleSensor::new(
            21,
            "c2_top",
            collider(
                V3::new(0.0, 2.2, 0.0),
                V3::new(2.0, 0.7, 1.0),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
        ParticleSensor::new(
            22,
            "c2_bot",
            collider(
                V3::new(0.3, 0.9, 0.0),
                V3::new(1.8, 0.7, 1.0),
                make_quat(0.2, 0.0, 0.0, 1.0),
                0.05,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
    ];
    let mut tracker = ParticleSensorTracker::new();
    let gravity = V3::new(0.0, -9.81, 0.0);

    write_init(w, "cloth_2d", &body)?;
    for step in 1..=STEPS {
        let mut grab_offset = None;
        if step == 14 {
            grab_offset = body.begin_grab(V3::new(0.0, 3.0, 0.0), 3.0);
        } else if (15..=48).contains(&step) {
            let t = (step - 14) as f32;
            body.update_grab(Some(V3::new(0.11 * t, 2.8 - 0.12 * t, 0.0)));
        } else if step == 49 {
            body.update_grab(None);
        } else if step == 66 {
            body.kick(V3::new(-1.2, 1.8, 0.0), false);
        } else if step == 82 {
            body.move_by(V3::new(-0.15, 0.2, 0.0));
        } else if step == 96 {
            let c = body.center();
            body.rotate(make_quat(-0.3, 0.0, 0.0, 1.0), c);
        }

        body.step_with(
            gravity,
            |pos, vel| V3::new(0.3 * pos.y - 0.05 * vel.x, 0.1 * pos.x, 0.0),
            |pt, prev, _| {
                let p = obstacles.project(pt, prev);
                surfaces.project(p)
            },
        );

        let mut events = Vec::new();
        tracker.track(&body, &sensors, |name, entered| {
            events.push((name.to_string(), entered));
        });
        let c = body.center();
        let rays = [
            (V3::new(c.x - 1.5, c.y, 0.0), V3::new(c.x + 1.5, c.y, 0.0)),
            (V3::new(c.x, c.y + 1.5, 0.0), V3::new(c.x, c.y - 1.5, 0.0)),
        ];
        write_step(w, step, &body, grab_offset, &events, &rays)?;
    }
    Ok(())
}

fn run_cloth_3d(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Cloth,
        V3::new(0.0, 2.5, 0.0),
        V3::new(1.8, 1.6, 0.2),
        25,
    );
    spec.is_3d = true;
    spec.stiffness = 0.72;
    spec.tear_ratio = 1.38;
    spec.damping = 1.8;
    spec.pinned = true;
    spec.velocity = V3::new(0.2, -0.2, 0.9);
    let mut body = ParticleBody::from_spec(spec);

    let mut soft_spec = ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.0, 1.6, 0.4),
        V3::new(0.85, 0.85, 0.85),
        20,
    );
    soft_spec.is_3d = true;
    let soft_base = ParticleBody::from_spec(soft_spec);
    let surface_list: Vec<ParticleSurface> = ParticleSurface::new(&soft_base).into_iter().collect();
    let surfaces = ParticleSurfaces::new(surface_list, body.radius);

    let colliders = vec![
        collider(
            V3::new(0.0, -0.4, 0.0),
            V3::new(4.0, 0.4, 4.0),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            false,
            true,
        ),
        collider(
            V3::new(-0.3, 1.4, -0.3),
            V3::new(0.6, 0.25, 0.5),
            make_quat(0.55, 1.0, 2.0, 1.0),
            0.08,
            1,
            u32::MAX,
            false,
            true,
        ),
        collider(
            V3::new(0.2, 1.8, 0.0),
            V3::new(1.2, 0.1, 1.2),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            true,
            true,
        ),
    ];
    let obstacles = ParticleObstacles::new(&colliders, body.radius);

    let sensors = vec![
        ParticleSensor::new(
            31,
            "c3_front",
            collider(
                V3::new(0.0, 2.0, 0.5),
                V3::new(2.0, 1.2, 0.6),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                true,
            ),
        ),
        ParticleSensor::new(
            32,
            "c3_back",
            collider(
                V3::new(0.0, 1.8, -0.5),
                V3::new(2.0, 1.2, 0.6),
                make_quat(-0.4, 0.0, 1.0, 2.0),
                0.04,
                1,
                u32::MAX,
                false,
                true,
            ),
        ),
    ];
    let mut tracker = ParticleSensorTracker::new();
    let gravity = V3::new(0.0, -9.81, 0.0);

    write_init(w, "cloth_3d", &body)?;
    for step in 1..=STEPS {
        let mut grab_offset = None;
        if step == 16 {
            grab_offset = body.begin_grab(V3::new(0.0, 1.7, 0.1), 3.0);
        } else if (17..=50).contains(&step) {
            let t = (step - 16) as f32;
            body.update_grab(Some(V3::new(0.07 * t, 1.7 - 0.1 * t, 0.1 + 0.1 * t)));
        } else if step == 51 {
            body.update_grab(None);
        } else if step == 68 {
            body.kick(V3::new(-0.8, 1.5, -2.0), false);
        } else if step == 84 {
            body.move_by(V3::new(0.1, 0.2, -0.15));
        } else if step == 98 {
            let c = body.center();
            body.rotate(make_quat(0.42, 0.3, -0.5, 0.8), c);
        }

        body.step_with(
            gravity,
            |pos, vel| V3::new(-0.2 * pos.z, 0.1 * pos.x, 1.2 - 0.1 * vel.z),
            |pt, prev, _| {
                let p = obstacles.project(pt, prev);
                surfaces.project(p)
            },
        );

        let mut events = Vec::new();
        tracker.track(&body, &sensors, |name, entered| {
            events.push((name.to_string(), entered));
        });
        let c = body.center();
        let rays = [
            (V3::new(c.x, c.y, c.z - 2.0), V3::new(c.x, c.y, c.z + 2.0)),
            (V3::new(c.x - 1.0, c.y + 0.5, c.z - 1.5), V3::new(c.x + 1.0, c.y - 0.5, c.z + 1.5)),
        ];
        write_step(w, step, &body, grab_offset, &events, &rays)?;
    }
    Ok(())
}

fn run_fluid(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Fluid,
        V3::new(0.0, 1.6, 0.0),
        V3::new(1.4, 1.2, 0.2),
        24,
    );
    spec.damping = 1.2;
    spec.velocity = V3::new(0.3, -0.4, 0.0);
    spec.seed = 42;
    let mut body = ParticleBody::from_spec(spec);

    let soft_base = ParticleBody::from_spec(ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(-0.4, 0.45, 0.0),
        V3::new(0.7, 0.7, 0.2),
        12,
    ));
    let surface_list: Vec<ParticleSurface> = ParticleSurface::new(&soft_base).into_iter().collect();
    let surfaces = ParticleSurfaces::new(surface_list, body.radius);

    let colliders = vec![
        collider(
            V3::new(0.0, -0.4, 0.0),
            V3::new(3.0, 0.4, 1.0),
            Quat::IDENTITY,
            0.04,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(-1.4, 1.2, 0.0),
            V3::new(0.2, 2.0, 1.0),
            Quat::IDENTITY,
            0.05,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(1.4, 1.2, 0.0),
            V3::new(0.2, 2.0, 1.0),
            Quat::IDENTITY,
            0.05,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(0.4, 0.8, 0.0),
            V3::new(0.6, 0.12, 0.6),
            make_quat(-0.35, 0.0, 0.0, 1.0),
            0.06,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(-0.2, 1.2, 0.0),
            V3::new(0.8, 0.08, 0.6),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            true,
            false,
        ),
    ];
    let obstacles = ParticleObstacles::new(&colliders, body.radius);

    let sensors = vec![
        ParticleSensor::new(
            100,
            "fl_top",
            collider(
                V3::new(0.0, 1.6, 0.0),
                V3::new(1.2, 0.5, 1.0),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
        ParticleSensor::new(
            50,
            "fl_left",
            collider(
                V3::new(-0.6, 0.7, 0.0),
                V3::new(0.6, 0.7, 1.0),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
        ParticleSensor::new(
            75,
            "fl_right",
            collider(
                V3::new(0.6, 0.7, 0.0),
                V3::new(0.6, 0.7, 1.0),
                make_quat(0.2, 0.0, 0.0, 1.0),
                0.04,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
    ];
    let mut tracker = ParticleSensorTracker::new();
    let gravity = V3::new(0.0, -9.81, 0.0);

    write_init(w, "fluid", &body)?;
    for step in 1..=STEPS {
        let mut grab_offset = None;
        if step == 20 {
            grab_offset = body.begin_grab(V3::new(0.0, 1.0, 0.0), 2.0);
        } else if (21..=36).contains(&step) {
            let t = (step - 20) as f32;
            body.update_grab(Some(V3::new(-0.04 * t, 1.0 + 0.05 * t, 0.0)));
        } else if step == 37 {
            body.update_grab(None);
        } else if step == 55 {
            body.kick(V3::new(1.4, 3.0, 0.0), false);
        } else if step == 72 {
            body.move_by(V3::new(0.0, 1.6, 0.0));
        } else if step == 88 {
            let c = body.center();
            body.rotate(make_quat(0.5, 0.0, 0.0, 1.0), c);
        } else if step == 104 {
            body.kick(V3::new(-1.0, -2.0, 0.0), true);
        }

        body.step_with(
            gravity,
            |pos, vel| V3::new(-0.25 * pos.x - 0.04 * vel.x, 0.1 * pos.x, 0.0),
            |pt, prev, _| {
                let p = obstacles.project(pt, prev);
                surfaces.project(p)
            },
        );

        let mut events = Vec::new();
        tracker.track(&body, &sensors, |name, entered| {
            events.push((name.to_string(), entered));
        });
        let c = body.center();
        let rays = [
            (V3::new(c.x - 1.5, c.y, 0.0), V3::new(c.x + 1.5, c.y, 0.0)),
            (V3::new(0.0, 2.5, 0.0), V3::new(0.2, -0.5, 0.0)),
        ];
        write_step(w, step, &body, grab_offset, &events, &rays)?;
    }
    Ok(())
}

fn run_particles(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Particles,
        V3::new(0.0, 1.8, 0.0),
        V3::new(1.3, 1.1, 0.2),
        22,
    );
    spec.damping = 1.5;
    spec.velocity = V3::new(-0.4, 0.2, 0.0);
    spec.seed = 1337;
    let mut body = ParticleBody::from_spec(spec);

    let soft_base = ParticleBody::from_spec(ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.45, 0.5, 0.0),
        V3::new(0.75, 0.75, 0.2),
        12,
    ));
    let surface_list: Vec<ParticleSurface> = ParticleSurface::new(&soft_base).into_iter().collect();
    let surfaces = ParticleSurfaces::new(surface_list, body.radius);

    let colliders = vec![
        collider(
            V3::new(0.0, -0.4, 0.0),
            V3::new(3.0, 0.4, 1.0),
            Quat::IDENTITY,
            0.03,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(-1.5, 1.2, 0.0),
            V3::new(0.2, 2.0, 1.0),
            Quat::IDENTITY,
            0.06,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(1.5, 1.2, 0.0),
            V3::new(0.2, 2.0, 1.0),
            Quat::IDENTITY,
            0.06,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(-0.3, 0.9, 0.0),
            V3::new(0.55, 0.14, 0.5),
            make_quat(0.45, 0.0, 0.0, 1.0),
            0.08,
            1,
            u32::MAX,
            false,
            false,
        ),
        collider(
            V3::new(0.1, 1.35, 0.0),
            V3::new(0.9, 0.08, 0.5),
            Quat::IDENTITY,
            0.0,
            1,
            u32::MAX,
            true,
            false,
        ),
    ];
    let obstacles = ParticleObstacles::new(&colliders, body.radius);

    let sensors = vec![
        ParticleSensor::new(
            200,
            "pt_a",
            collider(
                V3::new(0.0, 1.7, 0.0),
                V3::new(1.3, 0.5, 1.0),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
        ParticleSensor::new(
            150,
            "pt_b",
            collider(
                V3::new(0.0, 0.5, 0.0),
                V3::new(1.3, 0.5, 1.0),
                make_quat(-0.25, 0.0, 0.0, 1.0),
                0.05,
                1,
                u32::MAX,
                false,
                false,
            ),
        ),
        ParticleSensor::new(
            175,
            "pt_ow",
            collider(
                V3::new(0.1, 1.35, 0.0),
                V3::new(0.9, 0.08, 0.5),
                Quat::IDENTITY,
                0.0,
                1,
                u32::MAX,
                true,
                false,
            ),
        ),
    ];
    let mut tracker = ParticleSensorTracker::new();
    let gravity = V3::new(0.0, -9.81, 0.0);

    write_init(w, "particles", &body)?;
    for step in 1..=STEPS {
        let mut grab_offset = None;
        if step == 12 {
            grab_offset = body.begin_grab(V3::new(0.0, 1.6, 0.0), 2.0);
        } else if (13..=28).contains(&step) {
            let t = (step - 12) as f32;
            body.update_grab(Some(V3::new(0.05 * t, 1.5 - 0.03 * t, 0.0)));
        } else if step == 29 {
            body.update_grab(None);
        } else if step == 44 {
            body.kick(V3::new(3.5, -15.0, 0.0), false);
        } else if step == 66 {
            body.move_by(V3::new(-0.2, 1.2, 0.0));
        } else if step == 84 {
            let c = body.center();
            body.rotate(make_quat(-0.6, 0.0, 0.0, 1.0), c);
        } else if step == 102 {
            body.kick(V3::new(0.8, 2.2, 0.0), true);
        }

        body.step_with(
            gravity,
            |pos, vel| V3::new(0.2 * pos.y - 0.05 * vel.x, -0.15 * pos.x, 0.0),
            |pt, prev, _| {
                let p = obstacles.project(pt, prev);
                surfaces.project(p)
            },
        );

        let mut events = Vec::new();
        tracker.track(&body, &sensors, |name, entered| {
            events.push((name.to_string(), entered));
        });
        let c = body.center();
        let rays = [
            (V3::new(c.x - 1.5, c.y + 0.05, 0.0), V3::new(c.x + 1.5, c.y - 0.05, 0.0)),
            (V3::new(-1.0, 2.5, 0.0), V3::new(1.0, -0.5, 0.0)),
        ];
        write_step(w, step, &body, grab_offset, &events, &rays)?;
    }
    Ok(())
}

fn run_sleep_test(w: &mut impl Write) -> io::Result<()> {
    let mut spec = ParticleBodySpec::new(
        ParticleKind::Soft,
        V3::new(0.0, 0.5, 0.0),
        V3::new(0.8, 0.8, 0.2),
        10,
    );
    spec.damping = 25.0;
    spec.velocity = V3::new(0.002, -0.001, 0.0);
    let mut body = ParticleBody::from_spec(spec);

    write_init(w, "sleep_test", &body)?;
    for step in 1..=STEPS {
        body.step(V3::ZERO);
        let rays = [(V3::new(-1.0, 0.5, 0.0), V3::new(1.0, 0.5, 0.0))];
        write_step(w, step, &body, None, &[], &rays)?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let stdout = io::stdout();
    let mut w = BufWriter::new(stdout.lock());
    run_prelude(&mut w)?;
    run_soft_2d(&mut w)?;
    run_soft_3d(&mut w)?;
    run_rope_tear(&mut w)?;
    run_chain_3d(&mut w)?;
    run_cloth_2d(&mut w)?;
    run_cloth_3d(&mut w)?;
    run_fluid(&mut w)?;
    run_particles(&mut w)?;
    run_sleep_test(&mut w)?;
    w.flush()
}
