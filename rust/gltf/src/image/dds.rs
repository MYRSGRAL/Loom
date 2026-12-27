use super::*;
const TWO: [(u32, u16); 64] = [
    (0x50505050, 0x8001),
    (0x40404040, 0x8001),
    (0x54545454, 0x8001),
    (0x54505040, 0x8001),
    (0x50404000, 0x8001),
    (0x55545450, 0x8001),
    (0x55545040, 0x8001),
    (0x54504000, 0x8001),
    (0x50400000, 0x8001),
    (0x55555450, 0x8001),
    (0x55544000, 0x8001),
    (0x54400000, 0x8001),
    (0x55555440, 0x8001),
    (0x55550000, 0x8001),
    (0x55555500, 0x8001),
    (0x55000000, 0x8001),
    (0x55150100, 0x8001),
    (0x00004054, 0x0005),
    (0x15010000, 0x0101),
    (0x00405054, 0x0005),
    (0x00004050, 0x0005),
    (0x15050100, 0x0101),
    (0x05010000, 0x0101),
    (0x40505054, 0x8001),
    (0x00404050, 0x0005),
    (0x05010100, 0x0101),
    (0x14141414, 0x0005),
    (0x05141450, 0x0005),
    (0x01155440, 0x0101),
    (0x00555500, 0x0101),
    (0x15014054, 0x0005),
    (0x05414150, 0x0005),
    (0x44444444, 0x8001),
    (0x55005500, 0x8001),
    (0x11441144, 0x0041),
    (0x05055050, 0x0101),
    (0x05500550, 0x0005),
    (0x11114444, 0x0101),
    (0x41144114, 0x8001),
    (0x44111144, 0x8001),
    (0x15055054, 0x0005),
    (0x01055040, 0x0101),
    (0x05041050, 0x0005),
    (0x05455150, 0x0005),
    (0x14414114, 0x0005),
    (0x50050550, 0x8001),
    (0x41411414, 0x8001),
    (0x00141400, 0x0041),
    (0x00041504, 0x0041),
    (0x00105410, 0x0005),
    (0x10541000, 0x0041),
    (0x04150400, 0x0101),
    (0x50410514, 0x8001),
    (0x41051450, 0x8001),
    (0x05415014, 0x0005),
    (0x14054150, 0x0005),
    (0x41050514, 0x8001),
    (0x41505014, 0x8001),
    (0x40011554, 0x8001),
    (0x54150140, 0x8001),
    (0x50505500, 0x8001),
    (0x00555050, 0x0005),
    (0x15151010, 0x0005),
    (0x54540404, 0x8001),
];
fn bc7(src: &[u8]) -> Option<Block> {
    let encoded = src.first_chunk::<16>()?;
    let mode = encoded[0].trailing_zeros() as usize;
    let &(sets, partition, rgb, alpha, pbits, primary, secondary) = [
        (3, 4, 4, 0, 2, 3, 0),
        (2, 6, 6, 0, 1, 3, 0),
        (3, 6, 5, 0, 0, 2, 0),
        (2, 6, 7, 0, 2, 2, 0),
        (1, 0, 5, 6, 0, 2, 3),
        (1, 0, 7, 8, 0, 2, 2),
        (1, 0, 7, 7, 2, 4, 0),
        (2, 6, 5, 5, 2, 2, 0),
    ]
    .get(mode)?;
    let mut bits = u128::from_le_bytes(*encoded) >> (mode + 1);
    let mut take = |n: usize| {
        let v = bits & ((1 << n) - 1);
        bits >>= n;
        v as u8
    };
    let id = take(partition) as usize;
    let (groups, anchors) = match sets {
        2 => TWO[id],
        3 => THREE[id],
        _ => (0, 1),
    };
    let rotation = if secondary == 0 { 0 } else { take(2) };
    let swap = mode == 4 && take(1) != 0;
    let mut ends = [[255u8; 4]; 6];
    let count = sets * 2;
    for (i, width) in [rgb, rgb, rgb, alpha].into_iter().enumerate() {
        if width != 0 {
            for end in &mut ends[..count] {
                end[i] = take(width)
            }
        }
    }
    let mut bit = 0;
    for (i, end) in ends[..count].iter_mut().enumerate() {
        if pbits == 2 || pbits == 1 && i % 2 == 0 {
            bit = take(1)
        }
        for (v, n) in end.iter_mut().zip([rgb, rgb, rgb, alpha]) {
            if n == 0 {
                continue;
            }
            let extra = usize::from(pbits != 0);
            let value = (u16::from(*v) << extra) | u16::from(bit);
            let width = n + extra;
            *v = ((value << (8 - width)) | (value >> (2 * width - 8))) as u8
        }
    }
    let mut weights = |width: usize, anchors: u16| -> [u16; 16] {
        let max = (1u16 << width) - 1;
        std::array::from_fn(|i| {
            let index = take(width - usize::from((anchors >> i) & 1));
            (u16::from(index) * 64 + max / 2) / max
        })
    };
    let mut colors = weights(primary, anchors);
    let mut opacity = if secondary > 0 {
        weights(secondary, 1)
    } else {
        colors
    };
    if swap {
        std::mem::swap(&mut colors, &mut opacity)
    }
    Some(std::array::from_fn(|i| {
        let j = ((groups >> (2 * i)) & 3) as usize * 2;
        let mut pixel: [u8; 4] = std::array::from_fn(|k| {
            let weight = if k == 3 { opacity[i] } else { colors[i] };
            ((u16::from(ends[j][k]) * (64 - weight) + u16::from(ends[j + 1][k]) * weight + 32) >> 6)
                as u8
        });
        if rotation != 0 {
            pixel.swap(3, rotation as usize - 1)
        }
        pixel
    }))
}
fn ramp(src: &[u8]) -> Option<[u8; 16]> {
    let mut bits = u64::from_le_bytes(*src.first_chunk()?) >> 16;
    let a = u16::from(src[0]);
    let b = u16::from(src[1]);
    let d = if a > b { 7 } else { 5 };
    let palette: [u8; 8] = std::array::from_fn(|i| match i {
        0 => a as u8,
        1 => b as u8,
        6 if d == 5 => 0,
        7 if d == 5 => 255,
        _ => {
            let t = i as u16 - 1;
            (((d - t) * a + t * b) / d) as u8
        }
    });
    Some(std::array::from_fn(|_| {
        let p = palette[(bits & 7) as usize];
        bits >>= 3;
        p
    }))
}
fn rgb565(v: u16) -> [u8; 4] {
    let [r, g, b] = [(v >> 11) as u8, ((v >> 5) & 63) as u8, (v & 31) as u8];
    [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2, 255]
}
fn block(src: &[u8], format: u8) -> Option<Block> {
    match format {
        7 => bc7(src),
        4 | 5 => {
            let red = ramp(src)?;
            let green = if format == 5 {
                ramp(&src[8..])?
            } else {
                [0; 16]
            };
            Some(std::array::from_fn(|i| [red[i], green[i], 0, 255]))
        }
        _ => {
            let colors = if format == 1 { src } else { &src[8..] };
            let a = u16::from_le_bytes(*colors.first_chunk()?);
            let b = u16::from_le_bytes(*colors[2..].first_chunk()?);
            let mut palette = [rgb565(a), rgb565(b), [0, 0, 0, 255], [0; 4]];
            let transparent = format == 1 && a <= b;
            for i in 0..4 {
                let x = u16::from(palette[0][i]);
                let y = u16::from(palette[1][i]);
                if transparent {
                    palette[2][i] = ((x + y) / 2) as u8
                } else {
                    palette[2][i] = ((2 * x + y) / 3) as u8;
                    palette[3][i] = ((x + 2 * y) / 3) as u8
                }
            }
            let alpha = if format == 3 { ramp(src)? } else { [0; 16] };
            let indices = word(colors, 4)?;
            Some(std::array::from_fn(|i| {
                let mut p = palette[indices >> (2 * i) & 3];
                if format == 2 {
                    p[3] = ((src[i / 2] >> (4 * (i % 2))) & 15) * 17
                }
                if format == 3 {
                    p[3] = alpha[i]
                }
                p
            }))
        }
    }
}
pub(super) fn decode(src: &[u8], options: Options, alpha: bool) -> Option<Image> {
    let get = |i| word(src, i);
    if src.len() < 128
        || get(4)? != 124
        || get(76)? != 32
        || get(80)? & 4 == 0
        || get(112)? & 0x20fe00 != 0
        || get(8)? & 0x800000 != 0
        || get(24)? > 1
    {
        return None;
    }
    let w = get(16)?;
    let h = get(12)?;
    let levels = get(28)?.max(1);
    if !(1..=16384).contains(&w)
        || !(1..=16384).contains(&h)
        || levels > w.max(h).ilog2() as usize + 1
    {
        return None;
    }
    let mut cursor = 128;
    let mut opaque = false;
    let format = match &src[84..88] {
        b"DXT1" => 1,
        b"DXT3" => 2,
        b"DXT5" => 3,
        b"ATI1" | b"BC4U" => 4,
        b"ATI2" | b"BC5U" => 5,
        b"DX10" => {
            if get(132)? != 3 || get(136)? & 4 != 0 || get(140)? != 1 {
                return None;
            }
            opaque = match get(144)? & 7 {
                0 | 1 => false,
                3 => true,
                _ => return None,
            };
            cursor += 20;
            match get(128)? {
                71 | 72 => 1,
                74 | 75 => 2,
                77 | 78 => 3,
                80 => 4,
                83 => 5,
                98 | 99 => 7,
                _ => return None,
            }
        }
        _ => return None,
    };
    let size = if matches!(format, 1 | 4) { 8 } else { 16 };
    let mut choice = (w, h, cursor);
    let max = options.limits.texture_dimension;
    for level in 0..levels {
        let (x, y) = ((w >> level).max(1), (h >> level).max(1));
        if x.max(y) >= max {
            choice = (x, y, cursor)
        }
        cursor += x.div_ceil(4) * y.div_ceil(4) * size;
        if cursor > src.len() {
            return None;
        }
    }
    let (w, h, start) = choice;
    if w * h > options.source_pixels {
        return None;
    }
    let mut data = src[start..].chunks_exact(size);
    blocks(w, h, max, alpha && !opaque, false, || {
        block(data.next()?, format)
    })
}

