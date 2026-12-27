use super::{Error, Presenter, Revision, Scene, Surface, TableRange, resources};
use loom_render::{
    bindings::{HostedRevisions, PageResources, PageScene, Prepared},
    geometry::Affine,
    page_paint::PagePaint,
    page_text::TextRequest,
    runtime::{HostedPage, Snapshot, packed},
    text::{FirstLineIndent, LineGrid, Value},
};

#[derive(Default)]
struct NativePage {
    resources: PageResources,
    blocks: Vec<resources::ShapedText>,
}

fn face<'a>(request: &TextRequest<'a>) -> Result<resources::Face<'a>, Error> {
    let mut size = 13.;
    let mut weight = 400.;
    let mut family = ".SystemUIFont";
    let mut flags = 0;
    for property in request.properties.iter().filter(|p| p.action.is_none()) {
        let value = property.value;
        let text = if let Value::String(id) = value {
            request.values.string(id).map_err(|_| Error::Resource)?
        } else {
            ""
        };
        match property.key {
            24 if matches!(value, Value::String(_)) => {
                (size, weight) = match text {
                    "largeTitle" => (26., 700.),
                    "title" => (20., 600.),
                    "title2" => (17., 600.),
                    "headline" => (15., 600.),
                    "callout" | "subheadline" => (12., 400.),
                    "caption" => (11., 400.),
                    "footnote" => (10., 400.),
                    _ => (13., 400.),
                };
            }
            24 | 25 => size = request.values.double(value).unwrap_or(size),
            26 if !text.is_empty() => {
                weight = match text {
                    "ultraLight" => 100.,
                    "thin" => 200.,
                    "light" => 300.,
                    "medium" => 500.,
                    "semibold" => 600.,
                    "bold" => 700.,
                    "heavy" => 800.,
                    "black" => 900.,
                    _ => 400.,
                }
            }
            53 if value == Value::Bool(true) => family = ".AppleSystemUIFontMonospaced",
            54 if value == Value::Bool(true) => flags |= 4,
            55 if value == Value::Bool(true) => flags |= 2,
            _ => {}
        }
    }
    Ok(resources::Face {
        family,
        size: size.clamp(1., 200.) as f32,
        weight,
        flags,
        color: packed(request.color, 1.),
    })
}

impl NativePage {
    fn prepare(&mut self, snapshot: &Snapshot<'_, '_>) -> Result<(), Error> {
        if self.resources.text.revision() != Some(snapshot.into()) {
            self.blocks.clear();
            self.resources.text.prepare(snapshot, |request, output| {
                let font = face(&request)?;
                let bytes = TableRange {
                    start: 0,
                    count: request.text.len().try_into().map_err(|_| Error::Limit)?,
                };
                let span = resources::Span {
                    bytes,
                    face: font,
                    gap: 0.,
                    kern: 0.,
                    attachment: None,
                };
                let metrics = font.metrics()?;
                let height = (f64::from(metrics.ascent) + f64::from(metrics.descent)).floor();
                let grid = LineGrid::new(height, (height * 0.12).floor(), 0.);
                let block = resources::ShapedText::prepare(
                    &request.text,
                    font,
                    &[span],
                    &[resources::Row { bytes, cut: None }],
                )?;
                let mut widths = Vec::new();
                block
                    .layout(
                        &mut widths,
                        request.inner.width,
                        grid,
                        FirstLineIndent::new(0., request.inner.width, false),
                        false,
                    )?
                    .paint(&request, output)?;
                self.blocks.push(block);
                Ok(())
            })?;
        }
        self.resources
            .images
            .prepare(snapshot, Affine::IDENTITY, |request| {
                if request.name.is_empty() {
                    Ok(None)
                } else {
                    Err(Error::Resource)
                }
            })?;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct DesktopPage {
    root: NativePage,
    children: Vec<(String, u64, NativePage)>,
    used: usize,
    revisions: HostedRevisions,
    presenter: Presenter,
    pending: Option<Scene>,
}

impl DesktopPage {
    pub(crate) fn begin(&mut self) {
        self.used = 0;
    }
    pub(crate) fn child(&mut self, name: &str, handle: u64) -> bool {
        if name.is_empty()
            || name.len() > 4096
            || handle == 0
            || self.used >= 64
            || self.children[..self.used]
                .iter()
                .any(|c| c.0 == name || c.1 == handle)
        {
            return false;
        }
        if self.used == self.children.len() {
            self.children
                .push((name.to_owned(), handle, NativePage::default()));
        } else if self.children[self.used].0 != name || self.children[self.used].1 != handle {
            self.children[self.used] = (name.to_owned(), handle, NativePage::default());
        }
        self.used += 1;
        true
    }

    pub(crate) fn draw(&mut self, handle: u64, surface: Surface) -> Result<(), Error> {
        self.children.truncate(self.used);
        self.pending = None;
        loom_bridge::with_page_snapshot(handle, |snapshot| {
            self.root.prepare(&snapshot)?;
            let paint = PagePaint::new(snapshot.session);
            let mut slots = Vec::new();
            for layer in &snapshot.display.layers {
                if let Some(slot) = paint.media_slot(layer)? {
                    if let Some(index) = self.children.iter().position(|c| c.0 == slot.source) {
                        slots.push((layer.instance, index));
                    }
                }
            }
            slots.sort_unstable();
            borrow_children(&mut self.children, 0, &[], &mut |pages| {
                let mut hosts = Vec::with_capacity(slots.len());
                let mut stamps = Vec::with_capacity(slots.len());
                for &(instance, index) in &slots {
                    let (frame, stamp) = pages[index];
                    hosts.push(HostedPage {
                        instance,
                        page: frame,
                    });
                    stamps.push((instance, stamp));
                }
                let scene = self
                    .root
                    .resources
                    .scene(
                        &snapshot,
                        Prepared {
                            hosted: &hosts,
                            ..Default::default()
                        },
                    )
                    .track_children(&mut self.revisions, &stamps)?;
                self.presenter
                    .update(surface, scene.revision(), scene.frame())?;
                self.pending = self.presenter.scene.clone();
                Ok(())
            })
        })
        .ok_or(Error::Resource)?
    }

    pub(crate) fn take(&mut self) -> Option<Scene> {
        self.pending.take()
    }
}

type ChildFrame<'a> = (loom_render::runtime::RuntimeFrame<'a>, Revision);

fn borrow_children(
    children: &mut [(String, u64, NativePage)],
    index: usize,
    previous: &[ChildFrame<'_>],
    draw: &mut dyn FnMut(&[ChildFrame<'_>]) -> Result<(), Error>,
) -> Result<(), Error> {
    let Some(((_, handle, page), rest)) = children.split_first_mut() else {
        return draw(previous);
    };
    loom_bridge::with_page_snapshot(*handle, |snapshot| {
        page.prepare(&snapshot)?;
        let scene: PageScene<'_> = page.resources.scene(&snapshot, Prepared::default());
        let mut frames = Vec::with_capacity(index + 1);
        frames.extend_from_slice(previous);
        frames.push((scene.frame(), scene.revision()));
        borrow_children(rest, index + 1, &frames, draw)
    })
    .ok_or(Error::Resource)?
}
