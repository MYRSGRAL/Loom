#![forbid(unsafe_code)]

use loom_render::radial::*;

const CLEAR: Ink = [0.; 4];
const BLUE: Ink = [0.1, 0.4, 0.9, 1.];
const NIGHT: Ink = [0.05, 0.1, 0.2, 1.];
const SOLID: [Ink; 2] = [[0., 0., 0., 1.], [1.; 4]];

fn alpha(mut c: Ink, a: f64) -> Ink {
    c[3] = a;
    c
}
fn ramp(a: Ink, b: Ink) -> [Ink; 25] {
    std::array::from_fn(|i| mix(a, b, i as f64 / 24.))
}

#[test]
fn overlapping_layers_sum_to_the_gradient() {
    let check = |inks: &[Ink]| {
        let mut layers = [[0.; 4]; MAX_INKS];
        assert!(overlays(inks.iter().copied(), &mut layers));
        let mut old = CLEAR;
        for (ink, layer) in inks.iter().zip(layers) {
            let a = layer[3] + old[3] * (1. - layer[3]);
            for c in 0..3 {
                old[c] = if a > 0. {
                    (layer[c] * layer[3] + old[c] * old[3] * (1. - layer[3])) / a
                } else {
                    0.
                };
                if ink[3] > 0.05 {
                    assert!((old[c] - ink[c]).abs() <= 0.012 / ink[3].max(0.05));
                }
            }
            old[3] = a;
            assert!((a - ink[3]).abs() <= 0.012);
        }
    };
    check(&ramp(NIGHT, BLUE));
    check(&ramp(alpha(BLUE, 0.), BLUE));
    check(&ramp(CLEAR, BLUE));
    check(&ramp(alpha(BLUE, 0.), alpha(BLUE, 0.3)));
    check(&ramp(alpha(BLUE, 0.2), alpha(BLUE, 0.2)));
    check(&[CLEAR, CLEAR, alpha(BLUE, 0.5), BLUE, NIGHT]);
}

#[test]
fn unlayerable_gradients_keep_separate_rings() {
    let mut out = [[0.; 4]; 25];
    assert!(!overlays(ramp(BLUE, alpha(BLUE, 0.)), &mut out));
    assert!(!overlays(
        ramp([1., 0., 0., 0.5], [0., 0., 1., 0.5]),
        &mut out
    ));
}

#[test]
fn large_gradients_have_more_steps_up_to_a_limit() {
    assert_eq!(count(5., SOLID), 16);
    assert!(count(200., SOLID) > count(100., SOLID));
    for radius in [4000., 1e300, f64::INFINITY] {
        assert_eq!(count(radius, SOLID), 96);
    }
    let c = [0., 0., 1., 0.2];
    assert_eq!(count(4000., [c, alpha(c, 0.)]), 13);
    assert_eq!(count(4000., [c, CLEAR, c]), 51);
}

#[test]
fn neighboring_rings_stay_close_when_color_and_opacity_change() {
    let shown = |[r, g, b, a]: Ink| [a, r * a, g * a, b * a].map(|c| c * 255.);
    for (from, to) in [
        ([0., 0., 1., 0.3], CLEAR),
        (CLEAR, [1., 0.5, 0., 0.3]),
        ([1., 0., 0., 0.4], [0., 0., 1., 0.1]),
        ([1., 1., 1., 0.1], [0., 0., 0., 0.45]),
        (CLEAR, [0., 0., 0., 0.3]),
        (CLEAR, [0., 1., 0., 0.3]),
    ] {
        let n = count(4000., [from, to]);
        assert!(n < 96);
        let mut old = shown(from);
        for i in 1..=n {
            let new = shown(mix(from, to, i as f64 / n as f64));
            for (a, b) in old.into_iter().zip(new) {
                assert!((a - b).abs() <= 4.);
            }
            old = new;
        }
    }
}

#[test]
fn faded_opaque_gradient_keeps_its_steps() {
    let mut out = [[0.; 4]; MAX_INKS];
    for (a, order, n) in [
        (1., Order::Inward, 96),
        (0.99, Order::Apart, 64),
        (0.5, Order::Apart, 32),
        (0.1, Order::Apart, 24),
    ] {
        let (orange, violet) = ([1., 0.6, 0., a], [0.5, 0., 1., a]);
        if a == 0.99 {
            assert_eq!(count(300., [orange, violet]), 64);
        }
        assert_eq!(
            rings(&[(0., orange), (1., violet)], 300., &mut out),
            Some((order, n))
        );
        assert!(out[..=n].iter().all(|c| (c[3] - a).abs() < 1e-9));
    }
}

#[test]
fn rings_follow_the_colors_and_stay_wider_than_a_point() {
    let faint = [[0.5, 0.5, 0.5, 1.], [0.6, 0.6, 0.6, 1.]];
    assert_eq!(count(30., SOLID), 30);
    assert_eq!(count(60., SOLID), 60);
    assert_eq!(count(90., SOLID), 64);
    assert_eq!(count(90., faint), 30);
    assert_eq!(count(30., faint), 16);
}
