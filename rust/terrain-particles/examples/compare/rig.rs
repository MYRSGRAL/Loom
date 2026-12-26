use super::{CompareRng, CompareWriter};
use loom_terrain_particles::rig::{
    Binding, ChainBinding, FootIk, GroundHit, GroundQuery, LocalPose, Locomotion, LocomotionFrame,
    LookAt, Playback, PoseFrame, Rig, Spring,
};
use loom_terrain_particles::rig_math::{IDENTITY, Vec3, axis_angle, compose, from_to, limited};
use std::io::{self, Write};

const PARENT: [Option<usize>; 18] = [
    Some(5),
    Some(11),
    Some(10),
    None,
    Some(3),
    Some(6),
    Some(4),
    Some(4),
    Some(4),
    Some(0),
    Some(8),
    Some(7),
    Some(4),
    Some(12),
    Some(13),
    Some(0),
    Some(15),
    None,
];
const OFFSETS: [Vec3; 18] = [
    [0.0, 0.1875, 0.0],
    [0.0, -0.5, 0.125],
    [0.0, -0.5, 0.125],
    [0.0; 3],
    [0.0, 1.125, 0.0],
    [0.0, 0.25, 0.0],
    [0.0, 0.25, 0.0],
    [-0.25, 0.0, 0.0],
    [0.25, 0.0, 0.0],
    [0.125, 0.0625, 0.125],
    [0.0, -0.5, -0.125],
    [0.0, -0.5, -0.125],
    [0.0, 0.0, -0.25],
    [0.0, -0.125, -0.25],
    [0.0, -0.125, -0.25],
    [0.125, 0.1875, 0.0],
    [0.0, 0.125, 0.0],
    [-0.5, 0.25, 0.5],
];
const STEPS: [f32; 11] = [
    1.0 / 60.0,
    1.0 / 60.0,
    0.0,
    1.0 / 240.0,
    1.0 / 30.0,
    0.2,
    1.0 / 144.0,
    0.7,
    1.0 / 60.0,
    1.0 / 60.0,
    1.0 / 60.0,
];

fn centered(rng: &mut CompareRng) -> f32 {
    rng.unit_f32() * 2.0 - 1.0
}

