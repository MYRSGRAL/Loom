#![forbid(unsafe_code)]

use loom_scene_2d::{game::*, *};
use std::fmt::Write;
use std::io::{self, BufRead};

fn numbers<T: ToString, const N: usize>(a: Option<[T; N]>) -> String {
    a.map(|v| v.map(|x| x.to_string()).join(" "))
        .unwrap_or_else(|| "-".into())
}

fn sprites(n: usize, moving: usize) -> Sprites {
    let mut sprites = Sprites::default();
    let sheet = sprites.sheet(
        SpriteSheet::new(
            "a",
            [2, 2],
            4,
            vec![
                SpriteClip::new("idle", &[0], 0.),
                SpriteClip::new("walk", &[1, 2, 3], 12.),
            ],
        ),
        [8, 2],
    );
    for _ in 0..n {
        sprites.insert(sheet);
    }
    let commands: Vec<_> = (moving..n)
        .map(|id| SpriteCommand::Configure {
            id,
            clip: None,
            flip: None,
            playing: false,
            speed: 1.,
        })
        .collect();
    sprites.frame(&commands, 0., false, false);
    sprites
}
fn step(
    s: &mut Sprites,
    commands: &mut Vec<SpriteCommand>,
    moving: usize,
    tick: usize,
    dt: f64,
) -> usize {
    commands.clear();
    commands.extend((0..moving).map(|id| SpriteCommand::Body {
        id,
        mode: None,
        walking: true,
        facing: if tick.wrapping_add(id) & 1 == 0 {
            -1.
        } else {
            1.
        },
    }));
    commands.extend((0..moving).map(|id| SpriteCommand::Pose {
        id,
        position: [
            (id.wrapping_add(tick) % 2048) as f32,
            (id.wrapping_add(tick.wrapping_mul(2)) % 1024) as f32,
        ],
        rotation: [1., 0.],
        scale: 2.,
        center: [1., 2.],
    }));
    let poses = s
        .frame(commands, dt, false, false)
        .poses
        .iter()
        .map(|(_, p)| (p[0] + p[1] + 3.) as usize)
        .sum::<usize>();
    (0..moving)
        .filter_map(|id| s.picture(id))
        .map(|p| p.part.x as usize + usize::from(p.flipped))
        .sum::<usize>()
        + poses
}
fn measure(n: usize, moving: usize, loops: usize) {
    let mut s = sprites(n, moving);
    let side = if n == 0 { 1000 } else { 1 };
    let map = Tilemap {
        width: side,
        height: side,
        tile_width: 16,
        tile_height: 16,
        layers: vec![TileLayer {
            width: side,
            height: side,
            gids: vec![1; (side * side) as usize],
            ..TileLayer::default()
        }],
        ..Tilemap::default()
    };
    let Some(mut tiles) = Tiles::new(map, Options::default(), false) else {
        return;
    };
    let mut commands = Vec::new();
    let mut sum = 0;
    let start = std::time::Instant::now();
    for tick in 0..loops {
        sum += if n == 0 {
            tiles.cull([(tick % 14000) as f64, 0., 1280., 720.], Trust::App);
            tiles
                .visible()
                .iter()
                .map(|c| c.index + c.change as usize)
                .sum()
        } else {
            step(&mut s, &mut commands, moving, tick, 1. / 60.)
        }
    }
    println!("{} {}", start.elapsed().as_nanos(), sum);
}
struct Recording(Vec<String>);
impl Physics for Recording {
    fn create_static(&mut self, p: [f32; 2], _: &Options) -> Option<i32> {
        self.0
            .push(format!("body {}", numbers(Some(p.map(f32::to_bits)))));
        Some(1)
    }
    fn shape(&mut self, _: i32, s: Shape) {
        match s {
            Shape::Box {
                center,
                half,
                one_way,
                trigger,
            } => self.0.push(format!(
                "box {} {} {} {}",
                numbers(Some(center.map(f32::to_bits))),
                numbers(Some(half.map(f32::to_bits))),
                u8::from(one_way),
                trigger.unwrap_or(0)
            )),
            Shape::Polygon { points, count } => self.0.push(format!(
                "poly {}",
                points
                    .iter()
                    .take(count as usize)
                    .map(|p| numbers(Some(p.map(f32::to_bits))))
                    .collect::<Vec<_>>()
                    .join(" ")
            )),
        }
    }
    fn destroy(&mut self, _: i32) {}
    fn wake_movers(&mut self) {}
}
fn colliders(a: &[i64]) -> String {
    let Some(&collision) = [
        Collision::Solid,
        Collision::OneWay,
        Collision::SlopeLeft,
        Collision::SlopeRight,
        Collision::Custom,
    ]
    .get(a[0] as usize) else {
        return "?".into();
    };
    let mut set = Tileset {
        tile_width: 3,
        tile_height: 5,
        columns: 1,
        tile_count: 1,
        ..Default::default()
    };
    set.tiles.insert(
        0,
        TileInfo {
            collision,
            trigger: Some("door".into()),
            ..Default::default()
        },
    );
    let layer = TileLayer {
        width: 3,
        height: 1,
        gids: vec![a[1] as u32, 0, a[1] as u32],
        ..Default::default()
    };
    let map = Tilemap {
        width: 3,
        height: 1,
        tile_width: 3,
        tile_height: 5,
        tilesets: vec![set],
        layers: vec![layer],
        ..Default::default()
    };
    let options = Options {
        origin: [31., 17.],
        scale: f32::from_bits(a[2] as u32),
        ..Default::default()
    };
    let Some(mut tiles) = Tiles::new(map, options, false) else {
        return "?".into();
    };
    let mut world = Recording(Vec::new());
    tiles.rebuild(f32::from_bits(a[3] as u32), &mut world);
    world.0.join(" ")
}

