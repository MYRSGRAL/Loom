use super::rich;
use crate::binary::Constants;
use crate::model::Value::{self, Bool, Null, Record, Spans, String};
use crate::span_storage::SpanRun;
use crate::values::{Arena, COLLECTION_LIMIT, Error, Result, STRING_BYTES, Values};
use std::collections::BTreeMap;

pub(crate) trait Provider {
    fn parse(
        &mut self,
        c: &Constants<'_>,
        a: &mut Arena,
        inputs: &[Value],
        mode: &str,
        link_weight: &str,
    ) -> Result<Vec<Value>>;
}

struct Native;

impl Provider for Native {
    fn parse(
        &mut self,
        c: &Constants<'_>,
        a: &mut Arena,
        inputs: &[Value],
        mode: &str,
        link_weight: &str,
    ) -> Result<Vec<Value>> {
        inputs
            .iter()
            .map(|value| {
                let String(id) = *value else {
                    return Err(Error::InvalidReference);
                };
                if mode == "rich" {
                    return super::emphasis::parse(c, a, id);
                }
                let source = Values {
                    constants: c,
                    arena: a,
                }
                .string(id)?;
                let parsed = loom_text_tools::parse(source, mode != "links");
                if parsed.text == source && parsed.bold.is_empty() && parsed.links.is_empty() {
                    return a.store_spans(c, id, &[], true);
                }
                if parsed.links.len() > COLLECTION_LIMIT || parsed.bold.len() > COLLECTION_LIMIT {
                    return Err(Error::Limit("markdown marks"));
                }
                let links: Vec<_> = parsed
                    .links
                    .into_iter()
                    .map(|link| (link.range, link.target.into_owned()))
                    .collect();
                let bold = parsed.bold;
                let String(text) = a.string(parsed.text.into_owned())? else {
                    return Err(Error::Limit("markdown text"));
                };
                let links = links
                    .into_iter()
                    .map(|(range, name)| {
                        let String(key) = a.string(name)? else {
                            return Err(Error::InvalidReference);
                        };
                        Ok((range, key))
                    })
                    .collect::<Result<Vec<_>>>()?;
                inline(
                    c,
                    a,
                    Inline {
                        text,
                        bold: &bold,
                        links: &links,
                    },
                    mode,
                    link_weight,
                )
            })
            .collect()
    }
}

pub(crate) fn compose(
    c: &Constants<'_>,
    a: &mut Arena,
    input: Value,
    mode: &str,
    ink: Value,
    link_weight: &str,
) -> Result<Value> {
    compose_with(c, a, input, mode, ink, link_weight, &mut Native)
}

