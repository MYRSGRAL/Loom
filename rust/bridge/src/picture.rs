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

pub(crate) fn draw(
    width: usize,
    height: usize,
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
            PictureBitmap::draw([width, height], opaque, program, &images, None).ok()
        },
    )
}
