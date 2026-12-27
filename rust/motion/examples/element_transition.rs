#![forbid(unsafe_code)]
use loom_motion::{
    Curve, Rect,
    element_transition::{Context, Moving, Side, sides},
};
use std::io::{self, BufRead};

fn main() {
    let c = Context {
        frame: Rect::new(5., 7., 40., 30.),
        container_width: None,
        mirrored: false,
        own: Some(Curve::named("easeIn", 0.7, 0.1)),
        animation: 0.4,
        update_duration: 0.3,
        blur_limit: 16.,
    };
    for text in io::stdin().lock().lines().map_while(Result::ok) {
        let (enter, exit) = sides(&text);
        let mut m = Moving::entering(Side::read(enter, |v| v.parse().ok()), c, 0.);
        if !m.moves(0.) {
            m = Moving::default()
        }
        for (i, t) in [0., 0.0625, 0.125, 0.1875, 0.1875, 0.25, 0.5, 1.].into_iter().enumerate() {
            if i == 4
                && let Some(exit) = exit
                && !m.leaving(Side::read(exit, |v| v.parse().ok()), c, t)
            {
                m = Moving::default()
            }
            let p = m.pose(t);
            println!(
                "{:x} {:x} {:x} {:x} {:x} {:x} {}",
                p.opacity.to_bits(),
                p.scale.to_bits(),
                p.offset.x.to_bits(),
                p.offset.y.to_bits(),
                p.blur_own.to_bits(),
                p.blur_radius.to_bits(),
                m.moves(t) as u8
            );
        }
    }
}
