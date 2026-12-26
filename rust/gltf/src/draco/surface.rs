use super::*;

pub(super) struct Surface {
    pub t: Arc<Corners>,
    pub split: bool,
    pub corners: Vec<u32>,
    entries: Vec<u32>,
}
impl Surface {
    pub fn entry(&self, c: u32) -> usize {
        self.entries[self.t.vertex(c)] as usize
    }
    fn visit(&mut self, c: u32) -> bool {
        let v = self.t.vertex(c);
        if self.entries[v] != NONE {
            return false;
        }
        self.entries[v] = self.corners.len() as u32;
        self.corners.push(c);
        true
    }
    pub fn new(t: Arc<Corners>, by_degree: bool, split: bool) -> Self {
        let mut seen = vec![false; t.vertices.len() / 3];
        let mut degrees = vec![false; t.first.len()];
        let mut s = Self {
            split,
            entries: vec![NONE; t.first.len()],
            corners: Vec::with_capacity(t.first.len()),
            t,
        };
        let mut stacks = [Vec::new(), Vec::new(), Vec::new()];
        for face in 0..seen.len() {
            if seen[face] {
                continue;
            }
            let start = (face * 3) as u32;
            s.visit(next(start));
            s.visit(prev(start));
            if by_degree {
                s.visit(start);
            }
            stacks[0].push(start);
            let mut best = 0;
            while let Some(mut c) = (best..3).find_map(|k| stacks[k].pop().inspect(|_| best = k)) {
                while !visited(&seen, c) {
                    seen[c as usize / 3] = true;
                    let r = s.t.opposite(next(c));
                    let l = s.t.opposite(prev(c));
                    let fresh = s.visit(c);
                    if !by_degree {
                        if fresh && !s.t.open(c) {
                            c = r;
                            continue;
                        }
                        if visited(&seen, r) {
                            c = l
                        } else {
                            if !visited(&seen, l) {
                                stacks[0].push(l)
                            }
                            c = r
                        }
                        continue;
                    }
                    let mut priority = |corner| {
                        let v = s.t.vertex(corner);
                        if s.entries[v] != NONE {
                            0
                        } else if degrees[v] {
                            1
                        } else {
                            degrees[v] = true;
                            2
                        }
                    };
                    let done = visited(&seen, r);
                    if !visited(&seen, l) {
                        let p = priority(l);
                        if done && p <= best {
                            c = l;
                            continue;
                        }
                        stacks[p].push(l);
                        best = best.min(p)
                    }
                    if done {
                        break;
                    }
                    let p = priority(r);
                    if p <= best {
                        c = r;
                        continue;
                    }
                    stacks[p].push(r);
                    break;
                }
            }
        }
        s
    }
}
fn visited(seen: &[bool], c: u32) -> bool {
    c == NONE || seen[c as usize / 3]
}
