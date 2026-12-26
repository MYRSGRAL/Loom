use crate::{
    Frame, TableRange,
    geometry::Affine,
    list::{ColorStop, Command, DisplayList, Error, Path, PathStyle, Trust, frame_ok},
    path::coordinate_count,
    runtime::{Rgba, packed},
};
pub use loom_runtime::document::{Picture as VectorPicture, VectorLimits, VectorPaint};

#[derive(Default)]
pub struct VectorDrawing<'a> {
    verbs: &'a [u8],
    coordinates: Vec<f32>,
    dashes: Vec<f32>,
    layers: Vec<crate::list::Layer>,
    stops: Vec<ColorStop>,
    paths: Vec<Path>,
    commands: Vec<Command>,
}

fn fit(source: &VectorPicture<'_>, frame: Frame) -> Affine {
    let [x, y, w, h] = source.view_box.map(f64::from);
    let (mut sx, mut sy) = (frame.width / w, frame.height / h);
    let (mut dx, mut dy) = (0., 0.);
    if source.align != 0 {
        let k = if source.is_slice {
            sx.max(sy)
        } else {
            sx.min(sy)
        };
        sx = k;
        sy = k;
        dx = (frame.width - w * k) * f64::from((source.align - 1) % 3) / 2.;
        dy = (frame.height - h * k) * f64::from((source.align - 1) / 3) / 2.;
    }
    Affine {
        a: sx,
        d: sy,
        tx: dx - x * sx,
        ty: dy - y * sy,
        ..Affine::IDENTITY
    }
    .then(Affine {
        tx: frame.x,
        ty: frame.y,
        ..Affine::IDENTITY
    })
}

fn affine(source: &VectorPicture<'_>, index: i32) -> Affine {
    let t = source.transform(index);
    Affine {
        a: t.a,
        b: t.b,
        c: t.c,
        d: t.d,
        tx: t.tx,
        ty: t.ty,
    }
}

mod brush;
mod clip;
mod overlap;

