use crate::binary::Constants;
use crate::model::{StringId, TableRange, Value};
use crate::number;

pub const STRING_BYTES: usize = 1 << 20;
pub const VALUE_NODES: usize = 1 << 20;
pub const VALUE_DEPTH: usize = 32;
pub const STATE_BYTES: usize = 16 << 20;
pub const COLLECTION_LIMIT: usize = 100_000;
pub(crate) const DYNAMIC: u32 = 1 << 31;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidReference,
    Limit(&'static str),
    Unsupported(&'static str),
    Builtin(u8),
    UnboundFunction(u32),
    MissingReply(u32),
    AccessDenied,
    PageFault,
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Default)]
pub(crate) struct Arena {
    pub(crate) forms: Option<std::sync::Arc<crate::builtins::canonical::Forms>>,
    pub(crate) spans: crate::span_storage::SpanStorage,
    text: String,
    ends: Vec<u32>,
    items: Vec<Value>,
    keys: Vec<StringId>,
    records: Vec<(TableRange, TableRange)>,
    bytes: usize,
}

impl Arena {
    pub(crate) fn charge(&mut self, size: usize) -> Result<()> {
        if size > STATE_BYTES - self.bytes {
            return Err(Error::Limit("value arena"));
        }
        self.bytes += size;
        Ok(())
    }

    pub(crate) fn string(&mut self, text: String) -> Result<Value> {
        self.push_text(&text)
    }

    pub(crate) fn push_text(&mut self, text: &str) -> Result<Value> {
        if text.len() > STRING_BYTES {
            return Ok(Value::Null);
        }
        self.charge(text.len() + size_of::<u32>())?;
        let id = StringId(DYNAMIC | self.ends.len() as u32);
        self.text.push_str(text);
        self.ends.push(self.text.len() as u32);
        Ok(Value::String(id))
    }

    pub(crate) fn list(&mut self, items: &[Value]) -> Result<Value> {
        if items.len() > COLLECTION_LIMIT {
            return Ok(Value::Null);
        }
        self.charge(size_of_val(items))?;
        let start = DYNAMIC | self.items.len() as u32;
        self.items.extend_from_slice(items);
        Ok(Value::List(TableRange {
            start,
            count: items.len() as u32,
        }))
    }

    pub(crate) fn record(
        &mut self,
        constants: &Constants<'_>,
        keys: &[StringId],
        values: &[Value],
    ) -> Result<Value> {
        if keys.len() != values.len() || keys.len() > COLLECTION_LIMIT {
            return Err(Error::InvalidReference);
        }
        let mut fields = std::collections::BTreeMap::new();
        for (&key, &value) in keys.iter().zip(values) {
            let view = Values {
                constants,
                arena: self,
            };
            let name = view.string(key)?;
            if !name.is_ascii() && self.forms.is_none() {
                return Err(Error::Unsupported("Unicode record ordering"));
            }
            let name = view.canonical(name)?;
            fields
                .entry(name)
                .and_modify(|pair: &mut (StringId, Value)| pair.1 = value)
                .or_insert((key, value));
        }
        let (keys, values): (Vec<_>, Vec<_>) = fields.into_values().unzip();
        self.record_ordered(constants, &keys, &values)
    }

    pub(crate) fn shared_shape<'s>(
        &self,
        constants: &Constants<'_>,
        names: impl ExactSizeIterator<Item = Result<&'s str>>,
    ) -> Result<Option<TableRange>> {
        let Some(&(range, _)) = self.records.last() else {
            return Ok(None);
        };
        if range.count as usize != names.len() {
            return Ok(None);
        }
        let keys = range.slice(&self.keys).ok_or(Error::InvalidReference)?;
        let view = Values {
            constants,
            arena: self,
        };
        for (&key, name) in keys.iter().zip(names) {
            if view.string(key)? != name? {
                return Ok(None);
            }
        }
        Ok(Some(range))
    }

    pub(crate) fn record_ordered(
        &mut self,
        constants: &Constants<'_>,
        keys: &[StringId],
        items: &[Value],
    ) -> Result<Value> {
        if keys.len() != items.len() || keys.len() > COLLECTION_LIMIT {
            return Err(Error::InvalidReference);
        }
        let view = Values {
            constants,
            arena: self,
        };
        for &key in keys {
            view.string(key)?;
        }
        if let Some(shape) = self.shared_shape(constants, keys.iter().map(|&id| view.string(id)))? {
            return self.shaped(shape, items);
        }
        self.charge(size_of_val(keys))?;
        let shape = TableRange {
            start: self.keys.len() as u32,
            count: keys.len() as u32,
        };
        self.keys.extend_from_slice(keys);
        self.shaped(shape, items)
    }

    pub(crate) fn shaped(&mut self, shape: TableRange, items: &[Value]) -> Result<Value> {
        if shape.count as usize != items.len() || shape.slice(&self.keys).is_none() {
            return Err(Error::InvalidReference);
        }
        self.charge(size_of::<(TableRange, TableRange)>() + size_of_val(items))?;
        let values = TableRange {
            start: self.items.len() as u32,
            count: shape.count,
        };
        self.items.extend_from_slice(items);
        let id = DYNAMIC | self.records.len() as u32;
        self.records.push((shape, values));
        Ok(Value::Record(id))
    }
}

