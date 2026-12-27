use super::frame::Writer;
use loom_runtime::{layout::page::TextItem, page::Snapshot};
use std::collections::BTreeSet;

#[derive(PartialOrd, Ord, PartialEq, Eq)]
enum Request {
    Text(u32, i64, u64, String),
    Image(String),
}

#[derive(Default)]
pub(super) struct Requests {
    items: BTreeSet<Request>,
    bytes: usize,
    full: bool,
}

impl Requests {
    fn add(&mut self, size: usize, make: impl FnOnce() -> Request) {
        if self.full {
            return;
        }
        if size > 1 << 20 || self.bytes + size + 64 > 16 << 20 {
            self.full = true;
        } else if self.items.insert(make()) {
            self.bytes += size + 64;
        }
    }

    pub(super) fn text(&mut self, item: TextItem<'_>, width: f64) {
        self.add(item.text.len(), || {
            Request::Text(
                item.instance,
                item.line_limit,
                width.to_bits(),
                item.text.to_owned(),
            )
        });
    }

    pub(super) fn image(&mut self, name: &str) {
        self.add(name.len(), || Request::Image(name.to_owned()));
    }

    pub(super) fn encode(&self, snapshot: Snapshot<'_, '_>) -> Option<Vec<u8>> {
        if self.full {
            return None;
        }
        let mut w = Writer(Vec::new());
        w.put(b"LPM1")?;
        w.count(self.items.len())?;
        let s = snapshot.session;
        for item in &self.items {
            match item {
                Request::Text(id, lines, width, text) => {
                    w.byte(0)?;
                    w.u32(*id)?;
                    w.string(text)?;
                    w.put(&lines.to_le_bytes())?;
                    w.put(&width.to_le_bytes())?;
                    let props = s
                        .instances()
                        .get(*id as usize)?
                        .properties
                        .slice(s.properties())?;
                    let metrics = props.iter().filter(|p| {
                        p.action.is_none()
                            && matches!(p.key, 24..=27 | 53 | 67 | 125 | 139 | 172 | 256 | 271)
                    });
                    w.count(metrics.clone().count())?;
                    for p in metrics {
                        w.put(&p.key.to_le_bytes())?;
                        w.value(s.values(), p.value, 0)?;
                    }
                }
                Request::Image(name) => {
                    w.byte(1)?;
                    w.string(name)?;
                }
            }
        }
        Some(w.0)
    }
}
