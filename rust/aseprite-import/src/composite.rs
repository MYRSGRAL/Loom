use crate::{Cel, Document, Layer, Result, blend::over};

#[derive(Default)]
struct Node {
    shown: bool,
    picture: bool,
    parent: Option<usize>,
    children: Vec<usize>,
}
struct Tree {
    roots: Vec<usize>,
    nodes: Vec<Node>,
}

impl Tree {
    fn new(doc: &Document<'_>) -> Self {
        let mut parents: Vec<usize> = Vec::new();
        let mut nodes: Vec<Node> = Vec::with_capacity(doc.layers.len());
        let mut roots = Vec::new();
        for (i, layer) in doc.layers.iter().enumerate() {
            parents.truncate(layer.level as usize);
            let shown = layer.visible && parents.last().is_none_or(|&p| nodes[p].shown);
            let parent = if doc.groups {
                parents
                    .iter()
                    .rev()
                    .copied()
                    .find(|&p| doc.layers[p].kind == 1)
            } else {
                None
            };
            if let Some(p) = parent {
                nodes[p].children.push(i)
            } else {
                roots.push(i)
            }
            nodes.push(Node {
                shown,
                parent,
                ..Default::default()
            });
            parents.push(i);
        }
        for (i, layer) in doc.layers.iter().enumerate().rev() {
            if layer.kind == 1 {
                nodes[i].picture = layer.opacity != 255
                    || layer.blend != 0
                    || nodes[i].children.iter().any(|&j| {
                        if doc.layers[j].kind == 1 {
                            nodes[j].picture
                        } else {
                            doc.layers[j].blend != 0
                        }
                    });
            }
        }
        Self { roots, nodes }
    }
}

#[derive(Clone, Copy)]
struct Draw<'a> {
    cel: &'a Cel<'a>,
    source: &'a Cel<'a>,
}