#[derive(Clone, Copy)]
pub struct Values<'a> {
    pub(crate) constants: &'a Constants<'a>,
    pub(crate) arena: &'a Arena,
}

impl<'a> Values<'a> {
    pub fn string(self, id: StringId) -> Result<&'a str> {
        if id.0 < DYNAMIC {
            return self.constants.string(id).ok_or(Error::InvalidReference);
        }
        let i = (id.0 - DYNAMIC) as usize;
        let end = *self.arena.ends.get(i).ok_or(Error::InvalidReference)?;
        let start = if i == 0 { 0 } else { self.arena.ends[i - 1] };
        self.arena
            .text
            .get(start as usize..end as usize)
            .ok_or(Error::InvalidReference)
    }

    pub(crate) fn canonical<'s>(self, text: &'s str) -> Result<&'s str>
    where
        'a: 's,
    {
        if text.is_ascii() {
            return Ok(text);
        }
        match self.arena.forms.as_deref() {
            Some(forms) => forms.key(text),
            None => Ok(text),
        }
    }

    pub(crate) fn key(self, id: StringId) -> Result<&'a str> {
        self.canonical(self.string(id)?)
    }

    pub fn list(self, range: TableRange) -> Result<&'a [Value]> {
        if range.start < DYNAMIC {
            return self.constants.list(range).ok_or(Error::InvalidReference);
        }
        TableRange {
            start: range.start - DYNAMIC,
            ..range
        }
        .slice(&self.arena.items)
        .ok_or(Error::InvalidReference)
    }

    pub fn record(self, id: u32) -> Result<(&'a [StringId], &'a [Value])> {
        if id < DYNAMIC {
            return self.constants.record(id).ok_or(Error::InvalidReference);
        }
        let (keys, values) = self
            .arena
            .records
            .get((id - DYNAMIC) as usize)
            .ok_or(Error::InvalidReference)?;
        Ok((
            keys.slice(&self.arena.keys)
                .ok_or(Error::InvalidReference)?,
            values
                .slice(&self.arena.items)
                .ok_or(Error::InvalidReference)?,
        ))
    }

    pub(crate) fn consumed(self, value: Value) -> Result<usize> {
        let mut remaining = VALUE_NODES - 1;
        Ok(
            if self.consume_children(value, &mut remaining, VALUE_DEPTH)? {
                VALUE_NODES - remaining
            } else {
                VALUE_NODES + 1
            },
        )
    }

    fn consume_children(self, value: Value, remaining: &mut usize, depth: usize) -> Result<bool> {
        let items = match value {
            Value::List(range) => self.list(range)?,
            Value::Record(id) => self.record(id)?.1,
            _ => return Ok(true),
        };
        if items.is_empty() {
            return Ok(true);
        }
        if depth == 0 || items.len() > *remaining {
            return Ok(false);
        }
        *remaining -= items.len();
        for &child in items {
            if matches!(child, Value::List(_) | Value::Record(_))
                && !self.consume_children(child, remaining, depth - 1)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn truth(self, v: Value) -> Result<bool> {
        Ok(match v {
            Value::Null => false,
            Value::Bool(b) => b,
            Value::Int(i) => i != 0,
            Value::Double(d) => d != 0.0,
            Value::String(id) => !self.string(id)?.is_empty(),
            Value::List(range) => !self.list(range)?.is_empty(),
            Value::Record(id) => !self.record(id)?.0.is_empty(),
            Value::Spans(id) => {
                let spans = self.spans(id)?;
                !spans.plain || !self.string(spans.text)?.is_empty()
            }
        })
    }

    pub fn double(self, v: Value) -> Option<f64> {
        match v {
            Value::Int(i) => Some(i as f64),
            Value::Double(d) => Some(d),
            Value::Bool(b) => Some(u8::from(b) as f64),
            Value::String(id) => number::parse_double(self.string(id).ok()?),
            _ => None,
        }
    }

    pub fn integer(self, v: Value) -> Option<i64> {
        match v {
            Value::Int(i) => Some(i),
            Value::Double(d) if d.abs() < 9.2e18 => Some(d as i64),
            Value::Bool(b) => Some(i64::from(b)),
            Value::String(id) => number::parse_int(self.string(id).ok()?),
            _ => None,
        }
    }

    pub fn text(self, value: Value) -> Result<String> {
        let mut out = String::new();
        self.append(value, &mut out, 0)?;
        Ok(out)
    }

    fn append(self, value: Value, out: &mut String, depth: usize) -> Result<()> {
        if depth > 128 {
            return Err(Error::Limit("value depth"));
        }
        if out.len() >= STRING_BYTES {
            return Ok(());
        }
        match value {
            Value::Null => (),
            Value::Bool(b) => emit(out, if b { "true" } else { "false" }),
            Value::Int(i) => emit(out, &i.to_string()),
            Value::Double(d) if d.trunc() == d && d.abs() < 9.2e18 => {
                emit(out, &(d as i64).to_string())
            }
            Value::Double(d) => emit(out, &number::double_text(d)),
            Value::String(id) => emit(out, self.string(id)?),
            Value::List(range) => {
                emit(out, "[");
                for (i, &item) in self.list(range)?.iter().enumerate() {
                    if out.len() >= STRING_BYTES {
                        break;
                    }
                    if i != 0 {
                        emit(out, ", ");
                    }
                    self.append(item, out, depth + 1)?;
                }
                emit(out, "]");
            }
            Value::Record(id) => {
                emit(out, "{");
                let (keys, values) = self.record(id)?;
                for (i, (&key, &item)) in keys.iter().zip(values).enumerate() {
                    if out.len() >= STRING_BYTES {
                        break;
                    }
                    if i != 0 {
                        emit(out, ", ");
                    }
                    emit(out, self.string(key)?);
                    emit(out, ": ");
                    self.append(item, out, depth + 1)?;
                }
                emit(out, "}");
            }
            Value::Spans(id) => emit(out, self.string(self.spans(id)?.text)?),
        }
        Ok(())
    }

    pub(crate) fn charge_state(self, v: Value, remaining: &mut usize, depth: usize) -> Result<()> {
        let limit = Error::Limit("state memory limit");
        if depth > VALUE_DEPTH {
            return Err(limit);
        }
        *remaining = remaining.checked_sub(16).ok_or(limit.clone())?;
        let items = match v {
            Value::String(id) => {
                *remaining = remaining.checked_sub(self.string(id)?.len()).ok_or(limit)?;
                return Ok(());
            }
            Value::List(range) => self.list(range)?,
            Value::Record(id) => {
                let (keys, values) = self.record(id)?;
                for &key in keys {
                    *remaining = remaining
                        .checked_sub(self.string(key)?.len())
                        .ok_or(limit.clone())?;
                }
                values
            }
            Value::Spans(id) => {
                let spans = self.spans(id)?;
                *remaining = remaining
                    .checked_sub(self.string(spans.text)?.len())
                    .ok_or(limit.clone())?;
                for run in spans.runs {
                    *remaining = remaining
                        .checked_sub(32 + run.attribute_bytes as usize)
                        .ok_or(limit.clone())?;
                }
                return Ok(());
            }
            _ => return Ok(()),
        };
        if items.len() > COLLECTION_LIMIT {
            return Err(limit);
        }
        for &item in items {
            self.charge_state(item, remaining, depth + 1)?;
        }
        Ok(())
    }
}

fn emit(out: &mut String, s: &str) {
    let remaining = STRING_BYTES.saturating_sub(out.len());
    if s.len() <= remaining {
        out.push_str(s);
    } else if remaining > 0 {
        out.push_str(&String::from_utf8_lossy(&s.as_bytes()[..remaining]));
    }
}

impl Values<'_> {
    pub(crate) fn transfer(self, value: Value, into: &mut Arena, depth: usize) -> Result<Value> {
        if depth > 128 {
            return Err(Error::Limit("value depth"));
        }
        match value {
            Value::String(id) if id.0 >= DYNAMIC => into.push_text(self.string(id)?),
            Value::List(range) if range.start >= DYNAMIC => {
                let items = self
                    .list(range)?
                    .iter()
                    .map(|&v| self.transfer(v, into, depth + 1))
                    .collect::<Result<Vec<_>>>()?;
                into.list(&items)
            }
            Value::Record(id) if id >= DYNAMIC => {
                let (keys, items) = self.record(id)?;
                let items = items
                    .iter()
                    .map(|&v| self.transfer(v, into, depth + 1))
                    .collect::<Result<Vec<_>>>()?;
                if let Some(shape) =
                    into.shared_shape(self.constants, keys.iter().map(|&k| self.string(k)))?
                {
                    return into.shaped(shape, &items);
                }
                let keys = keys
                    .iter()
                    .map(|&key| {
                        let Value::String(key) =
                            self.transfer(Value::String(key), into, depth + 1)?
                        else {
                            return Err(Error::InvalidReference);
                        };
                        Ok(key)
                    })
                    .collect::<Result<Vec<_>>>()?;
                into.record_ordered(self.constants, &keys, &items)
            }
            Value::Spans(id) => self.transfer_spans(id, into, depth),
            v => Ok(v),
        }
    }
}