fn math(writer: &mut CompareWriter<impl Write>, rng: &mut CompareRng) -> io::Result<()> {
    let vectors = [
        ([0.0; 3], [0.0; 3]),
        ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, -1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
        ([0.0, 1.0, 0.0], [2e-7, 2.0, 0.0]),
        ([1e-10, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    for (i, (a, b)) in vectors.into_iter().enumerate() {
        writer.floats(&format!("math.{i}.from-to"), from_to(a, b))?;
    }
    for i in 0..32 {
        let a = std::array::from_fn(|_| centered(rng));
        let b = std::array::from_fn(|_| centered(rng));
        let q = from_to(a, b);
        writer.floats(&format!("random-math.{i}.from-to"), q)?;
        writer.floats(
            &format!("random-math.{i}.limited"),
            limited(q, rng.unit_f32()),
        )?;
    }
    let q = axis_angle(2.0, [0.0, 0.0, 1.0]);
    for (i, max) in [0.0, 1e-7, 0.6, 2.0, 4.0].into_iter().enumerate() {
        writer.floats(&format!("angle-limit.{i}"), limited(q, max))?;
    }
    Ok(())
}

fn sample_ground(query: GroundQuery, frame: usize, degenerate: bool) -> Option<GroundHit> {
    let level = if frame.is_multiple_of(3) {
        0.1875
    } else {
        -0.0625
    };
    let normal = match (degenerate, frame) {
        (true, _) => [0.0; 3],
        (_, 5) => [-0.25, -1.0, 0.5],
        _ => [0.25, 1.0, -0.5],
    };
    (frame != 2).then_some(GroundHit {
        height: level + query.x * 0.125 - query.z * 0.0625,
        normal,
    })
}

fn write_frames(
    writer: &mut CompareWriter<impl Write>,
    rng: &mut CompareRng,
    case: &str,
) -> io::Result<()> {
    let random = case == "random-pose";
    let degenerate = case == "degenerate-pose";
    let singular = case == "singular-modifiers";
    let bind = std::array::from_fn::<_, 18, _>(|j| LocalPose {
        translation: if degenerate && (j == 1 || j == 14) {
            [0.0; 3]
        } else {
            OFFSETS[j]
        },
        ..LocalPose::default()
    });
    let spring = [
        ChainBinding {
            joints: &[12, 13, 14],
            spring: Spring {
                scene_wind: true,
                ..Spring::default()
            },
        },
        ChainBinding {
            joints: &[0, 15, 16],
            spring: Spring {
                wind: [-0.25, 0.0, 0.125],
                ..Spring::default()
            },
        },
    ];
    let mut rig = Rig::new(
        &PARENT,
        &bind,
        Binding {
            pelvis: Some(4),
            root: Some(3),
            lean_joint: Some(6),
            feet: &[1, 2],
            look_joints: &[5, 0],
            eyes: &[9],
            chains: &spring,
        },
    )
    .map_err(io::Error::other)?;
    let mut x = 0.0;
    let mut z = 0.0;
    let mut time = 0.0;
    let mut playback_speed = 1.0;
    let mut clip = u32::MAX;
    let mut run_weight = 0.0;
    let mut playing = false;
    for (i, dt) in STEPS.into_iter().enumerate() {
        let name = format!("{case}.{i}");
        let direction = if i < 7 { 1.0 } else { -1.0 };
        let vx = if random { 1.5 + rng.unit_f32() } else { 2.375 };
        let vz = if random { centered(rng) } else { 0.75 };
        x += direction * vx * dt;
        z += vz * dt;
        if i == 6 {
            x += 8.0;
        }
        time += dt;
        let position = [x, 0.0, z];
        let q = axis_angle(if i >= 8 { -3.0 } else { x * 0.375 }, [0.0, 1.0, 0.0]);
        let instance = compose(
            position,
            q,
            if random {
                [1.125, 0.875, 1.25]
            } else if singular {
                [0.0, 1.0, 1.0]
            } else {
                [1.0; 3]
            },
        );
        let result = rig
            .step_locomotion(
                Some(Locomotion {
                    face: !degenerate,
                    ..Locomotion::default()
                }),
                LocomotionFrame {
                    position,
                    instance,
                    dt,
                    managed: i != 4 && i != 5,
                    playback_speed: Some(0.75),
                    walk_duration: Some(1.0),
                    run_duration: (!degenerate).then_some(0.75),
                    idle_available: !degenerate,
                },
            )
            .map_err(io::Error::other)?;
        match result {
            Playback::Keep => {}
            Playback::Release { speed } => {
                playback_speed = speed;
                run_weight = 0.0;
            }
            Playback::Idle { use_clip, speed } => {
                playback_speed = speed;
                run_weight = 0.0;
                if use_clip {
                    clip = 2;
                    playing = true;
                }
            }
            Playback::Move {
                run_weight: weight,
                speed,
            } => {
                clip = 0;
                playing = true;
                run_weight = weight;
                playback_speed = speed;
            }
        }
        rig.update_springs(&[
            spring[0].spring,
            Spring {
                damping: if i >= 8 { 0.625 } else { 0.2 },
                ..spring[1].spring
            },
        ])
        .map_err(io::Error::other)?;
        let mut animated = bind;
        for (j, pose) in animated.iter_mut().enumerate() {
            if random {
                pose.translation[0] += centered(rng) * 0.03125;
                pose.rotation = axis_angle(centered(rng) * 0.7, [0.0, 1.0, 0.0]);
                pose.scale[0] += centered(rng) * 0.125;
            } else if j == 4 && (3..=5).contains(&i) {
                pose.translation[1] += 0.375;
            } else if j == 6 {
                pose.rotation = axis_angle(i as f32 * 0.03125, [1.0, 0.0, 0.0]);
            } else {
                pose.rotation = IDENTITY;
            }
        }
        let mut queries = Vec::new();
        let mut probe = |query: GroundQuery| {
            queries.extend([query.x, query.z, query.top, query.bottom]);
            if singular {
                Some(GroundHit {
                    height: 0.0,
                    normal: [0.25, 1.0, -0.5],
                })
            } else {
                sample_ground(query, i, degenerate)
            }
        };
        rig.apply(
            &animated,
            PoseFrame {
                instance,
                dt,
                time,
                scene_wind: [0.125, 0.0, 0.25],
                look_target: match i {
                    2 | 6 => None,
                    4 => Some([1.5, 2.25, -5.0]),
                    _ => Some([1.5, 2.25, 3.0]),
                },
                foot_ik: Some(FootIk {
                    weight: 0.75,
                    tilt: 12.0,
                    ..FootIk::default()
                }),
                look: Some(LookAt {
                    limits: if i == 9 { [0.0; 2] } else { [25.0, 12.0] },
                    smoothing: if i == 9 { 0.0 } else { 0.15 },
                    ..LookAt::default()
                }),
            },
            Some(&mut probe),
        )
        .map_err(io::Error::other)?;
        writer.floats(
            &format!("{name}.input.instance"),
            instance.into_iter().flatten().collect::<Vec<_>>(),
        )?;
        writer.floats(
            &format!("{name}.input.translation"),
            animated
                .iter()
                .flat_map(|p| p.translation)
                .collect::<Vec<_>>(),
        )?;
        writer.floats(
            &format!("{name}.input.rotation"),
            animated.iter().flat_map(|p| p.rotation).collect::<Vec<_>>(),
        )?;
        writer.floats(
            &format!("{name}.input.scale"),
            animated.iter().flat_map(|p| p.scale).collect::<Vec<_>>(),
        )?;
        writer.words(
            &format!("{name}.flags"),
            [
                clip,
                u32::from(playing),
                u32::from(rig.active()),
                u32::from(rig.locomotion().moving()),
            ],
        )?;
        writer.floats(
            &format!("{name}.locomotion"),
            [
                playback_speed,
                run_weight,
                rig.locomotion().speed(),
                rig.locomotion().heading(),
                rig.locomotion().yaw_offset(),
                rig.locomotion().lean()[0],
                rig.locomotion().lean()[1],
            ],
        )?;
        writer.floats(&format!("{name}.velocity"), rig.locomotion().velocity())?;
        writer.floats(&format!("{name}.queries"), queries)?;
        let look = rig.look();
        writer.floats(
            &format!("{name}.state"),
            [
                rig.pelvis_offset(),
                look.yaw,
                look.pitch,
                look.weight,
                rig.spring_clock(),
            ],
        )?;
        for (j, leg) in rig.legs().enumerate() {
            writer.word(&format!("{name}.foot.{j}.contact"), u32::from(leg.contact))?;
            writer.floats(
                &format!("{name}.foot.{j}.plane"),
                [leg.offset, leg.normal[0], leg.normal[1], leg.normal[2]],
            )?;
        }
        if case == "ordinary-pose" {
            let footsteps: Vec<_> = rig
                .legs()
                .filter_map(|leg| leg.landed)
                .filter(|_| rig.locomotion().moving() && dt > 0.0)
                .flatten()
                .collect();
            if i == 6 && footsteps.is_empty() {
                return Err(io::Error::other("no footstep after the lift on frame 6"));
            }
            writer.floats(&format!("{name}.footsteps"), footsteps)?;
        }
        for (j, (root, links)) in rig.springs().enumerate() {
            writer.floats(&format!("{name}.spring.{j}.root"), root)?;
            writer.floats(
                &format!("{name}.spring.{j}.tail"),
                links.iter().flat_map(|link| link.tail).collect::<Vec<_>>(),
            )?;
            writer.floats(
                &format!("{name}.spring.{j}.previous"),
                links
                    .iter()
                    .flat_map(|link| link.previous)
                    .collect::<Vec<_>>(),
            )?;
        }
        writer.floats(
            &format!("{name}.local.translation"),
            rig.local_pose()
                .iter()
                .flat_map(|p| p.translation)
                .collect::<Vec<_>>(),
        )?;
        writer.floats(
            &format!("{name}.local.rotation"),
            rig.local_pose()
                .iter()
                .flat_map(|p| p.rotation)
                .collect::<Vec<_>>(),
        )?;
        writer.floats(
            &format!("{name}.local.scale"),
            rig.local_pose()
                .iter()
                .flat_map(|p| p.scale)
                .collect::<Vec<_>>(),
        )?;
        writer.floats(
            &format!("{name}.global"),
            rig.global_pose()
                .iter()
                .flatten()
                .flatten()
                .copied()
                .collect::<Vec<_>>(),
        )?;
    }
    Ok(())
}

fn write_singular_instance(writer: &mut CompareWriter<impl Write>) -> io::Result<()> {
    let bind = [LocalPose::default()];
    let mut rig = Rig::new(
        &[None],
        &bind,
        Binding {
            root: Some(0),
            lean_joint: Some(0),
            eyes: &[0],
            ..Binding::default()
        },
    )
    .map_err(io::Error::other)?;
    for (i, x) in [0.0, 0.0625, 0.125].into_iter().enumerate() {
        let position = [x, 0.0, 0.0];
        let instance = compose(position, IDENTITY, [0.0, 1.0, 1.0]);
        let dt = 1.0 / 60.0;
        rig.step_locomotion(
            Some(Locomotion {
                face: true,
                ..Locomotion::default()
            }),
            LocomotionFrame {
                position,
                instance,
                dt,
                managed: true,
                playback_speed: None,
                walk_duration: None,
                run_duration: None,
                idle_available: false,
            },
        )
        .map_err(io::Error::other)?;
        let animated = [LocalPose {
            translation: [1.0 + x, 2.0, 3.0],
            ..bind[0]
        }];
        rig.apply(
            &animated,
            PoseFrame {
                instance,
                dt,
                look: Some(LookAt::default()),
                look_target: Some([2.0, 0.0, 3.0]),
                ..PoseFrame::default()
            },
            None,
        )
        .map_err(io::Error::other)?;
        let name = format!("singular-instance.{i}");
        writer.floats(
            &format!("{name}.global"),
            rig.global_pose()[0]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
        )?;
        writer.floats(
            &format!("{name}.locomotion"),
            [rig.locomotion().yaw_offset(), rig.locomotion().speed()],
        )?;
        writer.word(&format!("{name}.active"), u32::from(rig.active()))?;
    }
    Ok(())
}

pub(super) fn write(
    writer: &mut CompareWriter<impl Write>,
    rng: &mut CompareRng,
) -> io::Result<()> {
    math(writer, rng)?;
    for case in [
        "ordinary-pose",
        "random-pose",
        "degenerate-pose",
        "singular-modifiers",
    ] {
        write_frames(writer, rng, case)?;
    }
    write_singular_instance(writer)
}
