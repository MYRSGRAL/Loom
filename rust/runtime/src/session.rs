mod appearance;
mod changes;
mod edits;
mod locals;
mod row_facts;
mod row_inputs;
pub use row_facts::RowFacts;
mod rows;
use crate::identity::{Identities, InstanceId};
use std::collections::HashMap;
use std::ops::Range;
mod pending;
mod restricted;
pub use restricted::OpenError;
mod timers;
use crate::document::{ActionOp, Document};
use crate::environment::Environment;
use crate::host::{Binding, Effect, Hosts, Kind, Subscription};
use crate::model::*;
use crate::values::{Arena, Error, Result, Values};
use crate::vm::{Budget, Machine};

#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    Text(&'a str),
    List(&'a [Input<'a>]),
    Record(&'a [(&'a str, Input<'a>)]),
}

impl Input<'_> {
    pub(crate) fn value(
        self,
        constants: &crate::binary::Constants<'_>,
        arena: &mut Arena,
    ) -> Result<Value> {
        self.import(constants, arena, &mut crate::values::STATE_BYTES.clone(), 0)
    }

    fn import(
        self,
        constants: &crate::binary::Constants<'_>,
        arena: &mut Arena,
        left: &mut usize,
        depth: usize,
    ) -> Result<Value> {
        let limit = Error::Limit("input value");
        if depth > crate::values::VALUE_DEPTH {
            return Err(limit);
        }
        *left = left.checked_sub(16).ok_or(limit.clone())?;
        Ok(match self {
            Self::Null => Value::Null,
            Self::Bool(v) => Value::Bool(v),
            Self::Int(v) => Value::Int(v),
            Self::Double(v) => Value::Double(v),
            Self::Text(v) => {
                if v.len() > crate::values::STRING_BYTES {
                    return Err(Error::Limit("input string"));
                }
                *left = left.checked_sub(v.len()).ok_or(limit)?;
                arena.push_text(v)?
            }
            Self::List(items) => {
                if items.len() > crate::values::COLLECTION_LIMIT {
                    return Err(limit);
                }
                let mut values = Vec::with_capacity(items.len());
                for &item in items {
                    values.push(item.import(constants, arena, left, depth + 1)?);
                }
                arena.list(&values)?
            }
            Self::Record(fields) => {
                if fields.len() > crate::values::COLLECTION_LIMIT {
                    return Err(limit);
                }
                let mut values = Vec::with_capacity(fields.len());
                for &(name, item) in fields {
                    if name.len() > crate::values::STRING_BYTES {
                        return Err(limit);
                    }
                    *left = left.checked_sub(name.len()).ok_or(limit.clone())?;
                    values.push(item.import(constants, arena, left, depth + 1)?);
                }
                if let Some(shape) =
                    arena.shared_shape(constants, fields.iter().map(|&(name, _)| Ok(name)))?
                {
                    return arena.shaped(shape, &values);
                }
                let mut keys = Vec::with_capacity(fields.len());
                for &(name, _) in fields {
                    let Value::String(key) = arena.push_text(name)? else {
                        return Err(limit);
                    };
                    keys.push(key);
                }
                arena.record(constants, &keys, &values)?
            }
        })
    }
}

