fn take<'a>(data: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, rest) = data.split_at_checked(n)?;
    *data = rest;
    Some(head)
}
fn byte(data: &mut &[u8]) -> Option<u8> {
    let (&v, rest) = data.split_first()?;
    *data = rest;
    Some(v)
}
fn number(data: &mut &[u8]) -> Option<u32> {
    let mut result = 0;
    for shift in (0..35).step_by(7) {
        let b = byte(data)?;
        result |= u32::from(b & 127) << shift;
        if b < 128 {
            return Some(result);
        }
    }
    None
}
fn signed(n: u32) -> u32 {
    (n >> 1) ^ (n & 1).wrapping_neg()
}

#[derive(Default)]
struct Ring<T: Default + Copy> {
    values: [T; 16],
    count: usize,
}
impl<T: Default + Copy> Ring<T> {
    fn push(&mut self, v: T) {
        self.values[self.count & 15] = v;
        self.count += 1
    }
    fn get(&self, back: u8) -> Option<T> {
        let i = self.count.checked_sub(1 + back as usize)?;
        Some(self.values[i & 15])
    }
}
#[derive(Default)]
struct Triangles {
    edges: Ring<(u32, u32)>,
    vertices: Ring<u32>,
    next: u32,
    last: u32,
}
impl Triangles {
    fn corner(&mut self, kind: u8, data: &mut &[u8]) -> Option<u32> {
        match kind {
            0 => {
                let v = self.next;
                self.next = self.next.wrapping_add(1);
                Some(v)
            }
            15 => {
                self.last = self.last.wrapping_add(signed(number(data)?));
                Some(self.last)
            }
            _ => self.vertices.get(kind - 1),
        }
    }
    fn triangle(&mut self, code: u8, table: &[u8], data: &mut &[u8]) -> Option<[u32; 3]> {
        if code < 240 {
            let (a, b) = self.edges.get(code >> 4)?;
            let kind = code & 15;
            let c = match kind {
                0 | 15 => self.corner(kind, data)?,
                13 | 14 => {
                    self.last = if kind == 13 {
                        self.last.wrapping_sub(1)
                    } else {
                        self.last.wrapping_add(1)
                    };
                    self.last
                }
                _ => self.vertices.get(kind)?,
            };
            if kind == 0 || kind >= 13 {
                self.vertices.push(c)
            }
            self.edges.push((c, b));
            self.edges.push((a, c));
            return Some([a, b, c]);
        }
        let pair = if code < 254 {
            table[(code & 15) as usize]
        } else {
            let b = byte(data)?;
            if b == 0 {
                self.next = 0
            }
            b
        };
        let a = self.corner(if code == 255 { 15 } else { 0 }, data)?;
        let b = self.corner(pair >> 4, data)?;
        let c = self.corner(pair & 15, data)?;
        self.edges.push((b, a));
        self.edges.push((c, b));
        self.edges.push((a, c));
        self.vertices.push(a);
        if matches!(pair >> 4, 0 | 15) {
            self.vertices.push(b)
        }
        if matches!(pair & 15, 0 | 15) {
            self.vertices.push(c)
        }
        Some([a, b, c])
    }
}
pub(super) fn decode(
    input: &[u8],
    mode: &str,
    filter: &str,
    count: usize,
    stride: usize,
) -> Option<Vec<u8>> {
    if mode == "ATTRIBUTES" {
        let group = (8192 / stride & !15).min(256);
        let min = 25 + count.div_ceil(group) * (stride / 4);
        let max = 321usize.checked_add((26 * stride).checked_mul(count.div_ceil(16))?)?;
        if !(min..=max).contains(&input.len()) {
            return None;
        }
        let mut out = attributes(input, count, stride, group)?;
        apply(&mut out, stride, filter);
        return Some(out);
    }
    let (&header, body) = input.split_first()?;
    let mut out = Vec::new();
    if mode == "TRIANGLES" {
        let n = count / 3;
        if header != 0xe1 || !(n + 16..=n.checked_mul(17)?.checked_add(16)?).contains(&body.len()) {
            return None;
        }
        let (body, table) = body.split_at(body.len() - 16);
        if table[14..] != [0, 0] || table.iter().any(|b| b >> 4 == 15 || b & 15 == 15) {
            return None;
        }
        let (codes, mut data) = body.split_at_checked(n)?;
        out.try_reserve_exact(count.checked_mul(stride)?).ok()?;
        let mut state = Triangles::default();
        for &code in codes {
            for index in state.triangle(code, table, &mut data)? {
                out.extend_from_slice(&index.to_le_bytes()[..stride]);
            }
        }
        if !data.is_empty() {
            return None;
        }
    } else {
        if header != 0xd1
            || !(count + 4..=count.checked_mul(5)?.checked_add(4)?).contains(&body.len())
        {
            return None;
        }
        let mut data = &body[..body.len() - 4];
        let mut bases = [0u32; 2];
        out.try_reserve_exact(count.checked_mul(stride)?).ok()?;
        for _ in 0..count {
            let v = number(&mut data)?;
            let base = &mut bases[(v & 1) as usize];
            *base = base.wrapping_add(signed(v >> 1));
            out.extend_from_slice(&base.to_le_bytes()[..stride])
        }
        if !data.is_empty() {
            return None;
        }
    }
    Some(out)
}

