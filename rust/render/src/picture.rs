use crate::{list::Error, sampling::bytes};
use loom_pixels::{Clip, Image, Page};

#[derive(Debug)]
pub struct PictureBitmap {
    width: usize,
    height: usize,
    stride: usize,
    pixels: Vec<u8>,
}

impl PictureBitmap {
    pub fn byte_count(size: [usize; 2]) -> Result<usize, Error> {
        if size.into_iter().any(|side| side > 8192) {
            return Err(Error::Limit);
        }
        bytes(size)
    }

    pub fn from_bgra(
        width: usize,
        height: usize,
        stride: usize,
        pixels: Vec<u8>,
    ) -> Result<Self, Error> {
        Self::byte_count([width, height])?;
        if height.checked_mul(stride) != Some(pixels.len()) || stride / 4 < width {
            return Err(Error::Index);
        }
        Ok(Self {
            width,
            height,
            stride,
            pixels,
        })
    }

    pub fn size(&self) -> [usize; 2] {
        [self.width, self.height]
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    pub fn bgra(&self) -> &[u8] {
        &self.pixels
    }

    pub fn image(&self) -> Image<'_> {
        Image::new(&self.pixels, self.width, self.height, self.stride)
            .expect("validated picture dimensions")
    }

    pub fn draw(
        size: [usize; 2],
        opaque: bool,
        program: &[f64],
        images: &[Image<'_>],
        clip: Option<&Clip<'_>>,
    ) -> Result<Self, Error> {
        let [width, height] = size;
        let mut pixels = vec![0; Self::byte_count(size)?];
        if opaque {
            for pixel in pixels.chunks_exact_mut(4) {
                pixel[3] = 255;
            }
        }
        let stride = width * 4;
        let page = Page {
            width,
            height,
            bytes_per_row: stride,
            is_opaque: opaque,
        };
        loom_pixels::draw(&mut pixels, &page, program, images, clip)
            .map_err(|_| Error::Resource)?;
        Self::from_bgra(width, height, stride, pixels)
    }
}

pub use loom_pixels::{Clip as PictureClip, Image as PictureImage};
