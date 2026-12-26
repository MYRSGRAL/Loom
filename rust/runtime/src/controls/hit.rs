use super::Point;
use crate::model::{Frame, TableRange};

#[derive(Clone, Copy, Debug)]
pub struct ProjectivePose {
    pub center: Point,
    pub xx: f64,
    pub xy: f64,
    pub xw: f64,
    pub yx: f64,
    pub yy: f64,
    pub yw: f64,
    pub tx: f64,
    pub ty: f64,
    pub tw: f64,
}

impl ProjectivePose {
    fn unpose(self, p: Point, plugin: bool) -> Option<Point> {
        let center = self.center;
        if self.xw == 0. && self.yw == 0. && self.tw == 1. {
            if !plugin && self.xx == 1. && self.yy == 1. && self.xy == 0. && self.yx == 0. {
                return Some(Point {
                    x: p.x - self.tx,
                    y: p.y - self.ty,
                });
            }
            let det = self.xx * self.yy - self.xy * self.yx;
            if det == 0. || !det.is_finite() {
                return plugin.then_some(p);
            }
            let vx = p.x - center.x - self.tx;
            let vy = p.y - center.y - self.ty;
            let q = Point {
                x: center.x + (vx * self.yy - vy * self.yx) / det,
                y: center.y + (vy * self.xx - vx * self.xy) / det,
            };
            return (plugin || q.x.is_finite() && q.y.is_finite()).then_some(q);
        }
        let sx = p.x - center.x;
        let sy = p.y - center.y;
        let (a, b, c) = (
            self.xx - sx * self.xw,
            self.yx - sx * self.yw,
            sx * self.tw - self.tx,
        );
        let (d, e, f) = (
            self.xy - sy * self.xw,
            self.yy - sy * self.yw,
            sy * self.tw - self.ty,
        );
        let det = a * e - b * d;
        let outside = plugin.then_some(Point {
            x: -f64::MAX,
            y: -f64::MAX,
        });
        if det == 0. || !det.is_finite() {
            return outside;
        }
        let x = (c * e - b * f) / det;
        let y = (a * f - c * d) / det;
        if !(x * self.xw + y * self.yw + self.tw > 0. && x.is_finite() && y.is_finite()) {
            return outside;
        }
        Some(Point {
            x: center.x + x,
            y: center.y + y,
        })
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub struct HitNode {
    pub frame: Frame,
    pub parent: Option<u32>,
    pub content_pose: Option<u32>,
    pub children: TableRange,
    pub scroll_offset: Option<Point>,
    pub pose: Option<u32>,
    pub plugin_pose: bool,
    pub hidden: bool,
    pub transparent: bool,
    pub escapes_frame: bool,
    pub moved_child: bool,
    pub pinned_children: TableRange,
    pub lazy: Option<u32>,
    pub round_hit: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct HitEdge {
    pub child: u32,
    pub pinned_shift: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub instance: u32,
    pub point: Point,
}

#[derive(Clone, Copy, Debug)]
enum Visit {
    Enter(Hit, bool),
    Match(Hit),
    Children {
        parent: u32,
        sorted: bool,
        start: usize,
        end: usize,
        point: Point,
        careful: bool,
    },
}

#[derive(Default)]
pub struct HitWalk {
    stack: Vec<Visit>,
    ancestors: Vec<u32>,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct LazyHitRows {
    pub offsets: TableRange,
    pub grid_starts: Option<TableRange>,
    pub sorted_edges: TableRange,
    pub child_count: u32,
    pub row_count: u32,
    pub horizontal: bool,
    pub rtl: bool,
    pub width: f64,
    pub padding: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct RowEdge {
    pub row: u32,
    pub edge: HitEdge,
}

pub struct HitTree<'a> {
    pub nodes: &'a mut [HitNode],
    pub edges: &'a [HitEdge],
    pub poses: &'a [ProjectivePose],
    pub lazy: &'a [LazyHitRows],
    pub offsets: &'a [f64],
    pub grid_starts: &'a [u32],
    pub row_edges: &'a [RowEdge],
    pub content_poses: &'a [Affine],
}

impl LazyHitRows {
    fn window(self, tree: &HitTree<'_>, point: Point) -> Option<Option<TableRange>> {
        if self.child_count <= 8 || self.offsets.count != self.row_count || self.row_count == 0 {
            return Some(None);
        }
        let offsets = self.offsets.slice(tree.offsets)?;
        let coordinate = if self.horizontal && self.rtl {
            self.width - point.x
        } else if self.horizontal {
            point.x
        } else {
            point.y
        };
        let end = offsets.partition_point(|&v| v <= coordinate - self.padding);
        let start = if let Some(starts) = self.grid_starts {
            let starts = starts.slice(tree.grid_starts)?;
            let row = *starts.get(end.saturating_sub(1))? as usize;
            if row == 0 {
                0
            } else {
                *starts.get(row - 1)? as usize
            }
        } else {
            end.saturating_sub(2)
        };
        let upper = end.saturating_add(1).min(offsets.len());
        let rows = self.sorted_edges.slice(tree.row_edges)?;
        let a = rows.partition_point(|r| (r.row as usize) < start);
        let b = rows.partition_point(|r| (r.row as usize) < upper);
        Some(Some(TableRange {
            start: self.sorted_edges.start.checked_add(a as u32)?,
            count: u32::try_from(b.checked_sub(a)?).ok()?,
        }))
    }
}

impl HitWalk {
    pub fn first(
        &mut self,
        tree: &HitTree<'_>,
        root: u32,
        point: Point,
        mut accepts: impl FnMut(Hit) -> bool,
    ) -> Option<Hit> {
        self.stack.clear();
        self.stack.push(Visit::Enter(
            Hit {
                instance: root,
                point,
            },
            true,
        ));
        let mut budget = tree.nodes.len();
        while let Some(visit) = self.stack.pop() {
            let (hit, careful) = match visit {
                Visit::Match(hit) => {
                    if accepts(hit) {
                        return Some(hit);
                    }
                    continue;
                }
                Visit::Children {
                    parent,
                    sorted,
                    start,
                    end,
                    point,
                    careful,
                } => {
                    let edge_at = end.checked_sub(1)?;
                    let edge = if sorted {
                        tree.row_edges.get(edge_at)?.edge
                    } else {
                        *tree.edges.get(edge_at)?
                    };
                    if edge.child <= parent {
                        return None;
                    }
                    if end - 1 > start {
                        self.stack.push(Visit::Children {
                            parent,
                            sorted,
                            start,
                            end: end - 1,
                            point,
                            careful,
                        });
                    }
                    let local = if let Some(dy) = edge.pinned_shift {
                        Point {
                            x: point.x,
                            y: point.y - dy,
                        }
                    } else {
                        point
                    };
                    (
                        Hit {
                            instance: edge.child,
                            point: local,
                        },
                        careful,
                    )
                }
                Visit::Enter(hit, careful) => (hit, careful),
            };
            budget = budget.checked_sub(1)?;
            let node = tree.nodes.get(hit.instance as usize)?;
            if node.hidden {
                continue;
            }
            let mut p = hit.point;
            if let Some(i) = node.pose {
                if node.plugin_pose || careful && !node.transparent {
                    let Some(posed) = tree.poses.get(i as usize)?.unpose(p, node.plugin_pose)
                    else {
                        continue;
                    };
                    p = posed;
                }
            }
            if !node.transparent {
                let f = node.frame;
                let (left, right) = if f.width < 0. {
                    (f.x + f.width, f.x)
                } else {
                    (f.x, f.x + f.width)
                };
                let (top, bottom) = if f.height < 0. {
                    (f.y + f.height, f.y)
                } else {
                    (f.y, f.y + f.height)
                };
                let inside = p.x >= left && p.x < right && p.y >= top && p.y < bottom;
                if !inside && !(careful && node.escapes_frame) {
                    continue;
                }
                p = Point {
                    x: p.x - left,
                    y: p.y - top,
                };
                let shape = !node.round_hit || {
                    let r = f.width.min(f.height) / 2.;
                    let x = p.x - f.width / 2.;
                    let y = p.y - f.height / 2.;
                    x * x + y * y <= r * r
                };
                if inside && shape {
                    self.stack.push(Visit::Match(Hit { point: p, ..hit }));
                }
                if let Some(offset) = node.scroll_offset {
                    p.x += offset.x;
                    p.y += offset.y;
                }
            }
            if !node.transparent
                && let Some(i) = node.content_pose
            {
                p = tree.content_poses.get(i as usize)?.apply(p);
            }
            let careful = if node.transparent {
                careful
            } else {
                node.moved_child
            };
            let (range, sorted) = if let Some(lazy) =
                node.lazy.and_then(|i| tree.lazy.get(i as usize))
                && let Some(range) = lazy.window(tree, p)?
            {
                (range, true)
            } else {
                node.children.slice(tree.edges)?;
                (node.children, false)
            };
            for (children, sorted) in [(range, sorted), (node.pinned_children, false)] {
                if children.count == 0 {
                    continue;
                }
                let start = children.start as usize;
                let count = children.count as usize;
                if count > budget {
                    return None;
                }
                self.stack.push(Visit::Children {
                    parent: hit.instance,
                    sorted,
                    start,
                    end: start.checked_add(count)?,
                    point: p,
                    careful,
                });
            }
        }
        None
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}
impl Affine {
    fn apply(self, p: Point) -> Point {
        Point {
            x: self.a * p.x + self.c * p.y + self.tx,
            y: self.b * p.x + self.d * p.y + self.ty,
        }
    }
}

impl HitWalk {
    pub fn local_point(
        &mut self,
        tree: &HitTree<'_>,
        root: u32,
        instance: u32,
        mut p: Point,
    ) -> Option<Point> {
        self.ancestors.clear();
        let mut id = instance;
        loop {
            let node = tree.nodes.get(id as usize)?;
            if node.hidden {
                return None;
            }
            self.ancestors.push(id);
            if id == root {
                break;
            }
            id = node.parent.filter(|parent| *parent < id)?;
        }
        for &i in self.ancestors.iter().rev() {
            let node = tree.nodes.get(i as usize)?;
            if i != root {
                let parent = tree.nodes.get(node.parent? as usize)?;
                let edge = parent
                    .pinned_children
                    .slice(tree.edges)?
                    .iter()
                    .chain(parent.children.slice(tree.edges)?.iter())
                    .find(|e| e.child == i)?;
                if let Some(shift) = edge.pinned_shift {
                    p.y -= shift;
                }
            }
            if let Some(i) = node.pose
                && (node.plugin_pose || !node.transparent)
            {
                p = tree.poses.get(i as usize)?.unpose(p, node.plugin_pose)?;
            }
            if !node.transparent {
                let f = node.frame;
                p.x -= if f.width < 0. { f.x + f.width } else { f.x };
                p.y -= if f.height < 0. { f.y + f.height } else { f.y };
                if i != instance {
                    if let Some(offset) = node.scroll_offset {
                        p.x += offset.x;
                        p.y += offset.y;
                    }
                    if let Some(i) = node.content_pose {
                        p = tree.content_poses.get(i as usize)?.apply(p);
                    }
                }
            }
        }
        Some(p)
    }
}
