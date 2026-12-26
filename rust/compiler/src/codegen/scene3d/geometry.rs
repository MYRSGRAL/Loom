use super::{Ast, Codegen, Location, Result, Scope, Value, error};
use crate::standard::{base64_decode, base64_encode};

const MAX_VALUES: usize = 196_608 * 4;
const MAX_COORDINATE: f64 = 1e6;
const PREFIX: &str = "loom.mesh1:";

fn append_coordinates(bytes: &mut Vec<u8>, list: &[Value]) -> Option<()> {
    if list.len() > MAX_VALUES {
        return None;
    }
    bytes.reserve(list.len() * 4);
    for item in list {
        let d = item.as_double()?;
        if !d.is_finite() || d.abs() > MAX_COORDINATE {
            return None;
        }
        bytes.extend_from_slice(&(d as f32).to_le_bytes());
    }
    Some(())
}

fn canonical(text: &str) -> Option<String> {
    let encoded = text.strip_prefix(PREFIX)?;
    if encoded.len() > (16 + MAX_VALUES * 16).div_ceil(3) * 4 {
        return None;
    }
    let bytes = base64_decode(encoded)?;
    let header = bytes.get(..16)?;
    let mut total = 0;
    let mut coordinates = 0;
    for (i, word) in header.chunks_exact(4).enumerate() {
        let count = u32::from_le_bytes(word.try_into().ok()?);
        if count == u32::MAX && i != 0 {
            continue;
        }
        if count as usize > MAX_VALUES {
            return None;
        }
        total += count as usize;
        if i < 3 {
            coordinates = total;
        }
    }
    if bytes.len() != 16 + 4 * total {
        return None;
    }
    for word in bytes[16..16 + 4 * coordinates].chunks_exact(4) {
        let coordinate = f32::from_le_bytes(word.try_into().ok()?);
        if !coordinate.is_finite() || coordinate.abs() > MAX_COORDINATE as f32 {
            return None;
        }
    }
    Some(format!("{PREFIX}{}", base64_encode(&bytes)))
}

fn packed(value: &Value) -> Option<String> {
    let record = match value {
        Value::Record(r) => r,
        Value::String(s) => return canonical(s),
        _ => return None,
    };
    let mut bytes = vec![0xff; 16];
    for (index, name) in ["positions", "normals", "colors"].iter().enumerate() {
        let start = bytes.len();
        let list = record.get(name).and_then(Value::as_list);
        if let Some(items) = list
            && append_coordinates(&mut bytes, items).is_some()
        {
            bytes[index * 4..index * 4 + 4].copy_from_slice(&(items.len() as u32).to_le_bytes());
        } else if index == 0 {
            return None;
        } else {
            bytes.truncate(start);
        }
    }
    if let Some(indices) = record.get("indices").and_then(Value::as_list) {
        if indices.len() > MAX_VALUES {
            return None;
        }
        bytes[12..16].copy_from_slice(&(indices.len() as u32).to_le_bytes());
        bytes.reserve(indices.len() * 4);
        for index in indices {
            let integer = u32::try_from(index.as_int()?).ok()?;
            if integer == u32::MAX {
                return None;
            }
            bytes.extend_from_slice(&integer.to_le_bytes());
        }
    }
    Some(format!("{PREFIX}{}", base64_encode(&bytes)))
}

impl Codegen<'_> {
    pub(super) fn mesh_geometry(&mut self, expr: &Ast, scope: &Scope, loc: Location) -> Result<Ast> {
        if let Ast::Record(fields) = expr
            && let Some((key, _)) =
                fields.iter().find(|(k, _)| !matches!(k.as_str(), "positions" | "normals" | "colors" | "indices"))
        {
            return Err(error(
                format!("Mesh(geometry:) takes colors, indices, normals, positions, not {key}"),
                Some(loc),
            ));
        }
        if let Some(value) = self.constant(expr, scope)?
            && let Some(text) = packed(&value)
        {
            return Ok(Ast::Literal(Value::String(text.into())));
        }
        Ok(expr.clone())
    }
}
