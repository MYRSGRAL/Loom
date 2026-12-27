use super::{
    Binding, Input, Item, Reader, Result, Session, Trust, Value, compare_value, inputs, run_step,
};
use loom_runtime::{
    display::{Display, Theme},
    environment::{Answer, Environment, Fact},
    host::{Effect, Kind, Reply},
    layout::{box_model::Size, page::PageLayout, style::flag, tree::Kind as Element},
    session::Event,
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, BufReader, Read},
    path::Path,
};

#[path = "../runtime/examples/support/display_rows.rs"]
mod display_rows;
#[path = "locale.rs"]
mod locale;
#[path = "measure.rs"]
mod measure;
#[allow(dead_code)]
#[path = "../runtime/examples/page_layout.rs"]
mod page_layout;

fn plain(encoded: &str) -> String {
    encoded
        .strip_prefix('s')
        .and_then(|s| loom_wire_bytes::decode_base64(s.as_bytes()))
        .and_then(|v| String::from_utf8(v).ok())
        .unwrap_or_else(|| encoded.to_owned())
}

fn packet(stream: &mut impl Read) -> Result<Vec<u8>> {
    let mut length = [0; 4];
    stream.read_exact(&mut length).map_err(|e| e.to_string())?;
    let size = u32::from_le_bytes(length) as usize;
    if size > 256 << 20 {
        return Err("packet too large".into());
    }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn instance(session: &Session<'_>, id: &str) -> Result<u32> {
    for (index, node) in session.instances().iter().enumerate() {
        let props = node
            .properties
            .slice(session.properties())
            .ok_or("bad properties")?;
        if props
            .iter()
            .any(|p| p.key == 48 && session.values().text(p.value).as_deref() == Ok(id))
        {
            return Ok(index as u32);
        }
    }
    Err(format!("missing element #{id}"))
}

pub(super) fn control(session: &mut Session<'_>, op: &str, input: Input<'_>) -> Result<()> {
    let Input::List(args) = input else {
        return Err(format!("unsupported event {op} with coordinates"));
    };
    let Some(Input::Text(id)) = args.first() else {
        return Err("missing target".into());
    };
    let index = instance(session, id)?;
    if op == "focus" {
        let blurred = [Input::Bool(false), Input::Bool(false), Input::Bool(true)];
        let focused = [Input::Bool(true), Input::Bool(true), Input::Bool(true)];
        let mut events = Vec::new();
        let previous = match args.get(1) {
            Some(Input::Text(old)) => instance(session, old).ok(),
            _ => None,
        };
        for (target, arguments) in [(previous, &blurred), (Some(index), &focused)] {
            if let Some(instance) = target {
                let props = session.instances()[instance as usize]
                    .properties
                    .slice(session.properties())
                    .ok_or("focus properties")?;
                if props.iter().any(|p| p.key == 204 && p.action.is_some()) {
                    events.push(Event::ActivateWith {
                        instance,
                        property: 204,
                        arguments,
                    });
                }
            }
        }
        return session
            .step(&events)
            .map_err(|e| format!("focus #{id}: {e:?}"));
    }
    if op == "menu" {
        let mut owner = Some(index);
        while let Some(e) = owner {
            let node = &session.instances()[e as usize];
            let props = node
                .properties
                .slice(session.properties())
                .ok_or("bad menu properties")?;
            if props.iter().any(|p| p.key == 61 && p.action.is_some()) {
                return session
                    .step(&[Event::ActivateWith {
                        instance: e,
                        property: 61,
                        arguments: &args[1..],
                    }])
                    .map_err(|e| format!("menu #{id}: {e:?}"));
            }
            owner = node.parent;
        }
        return Err(format!("missing menu #{id}"));
    }
    let properties = session.instances()[index as usize]
        .properties
        .slice(session.properties())
        .ok_or("bad properties")?;
    let binding = properties.iter().find_map(|p| p.binding);
    let activates = |key| {
        properties
            .iter()
            .any(|p| p.key == key && p.action.is_some())
    };
    let mut events = Vec::new();
    let updated;
    let changed;
    if op == "type" {
        let Some(Input::Text(text)) = args.get(1) else {
            return Err("missing text".into());
        };
        let (mut current, _) = PageLayout::default()
            .content(session, index)
            .map_err(|e| format!("text: {e:?}"))?;
        current.push_str(text);
        updated = current;
        changed = [Input::Text(&updated)];
        if let Some(slot) = binding {
            events.push(Event::Set(slot, changed[0]));
        }
        if activates(36) {
            events.push(Event::ActivateWith {
                instance: index,
                property: 36,
                arguments: &changed,
            });
        }
    } else {
        if op == "select" {
            let selection = *args.get(1).ok_or("missing segment index")?;
            if let Some(slot) = binding {
                events.push(Event::Set(slot, selection));
            }
            if activates(36) {
                events.push(Event::ActivateWith {
                    instance: index,
                    property: 36,
                    arguments: &args[1..],
                });
            }
        } else if session.instances()[index as usize].kind == 8 {
            let value = properties
                .iter()
                .rev()
                .find(|p| matches!(p.key, 30 | 37))
                .map(|p| p.value)
                .unwrap_or(Value::Bool(false));
            let on = !matches!(value, Value::Bool(true))
                && session.values().double(value).unwrap_or(0.0) == 0.0;
            changed = [Input::Bool(on)];
            if let Some(slot) = binding {
                events.push(Event::Set(slot, changed[0]));
            }
            if activates(36) {
                events.push(Event::ActivateWith {
                    instance: index,
                    property: 36,
                    arguments: &changed,
                });
            }
        }
        if activates(35) {
            events.push(Event::ActivateWith {
                instance: index,
                property: 35,
                arguments: &args[1..],
            });
        }
    }
    if events.is_empty() {
        return Err(format!("unsupported event {op} #{id}"));
    }
    session
        .step(&events)
        .map_err(|e| format!("{op} #{id}: {e:?}"))
}

fn scrollable(page: &PageLayout, e: u32, size: Size, x: f64, y: f64, optional: bool) -> Option<u32> {
    let tree = &page.layout;
    let node = tree.n(e);
    if tree.style(e).has(flag::HIDDEN) {
        return None;
    }
    let (x, y) = (x + node.frame.x, y + node.frame.y);
    let visible = x < size.width
        && y < size.height
        && x + node.frame.width > 0.0
        && y + node.frame.height > 0.0;
    let distance = match node.kind {
        Element::Scroll => tree.max_offset(e),
        Element::HScroll => tree.content(e).width - node.frame.width,
        _ => 0.0,
    };
    if matches!(node.kind, Element::Scroll | Element::HScroll) && (!optional || (visible && distance > 0.0)) {
        return Some(e);
    }
    let offset = tree.offset(e);
    tree.children(e)
        .iter()
        .find_map(|&child| scrollable(page, child, size, x - offset.x, y - offset.y, optional))
}

fn scroll(frame: &[u8], page: &mut PageLayout, session: &Session<'_>, size: Size) -> Result<()> {
    let mut reader = Reader {
        bytes: frame,
        nodes: vec![],
    };
    let op = reader.parse(0)?;
    let op = reader.text(op)?;
    if !matches!(op, "scroll" | "scrollIfPresent") {
        return Ok(());
    }
    let arg = reader.parse(0)?;
    let mut target = None;
    let mut absolute = false;
    let mut distance = 240.0;
    if let Item::List(args) = &reader.nodes[arg].item {
        if let Ok(id) = reader.text(args[0]) {
            let index = instance(session, id)?;
            target = Some(
                page.element(index as usize)
                    .ok_or("missing scroll target")?,
            );
        }
        absolute = args.len() == 2;
        distance = match reader.nodes[*args.last().unwrap()].item {
            Item::Scalar(Input::Int(v)) => v as f64,
            Item::Scalar(Input::Double(v)) => v,
            _ => return Err("invalid distance".into()),
        };
    }
    let optional = op == "scrollIfPresent";
    let Some(e) = target.or_else(|| scrollable(page, page.root(), size, 0.0, 0.0, optional)) else {
        return if optional { Ok(()) } else { Err("missing scrollable element".into()) };
    };
    if absolute {
        let point = page.layout.offset(e);
        distance -= if page.layout.n(e).kind == Element::HScroll {
            point.x
        } else {
            point.y
        };
    }
    page.scroll_by(e, distance);
    Ok(())
}

fn row(path: &str, key: &str, value: String) -> [String; 3] {
    [path.to_owned(), key.to_owned(), value]
}

fn numbers(values: [f64; 4]) -> String {
    let [a, b, c, d] = values.map(f64::to_bits);
    format!("[d{a:016x},d{b:016x},d{c:016x},d{d:016x}]")
}

fn tree(
    page: &PageLayout,
    session: &Session<'_>,
    e: u32,
    path: &str,
    rows: &mut display_rows::Shown,
) -> Result<()> {
    let node = page.layout.n(e);
    let index = page.instance(e).ok_or("missing instance")?;
    let frame = node.frame;
    let point = page.layout.offset(e);
    let content = page.layout.content(e);
    rows.push(row(path, "kind", format!("{:?}", node.kind).to_lowercase()));
    rows.push(row(
        path,
        "node",
        format!("i{}", session.instances()[index as usize].node.0),
    ));
    rows.push(row(
        path,
        "frame",
        numbers([frame.x, frame.y, frame.width, frame.height]),
    ));
    rows.push(row(
        path,
        "scroll",
        numbers([point.x, point.y, content.width, content.height]),
    ));
    for (i, &child) in page.layout.children(e).iter().enumerate() {
        tree(page, session, child, &format!("{path}.{i}"), rows)?;
    }
    Ok(())
}

#[derive(Default)]
struct Reference {
    frames: display_rows::Shown,
    paint: display_rows::Shown,
    access: display_rows::Shown,
}

impl Reference {
    fn parse(bytes: &[u8], index: usize) -> Result<Self> {
        let mut result = Self::default();
        for line in std::str::from_utf8(bytes)
            .map_err(|_| "invalid transcript")?
            .lines()
        {
            let mut fields = line.splitn(4, '\t');
            let (Some(step), Some(path), Some(key), Some(value)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                return Err("truncated row".into());
            };
            if step.parse::<usize>().ok() != Some(index) {
                return Err("unexpected step number".into());
            }
            if !path.starts_with('@') {
                continue;
            }
            match key {
                "kind" => result
                    .frames
                    .push(row(path, key, plain(value).to_lowercase())),
                "node" | "frame" | "scroll" => result.frames.push(row(path, key, value.into())),
                _ if key.starts_with("access.") => result.access.push(row(path, key, value.into())),
                _ if key.starts_with("display.") || key.starts_with("paint.") => {
                    let mut payload = value.to_owned();
                    if key.starts_with("display.")
                        && let Some((tag, rest)) = value.split_once(',')
                        && tag.starts_with("[s")
                        && tag != "[stroke"
                    {
                        payload = format!("[{},{rest}", plain(&tag[1..]).to_lowercase());
                    }
                    result.paint.push(row(path, key, payload));
                }
                _ => {}
            }
        }
        if result.frames.is_empty() {
            return Err("empty frame transcript".into());
        }
        Ok(result)
    }
}

#[derive(Default)]
struct MediaReplies<'a>(std::sync::Mutex<std::collections::VecDeque<Input<'a>>>);

