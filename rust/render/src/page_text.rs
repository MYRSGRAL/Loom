use crate::{
    Frame, TableRange,
    list::{Error, MAX_COMMANDS, Picture, Revision, TextLine},
    runtime::{Align, DisplayLayer, Op, Rgba},
};
use loom_runtime::{
    identity::InstanceId, model::Value, page::Snapshot, session::EvaluatedProperty, values::Values,
};

pub struct TextRequest<'a> {
    pub identity: InstanceId,
    pub instance: u32,
    pub text: String,
    pub spans: Value,
    pub properties: &'a [EvaluatedProperty],
    pub values: Values<'a>,
    pub inner: Frame,
    pub color: Rgba,
    pub alignment: Align,
    pub natural: bool,
}

impl TextRequest<'_> {
    pub fn origin(&self, text_height: f64) -> [f64; 2] {
        [
            self.inner.x,
            self.inner.y + ((self.inner.height - text_height) * 0.5).round().max(0.),
        ]
    }
}

pub struct TextOutput<'a> {
    lines: &'a mut Vec<TextLine>,
    pictures: &'a mut Vec<Picture>,
}

impl TextOutput<'_> {
    pub fn line(&mut self, line: TextLine) -> Result<(), Error> {
        if !line.valid() {
            return Err(Error::Geometry);
        }
        if self.lines.len() >= MAX_COMMANDS {
            return Err(Error::Limit);
        }
        self.lines.push(line);
        Ok(())
    }
    pub fn attachment(&mut self, picture: Picture) -> Result<(), Error> {
        if !picture.valid() {
            return Err(Error::Geometry);
        }
        if self.pictures.len() >= MAX_COMMANDS {
            return Err(Error::Limit);
        }
        self.pictures.push(picture);
        Ok(())
    }
}

#[derive(Default)]
pub struct PageText {
    revision: Option<Revision>,
    entries: Vec<(u32, TableRange, TableRange)>,
    lines: Vec<TextLine>,
    pictures: Vec<Picture>,
}

fn appended(start: usize, end: usize) -> Result<TableRange, Error> {
    if end > MAX_COMMANDS || start > end {
        return Err(Error::Limit);
    }
    Ok(TableRange {
        start: start as u32,
        count: (end - start) as u32,
    })
}

impl PageText {
    pub fn prepare(
        &mut self,
        s: &Snapshot<'_, '_>,
        mut shape: impl FnMut(TextRequest<'_>, &mut TextOutput<'_>) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        let stamp = Revision::from(s);
        if self.revision == Some(stamp) {
            return Ok(false);
        }
        self.revision = None;
        self.entries.clear();
        self.lines.clear();
        self.pictures.clear();
        crate::page_paint::visible_ops(s.display, |layer, op| {
            let Op::Text {
                frame,
                color,
                align,
            } = op
            else {
                return Ok(());
            };
            let item = s
                .session
                .instances()
                .get(layer.instance as usize)
                .ok_or(Error::Index)?;
            if s.layout.element(layer.instance as usize) != Some(layer.element) {
                return Err(Error::Index);
            }
            let field =
                loom_runtime::controls::field_label::FieldLabel::read(s.layout, s.session, layer)
                    .map_err(|_| Error::Resource)?;
            let (text, spans, inner) = if let Some(field) = field {
                (field.text, Value::Null, frame)
            } else if s.layout.layout.tree.n(layer.element).kind
                == loom_runtime::layout::tree::Kind::TextField
            {
                return Err(Error::Resource);
            } else {
                let (text, spans) = s
                    .layout
                    .content(s.session, layer.instance)
                    .map_err(|_| Error::Resource)?;
                let padding = s.layout.insets(layer.element);
                (
                    text,
                    spans,
                    Frame {
                        x: frame.x + padding.leading,
                        y: frame.y + padding.top,
                        width: (frame.width - padding.horizontal()).max(0.),
                        height: (frame.height - padding.vertical()).max(0.),
                    },
                )
            };
            let request = TextRequest {
                identity: item.identity,
                instance: layer.instance,
                text,
                spans,
                properties: item
                    .properties
                    .slice(s.session.properties())
                    .ok_or(Error::Index)?,
                values: s.session.values(),
                inner,
                color,
                alignment: align,
                natural: s.layout.paint(layer.element).natural,
            };
            let lines = self.lines.len();
            let pictures = self.pictures.len();
            shape(
                request,
                &mut TextOutput {
                    lines: &mut self.lines,
                    pictures: &mut self.pictures,
                },
            )?;
            self.entries.push((
                layer.instance,
                appended(lines, self.lines.len())?,
                appended(pictures, self.pictures.len())?,
            ));
            Ok(())
        })?;
        self.entries.sort_unstable_by_key(|item| item.0);
        if self.entries.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return Err(Error::Index);
        }
        self.revision = Some(stamp);
        Ok(true)
    }
    pub fn revision(&self) -> Option<Revision> {
        self.revision
    }
    fn entry(&self, layer: &DisplayLayer) -> Result<(u32, TableRange, TableRange), Error> {
        self.revision.ok_or(Error::Resource)?;
        self.entries
            .binary_search_by_key(&layer.instance, |item| item.0)
            .map(|n| self.entries[n])
            .map_err(|_| Error::Resource)
    }
    pub fn lines(&self, layer: &DisplayLayer) -> Result<&[TextLine], Error> {
        self.entry(layer)?.1.slice(&self.lines).ok_or(Error::Index)
    }
    pub fn attachments(&self, layer: &DisplayLayer) -> Result<&[Picture], Error> {
        self.entry(layer)?
            .2
            .slice(&self.pictures)
            .ok_or(Error::Index)
    }
}
