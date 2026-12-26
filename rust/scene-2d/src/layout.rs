use loom_game::{Cell, Frame, MAX_CELLS, MAX_SIDE, Tilemap};

pub const CHUNK: i64 = 16;
pub type Point = [f64; 2];
pub type Rect = [f64; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub origin: Point,
    pub scale: f32,
    width: i64,
    height: i64,
    tile: [i64; 2],
}

impl Layout {
    pub fn new(map: &Tilemap, origin: Point, scale: f32) -> Option<Self> {
        let side = 1..=MAX_SIDE as i64;
        if !side.contains(&map.width)
            || !side.contains(&map.height)
            || map.width * map.height > MAX_CELLS as i64
            || map.tile_width <= 0
            || map.tile_height <= 0
        {
            return None;
        }
        Some(Self {
            origin,
            scale,
            width: map.width,
            height: map.height,
            tile: [map.tile_width, map.tile_height],
        })
    }
    pub fn columns(self) -> usize {
        (self.width as usize).div_ceil(CHUNK as usize)
    }
    pub fn rows(self) -> usize {
        (self.height as usize).div_ceil(CHUNK as usize)
    }
    pub(crate) fn span(self, n: [i64; 2]) -> Point {
        std::array::from_fn(|i| (self.tile[i].saturating_mul(n[i]) as f32 * self.scale) as f64)
    }
    pub fn size(self) -> Point {
        self.span([self.width, self.height])
    }
    pub fn chunk_size(self) -> Point {
        self.span([CHUNK; 2])
    }
    pub fn chunks(self, [x, y, w, h]: Rect) -> Option<[i32; 4]> {
        fn axis(x: f64, w: f64, origin: f64, size: f64, count: usize) -> Option<(i32, i32)> {
            if !(size.is_finite() && size > 0.0) {
                return None;
            }
            let start = x - origin;
            let low = if w < 0. { start + w } else { start } - size * 0.5;
            let high = low + (w.abs() + size);
            if !low.is_finite() || !high.is_finite() {
                return None;
            }
            let first = (low.min(high) / size).floor().clamp(0.0, count as f64);
            let last = (low.max(high) / size)
                .floor()
                .clamp(-1.0, count as f64 - 1.0);
            Some((first as i32, last as i32))
        }
        let [cw, ch] = self.chunk_size();
        let (l, r) = axis(x, w, self.origin[0], cw, self.columns())?;
        let (t, b) = axis(y, h, self.origin[1], ch, self.rows())?;
        Some([l, t, r, b])
    }
    pub fn chunk_frame(self, x: usize, y: usize) -> Rect {
        let [w, h] = self.chunk_size();
        [x as f64 * w, y as f64 * h, w, h]
    }
    pub fn chunk(self, [x, y]: Cell) -> Option<usize> {
        if !(0..self.width).contains(&(x as i64)) || !(0..self.height).contains(&(y as i64)) {
            return None;
        }
        Some(y as usize / CHUNK as usize * self.columns() + x as usize / CHUNK as usize)
    }
    pub fn cell(self, p: Point) -> Option<Cell> {
        let size = self.span([1; 2]);
        let xy: [f64; 2] = std::array::from_fn(|i| ((p[i] - self.origin[i]) / size[i]).floor());
        xy.iter()
            .all(|x| x.abs() < 1e6)
            .then(|| xy.map(|x| x as i32))
    }
    pub fn tile(self, p: Point) -> Option<Cell> {
        self.cell(p).filter(|c| self.chunk(*c).is_some())
    }
    pub fn center(self, c: Cell) -> Point {
        let size = self.span([1; 2]);
        std::array::from_fn(|i| self.origin[i] + (c[i] as f64 + 0.5) * size[i])
    }
}

pub fn layer_index(map: &Tilemap, name: Option<&str>) -> Option<usize> {
    match name {
        Some(n) => map
            .layers
            .iter()
            .position(|l| loom_strings::equal(&l.name, n)),
        None => map
            .layers
            .iter()
            .position(|l| l.collides)
            .or_else(|| (!map.layers.is_empty()).then_some(0)),
    }
}

pub fn contains(r: Frame, w: i64, h: i64) -> bool {
    r.x >= 0
        && r.y >= 0
        && r.width > 0
        && r.height > 0
        && r.width <= w
        && r.height <= h
        && r.x <= w - r.width
        && r.y <= h - r.height
}

pub fn unit_rect(r: Frame, w: i64, h: i64) -> Option<Rect> {
    contains(r, w, h).then(|| {
        [
            r.x as f64 / w as f64,
            r.y as f64 / h as f64,
            r.width as f64 / w as f64,
            r.height as f64 / h as f64,
        ]
    })
}