impl loom_runtime::host::PureHost for MediaReplies<'_> {
    fn reply(
        &self,
        name: &str,
        _: loom_runtime::values::Values<'_>,
        args: &[Value],
    ) -> loom_runtime::values::Result<Option<Input<'_>>> {
        if name == "time.media" && args.is_empty() {
            return Ok(self
                .0
                .lock()
                .map_err(|_| loom_runtime::values::Error::PageFault)?
                .pop_front());
        }
        Ok(None)
    }
}

struct Call<'a> {
    args: usize,
    answer: Option<Input<'a>>,
    raw: Input<'a>,
}

fn field<'a>(record: Input<'a>, key: &str) -> Option<Input<'a>> {
    let Input::Record(fields) = record else {
        return None;
    };
    fields.iter().find(|item| item.0 == key).map(|item| item.1)
}

fn delay(value: Input<'_>) -> f64 {
    match value {
        Input::Double(n) => n,
        Input::Int(n) => n as f64,
        _ => 0.0,
    }
    .clamp(0.0, 3_600_000.0)
        / 1000.0
}

#[derive(Default)]
struct Host<'a> {
    calls: BTreeMap<&'a str, std::collections::VecDeque<Call<'a>>>,
    pending: Vec<(f64, Event<'a>)>,
    now: f64,
}

