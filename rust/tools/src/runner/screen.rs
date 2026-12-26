use super::{
    Prepared,
    expression::{ALLOWED, Resolver},
    mocks::Mocks,
    values::{export, reason, with_inputs},
};
use crate::{
    Value,
    protocol::{Fields, object},
    scenario::Scenario,
};
use loom_compiler::{Document, PropKey, Trust as Access, libraries::FunctionKind};
use loom_runtime::{
    binary::DecodeProfile,
    document::decode,
    environment::Environment,
    host::{Binding, Effect, Kind},
    model::{SlotId, Trust},
    session::{EvaluatedProperty, Event, Session},
};
use std::collections::BTreeMap;

fn error(doc: &Document, e: loom_runtime::values::Error) -> String {
    use loom_runtime::values::Error;
    match e {
        Error::UnboundFunction(i) | Error::MissingReply(i)
            if (i as usize) < doc.functions.len() =>
        {
            format!("{}: {e:?}", doc.functions[i as usize])
        }
        _ => reason(e),
    }
}
fn trust(t: Access) -> Trust {
    match t {
        Access::App => Trust::App,
        Access::User => Trust::User,
        Access::Untrusted => Trust::Untrusted,
    }
}
fn slot(doc: &Document, name: &str) -> Result<SlotId, String> {
    doc.state
        .iter()
        .position(|s| &*s.name == name)
        .map(|i| SlotId(i as u32))
        .ok_or_else(|| format!("unknown state slot {name}"))
}
fn answer(v: &Value) -> &Value {
    if ["value", "reply", "replies", "publish"]
        .iter()
        .any(|k| v.contains(k))
    {
        v.field("value")
    } else {
        v
    }
}

fn delay(v: &Value, name: &str) -> Result<f64, String> {
    if !v.contains("delayMs") {
        return Ok(0.);
    }
    v.field("delayMs")
        .as_double()
        .filter(|n| (0.0..=3_600_000.).contains(n))
        .ok_or_else(|| format!("{name}: delayMs is out of range"))
}

fn records(value: &Value) -> impl Iterator<Item = &Value> {
    value
        .as_list()
        .unwrap_or_default()
        .iter()
        .filter(|v| v.as_record().is_some())
}
fn awaited(ops: &[loom_compiler::ActionOp], id: i32) -> bool {
    use loom_compiler::ActionOp::*;
    ops.iter().any(|op| match op {
        AwaitHost { function, .. } => *function == id,
        AwaitGroup { branches, .. } => branches.iter().any(|b| b.function == id),
        IfElse {
            then, otherwise, ..
        } => awaited(then, id) || awaited(otherwise, id),
        Animate { ops, .. } | Timer { ops, .. } => awaited(ops, id),
        _ => false,
    })
}

enum Target {
    Handler(String),
    Source(SlotId, u64),
    Reply(u64, u8, bool),
}
struct Pending {
    time: f64,
    target: Target,
    value: Value,
}

pub(super) struct Screen<'a> {
    functions: &'a super::functions::Functions,
    pub viewport: super::viewport::Viewport,
    pub doc: &'a Document,
    pub runtime: Session<'a>,
    pub events: Vec<(String, Vec<Value>)>,
    pub calls: Vec<(String, Vec<Value>)>,
    scenario: &'a Scenario,
    mocks: &'a Mocks<'a>,
    cursors: BTreeMap<String, usize>,
    pending: Vec<Pending>,
    appeared: Option<std::collections::HashSet<loom_runtime::identity::InstanceId>>,
    time: f64,
}

