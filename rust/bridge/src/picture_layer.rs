#![forbid(unsafe_code)]

use crate::{LoomBridgeAnswer, find, keep};
use loom_render::{
    Frame,
    geometry::Affine,
    picture::PictureBitmap,
    picture_layer::{CornerClip, PictureLayer},
};
use std::sync::Mutex;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl From<Rect> for Frame {
    fn from(r: Rect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Transform {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}
impl From<Transform> for Affine {
    fn from(t: Transform) -> Self {
        Self {
            a: t.a,
            b: t.b,
            c: t.c,
            d: t.d,
            tx: t.tx,
            ty: t.ty,
        }
    }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Corners {
    pub frame: Rect,
    pub radius: f64,
    pub bits: u32,
}
impl Corners {
    fn clip(self) -> Option<CornerClip> {
        (self.bits < 16).then(|| CornerClip {
            frame: self.frame.into(),
            radius: self.radius,
            corners: std::array::from_fn(|i| self.bits & (1 << i) != 0),
        })
    }
}

struct Layers(Mutex<Vec<PictureLayer>>);

pub(crate) fn open(frame: Rect) -> LoomBridgeAnswer {
    keep(
        |_: &Layers| 0,
        || {
            Some(Layers(Mutex::new(vec![
                PictureLayer::covering(frame.into()).ok()?,
            ])))
        },
    )
}

fn change(id: u64, work: impl FnOnce(&mut Vec<PictureLayer>) -> Option<()>) -> bool {
    find::<Layers>(id).is_some_and(|handle| {
        handle
            .0
            .lock()
            .ok()
            .and_then(|mut stack| work(&mut stack))
            .is_some()
    })
}

pub(crate) fn image(
    id: u64,
    bitmap: u64,
    frame: Rect,
    transform: Transform,
    flags: u32,
    tint: u32,
    clip: Corners,
) -> bool {
    change(id, |stack| {
        if flags & !7 != 0 {
            return None;
        }
        let image = find::<PictureBitmap>(bitmap)?;
        stack
            .last_mut()?
            .draw_image(
                &image,
                frame.into(),
                transform.into(),
                flags & 1 != 0,
                (flags & 2 != 0).then_some(tint),
                if flags & 4 != 0 {
                    Some(clip.clip()?)
                } else {
                    None
                },
            )
            .ok()
    })
}

pub(crate) fn corners(id: u64, transform: Transform, clip: Corners) -> bool {
    change(id, |stack| {
        stack
            .last_mut()?
            .keep_corners(clip.clip()?, transform.into())
            .ok()
    })
}

pub(crate) fn group(id: u64, operation: u32, opacity: f32) -> bool {
    change(id, |stack| {
        if operation == 0 {
            if stack.len() >= 32 {
                return None;
            }
            let next = stack.last()?.empty();
            stack.push(next);
        } else {
            let (top, others) = stack.split_last_mut()?;
            let parent = others.last_mut()?;
            match operation {
                1 => parent.composite(top, opacity).ok()?,
                2 => parent.keep_alpha(top).ok()?,
                _ => return None,
            }
            stack.pop();
        }
        Some(())
    })
}

pub(crate) fn bitmap(id: u64) -> LoomBridgeAnswer {
    keep(
        |image: &PictureBitmap| image.bgra().len(),
        || {
            let handle = find::<Layers>(id)?;
            let stack = handle.0.lock().ok()?;
            let [layer] = stack.as_slice() else {
                return None;
            };
            let area = layer.area();
            let width = usize::try_from(area.columns.end - area.columns.start).ok()?;
            let height = usize::try_from(area.rows.end - area.rows.start).ok()?;
            PictureBitmap::from_bgra(width, height, width * 4, layer.bgra().to_vec()).ok()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DONE, REFUSED, free, picture};

    #[test]
    fn groups_publish_a_bitmap_only_after_the_stencil_closes() {
        let r = Rect {
            x: -4.,
            y: 3.,
            width: 1.,
            height: 1.,
        };
        let t = Transform {
            a: 1.,
            b: 0.,
            c: 0.,
            d: 1.,
            tx: 0.,
            ty: 0.,
        };
        let clip = Corners {
            frame: r,
            radius: 0.5,
            bits: 15,
        };
        let color = picture::upload(1, 1, 4, Some(&[40, 80, 120, 200]));
        let stencil = picture::upload(1, 1, 4, Some(&[0, 0, 0, 128]));
        let layer = open(r);
        assert_eq!(layer.state, DONE);
        assert!(image(layer.id, color.id, r, t, 0, 0, clip));
        assert!(group(layer.id, 0, 1.));
        assert!(image(layer.id, stencil.id, r, t, 0, 0, clip));
        assert_eq!(bitmap(layer.id).state, REFUSED);
        assert!(!group(layer.id, 99, 1.));
        assert!(group(layer.id, 2, 1.));
        assert!(!group(layer.id, 2, 1.));
        let result = bitmap(layer.id);
        for handle in [color, stencil, layer] {
            assert!(free(handle.id));
        }
        assert_eq!(
            find::<PictureBitmap>(result.id).unwrap().bgra(),
            [20, 40, 60, 100]
        );
        assert!(free(result.id));
    }
}
