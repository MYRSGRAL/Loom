use crate::{Edit, Fix};
use std::ops::Range;

pub(super) struct Repair {
    units: Vec<u16>,
}

fn words(text: &str) -> impl Iterator<Item = &str> + Clone {
    text.split(|c: char| c != '_' && !c.is_alphanumeric()).filter(|word| !word.is_empty())
}

impl Repair {
    pub fn new(source: &str) -> Self {
        Self { units: source.encode_utf16().collect() }
    }

    fn text(&self, range: Range<usize>) -> String {
        String::from_utf16_lossy(&self.units[range])
    }

    fn call(&self, name: &str, offset: usize) -> Option<Range<usize>> {
        let mut i = offset;
        for unit in name.encode_utf16() {
            if self.units.get(i) != Some(&unit) {
                return None;
            }
            i += 1;
        }
        if self.units.get(i) != Some(&40) {
            return None;
        }
        let mut depths = vec![0u16];
        let mut quoted = false;
        while i < self.units.len().min(offset + 2000) {
            let unit = self.units[i];
            i += 1;
            let next = self.units.get(i).copied();
            if quoted {
                if unit == 92 {
                    i += 1;
                    if next == Some(40) {
                        quoted = false;
                        depths.push(1);
                    }
                } else if unit == 34 {
                    quoted = false;
                }
                continue;
            }
            match unit {
                34 => quoted = true,
                47 if matches!(next, Some(47 | 42)) => return None,
                40 => *depths.last_mut()? += 1,
                41 => {
                    let d = depths.last_mut()?;
                    *d -= 1;
                    if *d == 0 {
                        depths.pop();
                        if depths.is_empty() {
                            return Some(offset..i);
                        }
                        quoted = true;
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn line(&self, offset: usize) -> Range<usize> {
        let start = self.units[..offset].iter().rposition(|&c| c == 10).map_or(0, |i| i + 1);
        let end = self.units[offset..].iter().position(|&c| c == 10).map_or(self.units.len(), |i| offset + i + 1);
        start..end
    }

    pub fn remove_state(&self, source: &str, slot: &str, name: &str, offset: usize) -> Option<Box<Fix>> {
        let call = self.call(name, offset)?;
        if words(source).filter(|&word| word == slot).take(2).count() != 1 {
            return None;
        }
        let line = self.line(offset);
        let before = self.text(line.start..offset);
        let mut tokens = words(&before);
        if tokens.next() != Some("state") || tokens.next() != Some(slot) || slot == "state" {
            return None;
        }
        let end = line.end.max(call.end);
        if tokens.clone().any(|t| t == "state")
            || tokens.last() != Some("from")
            || !self.text(call.end..end).trim().is_empty()
        {
            return None;
        }
        Some(Box::new(Fix(vec![Edit { offset: line.start, old: self.text(line.start..end), new: String::new() }])))
    }
}

use std::collections::{HashMap, HashSet};

pub(super) struct Shared<'a> {
    pub search: &'a str,
    pub offset: usize,
    pub pass: usize,
    pub inner: HashSet<&'a str>,
}

pub(super) struct Hoist<'a> {
    repair: Repair,
    taken: HashSet<&'a str>,
    names: HashMap<(usize, String), String>,
}

impl Repair {
    fn statement(&self, offset: usize) -> Option<(usize, &'static str)> {
        let tail = self.units.get(offset..)?;
        if tail.starts_with(&[102, 111, 114, 32]) {
            return Some((offset, "for"));
        }
        let line = self.line(offset);
        let start = line.start + self.units[line.clone()].iter().take_while(|&&c| c == 32 || c == 9).count();
        (start > line.start && start < offset && self.units[start..].starts_with(&[108, 101, 116, 32]))
            .then_some((start, "let"))
    }
}

impl<'a> Hoist<'a> {
    pub fn new(source: &'a str) -> Self {
        Self { repair: Repair::new(source), taken: words(source).collect(), names: HashMap::new() }
    }

    pub fn fix(&mut self, target: &Shared<'_>, shared: &[(usize, Shared<'_>)]) -> Option<Box<Fix>> {
        let r = &self.repair;
        let (place, word) = r.statement(target.pass)?;
        if place >= target.offset {
            return None;
        }
        let name = target.search;
        let first = r.call(name, target.offset)?;
        let expression = r.text(first.clone());
        let mut offsets: Vec<usize> = shared
            .iter()
            .filter_map(|(_, s)| {
                if s.search != name
                    || words(&expression).any(|w| s.inner.contains(w))
                    || r.statement(s.pass)?.0 != place
                {
                    return None;
                }
                let range = r.call(name, s.offset)?;
                (r.units[range] == r.units[first.clone()]).then_some(s.offset)
            })
            .collect();
        if !offsets.contains(&target.offset) {
            return None;
        }
        offsets.sort_unstable();
        let key = (place, expression.clone());
        let local = if let Some(known) = self.names.get(&key) {
            known.clone()
        } else {
            let mut chars = name.chars();
            let base = format!("shared{}{}", chars.next()?.to_uppercase(), chars.as_str());
            let fresh = (1..=99)
                .map(|i| if i == 1 { base.clone() } else { format!("{base}{i}") })
                .find(|s| !self.taken.contains(s.as_str()) && !self.names.values().any(|v| v == s))?;
            self.names.insert(key, fresh.clone());
            fresh
        };
        if word == "for" {
            let head = r.text(place..first.start);
            if let Some(index) = head.find(&format!(" in {expression} ")) {
                offsets.push(place + head[..index].encode_utf16().count() + 4);
            }
        }
        let line = r.text(r.line(place));
        let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
        let end = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
        let mut edits = vec![Edit {
            offset: place,
            old: word.into(),
            new: format!("let {local} = {expression}{end}{indent}{word}"),
        }];
        edits.extend(offsets.into_iter().map(|offset| Edit { offset, old: expression.clone(), new: local.clone() }));
        Some(Box::new(Fix(edits)))
    }
}
