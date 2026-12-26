use crate::{
    Frame, TableRange,
    list::{BoxShape, DisplayList, Error, Picture, TextLine},
    runtime::{Align, Bindings, DisplayLayer, PageLayout, Rgba},
};

#[derive(Clone, Copy, Debug, Default)]
pub enum Content {
    #[default]
    Empty,
    Text(TableRange),
    Picture(u32),
    Vector {
        picture: u32,
        drawing: u32,
    },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Instance {
    pub corners: Option<u32>,
    pub content: Content,
}

#[derive(Default)]
pub struct Prepared<'a> {
    pub layout: Option<&'a PageLayout>,
    pub instances: &'a [Instance],
    pub corners: &'a [BoxShape],
    pub lines: &'a [TextLine],
    pub pictures: &'a [Picture],
    pub drawings: &'a [DisplayList<'a>],
}

impl Prepared<'_> {
    fn instance(&self, layer: &DisplayLayer) -> Result<Instance, Error> {
        self.instances
            .get(layer.instance as usize)
            .copied()
            .ok_or(Error::Index)
    }
}

impl Bindings for Prepared<'_> {
    fn layout(&self) -> Option<&PageLayout> {
        self.layout
    }

    fn corners(&self, layer: &DisplayLayer) -> Result<([f32; 4], bool), Error> {
        let index = self.instance(layer)?.corners.ok_or(Error::Resource)?;
        let shape = self.corners.get(index as usize).ok_or(Error::Index)?;
        Ok((shape.radii, shape.smooth))
    }

    fn text(
        &self,
        layer: &DisplayLayer,
        _: Frame,
        _: Rgba,
        _: Align,
    ) -> Result<&[TextLine], Error> {
        let Content::Text(range) = self.instance(layer)?.content else {
            return Err(Error::Resource);
        };
        range.slice(self.lines).ok_or(Error::Index)
    }

    fn picture(&self, layer: &DisplayLayer, _: Frame) -> Result<Picture, Error> {
        let Content::Picture(index) = self.instance(layer)?.content else {
            return Err(Error::Resource);
        };
        self.pictures
            .get(index as usize)
            .copied()
            .ok_or(Error::Index)
    }

    fn vector(
        &self,
        layer: &DisplayLayer,
        _: Frame,
        id: u32,
        _: Rgba,
        _: Option<Rgba>,
    ) -> Result<DisplayList<'_>, Error> {
        let Content::Vector { picture, drawing } = self.instance(layer)?.content else {
            return Err(Error::Resource);
        };
        if picture != id {
            return Err(Error::Resource);
        }
        self.drawings
            .get(drawing as usize)
            .copied()
            .ok_or(Error::Index)
    }
}