pub enum Event<'a> {
    Refresh,
    Clock(f64),
    Reply {
        request: u64,
        branch: u8,
        answer: std::result::Result<Input<'a>, Input<'a>>,
    },
    Rows(InstanceId, Range<u32>),
    RowsWith(InstanceId, Range<u32>, &'a [u32]),
    Set(SlotId, Input<'a>),
    Source {
        slot: SlotId,
        generation: u64,
        value: Input<'a>,
    },
    Handler(&'a str, &'a [Input<'a>]),
    ActivateWith {
        instance: u32,
        property: u16,
        arguments: &'a [Input<'a>],
    },
    Activate {
        instance: u32,
        property: u16,
    },
}

#[derive(Debug)]
pub struct Instance {
    pub identity: crate::identity::InstanceId,
    pub row_key: Option<Value>,
    pub row_index: Option<u32>,
    pub node: NodeId,
    pub kind: u8,
    pub parent: Option<u32>,
    pub properties: TableRange,
    pub locals: TableRange,
}

#[derive(Clone, Copy, Debug)]
pub struct EvaluatedProperty {
    pub key: u16,
    pub value: Value,
    pub action: Option<ActionId>,
    pub binding: Option<SlotId>,
}

#[derive(Default)]
struct FrameState {
    views: Vec<appearance::View>,
    local_plan: Option<locals::Plan>,
    usage: restricted::StateUsage,
    written: Vec<SlotId>,
    watches: Vec<changes::Watch>,
    changed: Option<Vec<u32>>,
    reused: Vec<Range<u32>>,
    lists: HashMap<InstanceId, rows::List>,
    animation_ms: u32,
    pending: pending::Pending,
    timers: timers::Timers,
    effects: Vec<Effect>,
    subscriptions: Vec<Subscription>,
    dependencies: crate::dependencies::Dependencies,
    arena: Arena,
    slots: Vec<Value>,
    instances: Vec<Instance>,
    properties: Vec<EvaluatedProperty>,
    locals: Vec<Value>,
    reads: Vec<SlotId>,
    stack: Vec<Value>,
}

pub struct Session<'a> {
    has_appearance: bool,
    compact_at: usize,
    projecting: bool,
    environment_revision: u64,
    slot_revisions: Vec<u64>,
    document: Document<'a>,
    hosts: Hosts<'a>,
    live_sources: bool,
    trust: Trust,
    frame: FrameState,
    revision: u64,
    next_identity: u64,
}

struct Turn<'a, 'd> {
    reuse: Option<rows::Reuse<'a>>,
    ids: Identities,
    windows: HashMap<InstanceId, rows::Window>,
    animation_ms: u32,
    action_steps: usize,
    handler_depth: u8,
    exclusive: Option<(ActionId, Option<crate::identity::InstanceId>)>,
    target: Option<crate::identity::InstanceId>,
    doc: &'a Document<'d>,
    hosts: &'a Hosts<'d>,
    trust: Trust,
    state: &'a mut FrameState,
    budget: Budget,
}

impl Turn<'_, '_> {
    fn values(&self) -> Values<'_> {
        Values {
            constants: &self.doc.constants,
            arena: &self.state.arena,
        }
    }

    fn capture_fits(&self, locals: &[Value], maximum: usize) -> Result<bool> {
        let mut remaining = maximum
            .checked_sub(16)
            .ok_or(Error::Limit("capture size"))?;
        for &v in locals {
            match self.values().charge_state(v, &mut remaining, 1) {
                Err(Error::Limit(_)) => return Ok(false),
                other => other?,
            }
        }
        Ok(true)
    }

    fn eval(&mut self, expr: ExprId, locals: &[Value]) -> Result<Value> {
        self.eval_scope(expr, locals, None)
    }

    fn eval_scope(
        &mut self,
        expr: ExprId,
        locals: &[Value],
        scope: Option<TableRange>,
    ) -> Result<Value> {
        let locals = match scope {
            Some(range) => range
                .slice(&self.state.locals)
                .ok_or(Error::InvalidReference)?,
            None => locals,
        };
        Machine {
            hosts: self.hosts,
            document: self.doc,
            arena: &mut self.state.arena,
            trust: self.trust,
            slots: &self.state.slots,
            budget: &mut self.budget,
            reads: &mut self.state.reads,
            stack: &mut self.state.stack,
        }
        .eval(expr, locals)
    }

    fn arguments(&mut self, range: TableRange, locals: &[Value]) -> Result<Vec<Value>> {
        let args = range
            .slice(&self.doc.program.arguments)
            .ok_or(Error::InvalidReference)?;
        args.iter().map(|&e| self.eval(e, locals)).collect()
    }

    fn sources(&mut self, previous: Option<(&[Subscription], Values<'_>)>) -> Result<()> {
        for (index, source) in self.doc.sources.iter().enumerate() {
            let call = &source.call;
            self.hosts.get(
                call.function,
                Kind::Source,
                call.arguments.count as usize,
                self.trust,
            )?;
            let args = self.arguments(call.arguments, &[])?;
            let prior = previous.and_then(|(s, v)| s.get(index).map(|s| (s, v)));
            let mut generation = 1;
            let mut changed = true;
            if let Some((s, v)) = prior {
                changed = s.args.len() != args.len();
                if !changed {
                    let mark = self.state.arena.mark();
                    for (&old, &new) in s.args.iter().zip(&args) {
                        let old = v.transfer(old, &mut self.state.arena, 0)?;
                        if !self.values().equal(old, new)? {
                            changed = true;
                            break;
                        }
                    }
                    self.state.arena.rewind(mark);
                }
                generation = s
                    .generation
                    .checked_add(u64::from(changed))
                    .ok_or(Error::Limit("subscription generation"))?;
            }
            if changed {
                self.state.effects.push(Effect::Subscribe {
                    slot: source.slot,
                    function: call.function,
                    args: args.clone(),
                    generation,
                });
            }
            self.state
                .subscriptions
                .push(Subscription { args, generation });
        }
        Ok(())
    }

    fn add(
        &mut self,
        node: NodeId,
        kind: u8,
        parent: Option<u32>,
        locals: &[Value],
        row: Option<(u32, Value)>,
    ) -> Result<u32> {
        self.budget.charge(1 + locals.len())?;
        if self.state.instances.len() >= 100_000 {
            return Err(Error::Limit("element count"));
        }
        let id = self.state.instances.len() as u32;
        let range = TableRange {
            start: self.state.locals.len() as u32,
            count: locals.len() as u32,
        };
        self.state.locals.extend_from_slice(locals);
        self.state.instances.push(Instance {
            identity: Default::default(),
            row_key: row.map(|r| r.1),
            row_index: row.map(|r| r.0),
            node,
            kind,
            parent,
            properties: TableRange::default(),
            locals: range,
        });
        let identity = self.ids.assign(
            &self.state.instances,
            id as usize,
            Values {
                constants: &self.doc.constants,
                arena: &self.state.arena,
            },
        )?;
        self.state.instances[id as usize].identity = identity;
        Ok(id)
    }

    fn build(
        &mut self,
        index: NodeId,
        parent: Option<u32>,
        scope: &[Value],
        depth: usize,
    ) -> Result<()> {
        if depth > 128 {
            return Err(Error::Limit("element depth"));
        }
        let node = *self.doc.tree.node(index).ok_or(Error::InvalidReference)?;
        let mut locals = std::borrow::Cow::Borrowed(scope);
        if node.kind == 28 {
            locals.to_mut().resize(node.locals as usize, Value::Null);
        }
        let id = self.add(index, node.kind, parent, scope, None)?;
        let start = self.state.properties.len() as u32;
        let props = node
            .properties
            .slice(&self.doc.tree.properties)
            .ok_or(Error::InvalidReference)?;
        let mut condition = Value::Null;
        let mut items = Value::Null;
        let mut callbacks = props.iter().filter_map(|p| match p.value {
            PropertyValue::Action(a) if p.key == 277 => Some(a),
            _ => None,
        });
        for prop in props {
            self.state.reads.clear();
            self.budget.charge(1)?;
            let mut action = None;
            let mut binding = None;
            let value = match prop.value {
                PropertyValue::Expression(_) if node.kind == 16 && prop.key == 40 => Value::Null,
                PropertyValue::Constant(v) => v,
                PropertyValue::Expression(expr) => self.eval(expr, &locals)?,
                PropertyValue::Binding(slot) => {
                    binding = Some(slot);
                    self.state.reads.push(slot);
                    *self
                        .state
                        .slots
                        .get(slot.0 as usize)
                        .ok_or(Error::InvalidReference)?
                }
                PropertyValue::Action(a) => {
                    action = Some(a);
                    Value::Null
                }
            };
            if node.kind == 28 {
                locals.to_mut().push(value);
            }
            if prop.key == 38 {
                condition = value;
            }
            if prop.key == 39 {
                items = value;
            }
            if prop.key == 276
                && let Some(action) = callbacks.next()
            {
                self.state.watches.push(changes::Watch {
                    instance: id,
                    property: self.state.properties.len(),
                    action,
                    dependency: self.state.reads.iter().copied().min_by_key(|s| s.0),
                });
            }
            let single_local = node.kind == 28
                && props.len() == 1
                && node.locals as usize == scope.len()
                && prop.key == 39;
            if !single_local && (node.kind == 28 || matches!(prop.key, 39 | 40 | 276 | 290)) {
                self.state.dependencies.require_rebuild(&self.state.reads);
            } else {
                self.state.dependencies.add(
                    id,
                    self.state.properties.len(),
                    prop.value,
                    &mut self.state.reads,
                );
            }
            self.state.properties.push(EvaluatedProperty {
                key: prop.key,
                value,
                action,
                binding,
            });
        }
        self.state.instances[id as usize].properties = TableRange {
            start,
            count: props.len() as u32,
        };
        let children = node
            .children
            .slice(&self.doc.tree.children)
            .ok_or(Error::InvalidReference)?;
        match node.kind {
            15 => {
                let branch = usize::from(!self.values().truth(condition)?);
                if let Some(&child) = children.get(branch) {
                    let child_node = self.doc.tree.node(child).ok_or(Error::InvalidReference)?;
                    if child_node.kind == 19 {
                        let members = child_node
                            .children
                            .slice(&self.doc.tree.children)
                            .ok_or(Error::InvalidReference)?;
                        for &member in members {
                            self.build(member, Some(id), &locals, depth + 1)?;
                        }
                    } else {
                        self.build(child, Some(id), &locals, depth + 1)?;
                    }
                }
            }
            16 => self.build_rows(id, node, items, locals.into_owned(), depth)?,
            _ => {
                for &child in children {
                    self.build(child, Some(id), &locals, depth + 1)?;
                }
            }
        }
        Ok(())
    }

    fn action(&mut self, id: ActionId, locals: &mut Vec<Value>, depth: usize) -> Result<()> {
        let action = self
            .doc
            .program
            .actions
            .get(id.0 as usize)
            .ok_or(Error::InvalidReference)?;
        if action.exclusive {
            let key = (id, self.target);
            if self.state.pending.is_active(key) {
                return Ok(());
            }
            let previous = self.exclusive.replace(key);
            let result = self.ops(action.ops, locals, depth);
            self.exclusive = previous;
            return result;
        }
        self.ops(action.ops, locals, depth)
    }

    fn ops(&mut self, range: TableRange, locals: &mut Vec<Value>, depth: usize) -> Result<()> {
        if self.trust == Trust::App || self.budget.in_action() {
            return self.execute(range, locals, depth);
        }
        self.budget.begin_action();
        let result = self.execute(range, locals, depth);
        self.budget.end_action();
        result
    }

    fn execute(&mut self, range: TableRange, locals: &mut Vec<Value>, depth: usize) -> Result<()> {
        if depth >= 64 {
            return Err(Error::Limit("action depth"));
        }
        let ops = range
            .slice(&self.doc.program.operations)
            .ok_or(Error::InvalidReference)?;
        for op in ops {
            self.budget.charge(1)?;
            self.action_steps += 1;
            if self.action_steps > 100_000 {
                return Err(Error::Limit("action instruction limit"));
            }
            if locals.len() > 255 {
                return Err(Error::Limit("action locals"));
            }
            match *op {
                ActionOp::Set(id, expr) => {
                    let value = self.eval(expr, locals)?;
                    self.assign(id, value)?;
                }
                ActionOp::Append(slot, expr) => self.edit_list(slot, expr, true, locals)?,
                ActionOp::Remove(slot, expr) => self.edit_list(slot, expr, false, locals)?,
                ActionOp::SetField(slot, index, key, expr) => {
                    self.edit_member(slot, index, Some(key), expr, locals)?
                }
                ActionOp::SetIndex(slot, index, expr) => {
                    self.edit_member(slot, index, None, expr, locals)?
                }
                ActionOp::Animate(duration, body) => {
                    let prior = self.animation_ms;
                    self.animation_ms = prior.max(duration);
                    let scope = locals.len();
                    self.ops(body, locals, depth + 1)?;
                    locals.truncate(scope);
                    self.animation_ms = prior;
                }
                ActionOp::Timer(kind, delay, key, target, body) => {
                    self.schedule(kind, delay, key, target, body, locals, depth)?
                }
                ActionOp::CancelTimer(expr) => {
                    let handle = self.eval(expr, locals)?;
                    self.cancel_timer(handle)?;
                }
                ActionOp::AwaitHost(ref call, ref site) => {
                    return self.suspend(
                        std::slice::from_ref(call),
                        false,
                        false,
                        site,
                        locals,
                        depth,
                    );
                }
                ActionOp::AwaitGroup(race, branches, ref site) => {
                    let calls = branches
                        .slice(&self.doc.program.branches)
                        .ok_or(Error::InvalidReference)?;
                    return self.suspend(calls, true, race, site, locals, depth);
                }
                ActionOp::Host(ref call) => {
                    self.hosts.get(
                        call.function,
                        Kind::Action,
                        call.arguments.count as usize,
                        self.trust,
                    )?;
                    let args = self.arguments(call.arguments, locals)?;
                    self.state.effects.push(Effect::Action {
                        function: call.function,
                        args,
                    });
                }
                ActionOp::Emit(name, args) => {
                    let mut args = self.arguments(args, locals)?;
                    if self.handler_depth < 8
                        && let Some(h) = self.doc.handlers.iter().find(|h| {
                            self.doc.constants.string(h.name) == self.doc.constants.string(name)
                        })
                    {
                        args.resize(h.parameters as usize, Value::Null);
                        self.handler_depth += 1;
                        let result = self.action(h.action, &mut args, depth + 1);
                        self.handler_depth -= 1;
                        result?;
                    } else {
                        self.state.effects.push(Effect::Emit { name, args });
                    }
                }
                ActionOp::Toggle(id) => {
                    let value = *self
                        .state
                        .slots
                        .get(id.0 as usize)
                        .ok_or(Error::InvalidReference)?;
                    self.assign(id, Value::Bool(!self.values().truth(value)?))?;
                }
                ActionOp::SetLocal(index, expr) => {
                    if index == 255 {
                        continue;
                    }
                    let value = self.eval(expr, locals)?;
                    let index = index as usize;
                    if locals.len() <= index {
                        locals.resize(index + 1, Value::Null);
                    }
                    locals[index] = value;
                }
                ActionOp::Bind(expr) => {
                    if locals.len() >= 255 {
                        return Err(Error::Limit("action locals"));
                    }
                    let v = self.eval(expr, locals)?;
                    locals.push(v);
                }
                ActionOp::If(expr, yes, no) => {
                    let value = self.eval(expr, locals)?;
                    let branch = if self.values().truth(value)? { yes } else { no };
                    let scope = locals.len();
                    self.ops(branch, locals, depth + 1)?;
                    locals.truncate(scope);
                }
                ActionOp::Jump(action) => {
                    self.action(action, locals, depth + 1)?;
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

impl<'a> Session<'a> {
    pub fn open(document: Document<'a>, trust: Trust) -> Result<Self> {
        Self::open_with_state(document, trust, &[])
    }

    pub fn open_with_state(
        document: Document<'a>,
        trust: Trust,
        initial: &[(SlotId, Input<'_>)],
    ) -> Result<Self> {
        Self::create(document, trust, initial, &[], false, None)
    }

    pub fn open_with_host(
        document: Document<'a>,
        trust: Trust,
        initial: &[(SlotId, Input<'_>)],
        bindings: &[Binding<'a>],
    ) -> Result<Self> {
        Self::create(document, trust, initial, bindings, true, None)
    }

    pub fn open_with_environment(
        document: Document<'a>,
        trust: Trust,
        initial: &[(SlotId, Input<'_>)],
        bindings: &[Binding<'a>],
        environment: Environment<'a>,
    ) -> Result<Self> {
        Self::create(
            document,
            trust,
            initial,
            bindings,
            true,
            Some(Box::new(environment)),
        )
    }

    pub fn refresh_environment(&mut self, environment: Environment<'a>) -> Result<()> {
        let previous = self.hosts.environment.replace(Box::new(environment));
        if let Err(e) = self.step(&[Event::Refresh]) {
            self.hosts.environment = previous;
            return Err(e);
        }
        self.environment_revision = self.revision;
        Ok(())
    }

    fn create(
        document: Document<'a>,
        trust: Trust,
        initial: &[(SlotId, Input<'_>)],
        bindings: &[Binding<'a>],
        live_sources: bool,
        environment: Option<Box<Environment<'a>>>,
    ) -> Result<Self> {
        if trust != Trust::App {
            return Err(Error::AccessDenied);
        }
        Self::start(
            document,
            trust,
            initial,
            bindings,
            live_sources,
            environment,
        )
    }

    fn start(
        document: Document<'a>,
        trust: Trust,
        initial: &[(SlotId, Input<'_>)],
        bindings: &[Binding<'a>],
        live_sources: bool,
        environment: Option<Box<Environment<'a>>>,
    ) -> Result<Self> {
        let mut hosts = Hosts::resolve(&document, bindings)?;
        hosts.environment = environment;
        if !live_sources
            && document
                .sources
                .iter()
                .any(|s| !initial.iter().any(|(id, _)| *id == s.slot))
        {
            return Err(Error::Unsupported("source bindings"));
        }
        let mut frame = FrameState {
            slots: document.slots.iter().map(|s| s.initial).collect(),
            ..Default::default()
        };
        frame.arena.forms = hosts
            .environment
            .as_deref()
            .and_then(|env| env.forms.clone());
        for &(slot, input) in initial {
            let value = input.value(&document.constants, &mut frame.arena)?;
            *frame
                .slots
                .get_mut(slot.0 as usize)
                .ok_or(Error::InvalidReference)? = value;
        }
        if trust != Trust::App {
            frame.usage = restricted::StateUsage::admit(
                Values {
                    constants: &document.constants,
                    arena: &frame.arena,
                },
                &frame.slots,
            )?;
        }
        let mut turn = Turn {
            reuse: None,
            ids: Identities::new(1),
            windows: HashMap::new(),
            animation_ms: 0,
            action_steps: 0,
            handler_depth: 0,
            exclusive: None,
            target: None,
            doc: &document,
            hosts: &hosts,
            trust,
            state: &mut frame,
            budget: Budget::frame(),
        };
        if live_sources {
            turn.sources(None)?;
        }
        turn.build(document.root, None, &[], 0)?;
        turn.budget.check_time()?;
        let next_identity = turn.ids.next();
        Ok(Self {
            has_appearance: document
                .tree
                .properties
                .iter()
                .any(|p| matches!(p.key, 267 | 268)),
            compact_at: frame.arena.compaction_threshold(),
            projecting: false,
            environment_revision: 1,
            slot_revisions: vec![1; document.slots.len()],
            hosts,
            live_sources,
            next_identity,
            document,
            trust,
            frame,
            revision: 1,
        })
    }

    pub fn evaluate<T>(
        &mut self,
        expr: ExprId,
        arguments: &[Input<'_>],
        read: impl FnOnce(Values<'_>, Value) -> Result<T>,
    ) -> Result<T> {
        if arguments.len() > 255 {
            return Err(Error::Limit("expression arguments"));
        }
        let mark = self.frame.arena.mark();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut remaining = crate::values::STATE_BYTES;
            let locals = arguments
                .iter()
                .map(|v| {
                    v.import(
                        &self.document.constants,
                        &mut self.frame.arena,
                        &mut remaining,
                        1,
                    )
                })
                .collect::<Result<Vec<_>>>()?;
            let mut budget = Budget::frame();
            let value = Machine {
                hosts: &self.hosts,
                document: &self.document,
                arena: &mut self.frame.arena,
                trust: self.trust,
                slots: &self.frame.slots,
                budget: &mut budget,
                reads: &mut Vec::new(),
                stack: &mut Vec::new(),
            }
            .eval(expr, &locals)?;
            budget.check_time()?;
            read(self.values(), value)
        }));
        self.frame.arena.rewind(mark);
        result.unwrap_or(Err(Error::PageFault))
    }

    pub fn document(&self) -> &Document<'a> {
        &self.document
    }
    pub fn values(&self) -> Values<'_> {
        Values {
            constants: &self.document.constants,
            arena: &self.frame.arena,
        }
    }
    pub fn state(&self) -> &[Value] {
        &self.frame.slots
    }
    pub fn instances(&self) -> &[Instance] {
        &self.frame.instances
    }
    pub fn properties(&self) -> &[EvaluatedProperty] {
        &self.frame.properties
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn changed(&self) -> Option<&[u32]> {
        self.frame.changed.as_deref()
    }

    pub fn reused_instances(&self) -> &[Range<u32>] {
        &self.frame.reused
    }

    pub fn next_deadline(&self) -> Option<f64> {
        self.frame
            .timers
            .next()
            .map(|(_, t)| t)
            .into_iter()
            .chain(self.frame.pending.deadline())
            .min_by(f64::total_cmp)
    }

    fn set_scalar_tree(&mut self, slot: SlotId, input: Input<'_>) -> Result<bool> {
        let index = slot.0 as usize;
        let old = *self.frame.slots.get(index).ok_or(Error::InvalidReference)?;
        let revision = self
            .revision
            .checked_add(1)
            .ok_or(Error::Limit("revision"))?;
        let mark = self.frame.arena.mark();
        let mut rebuild = false;
        let result = (|| {
            let value = input.value(&self.document.constants, &mut self.frame.arena)?;
            if std::mem::discriminant(&old) == std::mem::discriminant(&value)
                && self.values().equal(old, value)?
            {
                return Ok(None);
            }
            self.frame.slots[index] = value;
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
            let mut patches = Vec::new();
            let mut local_update = None;
            for n in 0..turn.state.dependencies.affected(slot).len() {
                let id = turn.state.dependencies.affected(slot)[n];
                let consumer = turn.state.dependencies.consumer(id);
                let property = consumer.property;
                let owner = consumer.instance;
                turn.state.reads.clear();
                let value = match consumer.source {
                    PropertyValue::Expression(expr) => {
                        let scope = turn.state.instances[consumer.instance as usize].locals;
                        turn.eval_scope(expr, &[], Some(scope))?
                    }
                    PropertyValue::Binding(slot) => {
                        turn.state.reads.push(slot);
                        turn.state.slots[slot.0 as usize]
                    }
                    _ => return Err(Error::InvalidReference),
                };
                let prior = turn.state.properties[property];
                if prior.key == 38
                    && turn.values().truth(value)? != turn.values().truth(prior.value)?
                {
                    rebuild = true;
                    return Ok(None);
                }
                patches.push((id, property, value, turn.state.reads.clone()));
                if turn.state.instances[owner as usize].kind == 28 && value != prior.value {
                    if local_update.is_some() {
                        rebuild = true;
                        return Ok(None);
                    }
                    local_update = locals::Plan::stage(&mut turn, owner, value)?;
                    if local_update.is_none() {
                        rebuild = true;
                        return Ok(None);
                    }
                }
            }
            turn.budget.check_time()?;
            Ok(Some((patches, local_update)))
        })();
        match result {
            Ok(Some((patches, local_update))) => {
                self.frame.reused.clear();
                let changed = self.frame.changed.get_or_insert_with(Vec::new);
                changed.clear();
                if let (Some(plan), Some(update)) = (&self.frame.local_plan, local_update) {
                    plan.apply(
                        update,
                        &mut self.frame.locals,
                        &mut self.frame.properties,
                        changed,
                    );
                }
                for (id, property, value, reads) in patches {
                    if self.frame.properties[property].key != 38
                        && self.frame.properties[property].value != value
                    {
                        changed.push(self.frame.dependencies.consumer(id).instance);
                    }
                    self.frame.properties[property].value = value;
                    self.frame.dependencies.replace(id, reads);
                }
                changed.sort_unstable();
                changed.dedup();
                self.slot_revisions[index] = revision;
                self.revision = revision;
                Ok(true)
            }
            other => {
                self.frame.slots[index] = old;
                self.frame.arena.rewind(mark);
                other.map(|_| !rebuild)
            }
        }
    }

    pub fn project<T>(&mut self, work: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let prior = std::mem::replace(&mut self.projecting, true);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(self)))
            .unwrap_or(Err(Error::PageFault));
        self.projecting = prior;
        result
    }

    pub fn animation_ms(&self) -> u32 {
        self.frame.animation_ms
    }
    pub fn effects(&self) -> &[Effect] {
        &self.frame.effects
    }
    pub fn step(&mut self, events: &[Event<'_>]) -> Result<()> {
        self.dispatch(events, &[])
    }

    fn dispatch(&mut self, events: &[Event<'_>], leaving: &[&appearance::View]) -> Result<()> {
        let idle = match events {
            [] => true,
            [Event::Clock(time)] => {
                if !time.is_finite() || *time < self.frame.pending.now {
                    return Err(Error::InvalidReference);
                }
                if self.next_deadline().is_none_or(|t| t > *time) {
                    self.frame.pending.now = *time;
                    true
                } else {
                    false
                }
            }
            [Event::RowsWith(id, range, retained)] => self
                .frame
                .lists
                .get(id)
                .is_some_and(|l| l.window.range == *range && l.window.retained == *retained),
            [Event::Rows(id, range)] => self
                .frame
                .lists
                .get(id)
                .is_some_and(|l| l.window.range == *range && l.window.retained.is_empty()),
            [
                Event::Reply {
                    request, branch, ..
                },
            ] => !self.frame.pending.waiting(*request, *branch),
            [
                Event::Source {
                    slot, generation, ..
                },
            ] => !self
                .document
                .sources
                .iter()
                .zip(&self.frame.subscriptions)
                .any(|(src, s)| src.slot == *slot && s.generation == *generation),
            _ => false,
        };
        if idle {
            if !self.projecting {
                self.frame.effects.clear();
                self.frame.animation_ms = 0;
            }
            return Ok(());
        }
        if let [Event::Set(slot, input)] = events
            && self.trust == Trust::App
            && (!self.live_sources || self.document.sources.is_empty())
            && (self.projecting || self.frame.effects.is_empty())
            && !self.frame.dependencies.rebuilds(*slot)
            && self.frame.arena.used_bytes() < self.compact_at
            && match self.set_scalar_tree(*slot, *input) {
                Err(Error::Limit("value arena")) => false,
                result => result?,
            }
        {
            if !self.projecting {
                self.frame.animation_ms = 0;
            }
            return Ok(());
        }
        if self.frame.arena.used_bytes() < self.compact_at
            && events
                .iter()
                .all(|e| matches!(e, Event::Rows(..) | Event::RowsWith(..)))
        {
            match self.update_windows(events) {
                Err(Error::Limit("value arena")) => (),
                result => return result,
            }
        }
        let mut next = FrameState::default();
        next.arena.forms = self
            .hosts
            .environment
            .as_deref()
            .and_then(|env| env.forms.clone())
            .or_else(|| self.frame.arena.forms.clone());
        if self.projecting {
            next.animation_ms = self.frame.animation_ms;
            for effect in self.effects() {
                next.effects
                    .push(effect.transfer(self.values(), &mut next.arena)?);
            }
        }
        for view in &self.frame.views {
            next.views
                .push(view.transfer(self.values(), &mut next.arena)?);
        }
        next.usage = self.frame.usage.clone();
        next.timers = self.frame.timers.transfer(self.values(), &mut next.arena)?;
        next.pending = self
            .frame
            .pending
            .transfer(self.values(), &mut next.arena)?;
        let mut remaining = crate::values::STATE_BYTES;
        for &v in self.state() {
            self.values().charge_state(v, &mut remaining, 0)?;
            next.slots
                .push(self.values().transfer(v, &mut next.arena, 0)?);
        }
        let mut turn = Turn {
            reuse: None,
            ids: Identities::resume(self.next_identity, self.instances(), self.values())?,
            windows: self
                .frame
                .lists
                .iter()
                .map(|(&id, l)| (id, l.window.clone()))
                .collect(),
            animation_ms: 0,
            action_steps: 0,
            handler_depth: 0,
            exclusive: None,
            target: None,
            doc: &self.document,
            hosts: &self.hosts,
            trust: self.trust,
            state: &mut next,
            budget: Budget::frame(),
        };
        for view in leaving {
            let action = view.leave.ok_or(Error::InvalidReference)?;
            let mut removed = view.transfer(self.values(), &mut turn.state.arena)?;
            turn.target = Some(removed.id);
            turn.action(action, &mut removed.locals, 0)?;
        }
        for event in events {
            turn.budget.charge(1)?;
            turn.target = None;
            match *event {
                Event::Rows(id, ref range) | Event::RowsWith(id, ref range, _) => {
                    let list = self.frame.lists.get(&id).ok_or(Error::InvalidReference)?;
                    let retained = match *event {
                        Event::RowsWith(_, _, indices) => indices,
                        _ => &[],
                    };
                    turn.budget.charge(retained.len())?;
                    let window = rows::Window::checked(list.count, range.clone(), retained)?;
                    turn.windows.insert(id, window);
                }
                Event::Refresh => (),
                Event::Clock(time) => turn.advance(time)?,
                Event::Reply {
                    request,
                    branch,
                    answer,
                } => turn.complete(request, branch, answer)?,
                Event::Source {
                    slot,
                    generation,
                    value,
                } => {
                    let valid = self
                        .document
                        .sources
                        .iter()
                        .zip(&self.frame.subscriptions)
                        .any(|(src, s)| src.slot == slot && s.generation == generation);
                    if valid {
                        let value = value.value(&self.document.constants, &mut turn.state.arena)?;
                        turn.assign(slot, value)?;
                    }
                }
                Event::Set(slot, input) => {
                    let value = input.value(&self.document.constants, &mut turn.state.arena)?;
                    turn.assign(slot, value)?;
                }
                Event::Handler(name, args) => {
                    let Some(h) = self
                        .document
                        .handlers
                        .iter()
                        .find(|h| self.document.constants.string(h.name) == Some(name))
                    else {
                        continue;
                    };
                    let mut locals = args
                        .iter()
                        .take(h.parameters as usize)
                        .map(|a| a.value(&self.document.constants, &mut turn.state.arena))
                        .collect::<Result<Vec<_>>>()?;
                    locals.resize(h.parameters as usize, Value::Null);
                    turn.action(h.action, &mut locals, 0)?;
                }
                Event::Activate { instance, property }
                | Event::ActivateWith {
                    instance, property, ..
                } => {
                    let instance = self
                        .instances()
                        .get(instance as usize)
                        .ok_or(Error::InvalidReference)?;
                    turn.target = Some(instance.identity);
                    let props = instance
                        .properties
                        .slice(self.properties())
                        .ok_or(Error::InvalidReference)?;
                    let action = props
                        .iter()
                        .find(|p| p.key == property)
                        .and_then(|p| p.action)
                        .ok_or(Error::InvalidReference)?;
                    let locals = instance
                        .locals
                        .slice(&self.frame.locals)
                        .ok_or(Error::InvalidReference)?;
                    let mut locals = locals
                        .iter()
                        .map(|&v| self.values().transfer(v, &mut turn.state.arena, 0))
                        .collect::<Result<Vec<_>>>()?;
                    if let Event::ActivateWith { arguments, .. } = event {
                        let plain_tap = props
                            .iter()
                            .any(|p| p.key == 35 && p.action == Some(action))
                            && !props.iter().any(|p| {
                                (p.key == 36 && p.action == Some(action))
                                    || (p.key == 231 && p.value == Value::Bool(true))
                            });
                        if !plain_tap {
                            if arguments.len() > 255usize.saturating_sub(locals.len()) {
                                return Err(Error::Limit("action locals"));
                            }
                            turn.budget.charge(arguments.len())?;
                            for input in *arguments {
                                locals.push(
                                    input.value(&self.document.constants, &mut turn.state.arena)?,
                                );
                            }
                        }
                    }
                    turn.action(action, &mut locals, 0)?;
                }
            }
        }
        turn.state.reads.clear();
        turn.build(self.document.root, None, &[], 0)?;
        turn.changes(&self.frame, self.values())?;
        if self.live_sources {
            turn.sources(Some((&self.frame.subscriptions, self.values())))?;
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or(Error::Limit("revision"))?;
        turn.budget.check_time()?;
        self.next_identity = turn.ids.next();
        for slot in next.written.drain(..) {
            self.slot_revisions[slot.0 as usize] = revision;
        }
        self.compact_at = next.arena.compaction_threshold();
        self.frame = next;
        self.revision = revision;
        Ok(())
    }
}
