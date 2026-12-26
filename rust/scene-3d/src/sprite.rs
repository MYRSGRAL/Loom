use super::V4;
use loom_raster_3d::{Emission, Emitter, Texture};
pub fn accepts_sprite(width: usize, height: usize) -> bool {
    (1..=2048).contains(&width) && (1..=2048).contains(&height) && width * height <= 1_048_576
}
pub fn paint_sprite(texture: &Texture, extra: V4, color: V4, linear: bool) -> Option<Emission> {
    Emission::new(
        &Emitter {
            sprite: texture.clone(),
            place: [0.; 4],
            motion: [0.; 4],
            extra,
            color,
            additive: false,
            facing: None,
        },
        linear,
    )
}