pub(crate) fn compose_with(
    c: &Constants<'_>,
    a: &mut Arena,
    input: Value,
    mode: &str,
    ink: Value,
    link_weight: &str,
    provider: &mut impl Provider,
) -> Result<Value> {
    let Spans(id) = rich::parse(c, a, input)? else {
        return Err(Error::InvalidReference);
    };
    if mode.is_empty() {
        return Ok(Spans(id));
    }
    let v = Values {
        constants: c,
        arena: a,
    };
    let p = v.spans(id)?;
    let p_text = p.text;
    let source = v.string(p.text)?;
    let marker = |s: &str| match mode {
        "links" => s.contains('['),
        "rich" => super::emphasis::has_marker(s),
        _ => s.contains('[') || s.contains("**"),
    };
    if !marker(source) {
        return Ok(Spans(id));
    }
    let bases = if p.plain {
        vec![SpanRun {
            location: 0,
            length: crate::builtins::text::utf16_count(source) as u32,
            attributes: Null,
            attribute_bytes: 0,
        }]
    } else {
        p.runs.to_vec()
    };
    let mut texts = Vec::with_capacity(bases.len());
    let mut marked = Vec::new();
    let mut positions = Vec::new();
    if bases.len() == 1
        && bases[0].location == 0
        && bases[0].length as usize == crate::builtins::text::utf16_count(source)
    {
        marked.push(String(p.text));
        positions.push(0);
        texts.push(String(p.text));
    } else {
        let units: Vec<_> = source.encode_utf16().collect();
        for (index, r) in bases.iter().enumerate() {
            let part = units
                .get(r.location as usize..(r.location + r.length) as usize)
                .ok_or(Error::InvalidReference)?;
            let s = std::string::String::from_utf16(part).map_err(|_| Error::InvalidReference)?;
            let has = marker(&s);
            let value = a.string(s)?;
            texts.push(value);
            if has {
                marked.push(value);
                positions.push(index);
            }
        }
    }
    if marked.is_empty() {
        return Ok(Spans(id));
    }
    let decoded = provider.parse(c, a, &marked, mode, link_weight)?;
    if bases.len() == 1
        && bases[0].attributes == Null
        && ink == Null
        && decoded.len() == 1
        && let Spans(inner) = decoded[0]
    {
        let v = Values {
            constants: c,
            arena: a,
        };
        let parsed = v.spans(inner)?;
        if parsed.plain && parsed.text == p_text {
            return Ok(Spans(id));
        }
        return Ok(Spans(inner));
    }
    if decoded.len() != positions.len() {
        return Err(Error::InvalidReference);
    }
    let mut inner = positions.into_iter().zip(decoded).peekable();
    let mut combined = std::string::String::new();
    let mut result = Vec::new();
    let mut location = 0u32;
    for (i, (base, text)) in bases.iter().zip(texts).enumerate() {
        let (s, runs) = if inner.peek().is_some_and(|(index, _)| *index == i) {
            let Some((_, Spans(inner_id))) = inner.next() else {
                return Err(Error::InvalidReference);
            };
            let v = Values {
                constants: c,
                arena: a,
            };
            let unit = v.spans(inner_id)?;
            (unit.text, unit.runs.to_vec())
        } else if let String(id) = text {
            (id, Vec::new())
        } else {
            return Err(Error::InvalidReference);
        };
        let v = Values {
            constants: c,
            arena: a,
        };
        let part = v.string(s)?;
        if combined.len() + part.len() > STRING_BYTES {
            return Err(Error::Limit("markdown text"));
        }
        let units = crate::builtins::text::utf16_count(part) as u32;
        if units == 0 {
            continue;
        }
        combined.push_str(part);
        if runs.is_empty() {
            result.push(SpanRun {
                location,
                length: units,
                ..*base
            });
        } else {
            let mut next = 0;
            for run in runs {
                if run.location != next || run.length == 0 {
                    return Err(Error::InvalidReference);
                }
                next += run.length;
                if result.len() >= COLLECTION_LIMIT {
                    return Err(Error::Limit("markdown runs"));
                }
                let style = overlay(c, a, base.attributes, run.attributes, ink)?;
                let bytes = rich::attribute_bytes(
                    Values {
                        constants: c,
                        arena: a,
                    },
                    style,
                )?;
                result.push(SpanRun {
                    location: location + run.location,
                    length: run.length,
                    attributes: style,
                    attribute_bytes: bytes,
                });
            }
            if next != units {
                return Err(Error::InvalidReference);
            }
        }
        location += units;
    }
    let plain = result.is_empty() || result.len() == 1 && result[0].attributes == Null;
    let String(text) = a.string(combined)? else {
        return Err(Error::InvalidReference);
    };
    a.store_spans(c, text, if plain { &[] } else { &result }, plain)
}

