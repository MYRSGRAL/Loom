#![forbid(unsafe_code)]
#![allow(non_snake_case)]
use loom_raster_3d::math::transform;
use loom_scene_3d::*;
const PANEL: Panel = Panel {
    size: [400., 200.],
    width: 2.,
    frame: [10., 20., 100., 50.],
    view: IDENTITY,
    world: IDENTITY,
    centre: [0.; 3],
    eye: [0., 0., 5.],
    shown: true,
    depth: 0,
    mode: 0,
};
#[test]
fn testPanelProjection() {
    let mut p = Panel { width: 0., ..PANEL };
    let check = |p: Panel| transform(p.place(|_, _| false).matrix, [1., 1., 0., 1.]);
    assert_eq!(check(p), [142., 56., 0., 1.]);
    p.world[3][0] = 0.5;
    p.width = 2.;
    assert_eq!(check(p), [244., 57., 0., 1.]);
}
#[test]
fn testVisibilityAndOcclusion() {
    let mut calls = 0;
    let mut place = |p: Panel| {
        p.place(|v, d| {
            calls += 1;
            v == [0.; 3] && d == 5.
        })
    };
    let a = place(Panel { mode: 1, ..PANEL });
    assert!(a.visible && a.behind && a.texture && !a.hittable());
    assert!(place(Panel { depth: 1, ..PANEL }).hittable());
    assert!(place(Panel { depth: 2, ..PANEL }).behind);
    let mut p = PANEL;
    p.view[0][3] = 0.5;
    p.view[1][3] = 1.;
    assert!(!place(p).visible);
    p.view = IDENTITY;
    p.view[3][3] = 1e-3;
    assert!(!place(p).visible);
    assert_eq!(calls, 1)
}
#[test]
fn testFarToNearSlots() {
    let mut ps = [("a", 1., 1), ("b", 4., 2), ("c", 2., 2), ("d", 3., 1)].map(|(id, d, depth)| {
        (
            id,
            Panel {
                width: 0.,
                eye: [0., 0., d],
                depth,
                ..PANEL
            }
            .place(|_, _| false),
        )
    });
    Placement::sort(&mut ps);
    assert_eq!(ps.map(|p| p.0), ["b", "d", "c", "a"]);
    let mut slots = Slots::default();
    assert_eq!(ps.map(|p| slots.next(p.1.behind)), [-1000., 1., -999., 2.]);
}
#[test]
fn testZeroWidthAndNonFiniteProjectionAreHidden() {
    let mut p = Panel { depth: 1, ..PANEL };
    p.view[3][3] = -1.;
    p.frame = [0., 0., 0., 100.];
    assert!(!p.place(|_, _| false).visible);
    p.frame = PANEL.frame;
    p.view[3][3] = f32::NAN;
    assert!(!p.place(|_, _| false).visible);
}
