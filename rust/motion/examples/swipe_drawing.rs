#![forbid(unsafe_code)]
use loom_motion::{ButtonLabel, Point, Size, SwipeIcon, SwipeLayout, SwipeMetrics, SwipeMotion, swipe_scene::Scene};
fn main() {
    let bench = std::env::args().any(|s| s == "--bench");
    let mut digest = 0_u64;
    for _ in 0..if bench { 64 } else { 1 } {
        for i in 0..96 {
            let size = Size { width: (260 + i) as f64, height: (60 + i % 11) as f64 };
            let buttons = (0..i % 5)
                .map(|j| ButtonLabel {
                    title: Size { width: (25 + j) as f64, height: 13. },
                    icon: (i % 3 != 0).then_some(SwipeIcon {
                        size: Size { width: 24., height: 24. },
                        offset: 0.,
                        fits: true,
                    }),
                })
                .collect::<Vec<_>>();
            let layout = SwipeLayout {
                metrics: SwipeMetrics::fitting(size.height, &buttons, i % 2 == 0, 14.),
                buttons,
                direction: if i % 2 == 0 { 1. } else { -1. },
                size,
                scale: if i % 3 == 0 { 1. } else { 2. },
            };
            let scene = Scene {
                layout: &layout,
                row: i & 1 == 0,
                surface: i & 2 == 0,
                strip_follows: i & 4 == 0,
                surface_follows: i & 8 == 0,
                origin: Point { x: 5., y: 7. },
            };
            let mut motion = SwipeMotion::default();
            motion.configure(layout.parameters(false));
            motion.settle(motion.parameters().open_distance(), i as f64, true, false);
            let icons = (0..layout.buttons.len()).collect::<Vec<_>>();
            let result = scene.simulate(motion, [0, 10, 600][i % 3], &icons, &vec![false; icons.len()]);
            if bench {
                for track in &result.tracks {
                    digest = digest
                        .wrapping_add(track.keyframes().count() as u64)
                        .wrapping_add(track.final_value().components[0].to_bits());
                }
                continue;
            }
            println!("{} {} {}", i, result.steps, result.tracks.len());
            for track in result.tracks {
                for (step, value) in track.keyframes() {
                    println!("{} {:x} {:x}", step, value.components[0].to_bits(), value.components[1].to_bits());
                }
            }
            for (step, j, on) in result.changes {
                println!("{} {} {}", step, j, on as u8);
            }
        }
    }
    if bench {
        println!("{digest}");
    }
}