const THREE: [(u32, u16); 64] = [
    (0xaa685050, 0x8009),
    (0x6a5a5040, 0x0109),
    (0x5a5a4200, 0x8101),
    (0x5450a0a8, 0x8009),
    (0xa5a50000, 0x8101),
    (0xa0a05050, 0x8009),
    (0x5555a0a0, 0x8009),
    (0x5a5a5050, 0x8101),
    (0xaa550000, 0x8101),
    (0xaa555500, 0x8101),
    (0xaaaa5500, 0x8041),
    (0x90909090, 0x8041),
    (0x94949494, 0x8041),
    (0xa4a4a4a4, 0x8021),
    (0xa9a59450, 0x8009),
    (0x2a0a4250, 0x0109),
    (0xa5945040, 0x8009),
    (0x0a425054, 0x0109),
    (0xa5a5a500, 0x8101),
    (0x55a0a0a0, 0x8009),
    (0xa8a85454, 0x8009),
    (0x6a6a4040, 0x0109),
    (0xa4a45000, 0x8041),
    (0x1a1a0500, 0x0501),
    (0x0050a4a4, 0x0029),
    (0xaaa59090, 0x8101),
    (0x14696914, 0x0141),
    (0x69691400, 0x0441),
    (0xa08585a0, 0x8101),
    (0xaa821414, 0x8021),
    (0x50a4a450, 0x8401),
    (0x6a5a0200, 0x8101),
    (0xa9a58000, 0x8101),
    (0x5090a0a8, 0x8009),
    (0xa8a09050, 0x8009),
    (0x24242424, 0x0421),
    (0x00aa5500, 0x0441),
    (0x24924924, 0x0501),
    (0x24499224, 0x0301),
    (0x50a50a50, 0x8401),
    (0x500aa550, 0x8041),
    (0xaaaa4444, 0x8009),
    (0x66660000, 0x8101),
    (0xa5a0a5a0, 0x8021),
    (0x50a050a0, 0x8009),
    (0x69286928, 0x8041),
    (0x44aaaa44, 0x8041),
    (0x66666600, 0x8101),
    (0xaa444444, 0x8009),
    (0x54a854a8, 0x8009),
    (0x95809580, 0x8021),
    (0x96969600, 0x8021),
    (0xa85454a8, 0x8021),
    (0x80959580, 0x8101),
    (0xaa141414, 0x8021),
    (0x96960000, 0x8401),
    (0xaaaa1414, 0x8021),
    (0xa05050a0, 0x8401),
    (0xa0a5a5a0, 0x8101),
    (0x96000000, 0xa001),
    (0x40804080, 0x8009),
    (0xa9a8a9a8, 0x9001),
    (0xaaaaaa44, 0x8009),
    (0x2a4a5254, 0x0109),
];

