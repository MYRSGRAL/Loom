#![forbid(unsafe_code)]
#![allow(non_snake_case)]
use loom_motion::{Curve, Point, Rect, bezier, layer_motion::*, swipe_scene::*, transforms::Matrix};

const LINE: [f64; 4] = [0., 0., 1., 1.];
const EASE: [f64; 4] = [0., 0., 0.58, 1.];

#[test]
fn testALinearMoveChangesPixelHalfwayBetweenTwoPixels() {
    let t = PixelStepTrack::new(10., 14., 1., || LINE).unwrap();
    assert_eq!(t.values, [10., 11., 12., 13., 14.]);
    assert_eq!(t.times.len(), t.values.len() + 1);
    for (a, b) in t.times.iter().zip([0., 0.125, 0.375, 0.625, 0.875, 1.]) {
        assert!((a - b).abs() < 1e-9)
    }
    assert_eq!(PixelStepTrack::new(1., -0.5, 2., || LINE).unwrap().values, [1., 0.5, 0., -0.5]);
}
#[test]
fn testStepsStartAndEndOnThePixelGrid() {
    let t = PixelStepTrack::new(0.2, 2.9, 2., || LINE).unwrap();
    assert_eq!(t.values, [0., 0.5, 1., 1.5, 2., 2.5, 3.]);
    assert!((t.times[1] - 0.05 / 2.7).abs() < 1e-9);
    assert!((t.times[6] - 2.55 / 2.7).abs() < 1e-9);
    assert_eq!(PixelStepTrack::new(0., 2., 0., || LINE).unwrap().values, [0., 1., 2.]);
}
#[test]
fn testAnEasedMoveReachesEarlyPixelsSooner() {
    let t = PixelStepTrack::new(0., 100., 2., || EASE).unwrap();
    assert!(t.times.is_sorted());
    assert!(t.times[100] < 0.35);
    assert!((bezier(EASE, PixelStepTrack::time(0.5, EASE)) - 0.5).abs() < 1e-5);
}
#[test]
fn testAMoveWithoutAStepHasNoTrack() {
    for (a, b) in [(3., 3.), (3., 3.2), (0., 4097.), (f64::NAN, 1.), (1., f64::INFINITY)] {
        assert!(PixelStepTrack::new(a, b, if a == 3. { 2. } else { 1. }, || panic!()).is_none())
    }
    assert!(PixelStepTrack::new(0., 4096., 1., || LINE).is_some());
}

fn place(i: f64) -> MatchedPlace {
    MatchedPlace { frame: Rect::new(i, i, i, i), corner: i, retiring: Some(i as u64) }
}
#[test]
fn testALeftViewPairsOnceWithItsID() {
    let mut v = MatchedViews::default();
    v.begin(false);
    v.note("m", 7, place(1.));
    v.begin(false);
    assert_eq!(v.take("m", |_| false), Some(place(1.)));
    assert!(v.is_taken(7));
    assert_eq!(v.take("m", |_| false), None);
}
#[test]
fn testAnAttachedViewIsNotALeftSource() {
    let mut v = MatchedViews::default();
    v.note("m", 7, place(1.));
    v.begin(false);
    assert_eq!(v.take("m", |_| true), None);
    assert!(!v.is_taken(7));
}
#[test]
fn testOnlyTheLastViewWithTheSameIDIsTaken() {
    let mut v = MatchedViews::default();
    v.note("m", 1, place(1.));
    v.note("m", 2, place(2.));
    v.begin(false);
    assert_eq!(v.take("m", |_| false), Some(place(2.)));
    assert_eq!(v.take("m", |_| false), None);
    assert!(!v.is_taken(1));
}
#[test]
fn testAnEmptyIDIsNeverTakenAndLeavingKeepsTakenViews() {
    let mut v = MatchedViews::default();
    v.note("", 1, place(1.));
    v.note("m", 2, place(2.));
    v.begin(false);
    assert_eq!(v.take("", |_| false), None);
    assert_eq!(v.take("m", |_| false), Some(place(2.)));
    v.begin(true);
    assert!(v.is_taken(2));
    v.begin(false);
    assert!(!v.is_taken(2));
}
#[test]
fn testCollectedLeftViewsSkipEmptyIDsAndClear() {
    let mut v = MatchedViews::default();
    v.add_left("m", 1, place(1.));
    v.add_left("", 3, place(3.));
    v.add_left("m", 2, place(2.));
    assert_eq!(v.take("m", |_| false), Some(place(2.)));
    assert_eq!(v.take("", |_| false), None);
    v.clear();
    assert!(!v.is_taken(2));
    assert!(v.take("m", |_| false).is_none());
}
#[test]
fn scale_axis_and_matched_placement() {
    let a = Matrix::IDENTITY;
    let mut b = a;
    b.0[5] = 2.;
    assert_eq!(scale_axis(a, b), Some(("transform.scale.y", 1.)));
    b.0[12] = 1.;
    assert_eq!(scale_axis(a, b), None);
    let m = place(5.).movement(Rect::new(10., 20., 4., 10.), Point { x: 0.25, y: 0.5 }, 3., true);
    assert_eq!(m.position, Point { x: 11., y: 25. });
    assert_eq!(m.shadow_radius, Some(2.));
    let curve = Curve::named("easeIn", 1., 0.);
    assert_eq!(matched_curve(Some(curve), 2., 3., None, 1.), curve);
}
fn track(values: &[f64]) -> Track {
    let value = |v| Value::new(Kind::Number, v, 0.);
    let mut t = Track::new(Part::Row, Property::Opacity, value(values[0]));
    for &v in &values[1..] {
        t.feed(value(v))
    }
    t
}
#[test]
fn testAStraightTrackKeepsOnlyItsEnds() {
    let t = track(&(0..=50).map(|i| i as f64 * 0.02).collect::<Vec<_>>());
    assert!(t.animates());
    assert_eq!(t.keyframes().map(|p| p.0).collect::<Vec<_>>(), [0, 50]);
}
#[test]
fn testACornerIsKeptAndAConstantTrackDoesNotAnimate() {
    let t = track(&[0., 1., 2., 3., 2., 1., 0.]);
    assert_eq!(t.keyframes().map(|p| p.0).collect::<Vec<_>>(), [0, 3, 6]);
    assert_eq!(t.keyframes().map(|p| p.1.components[0]).collect::<Vec<_>>(), [0., 3., 0.]);
    assert!(!track(&[4.; 3]).animates());
}
#[test]
fn testReducedTracksStayWithinTheToleranceOfEveryFrame() {
    let src = (0..=240).map(|i| (i as f64 / 120.).sin()).collect::<Vec<_>>();
    let frames = track(&src).keyframes().collect::<Vec<_>>();
    assert!(frames.len() < src.len() / 2);
    for pair in frames.windows(2) {
        let [(a, x), (b, y)] = [pair[0], pair[1]];
        for (i, v) in src[a..=b].iter().enumerate() {
            assert!(
                (x.components[0] + (y.components[0] - x.components[0]) * (i as f64 / (b - a) as f64) - v).abs()
                    < 0.0011
            );
        }
    }
}
#[test]
fn testATrackThatMovesOnOneAxisUsesTheScalarKeyPath() {
    let mut t = Track::new(Part::Strip, Property::Position, Value::new(Kind::Point, 0., 4.));
    t.feed(Value::new(Kind::Point, 3., 4.));
    assert_eq!(t.key_path(), "position.x");
    t.feed(Value::new(Kind::Point, 3., 9.));
    assert_eq!(t.key_path(), "position");
}

