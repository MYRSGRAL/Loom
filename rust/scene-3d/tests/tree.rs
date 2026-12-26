#![forbid(unsafe_code)]
#![allow(non_snake_case)]
use loom_motion::{Curve, bezier};
use loom_scene_3d::*;
const ROOT: Id = Id {
    index: 0,
    generation: 1,
};
const CHILD: Id = Id {
    index: 1,
    generation: 1,
};
fn pos(x: f32) -> Pose {
    Pose {
        position: [x, 0., 0.],
        ..Default::default()
    }
}
fn frame(s: &mut Scene, t: usize, cmds: &[Command]) -> f32 {
    s.frame(t as f64 / 128., 1. / 128., cmds, &mut NoPhysics)
        .get(ROOT)
        .unwrap()
        .world[3][0]
}
fn tween(d: f64, c: Option<Curve>) -> Scene {
    let mut s = Scene::new(Trust::App);
    frame(
        &mut s,
        0,
        &[
            Command::Add(None, Node::default()),
            Command::Tween(ROOT, pos(4.), d, c),
        ],
    );
    s
}
#[test]
fn testDefaultCurveIsUnchanged() {
    let mut s = tween(0.5, None);
    for (t, x) in [(16, 0.25), (32, 2.), (72, 4.)] {
        assert!((frame(&mut s, t, &[]) - x).abs() < 1e-5)
    }
}
#[test]
fn testCurvesFollowTheAnimationModifier() {
    for (name, delay, t, x) in [
        ("linear", 0., 32, 1.),
        (
            "easeIn",
            0.,
            64,
            4. * bezier([0.42, 0., 1., 1.], 0.5) as f32,
        ),
        ("linear", 0.5, 96, 1.),
    ] {
        assert!(
            (frame(&mut tween(1., Some(Curve::named(name, 1., delay))), t, &[]) - x).abs() < 1e-3
        )
    }
    let mut s = tween(1., Some(Curve::spring(0.4, 0.4, 0.)));
    assert!(
        (1..=512)
            .map(|i| frame(&mut s, i, &[]))
            .fold(0f32, f32::max)
            > 4.1
    );
    assert_eq!(frame(&mut s, 512, &[]), 4.);
}
#[test]
fn testRetargetMidTweenStartsFromTheShownPosition() {
    for c in [Some(Curve::named("linear", 1., 0.)), None] {
        let mut s = tween(1., c);
        let before = frame(&mut s, 64, &[]);
        assert_eq!(
            frame(&mut s, 64, &[Command::Tween(ROOT, pos(-4.), 1., c)]),
            before
        );
        let next = frame(&mut s, 65, &[]);
        assert!(next <= before && (next - before).abs() < 0.08);
        assert_eq!(frame(&mut s, 265, &[]), -4.);
    }
}
fn mesh() -> Node {
    Node {
        shape: Some(Bounds {
            lo: [-1.; 3],
            hi: [1.; 3],
        }),
        ..Default::default()
    }
}
#[test]
fn testGroupWithOnlyHiddenChildrenHasNoBounds() {
    let mut s = Scene::new(Trust::User);
    let f = s.frame(
        0.,
        0.,
        &[
            Command::Add(
                None,
                Node {
                    visible: false,
                    pose: pos(1.),
                    ..Default::default()
                },
            ),
            Command::Add(
                Some(ROOT),
                Node {
                    pose: Pose {
                        position: [0., 0.5, 0.],
                        ..Default::default()
                    },
                    ..mesh()
                },
            ),
        ],
        &mut NoPhysics,
    );
    for id in [ROOT, CHILD] {
        assert!(f.get(id).unwrap().bounds.is_none())
    }
}
#[test]
fn stale_handles_cycles_and_dirty_subtrees() {
    let mut s = Scene::new(Trust::User);
    let grand = Id {
        index: 2,
        generation: 1,
    };
    frame(
        &mut s,
        0,
        &[
            Command::Add(None, Node::default()),
            Command::Add(Some(ROOT), Node::default()),
            Command::Add(Some(CHILD), mesh()),
        ],
    );
    assert_eq!(s.frame(0., 0., &[], &mut NoPhysics).changed.len(), 0);
    let f = s.frame(
        0.,
        0.,
        &[
            Command::Parent(ROOT, Some(grand)),
            Command::Set(
                grand,
                Node {
                    pose: pos(6.),
                    ..mesh()
                },
            ),
        ],
        &mut NoPhysics,
    );
    assert_eq!(f.rejected, 1);
    assert_eq!(f.get(ROOT).unwrap().bounds.unwrap().lo[0], 5.);
    let f = s.frame(
        0.,
        0.,
        &[
            Command::Remove(CHILD),
            Command::Add(None, mesh()),
            Command::Show(grand, false),
        ],
        &mut NoPhysics,
    );
    assert_eq!(f.rejected, 1);
    assert!(f.get(grand).is_none() && f.get(CHILD).is_none());
    assert!(f.get(ROOT).unwrap().bounds.is_none());
    assert!(f.get(f.added[0]).unwrap().shown);
}
#[test]
fn admission() {
    for (trust, n) in [
        (Trust::Untrusted, 500),
        (Trust::User, 5000),
        (Trust::App, 20000),
    ] {
        let mut s = Scene::new(trust);
        let f = s.frame(
            0.,
            0.,
            &vec![Command::Add(None, mesh()); n + 1],
            &mut NoPhysics,
        );
        assert_eq!((f.added.len(), f.rejected), (n, 1));
    }
}
#[test]
fn tag_overlap_respects_open_edges_visibility_and_generation() {
    let mut scene = Scene::new(Trust::Untrusted);
    let n = mesh();
    let f = scene.frame(
        0.,
        0.,
        &[
            Command::Add(None, n),
            Command::Add(None, n),
            Command::Tag(CHILD, Some(28)),
        ],
        &mut NoPhysics,
    );
    assert_eq!(f.hit(ROOT, 28, 0.), Some(CHILD));
    assert!(f.hit(ROOT, 28, f32::NAN).is_none());
    let f = scene.frame(
        0.,
        0.,
        &[Command::Set(CHILD, Node { pose: pos(2.), ..n })],
        &mut NoPhysics,
    );
    assert!(f.hit(ROOT, 28, 0.).is_none());
    assert_eq!(f.hit(ROOT, 28, -0.1), Some(CHILD));
    let f = scene.frame(0., 0., &[Command::Show(CHILD, false)], &mut NoPhysics);
    assert!(f.hit(ROOT, 28, -0.1).is_none());
    let f = scene.frame(
        0.,
        0.,
        &[Command::Remove(CHILD), Command::Add(None, n)],
        &mut NoPhysics,
    );
    assert!(f.hit(ROOT, 28, 0.).is_none());
}

#[test]
fn testRayBoxRejectsNonFiniteInputs() {
    let bounds = Bounds {
        lo: [-1.; 3],
        hi: [1.; 3],
    };
    let origin = [-3., 0., 0.];
    let direction = [1., 0., 0.];
    assert_eq!(bounds.ray(origin, direction), Some(2.));
    for (o, d, b) in [
        ([f32::NAN, 0., 0.], direction, bounds),
        ([0., f32::INFINITY, 0.], direction, bounds),
        (origin, [f32::NAN, 0., 0.], bounds),
        (origin, [1., 0., f32::INFINITY], bounds),
        (
            origin,
            direction,
            Bounds {
                lo: [f32::NAN, -1., -1.],
                ..bounds
            },
        ),
        (
            origin,
            direction,
            Bounds {
                hi: [1., f32::INFINITY, 1.],
                ..bounds
            },
        ),
    ] {
        assert_eq!(b.ray(o, d), None);
    }
}