impl<'a> VectorDrawing<'a> {
    pub fn from_op(
        pictures: &'a [VectorPicture<'_>],
        op: crate::runtime::Op,
        trust: Trust,
    ) -> Result<Self, Error> {
        let crate::runtime::Op::Vector {
            frame,
            picture,
            color,
            tint,
        } = op
        else {
            return Err(Error::Resource);
        };
        Self::new(
            pictures.get(picture as usize).ok_or(Error::Index)?,
            frame,
            color,
            tint,
            trust,
        )
    }

    pub fn new(
        source: &'a VectorPicture<'_>,
        frame: Frame,
        current: Rgba,
        tint: Option<Rgba>,
        trust: Trust,
    ) -> Result<Self, Error> {
        source
            .validate(match trust {
                Trust::Untrusted => &VectorLimits::UNTRUSTED,
                Trust::User | Trust::App => &VectorLimits::APP,
            })
            .map_err(|_| Error::Geometry)?;
        if !frame_ok(frame) {
            return Err(Error::Geometry);
        }
        if frame.width <= 0. || frame.height <= 0. || tint.is_some_and(|t| packed(t, 1.) & 255 == 0)
        {
            return Ok(Self::default());
        }
        let mut result = Self {
            verbs: &source.verbs,
            coordinates: source.points.iter().collect(),
            paths: Vec::with_capacity(source.nodes.len()),
            commands: Vec::with_capacity(source.nodes.len()),
            ..Default::default()
        };
        let mut clips = clip::Clips::new(source, &result.coordinates);
        let mut areas = overlap::Areas::default();
        let mut stack = vec![(source.nodes.len(), fit(source, frame), 1., [None; 2])];
        let mut i = 0;
        loop {
            while stack.last().is_some_and(|&(end, ..)| end == i) {
                if let Some((_, _, _, groups)) = stack.pop() {
                    Self::close_groups(&mut result.commands, groups)?;
                }
            }
            if i == source.nodes.len() {
                break;
            }
            let &(_, parent, opacity, _) = stack.last().ok_or(Error::Group)?;
            let mut node = source.nodes[i];
            let mut transform = affine(source, node.transform).then(parent);
            let mut groups = [None; 2];
            if node.clip >= 0 {
                match clips.plan(i, transform, tint.is_some())? {
                    clip::Plan::Empty => {
                        i = node.end as usize;
                        continue;
                    }
                    clip::Plan::Rect(bounds) => {
                        groups[0] = Some(result.commands.len());
                        result.commands.push(Command::Group {
                            layer: result.layers.len() as u32,
                            children: 0,
                        });
                        result.layers.push(crate::list::Layer::Clip(bounds));
                    }
                    clip::Plan::Cut { outline, placement } => {
                        let shape = source.clip_nodes[outline];
                        node.verb_start = shape.verb_start;
                        node.verb_count = shape.verb_count;
                        node.point_start = shape.point_start;
                        node.is_even_odd = shape.is_even_odd;
                        transform = placement;
                    }
                }
            }
            if node.effect >= 0 {
                return Err(Error::Effect);
            }
            let isolate =
                node.opacity < 1. && areas.overlaps(source, &result.coordinates, i, transform)?;
            if isolate {
                groups[1] = Some(result.commands.len());
                result.commands.push(Command::Group {
                    layer: result.layers.len() as u32,
                    children: 0,
                });
                result
                    .layers
                    .push(crate::list::Layer::Opacity(node.opacity));
            }
            let alpha = if isolate {
                opacity
            } else {
                opacity * f64::from(node.opacity)
            };
            if !transform.is_finite() || !alpha.is_finite() {
                return Err(Error::Geometry);
            }
            i += 1;
            if node.is_group {
                stack.push((node.end as usize, transform, alpha, groups));
                continue;
            }
            let verbs = TableRange {
                start: node.verb_start as u32,
                count: node.verb_count as u32,
            };
            let count = coordinate_count(verbs.slice(result.verbs).ok_or(Error::Index)?)?;
            let coordinates = TableRange {
                start: node.point_start as u32,
                count: count as u32,
            };
            let mut brush = brush::Brush {
                source,
                transform,
                verbs: verbs.slice(result.verbs).ok_or(Error::Index)?,
                points: coordinates.slice(&result.coordinates).ok_or(Error::Index)?,
                current,
                tint,
                stops: &mut result.stops,
            };
            let mut emit = |style, (color, gradient)| {
                result
                    .commands
                    .push(Command::Path(result.paths.len() as u32));
                result.paths.push(Path {
                    verbs,
                    coordinates,
                    transform,
                    style,
                    color,
                    gradient,
                });
            };
            if let Some(fill) = brush.resolve(node.fill, f64::from(node.fill_opacity) * alpha)? {
                emit(
                    PathStyle::Fill {
                        even_odd: node.is_even_odd,
                    },
                    fill,
                );
            }
            if node.is_stroked()
                && let Some(stroke) =
                    brush.resolve(node.stroke, f64::from(node.stroke_opacity) * alpha)?
            {
                let scale = transform.magnitude();
                let dash = TableRange {
                    start: result.dashes.len() as u32,
                    count: node.dash_count as u32,
                };
                let lengths = source
                    .dashes
                    .range(node.dash_start as usize, dash.count as usize)
                    .ok_or(Error::Index)?;
                result
                    .dashes
                    .extend(lengths.map(|v| (f64::from(v) * scale) as f32));
                emit(
                    PathStyle::Stroke {
                        width: (f64::from(node.stroke_width) * scale) as f32,
                        miter: node.miter,
                        cap: node.cap.into(),
                        join: node.join.into(),
                        dash,
                    },
                    stroke,
                );
            }
            Self::close_groups(&mut result.commands, groups)?;
        }
        result.list().validate()?;
        Ok(result)
    }

    fn close_groups(commands: &mut [Command], groups: [Option<usize>; 2]) -> Result<(), Error> {
        for index in groups.into_iter().flatten() {
            let count = commands.len() - index - 1;
            let Command::Group { children, .. } = &mut commands[index] else {
                return Err(Error::Group);
            };
            *children = count as u32;
        }
        Ok(())
    }

    pub fn list(&self) -> DisplayList<'_> {
        DisplayList {
            verbs: self.verbs,
            coordinates: &self.coordinates,
            dashes: &self.dashes,
            stops: &self.stops,
            layers: &self.layers,
            paths: &self.paths,
            commands: &self.commands,
            ..Default::default()
        }
    }
}
pub use crate::extent::path_bounds;
