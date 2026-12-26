use super::page::PageLayout;
use super::style::flag;
use super::tree::{Kind, NIL};
use crate::identity::InstanceId;
use crate::model::{SlotId, Value};
use crate::session::{Event, Input, Session};
use crate::values::{Error, Result};

const SCROLL_BINDING: u16 = 228;
const GEOMETRY_BINDING: u16 = 229;
const ON_CHANGE: u16 = 36;
const FIELDS: usize = 10;
const SCROLL_NAMES: [&str; FIELDS] = [
    "contentHeight",
    "contentWidth",
    "fromBottom",
    "fromTrailing",
    "height",
    "rootX",
    "rootY",
    "width",
    "x",
    "y",
];
const PLAIN: [usize; 4] = [4, 5, 6, 7];

pub(super) struct Target {
    identity: InstanceId,
    element: u32,
    scroll: Option<SlotId>,
    geometry: Option<SlotId>,
    published: Option<[f64; FIELDS]>,
    previous: Option<[f64; FIELDS]>,
}

struct Report {
    element: u32,
    offset: Option<(SlotId, f64)>,
    geometry: Option<(SlotId, [f64; FIELDS])>,
    argument: std::result::Result<f64, [f64; FIELDS]>,
}

fn holds(session: &Session<'_>, slot: SlotId, v: f64) -> bool {
    match (session.state().get(slot.0 as usize), number(v)) {
        (Some(Value::Int(old)), Input::Int(new)) => *old == new,
        (Some(Value::Double(old)), Input::Double(new)) => *old == new,
        _ => false,
    }
}

fn number(v: f64) -> Input<'static> {
    if !v.is_finite() {
        Input::Int(0)
    } else if v == v.round() && v.abs() < 1e15 {
        Input::Int(v as i64)
    } else {
        Input::Double(v)
    }
}

fn fields(values: &[f64; FIELDS], scrolls: bool) -> Vec<(&'static str, Input<'static>)> {
    let all = 0..FIELDS;
    all.filter(|at| scrolls || PLAIN.contains(at))
        .map(|at| (SCROLL_NAMES[at], number(values[at])))
        .collect()
}

impl PageLayout {
    pub(super) fn find_targets(&mut self, session: &Session<'_>) -> Result<()> {
        let mut old = std::mem::take(&mut self.targets);
        for (index, instance) in session.instances().iter().enumerate() {
            let props = instance
                .properties
                .slice(session.properties())
                .ok_or(Error::InvalidReference)?;
            let slot = |key| {
                let prop = props.iter().rev().find(|p| p.key == key)?;
                prop.binding.or(match prop.value {
                    Value::Int(slot) => u32::try_from(slot).ok().map(SlotId),
                    _ => None,
                })
            };
            let (scroll, geometry) = (slot(SCROLL_BINDING), slot(GEOMETRY_BINDING));
            if scroll.is_none() && geometry.is_none() {
                continue;
            }
            let known = old.iter().position(|t| t.identity == instance.identity);
            let (published, previous) = known.map_or((None, None), |at| {
                let target = old.swap_remove(at);
                (target.published, target.previous)
            });
            self.targets.push(Target {
                identity: instance.identity,
                element: self.element(index).ok_or(Error::InvalidReference)?,
                scroll,
                geometry,
                published,
                previous,
            });
        }
        Ok(())
    }

    fn geometry(&self, e: u32) -> [f64; FIELDS] {
        let tree = &self.layout.tree;
        let frame = tree.n(e).frame;
        let (mut x, mut y) = (frame.x, frame.y);
        let mut host = tree.host(e);
        while let Some(h) = host {
            x += tree.n(h).frame.x;
            y += tree.n(h).frame.y;
            host = tree.host(h);
        }
        let (offset, content) = (tree.offset(e), tree.content(e));
        [
            content.height,
            content.width,
            (tree.max_offset(e) - offset.y).max(0.0),
            (content.width - frame.width - offset.x).max(0.0),
            frame.height,
            x,
            y,
            frame.width,
            offset.x,
            offset.y,
        ]
    }

    fn unseen(&self, e: u32) -> bool {
        let tree = &self.layout.tree;
        let node = tree.n(e);
        tree.style(e).has(flag::HIDDEN) || (node.parent == NIL && e != self.root())
    }

    pub(super) fn publish(&mut self, session: &mut Session<'_>) -> Result<bool> {
        let mut reports = Vec::new();
        for at in 0..self.targets.len() {
            let e = self.targets[at].element;
            if self.unseen(e) {
                continue;
            }
            let now = self.geometry(e);
            let kind = self.layout.tree.n(e).kind;
            let scrolls = matches!(kind, Kind::Scroll | Kind::HScroll);
            let position = if kind == Kind::HScroll { now[8] } else { now[9] };
            let target = &mut self.targets[at];
            let geometry = target.geometry.filter(|_| {
                if target.published == Some(now) {
                    target.previous = None;
                    return false;
                }
                if target.previous == Some(now) {
                    return false;
                }
                target.previous = target.published.replace(now);
                true
            });
            reports.push(Report {
                element: e,
                offset: target.scroll.map(|slot| (slot, position)),
                geometry: geometry.map(|slot| (slot, now)),
                argument: if scrolls { Ok(position) } else { Err(now) },
            });
        }
        let mut changed = false;
        for report in &reports {
            let before = session.revision();
            if let Some((slot, position)) = report.offset
                && !holds(session, slot, position)
            {
                session.step(&[Event::Set(slot, number(position))])?;
                self.note(session);
            }
            if let Some((slot, values)) = &report.geometry {
                let kind = self.layout.tree.n(report.element).kind;
                let scrolls = matches!(kind, Kind::Scroll | Kind::HScroll);
                let record = fields(values, scrolls);
                session.step(&[Event::Set(*slot, Input::Record(&record))])?;
                self.note(session);
            }
            if session.revision() == before {
                continue;
            }
            changed = true;
            let identity = self.identity(report.element);
            let found = session.instances().iter().position(|i| i.identity == identity);
            let Some(instance) = found else { continue };
            let handles = session.instances()[instance]
                .properties
                .slice(session.properties())
                .is_some_and(|p| p.iter().any(|p| p.key == ON_CHANGE && p.action.is_some()));
            if !handles {
                continue;
            }
            let record;
            let argument = match &report.argument {
                Ok(position) => number(*position),
                Err(values) => {
                    record = fields(values, false);
                    Input::Record(&record)
                }
            };
            session.step(&[Event::ActivateWith {
                instance: instance as u32,
                property: ON_CHANGE,
                arguments: &[argument],
            }])?;
        }
        Ok(changed)
    }
}