fn answer(op: &str, a: &[i64]) -> String {
    let d = |i: usize| f64::from_bits(a[i] as u64);
    let f = |i: usize| f32::from_bits(a[i] as u32);
    match op {
        "n" if a.len() == 2 => letter_snap_factor(d(0), d(1))
            .map_or_else(|| "-".to_owned(), |left| left.to_bits().to_string()),
        "b" if a.len() == 4 => colliders(a),
        "v" if a.len() == 7 => {
            let v = CameraView {
                center: [d(0), d(1)],
                size: [d(2), d(3)],
                zoom: f(4),
            };
            let q = [d(5), d(6)];
            [
                numbers(Some(v.visible().map(f64::to_bits))),
                numbers(Some(v.offset().map(f64::to_bits))),
                numbers(Some(v.content_origin().map(f64::to_bits))),
                numbers(Some(v.content(q).map(f64::to_bits))),
                numbers(Some(v.shown(q.map(|x| x as f32)).map(f32::to_bits))),
            ]
            .join(" ")
        }
        "e" if a.len() == 5 => {
            let mut rng = a[0] as u64;
            let mut p = Particles::default();
            p.spawn(
                a[1].max(0) as usize,
                300,
                &[],
                &mut || {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    (rng % 10000) as f32 / 10000.
                },
                |_, r| {
                    if a[2] == 1 {
                        burst(3., 4., 900., r)
                    } else {
                        confetti(810., r)
                    }
                },
            );
            for _ in 0..a[3].clamp(0, 10000) {
                p.step(f(4), [2., 700.], Some(500.))
            }
            let mut result = p.items().len().to_string();
            for z in p.items() {
                let t = z.sample();
                for n in [
                    t.p[0], t.p[1], t.axes[0], t.axes[1], t.axes[2], t.axes[3], t.alpha, z.v[0],
                    z.v[1], z.life,
                ] {
                    let _ = write!(result, " {}", n.to_bits());
                }
                let _ = write!(result, " {} {}", t.rgb, t.shape);
            }
            result
        }
        "s" if a.len() == 2 => {
            let mut s = sprites(4, 2);
            let mut commands = Vec::new();
            let mut result = Vec::new();
            for i in 0..24 {
                step(
                    &mut s,
                    &mut commands,
                    2,
                    (i as usize).wrapping_add(a[1] as usize),
                    d(0),
                );
                for id in 0..4 {
                    if let Some(p) = s.picture(id) {
                        result.push(format!(
                            "{} {} {}",
                            p.part.x / 2,
                            usize::from(p.flipped),
                            numbers(p.unit.map(|u| u.map(f64::to_bits)))
                        ))
                    }
                }
            }
            result.join(" ")
        }
        "r" if a.len() == 6 => numbers(
            unit_rect(
                Frame {
                    x: a[0],
                    y: a[1],
                    width: a[2],
                    height: a[3],
                },
                a[4],
                a[5],
            )
            .map(|v| v.map(f64::to_bits)),
        ),
        "l" if a.len() == 11 => {
            let m = Tilemap {
                width: a[0],
                height: a[1],
                tile_width: a[2],
                tile_height: a[3],
                ..Tilemap::default()
            };
            let Some(l) = Layout::new(&m, [d(4), d(5)], f(6)) else {
                return "?".into();
            };
            let p = [d(7), d(8)];
            format!(
                "{} {} {}",
                numbers(l.chunks([p[0], p[1], d(9), d(10)])),
                numbers(l.tile(p)),
                numbers(l.cell(p))
            )
        }
        "p" if a.len() == 34 => {
            let atlas = Pixels::new(
                [8, 4],
                (0..128).map(|i| a[0].wrapping_add(i * 37) as u8).collect(),
            );
            let part = Frame {
                x: a[1],
                y: a[2],
                width: a[3],
                height: a[4],
            };
            let size = [a[5], a[6]];
            let output = if a[7] < 0 {
                atlas.and_then(|p| p.scaled(part, size, a[7] == -1))
            } else {
                let tileset = Tileset {
                    tile_width: 4,
                    tile_height: 4,
                    columns: 2,
                    tile_count: 2,
                    ..Tileset::default()
                };
                let layers = (0..2)
                    .map(|i| TileLayer {
                        width: 4,
                        height: 3,
                        gids: a[10 + 12 * i..22 + 12 * i]
                            .iter()
                            .map(|&x| x as u32)
                            .collect(),
                        opacity: f(8 + i),
                        ..TileLayer::default()
                    })
                    .collect();
                let m = Tilemap {
                    width: 4,
                    height: 3,
                    tile_width: 4,
                    tile_height: 4,
                    tilesets: vec![tileset],
                    layers,
                    ..Tilemap::default()
                };
                Picture {
                    map: &m,
                    draw: None,
                    atlases: &[if a[7] == 0 { None } else { atlas }],
                }
                .pixels(0, part, size)
            };
            let Some(image) = output else {
                return "-".into();
            };
            let mut result = String::new();
            for byte in image.bytes() {
                let _ = write!(result, "{byte:02x}");
            }
            result
        }
        _ => "?".into(),
    }
}
fn main() {
    let args = std::env::args()
        .skip(1)
        .filter_map(|x| x.parse::<usize>().ok())
        .collect::<Vec<_>>();
    if let [n, m, loops] = args[..] {
        if n <= 10000 && m <= n && loops <= 1000000 {
            measure(n, m, loops)
        }
        return;
    }
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let mut fields = line.split_ascii_whitespace();
        if let Some(op) = fields.next() {
            println!(
                "{}",
                answer(
                    op,
                    &fields.filter_map(|s| s.parse().ok()).collect::<Vec<_>>()
                )
            );
        }
    }
}