fn plane(data: &mut &[u8], out: &mut [u8; 256], n: usize, kind: u8) -> Option<()> {
    let sizes = match kind {
        0 => [0, 1, 2, 4],
        1 => [1, 2, 4, 8],
        2 => {
            out[..n].fill(0);
            return Some(());
        }
        3 => {
            out[..n].copy_from_slice(take(data, n)?);
            return Some(());
        }
        _ => [0, 2, 4, 8],
    };
    let groups = n.div_ceil(16);
    let header = take(data, groups.div_ceil(4))?;
    for (i, group) in out.chunks_exact_mut(16).take(groups).enumerate() {
        let bits = sizes[((header[i / 4] >> (i % 4 * 2)) & 3) as usize];
        let packed = take(data, bits * 2)?;
        match bits {
            0 => group.fill(0),
            8 => group.copy_from_slice(packed),
            _ => {
                let mask = (1u8 << bits) - 1;
                for (j, dest) in group.iter_mut().enumerate() {
                    let shift = if bits == 1 {
                        j % 8
                    } else {
                        8 - bits - j * bits % 8
                    };
                    let code = (packed[j * bits / 8] >> shift) & mask;
                    *dest = if code == mask { byte(data)? } else { code }
                }
            }
        }
    }
    Some(())
}
fn attributes(input: &[u8], count: usize, stride: usize, group: usize) -> Option<Vec<u8>> {
    let controls = match input.first()? {
        0xa0 => false,
        0xa1 => true,
        _ => return None,
    };
    let channels = stride / 4;
    let tail_size = if controls { stride + channels } else { stride };
    let end = input
        .len()
        .checked_sub(tail_size.max(if controls { 24 } else { 32 }))?;
    let mut data = input.get(1..end)?;
    let (last, modes) = input[input.len() - tail_size..].split_at(stride);
    if modes.iter().any(|m| *m >= 2 && m & 15 != 2) {
        return None;
    }
    let mut previous = [0u32; 64];
    for (v, b) in previous.iter_mut().zip(last.as_chunks::<4>().0) {
        *v = u32::from_le_bytes(*b)
    }
    let mut planes = [[0u8; 256]; 4];
    let mut out = Vec::new();
    let len = count.checked_mul(stride)?;
    out.try_reserve_exact(len).ok()?;
    out.resize(len, 0);
    for chunk in out.chunks_mut(group * stride) {
        let n = chunk.len() / stride;
        let kinds = take(&mut data, if controls { channels } else { 0 })?;
        for channel in 0..channels {
            let mode = modes.get(channel).copied().unwrap_or(0);
            for (i, p) in planes.iter_mut().enumerate() {
                let kind = if controls {
                    (kinds[channel] >> (i * 2)) & 3
                } else {
                    4
                };
                plane(&mut data, p, n, kind)?
            }
            let mut prev = previous[channel];
            for (i, row) in chunk.chunks_exact_mut(stride).enumerate() {
                let delta =
                    u32::from_le_bytes([planes[0][i], planes[1][i], planes[2][i], planes[3][i]]);
                prev = match mode {
                    0 | 1 => {
                        let (odd, low, mul) = if mode == 0 {
                            (0x01010101, 0x7f7f7f7f, 255)
                        } else {
                            (0x00010001, 0x7fff7fff, 65535)
                        };
                        let change = ((delta >> 1) & low) ^ ((delta & odd) * mul);
                        ((prev & low) + (change & low)) ^ ((prev ^ change) & !low)
                    }
                    _ => prev ^ delta.rotate_right(u32::from(mode >> 4)),
                };
                row[channel * 4..channel * 4 + 4].copy_from_slice(&prev.to_le_bytes())
            }
            previous[channel] = prev;
        }
    }
    data.is_empty().then_some(out)
}
fn nearest(x: f32) -> i32 {
    (x + 12_582_912.0 - 12_582_912.0) as i32
}
fn apply(out: &mut [u8], stride: usize, filter: &str) {
    if filter == "NONE" {
        return;
    }
    if filter == "EXPONENTIAL" {
        for bytes in out.as_chunks_mut::<4>().0 {
            let word = i32::from_le_bytes(*bytes);
            let exponent = word >> 24;
            let mantissa = (word << 8) >> 8;
            let power = if exponent >= -126 {
                ((exponent + 127) as u32) << 23
            } else {
                1u32 << (149 + exponent)
            };
            *bytes = (f32::from_bits(power) * mantissa as f32).to_le_bytes()
        }
        return;
    }
    let high = if stride == 4 { 255 } else { 65535 };
    for row in out.chunks_exact_mut(stride) {
        let [a, b, c, d] = if stride == 4 {
            std::array::from_fn(|i| i32::from(row[i] as i8))
        } else {
            std::array::from_fn(|i| i32::from(i16::from_le_bytes([row[i * 2], row[i * 2 + 1]])))
        };
        let parts = match filter {
            "OCTAHEDRAL" => {
                let mut x = a as f32;
                let mut y = b as f32;
                let z = c as f32 - x.abs() - y.abs();
                let fold = z.min(0.0);
                x += if x < 0.0 { -fold } else { fold };
                y += if y < 0.0 { -fold } else { fold };
                let length = (y * y + z * z + x * x).sqrt();
                let scale = if length > 0.0 {
                    (high >> 1) as f32 / length
                } else {
                    0.0
                };
                [
                    nearest(x * scale),
                    nearest(y * scale),
                    nearest(z * scale),
                    d,
                ]
            }
            "QUATERNION" => {
                let one = (d | 3) as f32;
                let [x, y, z] = [a, b, c].map(|n| n as f32);
                let scale = (32767.0 * 0.5f64.sqrt()) as f32 / one;
                let w = (2.0 * one * one - (y * y + z * z + x * x)).max(0.0).sqrt();
                let mut p = [x, y, z, w].map(|n| nearest(n * scale));
                p.rotate_right(((d + 1) & 3) as usize);
                p
            }
            _ => {
                let alpha = d & high;
                if alpha == 0 {
                    row.fill(0);
                    continue;
                }
                let luma = a & high;
                let ones = (u32::MAX >> alpha.leading_zeros()) as i32;
                let opacity = alpha & (ones >> 1);
                let scale = high as f32 / ones as f32;
                [
                    luma + b - c,
                    luma + c,
                    luma - b - c,
                    (opacity << 1) | (opacity & 1),
                ]
                .map(|n| nearest((n as f32 * scale).clamp(0.0, high as f32)))
            }
        };
        if stride == 4 {
            row.copy_from_slice(&parts.map(|v| v as u8))
        } else {
            for (pair, v) in row.as_chunks_mut::<2>().0.iter_mut().zip(parts) {
                *pair = (v as i16).to_le_bytes()
            }
        }
    }
}