impl Screen<'_> {
    pub fn run<T>(
        p: &Prepared,
        scenario: &Scenario,
        play: impl FnOnce(&mut Screen<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let doc = &p.compiled;
        let mut values = scenario.state.values().collect::<Vec<_>>();
        let slots = scenario
            .state
            .keys()
            .map(|k| slot(doc, k))
            .collect::<Result<Vec<_>, _>>()?;
        let mut functions = Vec::new();
        for (id, name) in doc.functions.iter().enumerate() {
            let async_fn = p.registry.function_of_kind(name, FunctionKind::Async);
            let Some(f) = async_fn
                .filter(|_| doc.actions.iter().any(|a| awaited(&a.ops, id as i32)))
                .or_else(|| p.registry.function(name))
            else {
                continue;
            };
            if f.kind == FunctionKind::Pure
                && !scenario.libraries.contains_key(&**name)
                && (name.starts_with("format.")
                    || name.starts_with("text.")
                    || name.starts_with("time."))
            {
                continue;
            }
            let result = if f.kind == FunctionKind::Pure {
                {
                    values.push(scenario.libraries.get(&**name).unwrap_or(&Value::Null));
                    Some(values.len() - 1)
                }
            } else {
                None
            };
            functions.push((f, result));
        }
        with_inputs(&values, |inputs| {
            let initial = slots
                .into_iter()
                .zip(inputs.iter().copied())
                .collect::<Vec<_>>();
            let mocks = Mocks::new(
                functions
                    .iter()
                    .filter_map(|(f, i)| Some((f.name.as_ref(), inputs[(*i)?]))),
            );
            let bindings = functions
                .iter()
                .map(|(f, _)| Binding {
                    name: &f.name,
                    kind: match f.kind {
                        FunctionKind::Action => Kind::Action,
                        FunctionKind::Pure => Kind::Pure,
                        FunctionKind::Source => Kind::Source,
                        FunctionKind::Async => Kind::Async,
                    },
                    access: trust(f.access),
                    min_arguments: *f.arity().start() as u8,
                    max_arguments: *f.arity().end() as u8,
                    replies: &[],
                })
                .collect::<Vec<_>>();
            let mut strings = scenario
                .strings
                .iter()
                .filter_map(|(k, v)| Some((k.as_str(), v.as_str()?)))
                .collect::<Vec<_>>();
            strings.extend(
                p.strings
                    .iter()
                    .filter(|(k, _)| !scenario.strings.contains_key(*k))
                    .copied(),
            );
            let environment = Environment::new(&strings, &[])
                .map_err(reason)?
                .with_pure_host(&mocks);
            let decoded = decode(&p.bytes, DecodeProfile::Bundled).map_err(reason)?;
            let runtime = Session::open_with_environment(
                decoded,
                trust(p.trust),
                &initial,
                &bindings,
                environment,
            )
            .map_err(|e| error(doc, e))?;
            let mut screen = Screen {
                functions: &p.functions,
                viewport: super::viewport::Viewport::new(doc, scenario),
                doc,
                runtime,
                events: vec![],
                calls: vec![],
                scenario,
                mocks: &mocks,
                cursors: BTreeMap::new(),
                pending: vec![],
                appeared: doc
                    .nodes
                    .iter()
                    .any(|n| n.props.iter().any(|p| p.key == PropKey::OnAppear))
                    .then(Default::default),
                time: 0.,
            };
            screen.record()?;
            screen.advance(0.)?;
            play(&mut screen)
        })
    }

    pub(super) fn layout(&mut self) -> Result<(), String> {
        for _ in 0..32 {
            let revision = self.runtime.revision();
            self.viewport.show(&mut self.runtime)?;
            if revision != self.runtime.revision() {
                self.collect()?
            }
            let Some(previous) = self.appeared.as_ref() else {
                return Ok(());
            };
            let mut current = std::collections::HashSet::new();
            let mut events = Vec::new();
            for (index, node) in self.runtime.instances().iter().enumerate() {
                if self
                    .prop(index, PropKey::OnAppear)
                    .is_some_and(|p| p.action.is_some())
                {
                    current.insert(node.identity);
                    if !previous.contains(&node.identity) {
                        events.push(Event::Activate {
                            instance: index as u32,
                            property: PropKey::OnAppear as u16,
                        })
                    }
                }
            }
            self.appeared = Some(current);
            if events.is_empty() {
                return Ok(());
            }
            self.runtime.step(&events).map_err(|e| error(self.doc, e))?;
            self.collect()?;
        }
        Err("too many appearance updates".into())
    }
    fn record(&mut self) -> Result<(), String> {
        self.collect()?;
        self.layout()
    }
    fn collect(&mut self) -> Result<(), String> {
        self.mocks.take(&mut self.calls)?;
        let values = self.runtime.values();
        for effect in self.runtime.effects() {
            let (function, args, target) = match effect {
                Effect::Emit { name, args } => {
                    let name = values.string(*name).map_err(reason)?;
                    let args = args
                        .iter()
                        .map(|v| export(values, *v))
                        .collect::<Result<_, _>>()?;
                    self.events.push((name.to_owned(), args));
                    continue;
                }
                Effect::Action { function, args } => (*function, args, None),
                Effect::Await {
                    function,
                    branch,
                    request,
                    args,
                    ..
                } => (
                    *function,
                    args,
                    Some(Target::Reply(*request, *branch, false)),
                ),
                Effect::Subscribe {
                    slot,
                    function,
                    generation,
                    args,
                } => (*function, args, Some(Target::Source(*slot, *generation))),
                Effect::CancelAwait { request, branch } => {
                    self.pending.retain(
                        |p| !matches!(p.target,Target::Reply(r,b,_) if r==*request&&b==*branch),
                    );
                    continue;
                }
            };
            let name = self.doc.functions[function as usize].as_ref();
            let args = args
                .iter()
                .map(|v| export(values, *v))
                .collect::<Result<Vec<_>, _>>()?;
            let mut script = self.scenario.libraries.get(name);
            if let Some(sequence) = script.and_then(|v| v.field("sequence").as_list()) {
                let index = self.cursors.entry(name.to_owned()).or_default();
                script = sequence.get(*index);
                if script.is_none() {
                    return Err(format!(
                        "{name}: mock responses exhausted at call {}",
                        *index + 1
                    ));
                }
                *index += 1;
            } else if let Some(table) = script.and_then(|v| v.field("byArgument").as_record()) {
                script = table.get(&args.first().map(Value::text).unwrap_or_default());
            }
            match target {
                Some(Target::Source(slot, generation)) => {
                    self.pending
                        .retain(|p| !matches!(p.target,Target::Source(s,_) if s == slot));
                    if let Some(script) = script {
                        let target = Target::Source(slot, generation);
                        if script.contains("value")
                            || !["publish", "reply", "replies"]
                                .iter()
                                .any(|k| script.contains(k))
                        {
                            self.pending.push(Pending {
                                time: self.time,
                                target,
                                value: answer(script).clone(),
                            });
                        }
                        for publication in records(script.field("publish")) {
                            let delay = delay(publication, name)?;
                            if !publication.contains("value") {
                                return Err(format!(
                                    "{name}: publication requires a value and a valid delay"
                                ));
                            }
                            self.pending.push(Pending {
                                time: self.time + delay,
                                target: Target::Source(slot, generation),
                                value: publication.field("value").clone(),
                            });
                        }
                    }
                }
                Some(Target::Reply(request, branch, _)) => {
                    let (delay, value, failed) = match script {
                        None if name == "time.sleep" => (
                            args.first()
                                .and_then(Value::as_double)
                                .unwrap_or(0.)
                                .clamp(0., 3_600_000.),
                            Value::Bool(true),
                            false,
                        ),
                        None => (0., Value::Null, false),
                        Some(s) if s.contains("error") => {
                            (delay(s, name)?, s.field("error").clone(), true)
                        }
                        Some(s) => (
                            if ["value", "reply", "replies", "publish"]
                                .iter()
                                .any(|k| s.contains(k))
                            {
                                delay(s, name)?
                            } else {
                                0.
                            },
                            answer(s).clone(),
                            false,
                        ),
                    };
                    self.pending.push(Pending {
                        time: self.time + delay,
                        target: Target::Reply(request, branch, failed),
                        value,
                    });
                }
                None => {
                    if let Some(s) = script {
                        let single = Some(s.field("reply")).filter(|v| v.as_record().is_some());
                        for reply in single.into_iter().chain(records(s.field("replies"))) {
                            let handler = reply
                                .string("handler")
                                .filter(|s| !s.is_empty())
                                .ok_or_else(|| {
                                    format!("{name}: reply requires a handler and a valid delay")
                                })?;
                            let handler = if handler == "$event" {
                                args.first().map(Value::text).unwrap_or_default()
                            } else {
                                handler.to_owned()
                            };
                            self.pending.push(Pending {
                                time: self.time + delay(reply, name)?,
                                target: Target::Handler(handler),
                                value: reply.field("args").clone(),
                            });
                        }
                    }
                }
                Some(Target::Handler(_)) => unreachable!(),
            }
            self.calls.push((name.to_owned(), args));
            if self.pending.len() > 10000 {
                return Err("too many mock responses".into());
            }
        }
        Ok(())
    }
    pub(super) fn advance(&mut self, millis: f64) -> Result<(), String> {
        if !(0.0..=3_600_000.).contains(&millis) {
            return Err("advance requires milliseconds between 0 and 3600000".into());
        }
        let end = self.time + millis;
        for _ in 0..10_000 {
            let due = self
                .pending
                .iter()
                .enumerate()
                .filter(|(_, p)| p.time <= end)
                .min_by(|a, b| a.1.time.total_cmp(&b.1.time))
                .map(|(i, p)| (i, p.time));
            let next = due.map_or(end, |(_, t)| t);
            if next > self.time {
                self.time = next;
                self.runtime
                    .step(&[Event::Clock(next / 1000.)])
                    .map_err(reason)?;
                self.record()?;
                continue;
            }
            let Some((i, _)) = due else { return Ok(()) };
            let pending = self.pending.remove(i);
            let args = if matches!(pending.target, Target::Handler(_)) {
                pending
                    .value
                    .as_list()
                    .unwrap_or_default()
                    .iter()
                    .collect::<Vec<_>>()
            } else {
                vec![&pending.value]
            };
            with_inputs(&args, |values| {
                let value = values
                    .first()
                    .copied()
                    .unwrap_or(loom_runtime::session::Input::Null);
                let event = match pending.target {
                    Target::Handler(ref name) => Event::Handler(name, values),
                    Target::Reply(request, branch, fail) => Event::Reply {
                        request,
                        branch,
                        answer: if fail { Err(value) } else { Ok(value) },
                    },
                    Target::Source(slot, generation) => Event::Source {
                        slot,
                        generation,
                        value,
                    },
                };
                self.runtime.step(&[event]).map_err(|e| error(self.doc, e))
            })?;
            self.record()?;
        }
        Err("too many mock responses".into())
    }
    pub fn step(&mut self, events: &[Event<'_>]) -> Result<(), String> {
        self.runtime.step(events).map_err(|e| error(self.doc, e))?;
        self.record()?;
        self.advance(0.)
    }
    pub fn set(&mut self, fields: &BTreeMap<String, Value>) -> Result<(), String> {
        if fields.is_empty() {
            return Err("set needs at least one state slot".into());
        }
        let slots = fields
            .keys()
            .map(|k| slot(self.doc, k))
            .collect::<Result<Vec<_>, _>>()?;
        with_inputs(&fields.values().collect::<Vec<_>>(), |values| {
            let updates = slots
                .into_iter()
                .zip(values)
                .map(|(s, v)| Event::Set(s, *v))
                .collect::<Vec<_>>();
            self.step(&updates)
        })
    }

    pub fn prop(&self, index: usize, key: PropKey) -> Option<&EvaluatedProperty> {
        self.runtime
            .instances()
            .get(index)?
            .properties
            .slice(self.runtime.properties())?
            .iter()
            .rev()
            .find(|p| p.key == key as u16)
    }
    pub fn property(&self, index: usize, key: PropKey) -> Option<Value> {
        export(self.runtime.values(), self.prop(index, key)?.value).ok()
    }
    pub fn index(&self, id: &str) -> Option<usize> {
        self.runtime.instances().iter().enumerate().find_map(|(i,_)|{
            let p=self.prop(i,PropKey::Id)?;
            matches!(p.value,loom_runtime::model::Value::String(k) if self.runtime.values().string(k).ok()==Some(id)).then_some(i)
        })
    }
    pub fn parent(&self, index: usize) -> Option<usize> {
        self.runtime.instances()[index].parent.map(|i| i as usize)
    }
    pub(super) fn reorder(&self, i: usize) -> Option<(usize, u32)> {
        let row = self
            .ancestors(i)
            .find_map(|n| self.runtime.instances()[n].row_index)?;
        let owner = self.ancestors(i).find(|&n| {
            self.prop(n, PropKey::OnMove)
                .is_some_and(|p| p.action.is_some())
        })?;
        Some((owner, row))
    }
    pub(super) fn control_value(&self, i: usize) -> Value {
        self.property(i, PropKey::Binding)
            .or_else(|| self.property(i, PropKey::Value))
            .unwrap_or_default()
    }
    pub fn flag(&self, index: usize, key: PropKey) -> bool {
        self.prop(index, key)
            .is_some_and(|p| self.runtime.values().truth(p.value).unwrap_or(false))
    }
    pub fn ancestors(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(index), |i| self.parent(*i))
    }
    pub fn element(&self, id: &str) -> Value {
        let Some(i) = self.index(id) else {
            return object([
                ("exists", Value::Bool(false)),
                ("visible", Value::Bool(false)),
            ]);
        };
        let (frame, intersects) = self.viewport.bounds(i);
        let visible = intersects && !self.ancestors(i).any(|n| self.flag(n, PropKey::Hidden));
        let text = |index| {
            self.property(index, PropKey::Text)
                .map(|s| s.text())
                .filter(|s| !s.is_empty() && !self.flag(index, PropKey::Hidden))
        };
        let text = text(i).unwrap_or_else(|| {
            (i + 1..self.runtime.instances().len())
                .filter(|n| self.ancestors(*n).any(|p| p == i))
                .filter_map(text)
                .collect::<Vec<_>>()
                .join(" ")
        });
        object([
            ("exists", Value::Bool(true)),
            ("visible", Value::Bool(visible)),
            ("disabled", Value::Bool(self.flag(i, PropKey::Disabled))),
            ("text", Value::string(&text)),
            ("frame", super::viewport::record(frame)),
            ("scrollOffset", Value::Double(self.viewport.position(i))),
        ])
    }
}

