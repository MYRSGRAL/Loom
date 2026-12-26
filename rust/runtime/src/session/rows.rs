use super::*;

#[derive(Clone, Default)]
pub(super) struct Window {
    pub range: Range<u32>,
    pub retained: Vec<u32>,
}

impl Window {
    pub fn checked(count: u32, range: Range<u32>, retained: &[u32]) -> Result<Self> {
        if range.start > range.end
            || range.end > count
            || retained.len() > crate::values::COLLECTION_LIMIT
            || retained.iter().any(|&row| row >= count)
        {
            return Err(Error::InvalidReference);
        }
        let mut retained: Vec<_> = retained
            .iter()
            .copied()
            .filter(|i| !range.contains(i))
            .collect();
        retained.sort_unstable();
        retained.dedup();
        Ok(Self { range, retained })
    }

    fn clamp(mut self, count: u32) -> Self {
        self.range = self.range.start.min(count)..self.range.end.min(count);
        self.retained
            .truncate(self.retained.partition_point(|i| *i < count));
        self
    }

    fn indices(&self) -> impl Iterator<Item = u32> + '_ {
        let (before, after) = self
            .retained
            .split_at(self.retained.partition_point(|i| *i < self.range.start));
        before
            .iter()
            .copied()
            .chain(self.range.clone())
            .chain(after.iter().copied())
    }
}

pub(super) struct List {
    pub(super) count: u32,
    pub(super) window: Window,
    pub(super) instance: u32,
    pub(super) items: Value,
}

pub(super) struct Reuse<'a> {
    previous: &'a FrameState,
    children: HashMap<InstanceId, Range<usize>>,
}

fn reusable_children(frame: &FrameState) -> Option<HashMap<InstanceId, Range<usize>>> {
    if frame.lists.len() != 1 || !frame.watches.is_empty() {
        return None;
    }
    let list = frame.lists.values().next()?.instance;
    let mut children = HashMap::new();
    let mut at = list as usize + 1;
    while let Some(row) = frame.instances.get(at) {
        if row.parent != Some(list) {
            break;
        }
        let start = at + 1;
        at = start;
        while frame
            .instances
            .get(at)
            .is_some_and(|i| i.parent.is_some_and(|p| p > list))
        {
            at += 1;
        }
        children.insert(row.identity, start..at);
    }
    (!children.is_empty()).then_some(children)
}

impl Turn<'_, '_> {
    fn reuse_children(&mut self, row: u32) -> Result<bool> {
        let Some(cache) = &self.reuse else {
            return Ok(false);
        };
        let instance = &self.state.instances[row as usize];
        let Some(range) = cache.children.get(&instance.identity).cloned() else {
            return Ok(false);
        };
        let old = cache.previous;
        let old_root = range.start - 1;
        if old.instances[old_root].row_index != instance.row_index
            || old.instances[old_root].locals.slice(&old.locals)
                != instance.locals.slice(&self.state.locals)
        {
            return Err(Error::Unsupported("rebind shifted keys"));
        }
        if self.state.instances.len() + range.len() > 100_000 {
            return Err(Error::Limit("element count"));
        }
        let start = self.state.instances.len() as u32;
        let mut work = range.len();
        for child in &old.instances[range.clone()] {
            let locals = child
                .locals
                .slice(&old.locals)
                .ok_or(Error::InvalidReference)?;
            let props = child
                .properties
                .slice(&old.properties)
                .ok_or(Error::InvalidReference)?;
            work += locals.len() + props.len();
            let parent = child
                .parent
                .and_then(|p| p.checked_sub(old_root as u32))
                .ok_or(Error::InvalidReference)?;
            let mut item = Instance {
                parent: Some(row + parent),
                ..*child
            };
            item.locals.start = self.state.locals.len() as u32;
            item.properties.start = self.state.properties.len() as u32;
            self.state.locals.extend_from_slice(locals);
            self.state.properties.extend_from_slice(props);
            self.state.instances.push(item);
        }
        self.budget.charge(work)?;
        if !range.is_empty() {
            self.state
                .reused
                .push(start..self.state.instances.len() as u32);
        }
        self.state.dependencies.retain_range(
            &old.dependencies,
            range.start as u32..range.end as u32,
            start,
            &self.state.instances,
            &old.instances,
        );
        Ok(true)
    }

