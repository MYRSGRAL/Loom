use super::{Error, TableRange, resources};
use loom_render::page_text::TextRequest;
use loom_render::text::{Value, for_each_run};

pub(super) fn weight(name: &str) -> Option<f32> {
    Some(match name {
        "ultraLight" => 100.,
        "thin" => 200.,
        "light" => 300.,
        "regular" => 400.,
        "medium" => 500.,
        "semibold" => 600.,
        "bold" => 700.,
        "heavy" => 800.,
        "black" => 900.,
        _ => return None,
    })
}

pub(super) fn spans<'a>(
    request: &TextRequest<'a>,
    base: resources::Face<'a>,
    whole: TableRange,
) -> Result<Vec<resources::Span<'a>>, Error> {
    let values = request.values;
    let mut result = Vec::new();
    let mut append = |range: TableRange, attrs| {
        let mut face = base;
        match attrs {
            Value::Null | Value::String(_) => {}
            Value::Record(id) => {
                let (keys, fields) = values.record(id).map_err(|_| Error::Index)?;
                for (&key, &value) in keys.iter().zip(fields) {
                    if value == Value::Null {
                        continue;
                    }
                    match values.string(key).map_err(|_| Error::Index)? {
                        "text" => {}
                        "weight" => {
                            let Value::String(id) = value else {
                                return Err(Error::Resource);
                            };
                            face.weight = weight(values.string(id).map_err(|_| Error::Index)?)
                                .ok_or(Error::Resource)?;
                        }
                        attr @ ("italic" | "strike" | "underline") => {
                            if values.truth(value).map_err(|_| Error::Resource)? {
                                face.flags |= match attr {
                                    "italic" => 1,
                                    "underline" => 2,
                                    _ => 4,
                                };
                            }
                        }
                        _ => return Err(Error::Resource),
                    }
                }
            }
            _ => return Err(Error::Resource),
        }
        result.push(resources::Span {
            bytes: range,
            face,
            gap: 0.,
            kern: 0.,
            attachment: None,
        });
        Ok(())
    };
    match request.spans {
        Value::Null => append(whole, Value::Null)?,
        Value::Spans(id) => {
            let parsed = values.spans(id).map_err(|_| Error::Index)?;
            for_each_run(&request.text, parsed.runs, &mut append)?;
        }
        Value::List(range) => {
            let mut offset = 0usize;
            for &part in values.list(range).map_err(|_| Error::Index)? {
                let id = match part {
                    Value::String(id) => id,
                    Value::Record(id) => {
                        let (keys, fields) = values.record(id).map_err(|_| Error::Index)?;
                        let Some(Value::String(id)) =
                            keys.iter().zip(fields).find_map(|(&k, v)| {
                                (values.string(k).ok() == Some("text")).then_some(*v)
                            })
                        else {
                            return Err(Error::Resource);
                        };
                        id
                    }
                    _ => return Err(Error::Resource),
                };
                let piece = values.string(id).map_err(|_| Error::Index)?;
                if !request
                    .text
                    .get(offset..)
                    .is_some_and(|tail| tail.starts_with(piece))
                {
                    return Err(Error::Resource);
                }
                append(
                    TableRange {
                        start: offset as u32,
                        count: piece.len() as u32,
                    },
                    part,
                )?;
                offset += piece.len();
            }
            if offset != request.text.len() {
                return Err(Error::Resource);
            }
        }
        _ => return Err(Error::Resource),
    }
    Ok(result)
}