#[test]
fn pixel_cache_keeps_64_successful_tracks_and_handles_a_nondiscrete_transform() {
    use std::sync::Arc;
    let mut cache = PixelSteps::default();
    let curve = Curve::named("easeOut", 0.2, 0.);
    let a = cache.track(PixelAxis::PositionX, 0., 2., 2., curve).unwrap();
    assert!(Arc::ptr_eq(&a, &cache.track(PixelAxis::PositionX, 0., 2., 2., curve).unwrap()));
    for i in 1..64 {
        cache.track(PixelAxis::PositionX, i as f64, i as f64 + 1., 1., curve);
    }
    assert!(cache.track(PixelAxis::PositionX, 0., 0., 1., curve).is_none());
    assert!(Arc::ptr_eq(&a, &cache.track(PixelAxis::PositionX, 0., 2., 2., curve).unwrap()));
    cache.track(PixelAxis::TranslationX, 1., 3., 1., curve);
    assert!(!Arc::ptr_eq(&a, &cache.track(PixelAxis::PositionX, 0., 2., 2., curve).unwrap()));
    let mut to = Matrix::IDENTITY;
    to.0[0] = 2.;
    let mut fallback = false;
    cache.transform(Matrix::IDENTITY, to, 1., curve, |action| {
        fallback = matches!(action, PixelAction::Transform(Matrix::IDENTITY))
    });
    assert!(fallback);
}

#[test]
fn swipe_attachments_and_native_children_follow_the_row_once() {
    let origin = Point { x: 9., y: 12. };
    let size = loom_motion::Size { width: 31., height: 22. };
    for masked in [false, true] {
        for flat in [false, true] {
            for contents in [false, true] {
                let a = Attachments::new(masked, flat, contents, origin, size, 2.);
                assert_eq!(a.strip, if masked { Attachment::AboveRow } else { Attachment::RowFront });
                let follows = !masked && !flat && !contents;
                assert_eq!(a.surface, if follows { Attachment::RowBack } else { Attachment::BelowRow });
                assert_eq!(a.surface_frame.min_x(), if follows { 2. } else { 11. });
                assert_eq!(a.surface_frame.size, loom_motion::Size { width: 27., height: 18. });
            }
        }
    }
    let mut p = NativePlacements::default();
    assert!(p.sync(&[(1, 10.), (2, 20.)], 3., |_| panic!()));
    assert!(!p.sync(&[(1, 11.), (2, 21.)], 4., |_| panic!()));
    let mut places = Vec::new();
    p.place(7., |id| (id == 1).then_some(5.), |k, v| places.push((k, v)));
    assert_eq!(places, [(1, Point { x: 14., y: 5. })]);
    let mut removed = Vec::new();
    assert!(p.sync(&[], 0., |k| removed.push(k)));
    assert_eq!(removed, [1, 2]);
}

#[test]
fn a_constant_track_retains_the_last_signed_zero() {
    let t = track(&[0., -0.]);
    assert!(!t.animates());
    assert_eq!(t.final_value().components[0].to_bits(), (-0.0_f64).to_bits());
}
