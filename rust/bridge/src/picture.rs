#![forbid(unsafe_code)]

use crate::{LoomBridgeAnswer, find, keep};
use loom_render::picture::PictureBitmap;

pub(crate) fn upload(
    width: usize,
    height: usize,
    stride: usize,
    data: Option<&[u8]>,
) -> LoomBridgeAnswer {
    keep(
        |bitmap: &PictureBitmap| bitmap.bgra().len(),
        || {
            let data = data?;
            let count = PictureBitmap::byte_count([width, height]).ok()?;
            let row = width * 4;
            if stride < row || height.checked_mul(stride)? != data.len() {
                return None;
            }
            let mut pixels = Vec::with_capacity(count);
            if stride == row {
                pixels.extend_from_slice(data);
            } else {
                for line in data.chunks_exact(stride) {
                    pixels.extend_from_slice(&line[..row]);
                }
            }
            PictureBitmap::from_bgra(width, height, row, pixels).ok()
        },
    )
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct ClipBounds {
    pub first_column: usize,
    pub end_column: usize,
    pub first_row: usize,
    pub end_row: usize,
    pub crisp: bool,
}

pub(crate) enum Destination<'a> {
    Empty(usize, usize),
    Clipped(u64, ClipBounds, Option<&'a [f32]>),
}

pub(crate) fn draw(
    destination: Destination,
    opaque: bool,
    program: Option<&[f64]>,
    handles: Option<&[u64]>,
) -> LoomBridgeAnswer {
    keep(
        |bitmap: &PictureBitmap| bitmap.bgra().len(),
        || {
            let program = program?;
            let handles = handles?;
            let owned: Vec<_> = handles
                .iter()
                .map(|&id| find::<PictureBitmap>(id))
                .collect::<Option<_>>()?;
            let images: Vec<_> = owned.iter().map(|image| image.image()).collect();
            match destination {
                Destination::Empty(w, h) => {
                    PictureBitmap::draw([w, h], opaque, program, &images, None).ok()
                }
                Destination::Clipped(id, bounds, mask) => {
                    let bitmap = find::<PictureBitmap>(id)?;
                    let [w, h] = bitmap.size();
                    if bounds.end_column > w
                        || bounds.first_column > bounds.end_column
                        || bounds.end_row > h
                        || bounds.first_row > bounds.end_row
                        || mask.is_some_and(|m| m.len() != w * h)
                    {
                        return None;
                    }
                    let clip = loom_render::picture::PictureClip {
                        columns: bounds.first_column..bounds.end_column,
                        rows: bounds.first_row..bounds.end_row,
                        is_crisp: bounds.crisp,
                        mask,
                    };
                    bitmap.painted(opaque, program, &images, &clip).ok()
                }
            }
        },
    )
}
