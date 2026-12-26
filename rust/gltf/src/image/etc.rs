use super::{huffman::*, *};
fn table(r: &mut Bits<'_>) -> Option<Code> {
    let order = [
        17, 18, 19, 20, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15, 16,
    ];
    let count = r.bits(14)?;
    if count == 0 {
        return Code::from_lengths(&[], true);
    }
    let used = r.bits(5)?;
    if used == 0 {
        return None;
    }
    let mut sizes = [0; 21];
    for &symbol in order.get(..used)? {
        sizes[symbol] = r.bits(3)?
    }
    let code = Code::from_lengths(&sizes, true)?;
    let mut lengths = Vec::with_capacity(count);
    while lengths.len() < count {
        let (len, n) = match code.read(r)? {
            17 => (0, 3 + r.bits(3)?),
            18 => (0, 11 + r.bits(7)?),
            k @ (19 | 20) => (
                *lengths.last().filter(|&&n| n != 0)?,
                if k == 19 {
                    3 + r.bits(2)?
                } else {
                    7 + r.bits(7)?
                },
            ),
            n => (n, 1),
        };
        if n > count - lengths.len() {
            return None;
        }
        lengths.resize(lengths.len() + n, len)
    }
    Code::from_lengths(&lengths, true)
}
type Palette = [[u8; 4]; 4];
fn palettes(bytes: &[u8], count: usize) -> Option<Vec<Palette>> {
    const STEPS: [[i16; 4]; 8] = [
        [-8, -2, 2, 8],
        [-17, -5, 5, 17],
        [-29, -9, 9, 29],
        [-42, -13, 13, 42],
        [-60, -18, 18, 60],
        [-80, -24, 24, 80],
        [-106, -33, 33, 106],
        [-183, -47, 47, 183],
    ];
    if count == 0 {
        return None;
    }
    let r = &mut Bits::new(bytes);
    let codes = [table(r)?, table(r)?, table(r)?];
    let strength = table(r)?;
    let gray = r.bits(1)? != 0;
    let mut out = Vec::with_capacity(count);
    let mut step = 0;
    let mut rgb = [16; 3];
    for _ in 0..count {
        step = (step + strength.read(r)?) & 7;
        for v in &mut rgb[..if gray { 1 } else { 3 }] {
            let index = if *v < 10 {
                0
            } else if *v < 22 {
                1
            } else {
                2
            };
            *v = (*v + codes[index].read(r)?) & 31;
        }
        if gray {
            rgb = [rgb[0]; 3]
        }
        out.push(STEPS[step].map(|d| {
            let [r, g, b] = rgb.map(|n| ((((n << 3) | (n >> 2)) as i16 + d).clamp(0, 255)) as u8);
            [r, g, b, 255]
        }))
    }
    Some(out)
}
fn masks(bytes: &[u8], count: usize) -> Option<Vec<u32>> {
    let r = &mut Bits::new(bytes);
    if count == 0 || r.bits(2)? != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    if r.bits(1)? == 1 {
        for _ in 0..count {
            out.push(r.bits(32)? as u32)
        }
    } else {
        let code = table(r)?;
        let mut prev = r.bits(32)? as u32;
        out.push(prev);
        for _ in 1..count {
            for i in 0..4 {
                prev ^= ((code.read(r)? & 255) as u32) << (8 * i)
            }
            out.push(prev)
        }
    }
    Some(out)
}
struct Tables {
    prediction: Code,
    step: Code,
    selector: Code,
    run: Code,
    palettes: Vec<Palette>,
    masks: Vec<u32>,
}
struct Slice<'a> {
    r: Bits<'a>,
    above: Vec<usize>,
    predictions: Vec<u8>,
    recent: Vec<usize>,
    rover: usize,
    prediction: usize,
    prediction_run: usize,
    run: usize,
    endpoint: usize,
    corner: usize,
    bits: usize,
}
impl<'a> Slice<'a> {
    fn new(data: &'a [u8], columns: usize, recent: usize) -> Option<Self> {
        if data.is_empty() {
            return None;
        }
        Some(Self {
            r: Bits::new(data),
            above: vec![0; columns],
            predictions: vec![0; columns.div_ceil(2)],
            recent: vec![0; recent],
            rover: recent / 2,
            prediction: 0,
            prediction_run: 0,
            run: 0,
            endpoint: 0,
            corner: 0,
            bits: 0,
        })
    }
    fn number(&mut self, n: u32) -> Option<usize> {
        let mut value = 0;
        for shift in (0..32).step_by(n as usize) {
            let part = self.r.bits(n + 1)?;
            value |= (part & ((1 << n) - 1)) << shift;
            if part >> n == 0 {
                break;
            }
        }
        Some(value)
    }
    fn selector(&mut self, t: &Tables) -> Option<usize> {
        let count = t.masks.len();
        let mut symbol = count;
        if self.run > 0 {
            self.run -= 1
        } else {
            symbol = t.selector.read(&mut self.r)?;
            if symbol == count + self.recent.len() {
                let len = t.run.read(&mut self.r)?;
                self.run = 2 + if len == 63 { self.number(7)? } else { len };
                symbol = count;
            }
        }
        if symbol < count {
            if !self.recent.is_empty() {
                self.recent[self.rover] = symbol;
                self.rover += 1;
                if self.rover == self.recent.len() {
                    self.rover /= 2
                }
            }
            return Some(symbol);
        }
        let i = symbol - count;
        let v = *self.recent.get(i)?;
        self.recent.swap(i / 2, i);
        Some(v)
    }
    fn block(&mut self, t: &Tables, x: usize, y: usize) -> Option<Block> {
        if x % 2 == 0 {
            if y % 2 == 0 {
                if self.prediction_run > 0 {
                    self.prediction_run -= 1
                } else {
                    let symbol = t.prediction.read(&mut self.r)?;
                    if symbol == 256 {
                        self.prediction_run = self.number(4)? + 2
                    } else {
                        self.prediction = symbol
                    }
                }
                self.bits = self.prediction;
                self.predictions[x / 2] = (self.bits >> 4) as u8;
            } else {
                self.bits = self.predictions[x / 2] as usize
            }
        }
        let top = self.above[x];
        match self.bits & 3 {
            0 if x > 0 => {}
            1 if y > 0 => self.endpoint = top,
            2 if y > 0 && x > 0 => self.endpoint = self.corner,
            3 => {
                self.endpoint += t.step.read(&mut self.r)?;
                if self.endpoint >= t.palettes.len() {
                    self.endpoint -= t.palettes.len()
                }
            }
            _ => return None,
        }
        self.bits >>= 2;
        self.corner = top;
        self.above[x] = self.endpoint;
        let palette = t.palettes.get(self.endpoint)?;
        let mask = *t.masks.get(self.selector(t)?)?;
        Some(std::array::from_fn(|i| {
            palette[((mask >> (i * 2)) & 3) as usize]
        }))
    }
}
pub(super) struct Decoder<'a> {
    tables: Tables,
    color: Slice<'a>,
    alpha: Option<Slice<'a>>,
    column: usize,
    row: usize,
}
impl<'a> Decoder<'a> {
    pub fn new(
        shared: &[u8],
        level: &'a [u8],
        image: usize,
        images: usize,
        alpha: bool,
        columns: usize,
    ) -> Option<Self> {
        let start = 20 + images * 20;
        if word(shared, 16)? != 0 || word(shared, 20 + image * 20)? != 0 {
            return None;
        }
        let selectors = start + word(shared, 4)?;
        let tables = selectors + word(shared, 8)?;
        if tables + word(shared, 12)? != shared.len() {
            return None;
        }
        let half = |i: usize| Some(u16::from_le_bytes(*shared.get(i..)?.first_chunk()?) as usize);
        let palettes = palettes(shared.get(start..selectors)?, half(0)?)?;
        let masks = masks(shared.get(selectors..tables)?, half(2)?)?;
        let r = &mut Bits::new(&shared[tables..]);
        let tables = Tables {
            palettes,
            masks,
            prediction: table(r)?,
            step: table(r)?,
            selector: table(r)?,
            run: table(r)?,
        };
        let recent = r.bits(13)?;
        let slice = |offset: usize| {
            let at = 20 + image * 20 + offset;
            Slice::new(
                level
                    .get(word(shared, at)?..)?
                    .get(..word(shared, at + 4)?)?,
                columns,
                recent,
            )
        };
        Some(Self {
            tables,
            color: slice(4)?,
            alpha: if alpha { Some(slice(12)?) } else { None },
            column: 0,
            row: 0,
        })
    }
    pub fn next(&mut self) -> Option<Block> {
        let mut pixels = self.color.block(&self.tables, self.column, self.row)?;
        if let Some(alpha) = &mut self.alpha {
            let opacity = alpha.block(&self.tables, self.column, self.row)?;
            for (p, a) in pixels.iter_mut().zip(opacity) {
                p[3] = a[1]
            }
        }
        self.column += 1;
        if self.column == self.color.above.len() {
            self.row += 1;
            self.column = 0
        }
        Some(pixels)
    }
}