struct Compositor<'a> {
    doc: &'a Document<'a>,
    tree: Tree,
    layers: Vec<Vec<Draw<'a>>>,
    active: Vec<bool>,
}
impl<'a> Compositor<'a> {
    fn draw(&self, draw: Draw<'_>, layer: &Layer<'_>, mode: u16, canvas: &mut [u32]) {
        let Draw { cel, source } = draw;
        let ox = i32::from(cel.x);
        let oy = i32::from(cel.y);
        let left = (-ox).max(0);
        let right = (self.doc.width as i32 - ox).min(source.width as i32);
        let top = (-oy).max(0);
        let bottom = (self.doc.height as i32 - oy).min(source.height as i32);
        if left >= right || top >= bottom {
            return;
        }
        let opacity = cel.opacity as f32 / 255.0 * layer.opacity as f32 / 255.0;
        let bytes = &source.pixels;
        let columns = (right - left) as usize;
        for y in top..bottom {
            let from = y as usize * source.width + left as usize;
            let to = (oy + y) as usize * self.doc.width + (ox + left) as usize;
            if self.doc.depth == 32 && mode == 0 && opacity == 1.0 {
                let rgba = bytes[from * 4..(from + columns) * 4].as_chunks::<4>().0;
                for (dst, &pixel) in canvas[to..to + columns].iter_mut().zip(rgba) {
                    if pixel[3] == 255 {
                        *dst = u32::from_be_bytes(pixel);
                    } else if pixel[3] != 0 {
                        *dst = over(u32::from_be_bytes(pixel), *dst, 1.0, 0)
                    }
                }
                continue;
            }
            for (i, dst) in canvas[to..to + columns].iter_mut().enumerate() {
                let index = from + i;
                let color = match self.doc.depth {
                    32 => {
                        let base = index * 4;
                        u32::from_be_bytes([
                            bytes[base],
                            bytes[base + 1],
                            bytes[base + 2],
                            bytes[base + 3],
                        ])
                    }
                    16 => {
                        let gray = bytes[index * 2];
                        u32::from_be_bytes([gray, gray, gray, bytes[index * 2 + 1]])
                    }
                    _ => {
                        let key = bytes[index];
                        if !layer.background && Some(key) == self.doc.transparent {
                            continue;
                        }
                        self.doc.palette.get(key as usize).copied().unwrap_or(0)
                    }
                };
                *dst = over(color, *dst, opacity, mode);
            }
        }
    }
    fn compose(&self, siblings: &[usize], canvas: &mut [u32]) -> Result<()> {
        let mut items = Vec::with_capacity(siblings.len());
        let mut needs_sort = false;
        for (order, &index) in siblings.iter().enumerate() {
            if !self.active[index] {
                continue;
            }
            if self.tree.nodes[index].children.is_empty() {
                for &draw in &self.layers[index] {
                    let z = draw.cel.z;
                    needs_sort |= z != 0;
                    items.push((order as i32 + i32::from(z), z, index, Some(draw)));
                }
            } else {
                items.push((order as i32, 0, index, None));
            }
        }
        if needs_sort {
            items.sort_by_key(|item| (item.0, item.1))
        }
        for (_, _, index, draw) in items {
            let layer = &self.doc.layers[index];
            let mode = match layer.blend {
                12..=15 if self.doc.depth == 16 => 0,
                0..=18 => layer.blend,
                _ => {
                    return Err(format!(
                        "aseprite layer {} has blend mode {}, which this reader doesn't know",
                        layer.name, layer.blend
                    ));
                }
            };
            if let Some(draw) = draw {
                if self.doc.depth == 8 && self.doc.palette.is_empty() {
                    return Err("aseprite indexed sprite is missing its palette chunk".into());
                }
                self.draw(draw, layer, mode, canvas);
            } else {
                let node = &self.tree.nodes[index];
                if !node.picture {
                    self.compose(&node.children, canvas)?;
                } else {
                    let mut picture = vec![0; canvas.len()];
                    self.compose(&node.children, &mut picture)?;
                    let opacity = layer.opacity as f32 / 255.0;
                    for (dst, color) in canvas.iter_mut().zip(picture) {
                        *dst = over(color, *dst, opacity, mode);
                    }
                }
            }
        }
        Ok(())
    }
}
impl Document<'_> {
    fn source<'b>(&'b self, cel: &'b Cel<'_>) -> Option<&'b Cel<'b>> {
        match cel.linked {
            Some(index) => self.frames[index]
                .cels
                .iter()
                .find(|p| p.layer == cel.layer),
            None => Some(cel),
        }
    }
    pub fn compose_frames(&self, mut visit: impl FnMut(usize, &[u32])) -> Result<()> {
        let cells = self.width * self.height;
        if cells
            .checked_mul(self.frames.len())
            .is_none_or(|n| n > 1 << 26)
        {
            return Err("aseprite frames composite to more than 256 MB".into());
        }
        let tree = Tree::new(self);
        let mut budget = 1usize << 26;
        let mut counted = vec![false; self.layers.len()];
        const DRAW_LIMIT: &str = "aseprite cels cover more than 67108864 pixels in total";
        for frame in &self.frames {
            counted.fill(false);
            for cel in &frame.cels {
                if !tree.nodes[cel.layer].shown {
                    continue;
                }
                let Some(source) = self.source(cel) else {
                    continue;
                };
                budget = budget
                    .checked_sub(source.width * source.height)
                    .ok_or(DRAW_LIMIT)?;
                let mut parent = tree.nodes[cel.layer].parent;
                while let Some(i) = parent {
                    if counted[i] {
                        break;
                    }
                    counted[i] = true;
                    if tree.nodes[i].picture {
                        budget = budget.checked_sub(cells).ok_or(DRAW_LIMIT)?
                    }
                    parent = tree.nodes[i].parent;
                }
            }
        }
        let mut state = Compositor {
            doc: self,
            tree,
            layers: vec![Vec::new(); self.layers.len()],
            active: vec![false; self.layers.len()],
        };
        let mut canvas = vec![0; cells];
        for (i, frame) in self.frames.iter().enumerate() {
            if i > 0 {
                canvas.fill(0);
                state.active.fill(false);
                for layer in &mut state.layers {
                    layer.clear()
                }
            }
            for cel in &frame.cels {
                if !state.tree.nodes[cel.layer].shown {
                    continue;
                }
                let Some(source) = self.source(cel) else {
                    continue;
                };
                state.layers[cel.layer].push(Draw { cel, source });
                let mut node = Some(cel.layer);
                while let Some(n) = node {
                    if state.active[n] {
                        break;
                    }
                    state.active[n] = true;
                    node = state.tree.nodes[n].parent;
                }
            }
            state.compose(&state.tree.roots, &mut canvas)?;
            visit(i, &canvas);
        }
        Ok(())
    }
}
