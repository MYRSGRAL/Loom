use super::values::export;
use crate::{Value, json, protocol::encode};
use loom_runtime::{
    host::PureHost,
    model::Value as Runtime,
    session::Input,
    values::{Error, Result, Values},
};
use std::{collections::BTreeMap, sync::Mutex};

fn field<'a>(value: Input<'a>, name: &str) -> Option<Input<'a>> {
    let Input::Record(entries) = value else {
        return None;
    };
    entries
        .iter()
        .find_map(|&(key, v)| (key == name).then_some(v))
}

#[derive(Default)]
struct Trace {
    calls: Vec<(String, String)>,
    cursors: BTreeMap<String, usize>,
    failure: Option<String>,
    bytes: usize,
}
pub(super) struct Mocks<'a> {
    scripts: BTreeMap<&'a str, Input<'a>>,
    trace: Mutex<Trace>,
}
impl<'a> Mocks<'a> {
    pub(super) fn new(scripts: impl Iterator<Item = (&'a str, Input<'a>)>) -> Self {
        Self {
            scripts: scripts.collect(),
            trace: Mutex::default(),
        }
    }
    pub(super) fn take(
        &self,
        calls: &mut Vec<(String, Vec<Value>)>,
    ) -> std::result::Result<(), String> {
        let mut trace = self.trace.lock().map_err(|_| "mock trace unavailable")?;
        if let Some(err) = trace.failure.take() {
            return Err(err);
        }
        for (name, args) in trace.calls.drain(..) {
            let Some(Value::List(args)) = json::read(args.as_bytes(), 1 << 20, 66, false) else {
                return Err("invalid mock arguments".into());
            };
            calls.push((name, std::rc::Rc::unwrap_or_clone(args)));
        }
        Ok(())
    }
}
impl PureHost for Mocks<'_> {
    fn reply(&self, name: &str, values: Values<'_>, args: &[Runtime]) -> Result<Option<Input<'_>>> {
        let args = args
            .iter()
            .map(|&v| export(values, v).map_err(|_| Error::InvalidReference))
            .collect::<Result<Vec<_>>>()?;
        let mut trace = self.trace.lock().map_err(|_| Error::InvalidReference)?;
        let mut v = self.scripts.get(name).copied().unwrap_or(Input::Null);
        if let Some(sequence) = field(v, "sequence") {
            let cursor = trace.cursors.entry(name.to_owned()).or_default();
            let entry = if let Input::List(items) = sequence {
                items.get(*cursor)
            } else {
                None
            };
            if let Some(entry) = entry {
                *cursor += 1;
                v = *entry;
            } else {
                let message = format!("{name}: mock responses exhausted at call {}", *cursor + 1);
                trace.failure.get_or_insert(message);
                v = Input::Null;
            }
        } else if let Some(table @ Input::Record(_)) = field(v, "byArgument") {
            v = field(table, &args.first().map(Value::text).unwrap_or_default())
                .unwrap_or(Input::Null);
        }
        let encoded = encode(&Value::list(args));
        trace.bytes += name.len() + encoded.len() + 48;
        if trace.bytes > 16 << 20 {
            return Err(Error::Limit("mock calls"));
        }
        trace.calls.push((name.to_owned(), encoded));
        let wrapped = ["reply", "replies", "publish"]
            .iter()
            .any(|k| field(v, k).is_some());
        Ok(Some(field(v, "value").unwrap_or(if wrapped {
            Input::Null
        } else {
            v
        })))
    }
}