#[cfg(test)]
mod tests {
    use super::bc7;

    #[test]
    fn all_bc7_modes_keep_the_reference_pixels() {
        let digests = [
            0x2f02_6b88_5241_9ddb,
            0x5a39_2ee1_5722_c8b7,
            0x25eb_9982_40d2_ac4a,
            0x4138_bc49_ecef_0b6c,
            0xc625_4261_b085_2a32,
            0xe92c_70ad_e92a_722d,
            0x39bf_9982_afe3_8785,
            0x59f3_502d_9d41_2173,
        ];
        for (mode, expected) in digests.into_iter().enumerate() {
            let mut noise = 88_172_645_463_325_252u64;
            let mut digest = 0xcbf2_9ce4_8422_2325u64;
            for _ in 0..512 {
                let mut bytes = [0; 16];
                for b in &mut bytes {
                    noise ^= noise << 13;
                    noise ^= noise >> 7;
                    noise ^= noise << 17;
                    *b = (noise >> 24) as u8;
                }
                bytes[0] = (bytes[0] & !((2u16 << mode) - 1) as u8) | (1 << mode);
                for pixel in bc7(&bytes).unwrap() {
                    digest = (digest ^ u64::from(u32::from_le_bytes(pixel)))
                        .wrapping_mul(0x100_0000_01b3);
                }
            }
            assert_eq!(digest, expected, "mode {mode}");
        }
    }

    #[test]
    fn four_bit_bc7_weights_interpolate_every_channel() {
        let mut bits = (1u128 << 6) | (1u128 << 64);
        for channel in 0..4 {
            bits |= 127u128 << (14 + channel * 14);
        }
        for i in 1..16 {
            bits |= (i as u128) << (64 + i * 4);
        }
        let weights = [
            0u16, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64,
        ];
        let pixels = bc7(&bits.to_le_bytes()).unwrap();
        assert_eq!(
            pixels,
            weights.map(|weight| [((weight * 255 + 32) >> 6) as u8; 4])
        );
    }

    #[test]
    fn incomplete_bc7_blocks_and_missing_modes_are_refused() {
        for size in 0..16 {
            assert!(bc7(&[1; 16][..size]).is_none());
        }
        assert!(bc7(&[0; 16]).is_none());
    }
}
