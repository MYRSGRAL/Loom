use crate::{
    model::{NodeId, Value},
    session::Instance,
    values::{Error, Result, STATE_BYTES, Values},
};
use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, Default, Hash, Eq, PartialEq)]
pub struct InstanceId(pub u64);

#[derive(Hash, Eq, PartialEq)]
struct Address {
    parent: Option<InstanceId>,
    node: NodeId,
    row: Option<Vec<u8>>,
}

fn put(out: &mut Vec<u8>, bytes: &[u8], left: &mut usize) -> Result<()> {
    *left = left
        .checked_sub(bytes.len())
        .ok_or(Error::Limit("row identity bytes"))?;
    out.extend_from_slice(bytes);
    Ok(())
}

fn sized(out: &mut Vec<u8>, bytes: &[u8], left: &mut usize) -> Result<()> {
    let size = u32::try_from(bytes.len()).map_err(|_| Error::Limit("row identity bytes"))?;
    put(out, &size.to_le_bytes(), left)?;
    put(out, bytes, left)
}

fn encode(
    values: Values<'_>,
    value: Value,
    out: &mut Vec<u8>,
    left: &mut usize,
    depth: usize,
) -> Result<()> {
    if depth > 128 {
        return Err(Error::Limit("row identity depth"));
    }
    let tag = match value {
        Value::Null => 0,
        Value::Bool(false) => 1,
        Value::Bool(true) => 2,
        Value::Int(_) => 3,
        Value::Double(_) => 4,
        Value::String(_) => 5,
        Value::List(_) => 6,
        Value::Record(_) => 7,
        Value::Spans(_) => 8,
    };
    put(out, &[tag], left)?;
    match value {
        Value::Int(i) => put(out, &i.to_le_bytes(), left)?,
        Value::Double(d) => {
            if d.is_nan() {
                return Err(Error::Unsupported("NaN row identity"));
            }
            let bits = if d == 0.0 { 0 } else { d.to_bits() };
            put(out, &bits.to_le_bytes(), left)?;
        }
        Value::String(id) => sized(out, values.key(id)?.as_bytes(), left)?,
        Value::List(range) => {
            put(out, &range.count.to_le_bytes(), left)?;
            for &v in values.list(range)? {
                encode(values, v, out, left, depth + 1)?;
            }
        }
        Value::Record(id) => {
            let (keys, items) = values.record(id)?;
            put(out, &(keys.len() as u32).to_le_bytes(), left)?;
            for (&key, &v) in keys.iter().zip(items) {
                sized(out, values.key(key)?.as_bytes(), left)?;
                encode(values, v, out, left, depth + 1)?;
            }
        }
        Value::Spans(id) => {
            let spans = values.spans(id)?;
            sized(out, values.key(spans.text)?.as_bytes(), left)?;
            put(out, &[u8::from(spans.plain)], left)?;
            put(out, &(spans.runs.len() as u32).to_le_bytes(), left)?;
            for run in spans.runs {
                put(out, &run.location.to_le_bytes(), left)?;
                put(out, &run.length.to_le_bytes(), left)?;
                encode(values, run.attributes, out, left, depth + 1)?;
            }
        }
        _ => (),
    }
    Ok(())
}

fn address(
    instances: &[Instance],
    index: usize,
    values: Values<'_>,
    left: &mut usize,
) -> Result<Address> {
    let i = &instances[index];
    let parent = i.parent.map(|p| instances[p as usize].identity);
    let row = i
        .row_key
        .map(|v| {
            let mut bytes = Vec::new();
            encode(values, v, &mut bytes, left, 0)?;
            Ok(bytes)
        })
        .transpose()?;
    Ok(Address {
        parent,
        node: i.node,
        row,
    })
}

#[derive(Default)]
struct Occurrences {
    first: Option<InstanceId>,
    duplicates: VecDeque<InstanceId>,
}

impl Occurrences {
    fn push(&mut self, id: InstanceId) {
        if self.first.is_none() {
            self.first = Some(id);
        } else {
            self.duplicates.push_back(id);
        }
    }
    fn pop(&mut self) -> Option<InstanceId> {
        self.first.take().or_else(|| self.duplicates.pop_front())
    }
}

pub(crate) struct Identities {
    old: HashMap<Address, Occurrences>,
    next: u64,
    left: usize,
}

impl Identities {
    pub(crate) fn new(next: u64) -> Self {
        Self {
            old: HashMap::new(),
            next,
            left: STATE_BYTES,
        }
    }

    pub(crate) fn resume(next: u64, prior: &[Instance], values: Values<'_>) -> Result<Self> {
        Self::resume_indices(next, prior, values, 0..prior.len())
    }

    pub(crate) fn resume_indices(
        next: u64,
        prior: &[Instance],
        values: Values<'_>,
        indices: impl Iterator<Item = usize>,
    ) -> Result<Self> {
        let mut ids = Self::new(next);
        ids.old.reserve(indices.size_hint().0);
        let mut left = STATE_BYTES;
        for index in indices {
            let i = &prior[index];
            ids.old
                .entry(address(prior, index, values, &mut left)?)
                .or_default()
                .push(i.identity);
        }
        Ok(ids)
    }

    pub(crate) fn next(&self) -> u64 {
        self.next
    }

    pub(crate) fn assign(
        &mut self,
        instances: &[Instance],
        index: usize,
        values: Values<'_>,
    ) -> Result<InstanceId> {
        if !self.old.is_empty() {
            let address = address(instances, index, values, &mut self.left)?;
            if let Some(id) = self.old.get_mut(&address).and_then(Occurrences::pop) {
                return Ok(id);
            }
        }
        let id = InstanceId(self.next);
        self.next = self
            .next
            .checked_add(1)
            .ok_or(Error::Limit("instance identities"))?;
        Ok(id)
    }
}
