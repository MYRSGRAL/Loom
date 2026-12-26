#![forbid(unsafe_code)]

mod layout;
mod pixels;

pub use layout::*;
pub use loom_game as game;
pub use pixels::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trust {
    #[default]
    Untrusted,
    User,
    App,
}

mod tiles;
pub use tiles::*;

fn bounded(x: f32, default: f32, min: f32, max: f32) -> f32 {
    if x.is_finite() {
        x.clamp(min, max)
    } else {
        default
    }
}

mod sprites;
pub use sprites::*;
mod camera;
pub use camera::*;
mod particles;
pub use particles::*;
mod scene;
pub use scene::*;
mod letters;
pub use letters::*;
mod controller;
pub use controller::*;