    fn in_list(&self, id: u32) -> bool {
        let mut parent = self.state.instances[id as usize].parent;
        while let Some(p) = parent {
            let ancestor = &self.state.instances[p as usize];
            match ancestor.kind {
                15 | 16 | 19 | 28 => parent = ancestor.parent,
                kind => return matches!(kind, 13 | 33),
            }
        }
        false
    }

    pub(super) fn row(
        &mut self,
        node: Node,
        items: Value,
        index: u32,
        scope: &mut Vec<Value>,
    ) -> Result<Value> {
        self.budget.charge(1)?;
        let ordinal = Value::Int(i64::from(index));
        let item = if let Value::List(range) = items {
            *self
                .values()
                .list(range)?
                .get(index as usize)
                .ok_or(Error::InvalidReference)?
        } else {
            ordinal
        };
        scope.resize(node.locals as usize, Value::Null);
        scope.extend_from_slice(&[item, ordinal]);
        let props = node
            .properties
            .slice(&self.doc.tree.properties)
            .ok_or(Error::InvalidReference)?;
        match props.iter().find(|p| p.key == 40).map(|p| p.value) {
            Some(PropertyValue::Expression(expr)) => self.eval(expr, scope),
            Some(PropertyValue::Constant(value)) => Ok(value),
            _ => Ok(item),
        }
    }

    pub(super) fn build_rows(
        &mut self,
        id: u32,
        node: Node,
        mut items: Value,
        mut scope: Vec<Value>,
        depth: usize,
    ) -> Result<()> {
        if matches!(items, Value::Record(_)) {
            self.budget
                .charge(crate::builtins::cost(self.values(), 111, &[items])?)?;
            items = crate::builtin_table::call(
                &self.doc.constants,
                &mut self.state.arena,
                111,
                &[items],
            )?;
        }
        let count = match items {
            Value::List(range) => range.count,
            other => self.values().integer(other).unwrap_or(0).clamp(0, 100_000) as u32,
        };
        let instance = &self.state.instances[id as usize];
        let index = instance.node;
        let window = if self.in_list(id) {
            let key = instance.identity;
            let requested = self.windows.remove(&key).unwrap_or_default();
            let window = requested.clamp(count);
            self.state.lists.insert(
                key,
                List {
                    count,
                    window: window.clone(),
                    instance: id,
                    items,
                },
            );
            window
        } else {
            Window {
                range: 0..count,
                retained: Vec::new(),
            }
        };
        let children = node
            .children
            .slice(&self.doc.tree.children)
            .ok_or(Error::InvalidReference)?;
        for i in window.indices() {
            self.state.reads.clear();
            let key = self.row(node, items, i, &mut scope)?;
            self.state.dependencies.require_rebuild(&self.state.reads);
            let row = self.add(index, 19, Some(id), &scope, Some((i, key)))?;
            if self.reuse_children(row)? {
                continue;
            }
            for &child in children {
                self.build(child, Some(row), &scope, depth + 1)?;
            }
        }
        Ok(())
    }
}

impl Session<'_> {
    pub fn lazy_rows(&self, id: InstanceId) -> Option<(u32, Range<u32>)> {
        self.frame
            .lists
            .get(&id)
            .map(|l| (l.count, l.window.range.clone()))
    }

    pub fn retained_rows(&self, id: InstanceId) -> Option<&[u32]> {
        self.frame
            .lists
            .get(&id)
            .map(|l| l.window.retained.as_slice())
    }

    pub fn with_row_keys<R>(
        &mut self,
        id: InstanceId,
        range: Range<u32>,
        visit: impl FnOnce(Values<'_>, &[Value]) -> R,
    ) -> Result<R> {
        let list = self.frame.lists.get(&id).ok_or(Error::InvalidReference)?;
        if range.start > range.end || range.end > list.count {
            return Err(Error::InvalidReference);
        }
        let items = list.items;
        let instance = &self.frame.instances[list.instance as usize];
        let node = *self
            .document
            .tree
            .node(instance.node)
            .ok_or(Error::InvalidReference)?;
        let mut scope = instance
            .locals
            .slice(&self.frame.locals)
            .ok_or(Error::InvalidReference)?
            .to_vec();
        let mark = self.frame.arena.mark();
        let result = self.with_turn(|turn| {
            let mut keys = Vec::with_capacity(range.len());
            for i in range {
                turn.state.reads.clear();
                keys.push(turn.row(node, items, i, &mut scope)?);
            }
            Ok(visit(turn.values(), &keys))
        });
        self.frame.arena.rewind(mark);
        result
    }

    pub(super) fn with_turn<R>(
        &mut self,
        work: impl FnOnce(&mut Turn<'_, '_>) -> Result<R>,
    ) -> Result<R> {
        let mut turn = Turn {
            reuse: None,
            ids: Identities::new(1),
            windows: HashMap::new(),
            animation_ms: 0,
            action_steps: 0,
            handler_depth: 0,
            exclusive: None,
            target: None,
            doc: &self.document,
            hosts: &self.hosts,
            trust: self.trust,
            state: &mut self.frame,
            budget: Budget::frame(),
        };
        work(&mut turn)
    }
}

