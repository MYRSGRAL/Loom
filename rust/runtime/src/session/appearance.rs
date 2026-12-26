use super::*;
use crate::layout::{
    box_model::Size,
    page::{PageLayout, TextHost},
    tree::Kind,
};
use std::collections::HashSet;

pub(super) struct View {
    pub id: InstanceId,
    pub leave: Option<ActionId>,
    pub locals: Vec<Value>,
}

impl View {
    pub(super) fn transfer(&self, values: Values<'_>, arena: &mut Arena) -> Result<Self> {
        Ok(Self {
            id: self.id,
            leave: self.leave,
            locals: self
                .locals
                .iter()
                .map(|&v| values.transfer(v, arena, 0))
                .collect::<Result<_>>()?,
        })
    }
}

fn chosen(layout: &mut PageLayout, index: usize) -> Result<bool> {
    let mut element = layout.element(index).ok_or(Error::InvalidReference)?;
    let tree = &mut layout.layout.tree;
    while let Some(parent) = tree.host(element) {
        if tree.n(parent).kind == Kind::Fits {
            let alternatives = tree.laid(parent);
            let choice = tree.n(parent).choice as usize;
            if choice >= alternatives.len() {
                return Ok(false);
            }
            let selected = tree.id(alternatives, choice);
            if selected != element {
                if !tree.n(element).kind.transparent() {
                    return Ok(false);
                }
                let children = tree.laid(element);
                if !(0..children.len()).any(|i| tree.id(children, i) == selected) {
                    return Ok(false);
                }
            }
        }
        element = parent;
    }
    Ok(true)
}

impl Session<'_> {
    pub fn show(
        &mut self,
        layout: &mut PageLayout,
        host: &mut impl TextHost,
        viewport: Size,
    ) -> Result<()> {
        self.project(|session| {
            layout.show(session, host, viewport)?;
            if session.has_appearance {
                for _ in 0..4 {
                    if !session.run_appearance_handlers(layout)? {
                        break;
                    }
                    layout.show(session, host, viewport)?;
                }
            }
            Ok(())
        })
    }

    pub fn run_appearance_handlers(&mut self, layout: &mut PageLayout) -> Result<bool> {
        if !self.has_appearance {
            return Ok(false);
        }
        let known: HashSet<_> = self.frame.views.iter().map(|v| v.id).collect();
        let mut remaining = crate::values::STATE_BYTES;
        let mut active = HashSet::new();
        let mut views = Vec::new();
        let mut events = Vec::new();
        for (i, item) in self.instances().iter().enumerate() {
            let props = item
                .properties
                .slice(self.properties())
                .ok_or(Error::InvalidReference)?;
            let mut enter = false;
            let mut leave = None;
            for p in props {
                match p.key {
                    267 => enter = p.action.is_some(),
                    268 => leave = p.action,
                    _ => (),
                }
            }
            if !enter && leave.is_none() || !chosen(layout, i)? {
                continue;
            }
            active.insert(item.identity);
            if enter && !known.contains(&item.identity) {
                events.push(Event::Activate {
                    instance: i as u32,
                    property: 267,
                });
            }
            let mut locals = Vec::new();
            if leave.is_some() {
                let scope = item
                    .locals
                    .slice(&self.frame.locals)
                    .ok_or(Error::InvalidReference)?;
                for &value in scope {
                    self.values().charge_state(value, &mut remaining, 1)?;
                }
                locals.extend_from_slice(scope);
            }
            views.push(View {
                id: item.identity,
                leave,
                locals,
            });
        }
        let prior = std::mem::replace(&mut self.frame.views, views);
        let leaving: Vec<_> = prior
            .iter()
            .filter(|v| v.leave.is_some() && !active.contains(&v.id))
            .collect();
        if events.is_empty() {
            if leaving.is_empty() {
                return Ok(false);
            }
            events.push(Event::Refresh);
        }
        if let Err(error) = self.dispatch(&events, &leaving) {
            self.frame.views = prior;
            return Err(error);
        }
        Ok(true)
    }
}