fn overlay(
    c: &Constants<'_>,
    a: &mut Arena,
    base: Value,
    inner: Value,
    ink: Value,
) -> Result<Value> {
    if inner == Null {
        return Ok(base);
    }
    let v = Values {
        constants: c,
        arena: a,
    };
    let mut fields = BTreeMap::new();
    if let Record(id) = base {
        let (keys, values) = v.record(id)?;
        for (&key, &value) in keys.iter().zip(values) {
            fields.insert(v.string(key)?.to_owned(), value);
        }
    }
    let weight = v.lookup(inner, "weight")?;
    for name in ["weight", "link"] {
        let value = v.lookup(inner, name)?;
        if value != Null {
            fields.insert(name.into(), value);
        }
    }
    for name in ["italic", "strike", "spoiler"] {
        if v.lookup(inner, name)? == Bool(true) {
            fields.insert(name.into(), Bool(true));
        }
    }
    if v.lookup(inner, "code")? == Bool(true) {
        fields.insert("code".into(), Bool(true));
        fields.insert("mono".into(), Bool(true));
        let bg = v.lookup(inner, "background")?;
        if bg != Null {
            fields.entry("background".into()).or_insert(bg);
        }
    }
    if weight != Null && ink != Null && !fields.contains_key("link") {
        fields.insert("color".into(), ink);
    }
    if fields.is_empty() {
        return Ok(Null);
    }
    let fields: Vec<_> = fields.iter().map(|(k, &v)| (k.as_str(), v)).collect();
    crate::builtins::locale::record(c, a, &fields)
}

pub(crate) struct Inline<'a> {
    pub text: crate::model::StringId,
    pub bold: &'a [std::ops::Range<usize>],
    pub links: &'a [(std::ops::Range<usize>, crate::model::StringId)],
}

pub(crate) fn inline(
    c: &Constants<'_>,
    a: &mut Arena,
    input: Inline<'_>,
    mode: &str,
    link_weight: &str,
) -> Result<Value> {
    if input.bold.is_empty() && input.links.is_empty() {
        return a.store_spans(c, input.text, &[], true);
    }
    let v = Values {
        constants: c,
        arena: a,
    };
    let count = v.string(input.text)?.encode_utf16().count();
    if input.bold.len() > COLLECTION_LIMIT || input.links.len() > COLLECTION_LIMIT {
        return Err(Error::Limit("markdown marks"));
    }
    let mut marks = vec![0u32; count];
    let mut previous = 0;
    for range in input.bold {
        if range.start < previous {
            return Err(Error::InvalidReference);
        }
        marks
            .get_mut(range.clone())
            .ok_or(Error::InvalidReference)?
            .fill(1);
        previous = range.end;
    }
    previous = 0;
    for (i, (range, target)) in input.links.iter().enumerate() {
        v.string(*target)?;
        if range.start < previous {
            return Err(Error::InvalidReference);
        }
        let link = (i as u32 + 1) << 1;
        let values = marks
            .get_mut(range.clone())
            .ok_or(Error::InvalidReference)?;
        if link_weight.is_empty() {
            for mark in values {
                *mark |= link;
            }
        } else {
            values.fill(link);
        }
        previous = range.end;
    }
    let weight = if !input.bold.is_empty() {
        a.push_text(mode)?
    } else {
        Null
    };
    let link_weight = if !link_weight.is_empty() && !input.links.is_empty() {
        a.push_text(link_weight)?
    } else {
        Null
    };
    let mut runs = Vec::new();
    let mut start = 0;
    while start < count {
        let mark = marks[start];
        let mut end = start + 1;
        while end < count && marks[end] == mark {
            end += 1;
        }
        if runs.len() >= COLLECTION_LIMIT {
            return Err(Error::Limit("markdown runs"));
        }
        let link = mark >> 1;
        let attributes = if link != 0 {
            let target = String(input.links[link as usize - 1].1);
            let chosen = if mark & 1 == 1 { weight } else { link_weight };
            let fields = [("link", target), ("weight", chosen)];
            crate::builtins::locale::record(c, a, &fields[..if chosen == Null { 1 } else { 2 }])?
        } else if mark == 1 {
            crate::builtins::locale::record(c, a, &[("weight", weight)])?
        } else {
            Null
        };
        runs.push(SpanRun {
            location: start as u32,
            length: (end - start) as u32,
            attributes,
            attribute_bytes: rich::attribute_bytes(
                Values {
                    constants: c,
                    arena: a,
                },
                attributes,
            )?,
        });
        start = end;
    }
    let plain = runs.is_empty() || runs.len() == 1 && runs[0].attributes == Null;
    a.store_spans(c, input.text, if plain { &[] } else { &runs }, plain)
}