impl<'a> Host<'a> {
    fn schedule(&mut self, response: Input<'a>, event: Event<'a>) {
        let due = self.now + field(response, "delayMs").map(delay).unwrap_or(0.0);
        let at = self.pending.partition_point(|entry| entry.0 <= due);
        self.pending.insert(at, (due, event));
    }

    fn collect(&mut self, session: &Session<'_>, reader: &Reader<'a>) -> Result<()> {
        for effect in session.effects() {
            let (function, args) = match effect {
                Effect::Subscribe { function, args, .. }
                | Effect::Await { function, args, .. }
                | Effect::Action { function, args } => (*function, args),
                _ => continue,
            };
            let name = session
                .document()
                .constants
                .string(session.document().functions[function as usize])
                .ok_or("host name")?;
            let Some(call) = self.calls.get_mut(name).and_then(|queue| queue.pop_front()) else {
                return Err(format!("unrecorded host call {name}"));
            };
            let Item::List(ids) = &reader.nodes[call.args].item else {
                return Err("host args".into());
            };
            if args.len() != ids.len() {
                return Err(format!("host arity {name}"));
            }
            for (id, actual) in ids.iter().zip(args) {
                compare_value(reader, *id, session.values(), *actual)
                    .map_err(|e| format!("host arguments {name}{e}"))?;
            }
            match *effect {
                Effect::Subscribe {
                    slot, generation, ..
                } => {
                    let send = |value| Event::Source {
                        slot,
                        generation,
                        value,
                    };
                    if let Some(value) = call.answer {
                        self.schedule(Input::Null, send(value));
                    }
                    if let Some(Input::List(items)) = field(call.raw, "publish") {
                        for &item in items {
                            if let Some(value) = field(item, "value") {
                                self.schedule(item, send(value));
                            }
                        }
                    }
                }
                Effect::Await {
                    request, branch, ..
                } => {
                    let answer = match field(call.raw, "error") {
                        Some(failure) => Err(failure),
                        None => Ok(call.answer.unwrap_or(Input::Null)),
                    };
                    if name == "time.sleep" && call.answer.is_none() {
                        let duration = args
                            .first()
                            .and_then(|v| session.values().double(*v))
                            .unwrap_or(0.0);
                        let due = self.now + delay(Input::Double(duration));
                        let at = self.pending.partition_point(|entry| entry.0 <= due);
                        self.pending.insert(
                            at,
                            (
                                due,
                                Event::Reply {
                                    request,
                                    branch,
                                    answer: Ok(Input::Bool(true)),
                                },
                            ),
                        );
                    } else {
                        self.schedule(
                            call.raw,
                            Event::Reply {
                                request,
                                branch,
                                answer,
                            },
                        );
                    }
                }
                Effect::Action { .. } => {
                    let list = match field(call.raw, "replies") {
                        Some(Input::List(items)) => items,
                        _ => &[],
                    };
                    for item in field(call.raw, "reply")
                        .into_iter()
                        .chain(list.iter().copied())
                    {
                        let Some(Input::Text(mut handler)) = field(item, "handler") else {
                            continue;
                        };
                        if handler == "$event" {
                            let Item::Scalar(Input::Text(value)) = reader.nodes[ids[0]].item else {
                                return Err("invalid event name".into());
                            };
                            handler = value;
                        }
                        if !session
                            .document()
                            .handlers
                            .iter()
                            .any(|h| session.document().constants.string(h.name) == Some(handler))
                        {
                            continue;
                        }
                        let arguments = match field(item, "args") {
                            Some(Input::List(items)) => items,
                            _ => &[],
                        };
                        self.schedule(item, Event::Handler(handler, arguments));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn advance(&mut self, session: &mut Session<'_>, reader: &Reader<'a>, end: f64) -> Result<()> {
        for _ in 0..10_000 {
            let Some((due, _)) = self.pending.first() else {
                self.now = end;
                return Ok(());
            };
            if *due > end {
                self.now = end;
                return Ok(());
            }
            if *due > self.now {
                self.now = *due;
                session
                    .step(&[Event::Clock(*due)])
                    .map_err(|e| format!("clock: {e:?}"))?;
            } else {
                let (_, event) = self.pending.remove(0);
                session
                    .step(&[event])
                    .map_err(|e| format!("reply: {e:?}"))?;
            }
            self.collect(session, reader)?;
        }
        Err("host delivery limit".into())
    }
}

type Capture<'a> = dyn FnMut(usize, Size, &PageLayout, &Display) -> Result<()> + 'a;

#[derive(Default)]
struct Report {
    index: usize,
    matched: [usize; 4],
    first: Option<String>,
}

impl Report {
    fn record(&mut self, lane: usize, problem: Option<String>) {
        if let Some(problem) = problem {
            let channel = ["state", "frame", "display", "access"][lane];
            self.first.get_or_insert_with(|| {
                format!(
                    "{}\t{channel}\t{}",
                    self.index,
                    problem.replace(['\n', '\t', '\r'], " ")
                )
            });
        } else {
            self.matched[lane] += 1;
        }
    }

    fn script(
        &mut self,
        bytes: &[u8],
        stream: &mut impl Read,
        header: &[u8],
        expected: usize,
        facts: &Resources,
        scale: f64,
        capture: &mut Option<&mut Capture>,
    ) -> Result<()> {
        let mut reader = Reader {
            bytes: header,
            nodes: vec![],
        };
        let root = reader.parse(0)?;
        let Item::List(fields) = &reader.nodes[root].item else {
            return Err("missing header".into());
        };
        let Item::List(calls) = &reader.nodes[fields[4]].item else {
            return Err("missing calls".into());
        };
        let nodes = &reader.nodes;
        inputs(nodes, 0, &vec![Input::Null; nodes.len()], &mut |items| {
            let Input::List(
                [
                    Input::Int(n),
                    Input::Double(w),
                    Input::Double(h),
                    Input::Bool(dark),
                    _,
                    Input::Bool(rtl),
                ],
            ) = items[root]
            else {
                return Err("invalid header".into());
            };
            if *n <= 0 || *n as usize > expected - self.index {
                return Err("invalid script length".into());
            }
            let size = Size {
                width: *w,
                height: *h,
            };
            let mut answers = BTreeMap::new();
            let mut host = Host::default();
            let mut media = MediaReplies::default();
            for &id in calls {
                let Input::List(
                    [
                        Input::Text(name),
                        Input::Text(kind),
                        Input::List(args),
                        Input::Bool(present),
                        value,
                        tail @ ..,
                    ],
                ) = items[id]
                else {
                    return Err("invalid host call".into());
                };
                let kind = match *kind {
                    "pure" => Kind::Pure,
                    "source" => Kind::Source,
                    "action" => Kind::Action,
                    "async" => Kind::Async,
                    _ => continue,
                };
                let (_, replies) = answers.entry(*name).or_insert((kind, Vec::new()));
                if kind != Kind::Pure {
                    let Item::List(call) = &nodes[id].item else {
                        unreachable!()
                    };
                    host.calls.entry(*name).or_default().push_back(Call {
                        args: call[2],
                        answer: present.then_some(*value),
                        raw: tail.first().copied().unwrap_or(Input::Null),
                    });
                }
                if *name == "time.media" && args.is_empty() {
                    media
                        .0
                        .get_mut()
                        .map_err(|_| "media clock unavailable")?
                        .push_back(*value);
                } else if kind == Kind::Pure {
                    replies.push(Reply {
                        arguments: args,
                        value: *value,
                    });
                }
            }
            let bindings: Vec<_> = answers
                .iter()
                .map(|(&name, (kind, replies))| Binding {
                    name,
                    kind: *kind,
                    access: Trust::App,
                    min_arguments: 0,
                    max_arguments: 16,
                    replies,
                })
                .collect();
            let mut page = PageLayout::default();
            page.layout.scale = if capture.is_some() { scale } else { 2.0 };
            page.layout.right_to_left = *rtl;
            page.row_keep = Some(4.0);
            page.theme = Theme::standard(*dark);
            let mut session = None;
            let mut environment = Some(facts.environment()?.with_pure_host(&media));
            let mut display = Display::default();
            for at in 0..*n {
                let command = packet(stream)?;
                let text = packet(stream)?;
                if at > 0 && session.is_none() {
                    self.index += 1;
                    continue;
                }
                let result = (|| {
                    if let Some(s) = session.as_mut() {
                        let mut input = Reader {
                            bytes: &command,
                            nodes: vec![],
                        };
                        let op = input.parse(0)?;
                        match input.text(op)? {
                            "advance" => {
                                let id = input.parse(0)?;
                                let Item::Scalar(Input::Double(end)) = input.nodes[id].item else {
                                    return Err("invalid time".into());
                                };
                                host.advance(s, &reader, end)?;
                            }
                            "scroll" | "scrollIfPresent" => scroll(&command, &mut page, s, size)?,
                            _ => {}
                        }
                    }
                    let mut shown = false;
                    let state = run_step(
                        &mut session,
                        bytes,
                        &command,
                        &[],
                        true,
                        Some((&bindings, environment.take().unwrap_or_default())),
                        |s| {
                            host.collect(s, &reader)?;
                            if at == 0 && *rtl {
                                let doc = s.document();
                                if let Some(index) = doc.slots.iter().position(|slot| {
                                    doc.constants.string(slot.name) == Some("env.rtl")
                                }) {
                                    s.step(&[Event::Set(
                                        super::SlotId(index as u32),
                                        Input::Bool(true),
                                    )])
                                    .map_err(|e| format!("env.rtl: {e:?}"))?;
                                    host.collect(s, &reader)?;
                                }
                            }
                            host.advance(s, &reader, host.now)?;
                            for _ in 0..if at == 0 { 2 } else { 1 } {
                                page.show(s, &mut page_layout::Cells, size)
                                    .map_err(|e| format!("layout: {e:?}"))?;
                            }
                            shown = true;
                            Ok(())
                        },
                    );
                    if !shown {
                        return Err(state.err().unwrap_or_else(|| "missing open".into()));
                    }
                    self.record(0, state.err());
                    let s = session.as_ref().ok_or("missing session")?;
                    if let Some(capture) = capture {
                        page.display(size, loom_runtime::display::Grid { factor: 1., backing: scale }, &mut display);
                        return capture(self.index, size, &page, &display);
                    }
                    let want = Reference::parse(&text, self.index)?;
                    let mut got = vec![];
                    tree(&page, s, page.root(), "@0", &mut got)?;
                    self.record(1, display_rows::difference(&want.frames, &got));
                    let paint = display_rows::rows(
                        &mut page,
                        s,
                        size,
                        &mut display,
                        &mut page_layout::Cells,
                    );
                    self.record(2, display_rows::difference(&want.paint, &paint));
                    let access = display_rows::spoken(&mut page, s);
                    self.record(3, display_rows::difference(&want.access, &access));
                    Ok(())
                })();
                if let Err(error) = result {
                    if capture.is_some() { return Err(error); }
                    self.record(0, Some(error));
                    session = None;
                }
                self.index += 1;
            }
            Ok(())
        })
    }
}

pub(super) fn run(bundle: &Path, mode: &str) -> Result<bool> {
    let path = std::env::args_os().nth(3).ok_or("expected host file")?;
    replay(bundle, mode, Path::new(&path), 1., None)
}

pub(crate) fn replay(bundle: &Path, mode: &str, hosts: &Path, scale: f64, mut capture: Option<&mut Capture>) -> Result<bool> {
    let bytes = std::fs::read(bundle.join("page.loomb")).map_err(|e| e.to_string())?;
    let expected: usize = std::fs::read_to_string(bundle.join("steps"))
        .map_err(|e| e.to_string())?
        .trim()
        .parse()
        .map_err(|_| "invalid step count")?;
    let mut hosts = BufReader::new(File::open(hosts).map_err(|e| e.to_string())?);

    let translations = std::env::var_os("LOOM_PROOF_STRINGS")
        .map(std::fs::read)
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let clusters = std::env::var_os("LOOM_PROOF_CLUSTERS")
        .map(std::fs::read)
        .transpose()
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let facts = Resources::new(&translations, &clusters)?;
    if mode == "measure" {
        return measure::run(&bytes, &packet(&mut hosts)?, &facts).map(|_| true);
    }
    if mode != "project" {
        return Err("expected project".into());
    }
    let mut stream = io::stdin().lock();
    let mut report = Report::default();
    while report.index < expected {
        let header = packet(&mut hosts)?;
        report.script(&bytes, &mut stream, &header, expected, &facts, scale, &mut capture)?;
    }
    if expected == 0
        || stream.read(&mut [0]).map_err(|e| e.to_string())? != 0
        || hosts.read(&mut [0]).map_err(|e| e.to_string())? != 0
    {
        return Err("invalid projection length".into());
    }
    if capture.is_some() { return Ok(true); }
    let [state, frame, paint, access] = report.matched;
    if let Some(message) = &mut report.first {
        for prefix in ["UnboundFunction(", "MissingReply("] {
            if let Some((_, suffix)) = message.split_once(prefix)
                && let Some((index, _)) = suffix.split_once(')')
                && let Ok(index) = index.parse::<usize>()
                && let Ok(doc) = super::decode(&bytes, super::DecodeProfile::Bundled)
                && let Some(&id) = doc.functions.get(index)
                && let Some(name) = doc.constants.string(id)
            {
                message.push_str(&format!(" {name}"));
            }
        }
    }
    println!(
        "{expected}\t{state}\t{frame}\t{paint}\t{access}\t{}",
        report.first.as_deref().unwrap_or("")
    );
    Ok(report.first.is_none() && report.matched == [expected; 4])
}

struct Resources<'a> {
    locale: Option<locale::LocaleHost>,
    strings: Vec<(&'a str, &'a str)>,
    initials: Vec<([Input<'a>; 3], Vec<(u32, u32, bool)>)>,
}

impl<'a> Resources<'a> {
    fn new(translations: &'a [u8], clusters: &'a [u8]) -> Result<Self> {
        let mut strings = Vec::new();
        if !translations.is_empty() {
            let mut r = Reader {
                bytes: translations,
                nodes: Vec::new(),
            };
            let root = r.parse(0)?;
            for &(key, id) in r.record(root)? {
                strings.push((key, r.text(id)?));
            }
        }
        let mut r = Reader {
            bytes: clusters,
            nodes: Vec::new(),
        };
        let mut initials = Vec::new();
        while !r.bytes.is_empty() {
            r.nodes.clear();
            let id = r.parse(0)?;
            let Item::List(item) = &r.nodes[id].item else {
                return Err("invalid word".into());
            };
            let name = r.text(item[0])?;
            let Item::List(data) = &r.nodes[item[1]].item else {
                return Err("invalid clusters".into());
            };
            let mut boundaries = Vec::new();
            for &i in data {
                let Item::List(cluster) = &r.nodes[i].item else {
                    return Err("invalid cluster".into());
                };
                let Item::Scalar(Input::Int(end)) = r.nodes[cluster[0]].item else {
                    return Err("invalid end".into());
                };
                let Item::Scalar(Input::Int(symbol)) = r.nodes[cluster[1]].item else {
                    return Err("invalid spelling".into());
                };
                let Item::Scalar(Input::Bool(space)) = r.nodes[cluster[2]].item else {
                    return Err("invalid whitespace".into());
                };
                boundaries.push((end as u32, symbol as u32, space));
            }
            initials.push((
                [Input::Text(name), Input::Int(0), Input::Int(1)],
                boundaries,
            ));
        }
        Ok(Self { strings, initials, locale: locale::LocaleHost::configured() })
    }

    fn environment(&self) -> Result<Environment<'_>> {
        let facts = self
            .initials
            .iter()
            .map(|(arguments, clusters)| Fact {
                opcode: 31,
                arguments,
                answer: Answer::Graphemes(clusters, &[]),
            })
            .collect::<Vec<_>>();
        let env = Environment::new(&self.strings, &facts).map_err(|e| format!("environment: {e:?}"))?;
        Ok(match &self.locale {
            Some(host) => env.with_fact_host(locale::OPCODES, host),
            None => env,
        })
    }
}
