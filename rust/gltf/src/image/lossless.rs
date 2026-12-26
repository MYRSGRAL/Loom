use super::huffman::*;
const NEAR: [usize; 120] = [
    24, 7, 23, 25, 40, 6, 39, 41, 22, 26, 38, 42, 56, 5, 55, 57, 21, 27, 54, 58, 37, 43, 72, 4, 71,
    73, 20, 28, 53, 59, 70, 74, 36, 44, 88, 69, 75, 52, 60, 3, 87, 89, 19, 29, 86, 90, 35, 45, 68,
    76, 85, 91, 51, 61, 104, 2, 103, 105, 18, 30, 102, 106, 34, 46, 84, 92, 67, 77, 101, 107, 50,
    62, 120, 1, 119, 121, 83, 93, 17, 31, 100, 108, 66, 78, 118, 122, 33, 47, 117, 123, 49, 63, 99,
    109, 82, 94, 0, 116, 124, 65, 79, 16, 32, 98, 110, 48, 115, 125, 81, 95, 64, 114, 126, 97, 111,
    80, 113, 127, 96, 112,
];
enum Transform {
    Predict(usize, Vec<u32>),
    Cross(usize, Vec<u32>),
    Green,
    Palette(usize, usize, Vec<u32>),
}
fn add(x: u32, y: u32) -> u32 {
    let a = 0x00ff00ff;
    (x & a).wrapping_add(y & a) & a | (x & !a).wrapping_add(y & !a) & !a
}
fn avg(x: u32, y: u32) -> u32 {
    (x & y) + (((x ^ y) & 0xfefefefe) >> 1)
}
fn predict(mode: u32, l: u32, t: u32, c: u32, r: u32) -> u32 {
    match mode {
        1 => l,
        2 => t,
        3 => r,
        4 => c,
        5 => avg(avg(l, r), t),
        6 => avg(l, c),
        7 => avg(l, t),
        8 => avg(c, t),
        9 => avg(t, r),
        10 => avg(avg(l, c), avg(t, r)),
        11 => {
            let dist = |x: u32| {
                x.to_le_bytes()
                    .into_iter()
                    .zip(c.to_le_bytes())
                    .map(|(v, b)| u16::from(v.abs_diff(b)))
                    .sum::<u16>()
            };
            if dist(l) <= dist(t) { t } else { l }
        }
        12 | 13 => {
            let channel = |v: u32| v.to_le_bytes().map(i16::from);
            let [a, b, d] = [l, t, c].map(channel);
            u32::from_le_bytes(std::array::from_fn(|i| {
                let m = (a[i] + b[i]) / 2;
                let value = if mode == 12 {
                    a[i] + b[i] - d[i]
                } else {
                    m + (m - d[i]) / 2
                };
                value.clamp(0, 255) as u8
            }))
        }
        _ => 0xff000000,
    }
}
fn code(r: &mut Bits<'_>, count: usize, buffer: &mut [usize]) -> Option<Code> {
    let simple = r.bits(1)? != 0;
    buffer[..count.max(256)].fill(0);
    if simple {
        let two = r.bits(1)? != 0;
        let width = if r.bits(1)? == 1 { 8 } else { 1 };
        let first = r.bits(width)?;
        if !two {
            return (first < count).then(|| Code::only(first));
        }
        buffer[first] = 1;
        buffer[r.bits(8)?] = 1
    } else {
        let mut sizes = [0; 19];
        for &i in &[
            17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
        ][..4 + r.bits(4)?]
        {
            sizes[i] = r.bits(3)?
        }
        let order = Code::from_lengths(&sizes, false)?;
        let mut left = count;
        if r.bits(1)? != 0 {
            let n = 2 + 2 * r.bits(3)?;
            left = 2 + r.bits(n as u32)?;
            if left > count {
                return None;
            }
        }
        let mut i = 0;
        let mut previous = 8;
        while i < count && left > 0 {
            left -= 1;
            let len = order.read(r)?;
            if len < 16 {
                buffer[i] = len;
                if len != 0 {
                    previous = len
                }
                i += 1;
            } else {
                let times = match len {
                    16 => 3 + r.bits(2)?,
                    17 => 3 + r.bits(3)?,
                    _ => 11 + r.bits(7)?,
                };
                if i + times > count {
                    return None;
                }
                if len == 16 {
                    buffer[i..i + times].fill(previous)
                }
                i += times
            }
        }
    }
    Code::from_lengths(&buffer[..count], false)
}
fn span(s: usize, r: &mut Bits<'_>) -> Option<usize> {
    if s < 4 {
        return Some(s + 1);
    }
    let n = (s - 2) >> 1;
    Some(((2 + (s & 1)) << n) + r.bits(n as u32)? + 1)
}
fn grid(n: usize, b: usize) -> usize {
    n.div_ceil(1 << b)
}
struct Group {
    codes: [Code; 5],
    fixed: Option<u32>,
}
fn image(r: &mut Bits<'_>, w: usize, h: usize, main: bool) -> Option<Vec<u32>> {
    let mut shift = 0;
    let mut cache = Vec::new();
    if r.bits(1)? != 0 {
        let bits = r.bits(4)?;
        if !(1..=11).contains(&bits) {
            return None;
        }
        shift = 32 - bits;
        cache.resize(1 << bits, 0)
    }
    let mut size = 0;
    let mut tiles = Vec::new();
    if main && r.bits(1)? == 1 {
        size = r.bits(3)? + 2;
        tiles = image(r, grid(w, size), grid(h, size), false)?;
        for v in &mut tiles {
            *v = (*v >> 8) & 65535
        }
    }
    let count = 1 + tiles.iter().copied().max().unwrap_or(0) as usize;
    let mut lookup = vec![usize::MAX; count];
    if tiles.is_empty() {
        lookup[0] = 0
    }
    for &v in &tiles {
        lookup[v as usize] = 0
    }
    let mut groups = Vec::new();
    let mut room = 1usize << 24;
    let mut scratch = vec![0; 280 + cache.len()];
    for index in &mut lookup {
        let mut read = |n| code(r, n, &mut scratch);
        let codes = [
            read(280 + cache.len())?,
            read(256)?,
            read(256)?,
            read(256)?,
            read(40)?,
        ];
        if *index == usize::MAX {
            continue;
        }
        for c in &codes {
            room = room.checked_sub(c.entries())?
        }
        let fixed = match (codes[1].single(), codes[2].single(), codes[3].single()) {
            (Some(a), Some(b), Some(c)) => Some((c << 24 | a << 16 | b) as u32),
            _ => None,
        };
        *index = groups.len();
        groups.push(Group { codes, fixed })
    }
    let count = w.checked_mul(h)?;
    let mut out = Vec::<u32>::with_capacity(count);
    let cols = grid(w, size);
    while out.len() < count {
        let pos = out.len();
        let id = if tiles.is_empty() {
            0
        } else {
            lookup[tiles[((pos / w) >> size) * cols + ((pos % w) >> size)] as usize]
        };
        let group = &groups[id];
        let [g, a, b, c, d] = &group.codes;
        let symbol = g.read(r)?;
        if (256..280).contains(&symbol) {
            let len = span(symbol - 256, r)?;
            let distance = span(d.read(r)?, r)?;
            let distance = if distance <= 120 {
                let near = NEAR[distance - 1];
                ((near >> 4) * w + 8).saturating_sub(near & 15).max(1)
            } else {
                distance - 120
            };
            if distance > pos || len > count - pos {
                return None;
            }
            for _ in 0..len {
                out.push(out[out.len() - distance])
            }
        } else if symbol < 256 {
            let color = if let Some(fixed) = group.fixed {
                fixed
            } else {
                (a.read(r)? << 16 | b.read(r)? | c.read(r)? << 24) as u32
            };
            out.push(color | ((symbol as u32) << 8));
        } else {
            out.push(*cache.get(symbol - 280)?)
        }
        if !cache.is_empty() {
            for &color in &out[pos..] {
                cache[(color.wrapping_mul(0x1e35a7bd) >> shift) as usize] = color
            }
        }
    }
    Some(out)
}
pub(super) fn pixels(r: &mut Bits<'_>, mut w: usize, h: usize) -> Option<Vec<u32>> {
    let mut transforms = Vec::new();
    let mut seen = [false; 4];
    while r.bits(1)? == 1 {
        let kind = r.bits(2)?;
        if std::mem::replace(&mut seen[kind], true) {
            return None;
        }
        transforms.push(match kind {
            0 | 1 => {
                let b = r.bits(3)? + 2;
                let tile = image(r, grid(w, b), grid(h, b), false)?;
                if kind == 0 {
                    Transform::Predict(b, tile)
                } else {
                    Transform::Cross(b, tile)
                }
            }
            2 => Transform::Green,
            _ => {
                let count = 1 + r.bits(8)?;
                let b = match count {
                    1..=2 => 3,
                    3..=4 => 2,
                    5..=16 => 1,
                    _ => 0,
                };
                let mut palette = image(r, count, 1, false)?;
                for i in 1..count {
                    palette[i] = add(palette[i], palette[i - 1])
                }
                palette.resize(1 << (8 >> b), 0);
                let orig = w;
                w = grid(w, b);
                Transform::Palette(orig, b, palette)
            }
        })
    }
    let mut v = image(r, w, h, true)?;
    for t in transforms.into_iter().rev() {
        match t {
            Transform::Green => {
                for p in &mut v {
                    let g = *p >> 8 & 255;
                    *p = add(*p, (g << 16) | g)
                }
            }
            Transform::Palette(width, b, colors) => {
                if b == 0 {
                    for p in &mut v {
                        *p = colors[(*p as usize >> 8) & 255]
                    }
                } else {
                    let step = 8 >> b;
                    let mut pixels = Vec::with_capacity(width * h);
                    for row in v.chunks_exact(w) {
                        for x in 0..width {
                            let shift = 8 + step * (x % (1 << b));
                            pixels.push(colors[(row[x >> b] as usize >> shift) & ((1 << step) - 1)])
                        }
                    }
                    v = pixels;
                }
                w = width;
            }
            Transform::Cross(b, tiles) => {
                let cols = grid(w, b);
                let share = |a: u32, c: u32| ((a as i8 as i32) * (c as i8 as i32) >> 5) as u32;
                for (y, row) in v.chunks_exact_mut(w).enumerate() {
                    for (x, p) in row.iter_mut().enumerate() {
                        let factor = tiles[(y >> b) * cols + (x >> b)];
                        let green = *p >> 8;
                        let red = (*p >> 16).wrapping_add(share(factor, green)) & 255;
                        let blue = p
                            .wrapping_add(share(factor >> 8, green))
                            .wrapping_add(share(factor >> 16, red))
                            & 255;
                        *p = *p & 0xff00ff00 | red << 16 | blue
                    }
                }
            }
            Transform::Predict(b, modes) => {
                let cols = grid(w, b);
                v[0] = add(v[0], 0xff000000);
                for i in 1..w {
                    v[i] = add(v[i], v[i - 1])
                }
                for y in 1..h {
                    let start = y * w;
                    v[start] = add(v[start], v[start - w]);
                    for x in 1..w {
                        let i = start + x;
                        let mode = (modes[(y >> b) * cols + (x >> b)] >> 8) & 15;
                        v[i] = add(
                            v[i],
                            predict(mode, v[i - 1], v[i - w], v[i - w - 1], v[i - w + 1]),
                        )
                    }
                }
            }
        }
    }
    Some(v)
}