impl Resolver for std::cell::RefCell<&mut Screen<'_>> {
    fn document_function(&self, name: &str) -> bool {
        self.borrow().functions.contains_key(name)
    }
    fn resolve(&self, name: &str, args: &[Value]) -> Result<Value, String> {
        self.borrow_mut().resolve(name, args)
    }
}

impl Screen<'_> {
    fn invoke(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        use super::functions::Function;
        match self.functions.get(name).copied() {
            Some(Function::Pure(expr, arity)) => {
                if args.len() != arity {
                    let plural = if arity == 1 { "" } else { "s" };
                    return Err(format!(
                        "{name} takes {arity} argument{plural}, the test passes {}",
                        args.len()
                    ));
                }
                let value = with_inputs(&args.iter().collect::<Vec<_>>(), |a| {
                    self.runtime
                        .evaluate(expr, a, |values, v| Ok(export(values, v)))
                        .map_err(|_| format!("{name} could not run in this test"))?
                })?;
                self.mocks.take(&mut self.calls)?;
                Ok(value)
            }
            Some(Function::Action(true)) => Err(format!(
                "{name} is an async func, and a test expression calls only pure functions; mock its library calls in the mock file, run the on handler that awaits it with handle(…), advance(ms), then expect the state it sets"
            )),
            Some(Function::Action(false)) => Err(format!(
                "{name} is an action function (it assigns state, emits or calls actions), and a test expression calls only pure functions; run it through its on handler with handle(…) and expect the state it sets, or move the value it computes into a pure func"
            )),
            Some(Function::HigherOrder) => Err(format!(
                "{name} takes a function argument, which a test expression cannot hold; test the pure function that calls it"
            )),
            None => match name {
                _ if self.doc.handlers.iter().any(|h| &*h.name == name) => Err(format!(
                    "{name} is an on handler, and a test expression calls only pure functions; run it with handle(\"{name}\", args: […]) and expect the state it sets"
                )),
                _ if name.contains('.') => Err(format!(
                    "{name} is a library function, and a test expression calls only the document's pure functions; mock it under \"libraries\" in the mock file and call the document function that uses it"
                )),
                _ => Err(format!(
                    "unknown function {name} in a test: the document has no func {name}. {ALLOWED}"
                )),
            },
        }
    }

    fn resolve(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        match name {
            "element" | "state" => {
                if args.len() != 1 {
                    return Err(format!("{name} expects 1 positional arguments"));
                }
                let id = args[0]
                    .as_str()
                    .ok_or_else(|| format!("{name} argument 1 must be a string"))?;
                if name == "element" {
                    return Ok(self.element(id));
                }
                export(
                    self.runtime.values(),
                    self.runtime.state()[slot(self.doc, id)?.0 as usize],
                )
            }
            "call" => {
                let Some(function) = args
                    .first()
                    .and_then(Value::as_str)
                    .filter(|_| args.len() <= 2)
                else {
                    return Err("call takes a function name and a list of arguments: call(\"statusText\", [[\"count\": 3]])".into());
                };
                let values = if args.len() == 1 {
                    &[][..]
                } else {
                    args[1].as_list().ok_or_else(||format!("the arguments of call(\"{function}\", …) must be a list: call(\"{function}\", [first, second])"))?
                };
                self.invoke(function, values)
            }
            "imageSize" if args.len() != 1 => Err("imageSize takes one image name".into()),
            _ => self.invoke(name, args),
        }
    }
}
