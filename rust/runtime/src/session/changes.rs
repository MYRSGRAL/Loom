use super::*;

pub(super) struct Watch {
    pub instance: u32,
    pub property: usize,
    pub action: ActionId,
    pub dependency: Option<SlotId>,
}

type Prior = HashMap<(InstanceId, usize), Value>;

impl FrameState {
    fn observed(&self) -> Prior {
        self.watches
            .iter()
            .map(|w| {
                let i = &self.instances[w.instance as usize];
                (
                    (i.identity, w.property - i.properties.start as usize),
                    self.properties[w.property].value,
                )
            })
            .collect()
    }
}

impl Turn<'_, '_> {
    pub(super) fn changes(&mut self, previous: &FrameState, values: Values<'_>) -> Result<()> {
        if previous.watches.is_empty() || self.state.watches.is_empty() {
            return Ok(());
        }
        let mut prior = previous.observed();
        for pass in 0..8 {
            let mut batch = Vec::new();
            for watch in &self.state.watches {
                self.budget.charge(1)?;
                let i = &self.state.instances[watch.instance as usize];
                let key = (i.identity, watch.property - i.properties.start as usize);
                let Some(&old) = prior.get(&key) else {
                    continue;
                };
                let old = if pass == 0 {
                    values.transfer(old, &mut self.state.arena, 0)?
                } else {
                    old
                };
                let new = self.state.properties[watch.property].value;
                if std::mem::discriminant(&old) != std::mem::discriminant(&new)
                    || !self.values().equal(old, new)?
                {
                    batch.push((watch.dependency, watch.instance, watch.action, new, old));
                }
            }
            if batch.is_empty() {
                break;
            }
            batch.sort_by_key(|(s, ..)| s.map(|s| s.0));
            for (_, index, action, new, old) in batch {
                let instance = &self.state.instances[index as usize];
                self.target = Some(instance.identity);
                let mut locals = instance
                    .locals
                    .slice(&self.state.locals)
                    .ok_or(Error::InvalidReference)?
                    .to_vec();
                locals.extend_from_slice(&[new, old]);
                self.action(action, &mut locals, 0)?;
            }
            self.target = None;
            prior = self.state.observed();
            self.ids = Identities::resume(self.ids.next(), &self.state.instances, self.values())?;
            self.windows = self
                .state
                .lists
                .drain()
                .map(|(id, l)| (id, l.window))
                .collect();
            self.state.watches.clear();
            self.state.instances.clear();
            self.state.locals.clear();
            self.state.properties.clear();
            self.state.dependencies = Default::default();
            self.build(self.doc.root, None, &[], 0)?;
        }
        Ok(())
    }
}
