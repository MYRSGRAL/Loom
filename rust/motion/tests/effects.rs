#![forbid(unsafe_code)]
#![allow(non_snake_case)]
use loom_motion::{Point, Rect, Size, effects::*, placement::*, transforms::Matrix};
use std::cell::Cell;
use std::f64::consts::PI;
fn p(x: f64, y: f64) -> Point {
    Point { x, y }
}
fn s(width: f64, height: f64) -> Size {
    Size { width, height }
}
fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h)
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() <= 1e-9)
}
const O: Point = Point { x: 0., y: 0. };
#[test]
fn testInitialAdvanceSpawnsOneParticleAndOpacityDecaysQuadratically() {
    let mut a = Sparks::default();
    a.advance(1., p(10., 20.), PI / 2., |_| 40, || 0);
    assert_eq!(a.particles.len(), 1);
    let v = a.particles[0];
    assert_eq!(v.position, p(10., 20.));
    close(v.velocity.x, 6.);
    close(v.velocity.y, 0.);
    close(v.lifetime, 0.8);
    close(v.opacity(1.), 1.);
    close(v.opacity(1.4), 0.25);
    close(v.opacity(2.), 0.)
}
#[test]
fn testStepClampingAndExpiration() {
    let mut a = Sparks::default();
    for (t, q, n) in [(0., O, 1), (0.5, p(5., 5.), 4), (2., O, 3)] {
        a.advance(t, q, PI / 2., |_| 40, || 0);
        assert_eq!(a.particles.len(), n)
    }
    assert!(a.particles.iter().all(|v| v.birth == 2.))
}
#[test]
fn testLayoutFramesAndMaskParameters() {
    let a = Bend::standard(s(320., 200.));
    assert_eq!(a.viewport, r(0., 0., 320., 200.));
    assert_eq!(a.clip, r(0., 0., 320., 179.));
    assert_eq!(a.edge, r(0., 175., 320., 25.));
    assert_eq!(a.mask, r(0., 0., 320., 25.));
    assert_eq!(a.strips().count(), STRIP_COUNT);
    assert_eq!(mask_stops().map(|v| v.0).collect::<Vec<_>>(), [0., 0.2, 0.4, 0.6, 0.8, 1.]);
    assert_eq!(mask_stops().next().unwrap().1, 1.);
    assert_eq!(mask_stops().last().unwrap().1, 0.);
    close(MASK_START.y, 1. - 6. / 25.);
    assert_eq!(MASK_END, p(0., 1.))
}
#[test]
fn testStripTransformsAndShortViewportClamp() {
    let a = Bend::standard(s(200., 10.));
    assert_eq!(a.clip.height(), 0.);
    assert_eq!(a.edge.origin.y, -15.);
    let f = a.strips().next().unwrap();
    assert_eq!(f.position, p(100., LEAD));
    assert_eq!(f.bounds.size, s(200., a.length));
    close(f.portal.origin.y, 0.);
    let step = PI / 2. / STRIP_COUNT as f64;
    close(f.transform.0[11], (step / 2.).cos() * PERSPECTIVE);
    let last = a.strips().last().unwrap();
    let angle = 7. * step;
    let mut m = Matrix::IDENTITY;
    m.0[11] = PERSPECTIVE;
    m = m.translated(0., angle.sin() * DEPTH, (1. - angle.cos()) * DEPTH).rotated(angle + step / 2., [1., 0., 0.]);
    for i in [11, 13, 14] {
        close(last.transform.0[i], m.0[i])
    }
    close(last.portal.origin.y, -7. * a.length)
}
#[test]
fn testZeroStripCountProducesEmptyStrips() {
    let a = Bend::new(s(100., 100.), DEPTH, LEAD, 0, PERSPECTIVE);
    assert_eq!(a.length, 0.);
    assert_eq!(a.strips().count(), 0)
}
#[test]
fn testResizingReusesPortalsAndPlacesThemWithTheViewport() {
    let mut a = BendStrips::default();
    let (t, b) = (s(320., 200.), s(180., 10.));
    let mut layouts = vec![];
    let mut portals = vec![vec![]; STRIP_COUNT];
    for size in [Size::default(), t, t, b, b, t] {
        if let Some(l) = a.layout(size) {
            assert!(portals.iter().all(|v| v.len() == layouts.len()));
            layouts.push(l);
            for (v, x) in portals.iter_mut().zip(l.strips()) {
                v.push(x)
            }
            assert!(portals.iter().all(|v| v.len() == layouts.len()));
            assert!(portals.iter().filter_map(|v| v.last().copied()).eq(l.strips()))
        }
    }
    assert_eq!(layouts, [t, b, t].map(Bend::standard))
}
#[test]
fn testRemovalDisconnectsEveryPortalBeforeDetachingTheViewport() {
    let connected = [const { Cell::new(true) }; STRIP_COUNT];
    let mut detached = false;
    assert!(connected.iter().all(Cell::get));
    BendStrips::remove(
        |i| connected[i].set(false),
        || {
            assert!(connected.iter().all(|c| !c.get()));
            detached = true
        },
    );
    assert!(detached)
}
#[test]
fn testFinGeometryUsesTheShorterSideAndTheActualCenter() {
    for (size, c) in [(s(64., 96.), p(32., 48.)), (s(96., 64.), p(48., 32.))] {
        assert_eq!(spinner(size), (c, p(0., 15.), p(0., 27.), 5.5))
    }
}
#[test]
fn testZeroLengthFinStaysAtTheCenter() {
    assert_eq!(spinner(s(0., 64.)), (p(0., 32.), O, O, 0.))
}
#[test]
fn testFinTimingAngleAndOpacityWrap() {
    assert_eq!((FIN_COUNT, STEP_INTERVAL, STEP_ANGLE, STOPPED_ALPHA), (12, 0.04, PI / 6., 0.15));
    assert_eq!(fin_alpha(0, 0), 1.);
    close(fin_alpha(1, 0), 0.85);
    assert_eq!(fin_alpha(11, 1), 1.);
    close(fin_alpha(11, 3), 0.7225);
    assert!(fin_alpha(i64::MAX, i64::MAX).is_finite())
}
#[test]
fn testGradientStopsRemainNormalizedOrderedAndComplete() {
    let v = GRADIENT_STOPS;
    assert_eq!(v.len(), 90);
    assert_eq!(v[0], (0., 1.));
    assert_eq!(v[89], (1., 0.));
    assert!(v.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 >= w[1].1));
    assert!((v[38].1 - 0.6862745098039216 / 0.8470588235294118).abs() <= 1e-12)
}
#[test]
fn testBottomAndTopMasksMirrorWithFractionalScale() {
    let size = s(30., 75.);
    let a = blur(size, 50., 13., false);
    let b = blur(size, 50., 13., true);
    assert_eq!(
        (a.gradient, a.solid, a.start, a.end),
        (r(0., 55.5, 30., 19.5), r(0., 0., 30., 55.5), p(0., 55.5), p(0., 75.))
    );
    assert_eq!((b.gradient, b.solid, b.start, b.end), (r(0., 0., 30., 19.5), r(0., 19.5, 30., 55.5), p(0., 19.5), O))
}
#[test]
fn testEdgeAndMaskHeightClamp() {
    let size = s(10., 20.);
    for fade in [false, true] {
        let z = blur(size, 0., -2., fade);
        let full = blur(size, 0., 10., fade);
        assert_eq!(z.gradient.height(), 0.);
        assert_eq!(z.solid, Rect { origin: O, size });
        assert_eq!(full.gradient, z.solid);
        assert_eq!(full.solid.height(), 0.)
    }
    assert_eq!([-5., 33.5, 5000.].map(mask_height), [1., 33.5, 2048.]);
    assert_eq!(CAPTURE_DENSITY, 1.5)
}
#[test]
fn testDisabledTrackerAlwaysReturnsFalse() {
    let mut a = TextFillTracker::new(false);
    assert!(!a.tracking() && !a.take_empty(r(0., 0., 10., 10.)))
}
#[test]
fn testDisjointAndOverlappingRects() {
    let mut a = TextFillTracker::new(true);
    let b = r(0., 0., 10., 10.);
    assert!(a.take_empty(b) && a.take_empty(b.moved(20., 0.)) && !a.take_empty(b.moved(5., 5.)));
    a.note(b.moved(100., 0.));
    assert!(!a.take_empty(b.moved(105., 0.)));
    assert!(a.take_empty(b.moved(30., 0.)) && a.take_empty(r(102., 2., 0., 4.)) && a.tracking())
}
#[test]
fn testDisablesTrackingAfterTrackedLimit() {
    let mut a = TextFillTracker::new(true);
    assert_eq!(TextFillTracker::LIMIT, 128);
    for i in 0..128 {
        assert!(a.take_empty(r(i as f64 * 10., 0., 5., 5.)))
    }
    assert!(!a.take_empty(r(10000., 0., 5., 5.)) && !a.tracking())
}
#[test]
fn testAStrikeCoversWholePixels() {
    assert_eq!(StrikeSpan::new(10.6, 24.2, 40., || 40.).rect(p(5., 20.), 8.), r(15., 16., 15., 1.))
}
#[test]
fn testARightToLeftRunIsDrawnFromItsLeftEdge() {
    assert_eq!(StrikeSpan::new(30., 12., 0., || 40.).rect(O, 0.), r(12., 0., 18., 1.))
}
#[test]
fn testARunThatEndsWithTheLineReachesItsWidth() {
    assert_eq!(StrikeSpan::new(12., 0., 39.5, || 39.5).end, 40.);
    assert_eq!(StrikeSpan::new(12., 0., 0., || 39.5).end, 0.)
}
#[test]
fn prefix_end_at_integer_limits() {
    for t in [i64::MIN, -10, 0, 10, i64::MAX] {
        assert_eq!(prefix_end(i64::MIN, i64::MAX, |x| x < t), t)
    }
}