pub(crate) struct ArenaMark {
    ends: usize,
    items: usize,
    keys: usize,
    records: usize,
    spans: (usize, usize),
    bytes: usize,
}

impl Arena {
    pub(crate) fn compaction_threshold(&self) -> usize {
        self.bytes + ((STATE_BYTES - self.bytes) / 2).min(STATE_BYTES / 4)
    }

    pub(crate) fn used_bytes(&self) -> usize {
        self.bytes
    }
    pub(crate) fn mark(&self) -> ArenaMark {
        ArenaMark {
            ends: self.ends.len(),
            items: self.items.len(),
            keys: self.keys.len(),
            records: self.records.len(),
            spans: self.spans.mark(),
            bytes: self.bytes,
        }
    }
    pub(crate) fn rewind(&mut self, m: ArenaMark) {
        self.ends.truncate(m.ends);
        self.text
            .truncate(self.ends.last().copied().unwrap_or(0) as usize);
        self.items.truncate(m.items);
        self.keys.truncate(m.keys);
        self.records.truncate(m.records);
        self.spans.rewind(m.spans);
        self.bytes = m.bytes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Input;

    #[test]
    fn adjacent_host_records_share_keys_and_keep_duplicate_resolution() {
        let c = Constants::default();
        let mut a = Arena::default();
        let fields = [("age", Input::Int(7)), ("name", Input::Text("Zoë"))];
        for _ in 0..5000 {
            Input::Record(&fields).value(&c, &mut a).unwrap();
        }
        assert_eq!(a.keys.len(), 2);
        assert_eq!(a.ends.len(), 5002);
        let last = Input::Record(&[
            ("name", Input::Text("1")),
            ("age", Input::Int(3)),
            ("name", Input::Text("2")),
        ])
        .value(&c, &mut a)
        .unwrap();
        let v = Values {
            constants: &c,
            arena: &a,
        };
        assert_eq!(v.text(last).unwrap(), "{age: 3, name: 2}");
        assert_eq!(
            v.text(Value::Record(DYNAMIC)).unwrap(),
            "{age: 7, name: Zoë}"
        );
        assert_eq!(a.keys.len(), 2);
    }

    #[test]
    fn ordered_keys_keep_their_original_spelling_across_arena_transfer_and_rollback() {
        let c = Constants::default();
        let mut a = Arena::default();
        let Value::String(key) = a.push_text("e\u{301}").unwrap() else {
            panic!()
        };
        let item = a.push_text("猫").unwrap();
        let record = a.record_ordered(&c, &[key], &[item]).unwrap();
        let src = Values {
            constants: &c,
            arena: &a,
        };
        let mut b = Arena::default();
        let saved = src.transfer(record, &mut b, 0).unwrap();
        let checkpoint = b.mark();
        b.push_text("🌎").unwrap();
        b.push_text("").unwrap();
        b.rewind(checkpoint);
        let second = src.transfer(record, &mut b, 0).unwrap();
        let dest = Values {
            constants: &c,
            arena: &b,
        };
        assert_eq!(b.keys.len(), 1);
        for value in [saved, second] {
            assert_eq!(dest.text(value).unwrap(), "{e\u{301}: 猫}");
        }
        assert_eq!(
            dest.string(StringId(u32::MAX)),
            Err(Error::InvalidReference)
        );
    }
}
