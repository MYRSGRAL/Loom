use crate::{
    Result,
    json::{Fields, Object, Value},
};
use loom_wire_bytes::{crc32, decode_base64, decode_zstandard, inflate_raw, inflate_zlib};

fn gunzip(data: &[u8], expected: usize) -> Option<Vec<u8>> {
    if data.len() < 20 || !data.starts_with(&[31, 139, 8]) {
        return None;
    }
    let flags = data[3];
    let (body, trailer) = data.split_at(data.len() - 8);
    if flags & 0xe0 != 0 || u32::from_le_bytes(trailer[4..].try_into().ok()?) as usize != expected {
        return None;
    }
    let mut rest = &body[10..];
    if flags & 4 != 0 {
        let (size, tail) = rest.split_first_chunk()?;
        rest = tail.get(u16::from_le_bytes(*size) as usize..)?;
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            rest = &rest[rest.iter().position(|&b| b == 0)? + 1..];
        }
    }
    if flags & 2 != 0 {
        let (check, tail) = rest.split_first_chunk()?;
        if u16::from_le_bytes(*check) != crc32(&body[..body.len() - rest.len()]) as u16 {
            return None;
        }
        rest = tail;
    }
    if rest.len() < 2 {
        return None;
    }
    let bytes = inflate_raw(rest, expected)?;
    (crc32(&bytes) == u32::from_le_bytes(trailer[..4].try_into().ok()?)).then_some(bytes)
}
fn unpack(data: Vec<u8>, compression: &str, expected: usize) -> Result<Vec<u8>> {
    match compression {
        "" => Ok(data),
        "zlib" => {
            if data.len() <= 6 {
                return Err("zlib data is truncated".into());
            }
            if data[0] & 15 != 8
                || u16::from_be_bytes([data[0], data[1]]) % 31 != 0
                || data[1] & 32 != 0
            {
                return Err("zlib header is invalid".into());
            }
            inflate_zlib(&data, expected)
                .ok_or_else(|| format!("zlib data does not inflate to {expected} bytes"))
        }
        "gzip" | "zstd" => {
            let result = if compression == "gzip" {
                gunzip(&data, expected)
            } else {
                decode_zstandard(&data, expected)
            };
            result.ok_or_else(|| {
                format!(
                    "invalid {compression} tile layer or incorrect size, expected {expected} bytes"
                )
            })
        }
        _ => Err(format!("compression {compression} is not supported")),
    }
}
pub fn gids(layer: &Object<'_>, count: usize) -> Result<Vec<u32>> {
    let data = layer.get("data").ok_or("tile layer has no data")?;
    let encoding = layer.text("encoding")?.unwrap_or("csv");
    if encoding == "csv" {
        let len = match data {
            Value::Cells(n, _) => *n,
            Value::Array(v) => v.len(),
            _ => return Err("tile layer data must be an array".into()),
        };
        if len != count {
            return Err(format!("tile layer data has {len} cells, expected {count}"));
        }
        if let Value::Cells(_, v) = data {
            return Ok(v.take());
        }
        return layer
            .list("data")?
            .iter()
            .map(|v| {
                v.number()
                    .filter(|n| *n >= 0.0 && *n <= u32::MAX as f64 && n.fract() == 0.0)
                    .map(|n| n as u32)
                    .ok_or_else(|| "tile layer data holds an invalid gid".into())
            })
            .collect();
    }
    if encoding != "base64" {
        return Err(format!("tile layer encoding {encoding} is not supported"));
    }
    let text = data
        .as_str()
        .ok_or("base64 tile layer data must be a string")?;
    let encoded: Vec<_> = text
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
        .collect();
    let data = decode_base64(&encoded).ok_or("tile layer data is not valid base64")?;
    let expected = count * 4;
    let bytes = unpack(data, layer.text("compression")?.unwrap_or(""), expected)?;
    if bytes.len() != expected {
        return Err(format!(
            "tile layer data has {} bytes, expected {expected}",
            bytes.len()
        ));
    }
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect())
}
