use crate::binary::Constants;
use crate::model::Value::{self, Bool, Null, String};
use crate::span_storage::SpanRun;
use crate::values::{Arena, Error, Result, Values};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Attribute {
    Link,
    Emoji,
    Image,
    Quote,
    Spoiler,
}
pub(crate) struct Region {
    pub(crate) units: Range<u32>,
    pub(crate) value: Value,
}

pub(crate) fn regions(v: Values<'_>, id: u32, attr: Attribute) -> Result<Vec<Region>> {
    let p = v.spans(id)?;
    let name = match attr {
        Attribute::Link => "link",
        Attribute::Emoji => "emoji",
        Attribute::Image => "image",
        Attribute::Quote => "quote",
        Attribute::Spoiler => "spoiler",
    };
    let mut result: Vec<Region> = Vec::new();
    for run in p.runs {
        let val = v.lookup(run.attributes, name)?;
        if val == Null || attr == Attribute::Spoiler && val != Bool(true) {
            continue;
        }
        let end = run
            .location
            .checked_add(run.length)
            .ok_or(Error::InvalidReference)?;
        if let Some(last) = result.last_mut().filter(|r| r.units.end == run.location) {
            let merge = match (attr, last.value, val) {
                (Attribute::Link, String(a), String(b)) => v.string(a)? == v.string(b)?,
                (Attribute::Quote, a, b) => v.equal(a, b)?,
                (Attribute::Spoiler, _, _) => true,
                _ => false,
            };
            if merge {
                last.units.end = end;
                continue;
            }
        }
        result.push(Region {
            units: run.location..end,
            value: val,
        });
    }
    Ok(result)
}

pub(crate) fn slice(
    c: &Constants<'_>,
    a: &mut Arena,
    id: u32,
    start: i64,
    length: i64,
    composed_ends: Option<&[u32]>,
) -> Result<Value> {
    let (Ok(start), Ok(length)) = (u32::try_from(start), u32::try_from(length)) else {
        return Ok(Null);
    };
    let Some(end) = start.checked_add(length) else {
        return Ok(Null);
    };
    if length == 0 {
        return Ok(Null);
    }
    let v = Values {
        constants: c,
        arena: a,
    };
    let p = v.spans(id)?;
    let source = v.string(p.text)?;
    let (first, last) = if source.is_ascii() {
        let (i, j) = (start as usize, end as usize);
        if j > source.len() {
            return Ok(Null);
        }
        (i, j)
    } else {
        let max = source.encode_utf16().count() as u32;
        if end > max {
            return Ok(Null);
        }
        if start == 0 && end == max {
            return Ok(Value::Spans(id));
        }
        let ends =
            composed_ends.ok_or(Error::Unsupported("Foundation composed character ranges"))?;
        if ends.len() > source.len()
            || ends.first() == Some(&0)
            || ends.last() != Some(&max)
            || ends.windows(2).any(|p| p[0] >= p[1])
        {
            return Err(Error::InvalidReference);
        }
        if (start != 0 && ends.binary_search(&start).is_err()) || ends.binary_search(&end).is_err()
        {
            return Ok(Null);
        }
        let (mut units, mut first, mut last) = (0u32, None, None);
        for (i, ch) in source.char_indices() {
            if units == start {
                first = Some(i);
            }
            if units == end {
                last = Some(i);
                break;
            }
            units += ch.len_utf16() as u32;
        }
        (
            first.ok_or(Error::InvalidReference)?,
            last.or((units == end).then_some(source.len()))
                .ok_or(Error::InvalidReference)?,
        )
    };
    if first == 0 && last == source.len() {
        return Ok(Value::Spans(id));
    }
    let runs: Vec<_> = p
        .runs
        .iter()
        .filter_map(|&run| {
            let lo = start.max(run.location);
            let hi = end.min(run.location + run.length);
            (hi > lo).then(|| SpanRun {
                location: lo - start,
                length: hi - lo,
                ..run
            })
        })
        .collect();
    let plain =
        p.plain || runs.len() == 1 && runs[0].attributes == Null && runs[0].length == length;
    let String(text) = a.string(source[first..last].to_owned())? else {
        return Err(Error::InvalidReference);
    };
    a.store_spans(c, text, if plain { &[] } else { &runs }, plain)
}
