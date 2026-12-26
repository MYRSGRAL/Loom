use super::{Error, TableRange};
use crate::desktop::{media, text};
use std::{marker::PhantomData, rc::Rc};

#[derive(Clone, Copy)]
pub struct Face<'a> {
    pub family: &'a str,
    pub size: f32,
    pub weight: f32,
    pub flags: u32,
    pub color: u32,
}

#[derive(Clone, Copy)]
pub struct Span<'a> {
    pub bytes: TableRange,
    pub face: Face<'a>,
    pub gap: f32,
    pub kern: f32,
}

#[derive(Clone, Copy)]
pub struct Row {
    pub bytes: TableRange,
    pub cut: Option<TableRange>,
}

fn end(range: TableRange) -> Result<u32, Error> {
    range.start.checked_add(range.count).ok_or(Error::Index)
}

fn substring(source: &str, range: TableRange) -> Result<&str, Error> {
    source
        .get(range.start as usize..end(range)? as usize)
        .ok_or(Error::Index)
}

fn valid_face(face: Face<'_>) -> bool {
    face.size.is_finite() && face.weight.is_finite() && face.family.len() <= 1 << 20
}

#[path = "blocks.rs"]
mod blocks;
pub use blocks::TextBlocks;

pub struct ShapedText {
    rows: usize,
    handle: u32,
    owner: PhantomData<Rc<()>>,
}

impl ShapedText {
    pub fn prepare(
        source: &str,
        base: Face<'_>,
        spans: &[Span<'_>],
        rows: &[Row],
    ) -> Result<Self, Error> {
        if source.len() > 1 << 20
            || spans.len() > super::MAX_COMMANDS
            || rows.len() > super::MAX_COMMANDS
        {
            return Err(Error::Limit);
        }
        if !valid_face(base) {
            return Err(Error::Geometry);
        }
        let mut next = 0;
        for span in spans {
            if span.bytes.start != next {
                return Err(Error::Index);
            }
            substring(source, span.bytes)?;
            next = end(span.bytes)?;
            if !valid_face(span.face) || !span.gap.is_finite() || !span.kern.is_finite() {
                return Err(Error::Geometry);
            }
        }
        if next as usize != source.len() {
            return Err(Error::Index);
        }
        for row in rows {
            substring(source, row.bytes)?;
            if let Some(cut) = row.cut {
                if cut.start < row.bytes.start || end(cut)? > end(row.bytes)? {
                    return Err(Error::Index);
                }
                substring(source, cut)?;
            }
        }

        text::loom_text_begin();
        for span in spans {
            text::batch::push(substring(source, span.bytes)?, span);
        }
        text::batch::base(base);
        for row in rows {
            let cut = row.cut.unwrap_or_default();
            text::loom_text_line(
                row.bytes.start,
                end(row.bytes)?,
                row.cut.is_some(),
                cut.start,
                end(cut)?,
            );
        }
        let handle = text::loom_text_end();
        if handle == 0 {
            return Err(Error::Resource);
        }
        Ok(Self {
            handle,
            rows: rows.len(),
            owner: PhantomData,
        })
    }

    pub fn handle(&self) -> u32 {
        self.handle
    }
}

impl Drop for ShapedText {
    fn drop(&mut self) {
        text::batch::release(self.handle);
    }
}

pub struct DecodedPicture {
    session: u64,
    handle: u32,
    owner: PhantomData<Rc<()>>,
}

impl DecodedPicture {
    pub fn rgba(width: u32, height: u32, pixels: &[u8]) -> Result<Self, Error> {
        let picture = Self {
            handle: media::loom_image_create(),
            session: media::loom_image_session(),
            owner: PhantomData,
        };
        picture.replace(width, height, pixels)?;
        Ok(picture)
    }

    pub fn replace(&self, width: u32, height: u32, pixels: &[u8]) -> Result<(), Error> {
        if self.session == media::loom_image_session()
            && media::loom_image_push(self.handle, width, height, Some(pixels.into()))
        {
            Ok(())
        } else {
            Err(Error::Resource)
        }
    }

    pub fn handle(&self) -> Result<u32, Error> {
        (self.session == media::loom_image_session())
            .then_some(self.handle)
            .ok_or(Error::Resource)
    }
}

impl Drop for DecodedPicture {
    fn drop(&mut self) {
        media::release_hosted(self.session, self.handle);
    }
}

#[path = "paragraphs.rs"]
mod paragraphs;
pub use paragraphs::{Cluster, Paragraphs};

pub use loom_render::text::{MeasuredLine, PlacedLine, Value, Values};

#[derive(Clone, Copy)]
pub struct RunStyle<'a> {
    pub face: Face<'a>,
    pub gap: f32,
    pub kern: f32,
}

impl ShapedText {
    pub fn prepare_runtime<'a>(
        values: Values<'a>,
        value: Value,
        base: Face<'a>,
        rows: &[Row],
        scratch: &mut Vec<Span<'a>>,
        mut style: impl FnMut(Value) -> Result<RunStyle<'a>, Error>,
    ) -> Result<Self, Error> {
        let (id, runs) = match value {
            Value::Spans(id) => {
                let spans = values.spans(id).map_err(|_| Error::Index)?;
                (spans.text, spans.runs)
            }
            Value::String(id) => (id, &[][..]),
            _ => return Err(Error::Resource),
        };
        let source = values.string(id).map_err(|_| Error::Index)?;
        scratch.clear();
        loom_render::text::for_each_run(source, runs, |bytes, attributes| {
            let RunStyle { face, gap, kern } = style(attributes)?;
            scratch.push(Span {
                bytes,
                face,
                gap,
                kern,
            });
            Ok(())
        })?;
        Self::prepare(source, base, scratch, rows)
    }

    pub fn measured_line(&self, line: u32, right_to_left: bool) -> Result<MeasuredLine, Error> {
        if !text::batch::has_line(self.handle, line) {
            return Err(Error::Index);
        }
        Ok(MeasuredLine {
            width: f64::from(text::loom_text_line_width(self.handle, line)),
            right_to_left,
        })
    }
}