impl Session<'_> {
    pub(super) fn update_windows(&mut self, events: &[Event<'_>]) -> Result<()> {
        let reuse = if self.trust == Trust::App {
            reusable_children(&self.frame)
        } else {
            None
        };
        match self.rebuild_windows(events, reuse) {
            Err(Error::Unsupported("rebind shifted keys")) => self.rebuild_windows(events, None),
            other => other,
        }
    }

    fn rebuild_windows(
        &mut self,
        events: &[Event<'_>],
        reuse: Option<HashMap<InstanceId, Range<usize>>>,
    ) -> Result<()> {
        let revision = self
            .revision
            .checked_add(1)
            .ok_or(Error::Limit("revision"))?;
        let mut windows: HashMap<_, _> = self
            .frame
            .lists
            .iter()
            .map(|(&id, l)| (id, l.window.clone()))
            .collect();
        let mut budget = Budget::frame();
        for event in events {
            let (id, range, retained) = match event {
                Event::Rows(id, range) => (*id, range, &[][..]),
                Event::RowsWith(id, range, retained) => (*id, range, *retained),
                _ => return Err(Error::InvalidReference),
            };
            budget.charge(1 + retained.len())?;
            let list = self.frame.lists.get(&id).ok_or(Error::InvalidReference)?;
            windows.insert(id, Window::checked(list.count, range.clone(), retained)?);
        }
        let ids = if let Some(ranges) = &reuse {
            let mut end = 0;
            let indices = self
                .instances()
                .iter()
                .enumerate()
                .filter_map(|(index, i)| {
                    if index < end {
                        return None;
                    }
                    if let Some(children) = ranges.get(&i.identity) {
                        end = children.end;
                    }
                    Some(index)
                });
            Identities::resume_indices(
                self.next_identity,
                self.instances(),
                self.values(),
                indices,
            )?
        } else {
            Identities::resume(self.next_identity, self.instances(), self.values())?
        };
        let mark = self.frame.arena.mark();
        let mut next = FrameState {
            slots: std::mem::take(&mut self.frame.slots),
            arena: std::mem::take(&mut self.frame.arena),
            stack: std::mem::take(&mut self.frame.stack),
            reads: std::mem::take(&mut self.frame.reads),
            instances: Vec::with_capacity(self.frame.instances.len()),
            properties: Vec::with_capacity(self.frame.properties.len()),
            locals: Vec::with_capacity(self.frame.locals.len()),
            ..Default::default()
        };
        if reuse.is_some() {
            next.dependencies
                .keep_structural_reads(&self.frame.dependencies);
        }
        let mut turn = Turn {
            reuse: reuse.map(|children| Reuse {
                previous: &self.frame,
                children,
            }),
            ids,
            windows,
            budget,
            animation_ms: 0,
            action_steps: 0,
            handler_depth: 0,
            exclusive: None,
            target: None,
            doc: &self.document,
            hosts: &self.hosts,
            trust: self.trust,
            state: &mut next,
        };
        if let Err(error) = turn
            .build(self.document.root, None, &[], 0)
            .and_then(|_| turn.budget.check_time())
        {
            next.arena.rewind(mark);
            self.frame.slots = next.slots;
            self.frame.arena = next.arena;
            self.frame.stack = next.stack;
            self.frame.reads = next.reads;
            return Err(error);
        }
        self.next_identity = turn.ids.next();
        if self.projecting {
            next.animation_ms = self.frame.animation_ms;
            next.effects = std::mem::take(&mut self.frame.effects);
        }
        next.views = std::mem::take(&mut self.frame.views);
        next.usage = std::mem::take(&mut self.frame.usage);
        next.pending = std::mem::take(&mut self.frame.pending);
        next.timers = std::mem::take(&mut self.frame.timers);
        next.subscriptions = std::mem::take(&mut self.frame.subscriptions);
        self.frame = next;
        self.revision = revision;
        Ok(())
    }
}
