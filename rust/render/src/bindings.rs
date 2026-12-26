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
    pub border: Option<u32>,
    pub content: Content,
    pub attachments: TableRange,
}

#[derive(Default)]
pub struct Prepared<'a> {
    pub hosted: &'a [crate::runtime::HostedPage<'a>],
    pub layout: Option<&'a PageLayout>,
    pub page: Option<crate::page_paint::PagePaint<'a>>,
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
    fn hosted_pages(&self) -> &[crate::runtime::HostedPage<'_>] {
        self.hosted
    }
    fn layout(&self) -> Option<&PageLayout> {
        self.layout
    }

    fn border(&self, layer: &DisplayLayer) -> Result<Option<DisplayList<'_>>, Error> {
        let Some(index) = self
            .instances
            .get(layer.instance as usize)
            .and_then(|i| i.border)
        else {
            return Ok(None);
        };
        self.drawings
            .get(index as usize)
            .copied()
            .map(Some)
            .ok_or(Error::Index)
    }

    fn corners(&self, layer: &DisplayLayer) -> Result<([f32; 4], bool), Error> {
        let index = self
            .instances
            .get(layer.instance as usize)
            .and_then(|i| i.corners);
        if index.is_none()
            && let (Some(layout), Some(page)) = (self.layout, self.page.as_ref())
        {
            let shape = page.corners(layout, layer)?;
            return Ok((shape.radii, shape.smooth));
        }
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

    fn attachments(&self, layer: &DisplayLayer) -> Result<&[Picture], Error> {
        self.instance(layer)?
            .attachments
            .slice(self.pictures)
            .ok_or(Error::Index)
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

pub struct PageScene<'a> {
    display: &'a crate::runtime::Display,
    revision: crate::list::Revision,
    bindings: Prepared<'a>,
}

impl<'a> PageScene<'a> {
    pub fn new(
        snapshot: &loom_runtime::page::Snapshot<'a, '_>,
        mut bindings: Prepared<'a>,
    ) -> Self {
        bindings.layout = Some(snapshot.layout);
        bindings.page = Some(crate::page_paint::PagePaint::new(snapshot.session));
        Self {
            display: snapshot.display,
            revision: crate::list::Revision {
                session: snapshot.session_id,
                display: snapshot.revision,
                resources: snapshot.resources,
            },
            bindings,
        }
    }
    pub fn frame(&self) -> crate::runtime::RuntimeFrame<'_> {
        crate::runtime::RuntimeFrame {
            display: self.display,
            resources: &self.bindings,
        }
    }
    pub fn revision(&self) -> crate::list::Revision {
        self.revision
    }
}
