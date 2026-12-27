#![forbid(unsafe_code)]

mod frame;
mod input;
pub(crate) mod interaction;
mod library;
mod measurements;
use super::{LoomBridgeAnswer, bytes, find, keep};
use input::{integer, list, number, packet, text};
use loom_runtime::{
    access::AccessHost,
    display::Grid,
    host::{Kind, NamedBinding},
    layout::{
        box_model::Size,
        engine::TextAnswer,
        page::{TextHost, TextItem},
    },
    model::{SlotId, Trust},
    page::{Page, Scroll, Surface},
    session::{Event, Input},
};
use std::{collections::HashMap, sync::Mutex};

struct LivePage {
    metrics: Measurements,
    library: std::sync::Arc<library::Library>,
    page: Page<'static>,
    surface: Surface,
}

type PageHandle = Mutex<Option<LivePage>>;

fn trust(code: u32) -> Option<Trust> {
    match code {
        0 => Some(Trust::Untrusted),
        1 => Some(Trust::User),
        2 => Some(Trust::App),
        _ => None,
    }
}

fn surface(value: Input<'_>) -> Option<Surface> {
    let &[
        width,
        height,
        now,
        factor,
        backing,
        flags,
        row_keep,
        resources,
    ] = list(value)?
    else {
        return None;
    };
    let flags: u8 = integer(flags)?;
    if flags > 15 {
        return None;
    }
    Some(Surface {
        viewport: Size {
            width: number(width)?,
            height: number(height)?,
        },
        now: number(now)?,
        grid: Grid {
            factor: number(factor)?,
            backing: number(backing)?,
        },
        dark: flags & 1 != 0,
        right_to_left: flags & 2 != 0,
        reduces_motion: flags & 4 != 0,
        accessibility: flags & 8 != 0,
        row_keep: match row_keep {
            Input::Null => None,
            value => Some(number(value)?),
        },
        resources: integer(resources)?,
    })
}

#[derive(Default)]
struct Measurements {
    texts: HashMap<String, HashMap<(u32, i64, u64), TextAnswer>>,
    images: HashMap<String, Size>,
    bytes: usize,
    missing: bool,
    requests: Option<measurements::Requests>,
}

impl Measurements {
    fn new(value: Input<'_>) -> Option<Self> {
        let mut host = Self::default();
        for &entry in list(value)? {
            let size = |w, h| {
                let (width, height) = (number(w)?, number(h)?);
                ((0.0..=1e7).contains(&width) && (0.0..=1e7).contains(&height))
                    .then_some(Size { width, height })
            };
            match list(entry)? {
                &[
                    Input::Int(0),
                    instance,
                    Input::Text(s),
                    lines,
                    width,
                    w,
                    h,
                    Input::Bool(reusable),
                ] => {
                    let width = number(width)?;
                    if !(width >= 0.) {
                        return None;
                    }
                    let key = (integer(instance)?, integer(lines)?, width.to_bits());
                    host.bytes += 96 + s.len();
                    if host
                        .texts
                        .entry(s.to_owned())
                        .or_default()
                        .insert(
                            key,
                            TextAnswer {
                                size: size(w, h)?,
                                reusable,
                            },
                        )
                        .is_some()
                    {
                        return None;
                    }
                }
                &[Input::Int(1), Input::Text(name), w, h] => {
                    host.bytes += 64 + name.len();
                    if host.images.insert(name.to_owned(), size(w, h)?).is_some() {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        (host.bytes <= 16 << 20).then_some(host)
    }

    fn size_with(&self, updates: &Self, reset: bool) -> Option<usize> {
        if reset {
            return Some(updates.bytes);
        }
        if updates.bytes == 0 {
            return Some(self.bytes);
        }
        let mut added = 0;
        for (text, values) in &updates.texts {
            let prior = self.texts.get(text);
            for key in values.keys() {
                if prior.is_none_or(|p| !p.contains_key(key)) {
                    added += 96 + text.len();
                }
            }
        }
        for key in updates.images.keys() {
            if !self.images.contains_key(key) {
                added += 64 + key.len();
            }
        }
        let total = self.bytes.checked_add(added)?;
        if total > 16 << 20 {
            return None;
        }
        Some(total)
    }

    fn install(&mut self, updates: Self, reset: bool, total: usize) {
        if reset {
            *self = updates;
            return;
        }
        for (text, values) in updates.texts {
            self.texts.entry(text).or_default().extend(values);
        }
        self.images.extend(updates.images);
        self.bytes = total;
    }
}

impl AccessHost for Measurements {}
impl TextHost for Measurements {
    fn text(&mut self, item: TextItem<'_>, width: f64) -> TextAnswer {
        self.texts
            .get(item.text)
            .and_then(|sizes| sizes.get(&(item.instance, item.line_limit, width.to_bits())))
            .copied()
            .unwrap_or_else(|| {
                self.missing = true;
                if let Some(requests) = &mut self.requests {
                    requests.text(item, width);
                }
                TextAnswer {
                    size: Size::default(),
                    reusable: false,
                }
            })
    }

    fn image(&mut self, name: &str) -> Size {
        self.images.get(name).copied().unwrap_or_else(|| {
            self.missing = true;
            if let Some(requests) = &mut self.requests {
                requests.image(name);
            }
            Size::default()
        })
    }
}

fn binding(value: Input<'_>) -> Option<NamedBinding<'_, 'static>> {
    let &[Input::Text(name), kind, access, min, max] = list(value)? else {
        return None;
    };
    Some(NamedBinding {
        name,
        kind: match integer::<u8>(kind)? {
            0 => Kind::Pure,
            1 => Kind::Action,
            2 => Kind::Source,
            3 => Kind::Async,
            _ => return None,
        },
        access: trust(integer(access)?)?,
        min_arguments: integer(min)?,
        max_arguments: integer(max)?,
        replies: &[],
    })
}

pub(crate) fn translations(data: Option<&[u8]>) -> LoomBridgeAnswer {
    keep(
        |_| 0,
        || {
            packet(data?, |root| {
                let Input::Record(entries) = root else {
                    return None;
                };
                let pairs = entries
                    .iter()
                    .map(|&(key, value)| Some((key, text(value)?)))
                    .collect::<Option<Vec<_>>>()?;
                loom_runtime::environment::Translations::new(pairs).ok()
            })
        },
    )
}

fn environment(
    fields: &[Input<'_>],
    discover: bool,
) -> Option<(
    std::sync::Arc<library::Library>,
    loom_runtime::environment::Environment<'static>,
)> {
    let (fields, palette) = match fields.split_last() {
        Some((Input::Record(tokens), rest)) => (rest, Some(*tokens)),
        _ => (fields, None),
    };
    let (replies, translations) = match fields {
        [replies @ .., source] if replies.len() == 2 => (
            replies,
            Some(find::<loom_runtime::environment::Translations>(integer(
                *source,
            )?)?),
        ),
        _ => (fields, None),
    };
    let library = std::sync::Arc::new(library::Library::new(
        library::Replies::read(replies)?,
        discover,
    )?);
    let mut env = library.environment();
    if let Some(palette) = palette {
        let colors = palette
            .iter()
            .map(|&(name, value)| {
                let &[r, g, b, a] = list(value)? else {
                    return None;
                };
                Some((name, [number(r)?, number(g)?, number(b)?, number(a)?]))
            })
            .collect::<Option<Vec<_>>>()?;
        env = env.with_palette(colors).ok()?;
    }
    if let Some(translations) = translations {
        env = env.with_translations(translations);
    }
    Some((library, env))
}

fn configured(
    document: Option<&[u8]>,
    access: u32,
    config: Option<&[u8]>,
    discover: bool,
) -> Option<(
    Result<(LivePage, bool, Option<measurements::Requests>), loom_runtime::session::OpenError>,
    std::sync::Arc<library::Library>,
)> {
    let document = document?;
    let access = trust(access)?;
    packet(config?, |root| {
        let [settings, metrics, bindings, slots, rest @ ..] = list(root)? else {
            return None;
        };
        let (library, env) = environment(rest, discover)?;
        let surface = surface(*settings)?;
        let mut host = Measurements::new(*metrics)?;
        host.requests = discover.then(Default::default);
        let bindings = list(*bindings)?
            .iter()
            .copied()
            .map(binding)
            .collect::<Option<Vec<_>>>()?;
        let initial = list(*slots)?
            .iter()
            .map(|&slot| {
                let &[id, value] = list(slot)? else {
                    return None;
                };
                Some((SlotId(integer(id)?), value))
            })
            .collect::<Option<Vec<_>>>()?;
        let page = Page::open_owned_with_environment(
            document, access, &initial, &bindings, env, surface, &mut host,
        );
        Some((
            page.map(|page| {
                let requests = host.requests.take();
                let missing = host.missing;
                (
                    LivePage {
                        page,
                        surface,
                        metrics: host,
                        library: library.clone(),
                    },
                    missing,
                    requests,
                )
            }),
            library,
        ))
    })
}

pub(crate) fn schema(document: Option<&[u8]>, access: u32) -> LoomBridgeAnswer {
    use loom_runtime::{
        binary::DecodeProfile,
        document::{VectorLimits, decode, decode_with_vector_limits},
    };
    bytes(|| {
        let document = document?;
        let doc = match trust(access)? {
            Trust::App => decode(document, DecodeProfile::Bundled),
            _ => decode_with_vector_limits(
                document,
                DecodeProfile::Standard,
                VectorLimits::UNTRUSTED,
            ),
        }
        .ok()?;
        let mut w = frame::Writer(Vec::new());
        w.put(b"LPS1")?;
        w.count(doc.slots.len())?;
        for slot in &doc.slots {
            w.string(doc.constants.string(slot.name)?)?;
        }
        w.count(doc.functions.len())?;
        for &id in &doc.functions {
            w.string(doc.constants.string(id)?)?;
        }
        Some(w.0)
    })
}

pub(crate) fn open(
    document: Option<&[u8]>,
    access: u32,
    config: Option<&[u8]>,
) -> LoomBridgeAnswer {
    keep(
        |_| 0,
        || {
            let (live, missing, _) = configured(document, access, config, false)?.0.ok()?;
            (!missing).then(|| Mutex::new(Some(live)))
        },
    )
}

pub(crate) fn requirements(
    document: Option<&[u8]>,
    access: u32,
    config: Option<&[u8]>,
) -> LoomBridgeAnswer {
    bytes(|| {
        let (result, library) = configured(document, access, config, true)?;
        if let Some(requests) = library.requests()? {
            return Some(requests);
        }
        match result {
            Ok((live, _, requests)) => requests?.encode(live.page.snapshot().ok()?),
            Err(error) => {
                let mut message = b"LPE1".to_vec();
                message.extend_from_slice(format!("{error:?}").as_bytes());
                Some(message)
            }
        }
    })
}

fn event<'a>(value: Input<'a>) -> Option<Event<'a>> {
    Some(match list(value)? {
        &[Input::Int(0), id, v] => Event::Set(SlotId(integer(id)?), v),
        &[Input::Int(1), name, args] => Event::Handler(text(name)?, list(args)?),
        &[Input::Int(2), time] => Event::Clock(number(time)?),
        &[Input::Int(3), instance, property, args] => Event::ActivateWith {
            instance: integer(instance)?,
            property: integer(property)?,
            arguments: list(args)?,
        },
        &[Input::Int(4), id, generation, value] => Event::Source {
            slot: SlotId(integer(id)?),
            generation: integer(generation)?,
            value,
        },
        &[Input::Int(5), request, branch, Input::Bool(success), value] => Event::Reply {
            request: integer(request)?,
            branch: integer(branch)?,
            answer: if success { Ok(value) } else { Err(value) },
        },
        &[Input::Int(6), instance, from, to] => Event::Move {
            instance: integer(instance)?,
            from: integer(from)?,
            to: integer(to)?,
        },
        _ => return None,
    })
}

pub fn with_page_snapshot<T>(
    id: u64,
    work: impl FnOnce(loom_runtime::page::Snapshot<'_, 'static>) -> T,
) -> Option<T> {
    let handle = find::<PageHandle>(id)?;
    let guard = handle.try_lock().ok()?;
    let snapshot = guard.as_ref()?.page.snapshot().ok()?;
    Some(work(snapshot))
}

pub(crate) fn vectors(id: u64) -> LoomBridgeAnswer {
    bytes(|| {
        with_page_snapshot(id, |snapshot| {
            let pictures = snapshot.session.document().vectors();
            let mut w = frame::Writer(b"LPV1".to_vec());
            w.count(pictures.len())?;
            for picture in pictures {
                let data = picture.encode();
                w.count(data.len())?;
                w.put(&data)?;
            }
            Some(w.0)
        })
        .flatten()
    })
}

pub(crate) fn accessibility(id: u64) -> LoomBridgeAnswer {
    bytes(|| with_page_snapshot(id, |snapshot| frame::accessibility(snapshot)).flatten())
}

pub(crate) fn frame(id: u64) -> LoomBridgeAnswer {
    bytes(|| {
        let page = find::<PageHandle>(id)?;
        let guard = page.try_lock().ok()?;
        frame::encode(guard.as_ref()?.page.snapshot().ok()?)
    })
}

pub(crate) fn refresh_environment(id: u64, config: Option<&[u8]>) -> LoomBridgeAnswer {
    bytes(|| {
        let (surface, mut metrics, library, env) = packet(config?, |root| {
            let [settings, metrics, replies @ ..] = list(root)? else {
                return None;
            };
            let (library, env) = environment(replies, false)?;
            Some((
                surface(*settings)?,
                Measurements::new(*metrics)?,
                library,
                env,
            ))
        })?;
        let handle = find::<PageHandle>(id)?;
        let mut guard = handle.try_lock().ok()?;
        let live = guard.as_mut()?;
        let result = live.page.refresh_environment(env, surface, &mut metrics);
        if result.is_err() || metrics.missing {
            *guard = None;
            return None;
        }
        live.surface = surface;
        live.metrics = metrics;
        live.library = library;
        frame::encode(live.page.snapshot().ok()?)
    })
}

pub(crate) fn step(id: u64, commands: Option<&[u8]>, encode_frame: bool) -> LoomBridgeAnswer {
    let result = (|| {
        let data = commands?;
        let handle = find::<PageHandle>(id)?;
        let mut guard = handle.try_lock().ok()?;
        let live = guard.as_mut()?;
        let result = if let Some(time) = data.strip_prefix(b"LPI0") {
            let now = f64::from_le_bytes(time.try_into().ok()?);
            let surface = Surface {
                now,
                ..live.surface
            };
            let needs_clock = live
                .page
                .snapshot()
                .ok()?
                .session
                .next_deadline()
                .is_some_and(|due| due <= now);
            let clock = [Event::Clock(now)];
            perform(
                live,
                surface,
                if needs_clock { &clock } else { &[] },
                &[],
                encode_frame,
            )
        } else {
            let result = packet(data, |root| {
                let [settings, metrics, events, scrolls, extra @ ..] = list(root)? else {
                    return None;
                };
                let replies = library::Replies::read(extra)?;
                let surface = surface(*settings)?;
                let metrics = Measurements::new(*metrics)?;
                let events = list(*events)?
                    .iter()
                    .copied()
                    .map(event)
                    .collect::<Option<Vec<_>>>()?;
                let scrolls = list(*scrolls)?
                    .iter()
                    .map(|&entry| {
                        let &[instance, distance] = list(entry)? else {
                            return None;
                        };
                        Some(Scroll {
                            instance: integer(instance)?,
                            distance: number(distance)?,
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                let reset = surface.resources != live.surface.resources;
                let total = live.metrics.size_with(&metrics, reset)?;
                live.library.replace(replies)?;
                live.metrics.install(metrics, reset, total);
                Some(perform(live, surface, &events, &scrolls, encode_frame))
            })?;
            result
        };
        if result.is_none() {
            *guard = None;
        }
        result
    })();
    match result {
        Some(None) => LoomBridgeAnswer {
            id: 0,
            length: 0,
            state: super::DONE,
        },
        other => bytes(|| other.flatten()),
    }
}

fn perform(
    live: &mut LivePage,
    surface: Surface,
    events: &[Event<'_>],
    scrolls: &[Scroll],
    encode_frame: bool,
) -> Option<Option<Vec<u8>>> {
    let before = live.page.snapshot().ok()?.revision;
    let snap = live
        .page
        .step(events, scrolls, surface, &mut live.metrics)
        .ok()?;
    if live.metrics.missing {
        return None;
    }
    live.surface = surface;
    if !encode_frame || before == snap.revision && snap.session.effects().is_empty() {
        return Some(None);
    }
    frame::encode(snap).map(Some)
}

#[cfg(test)]
mod measurement_tests {
    use super::*;

    fn ask(metrics: &mut Measurements) -> TextAnswer {
        metrics.text(
            TextItem {
                instance: 0,
                text: "abc",
                line_limit: 1,
            },
            120.,
        )
    }

    #[test]
    fn retained_measurements_survive_empty_batches_until_resources_change() {
        let entry = [
            Input::Int(0),
            Input::Int(0),
            Input::Text("abc"),
            Input::Int(1),
            Input::Int(120),
            Input::Int(7),
            Input::Int(12),
            Input::Bool(true),
        ];
        let values = [Input::List(&entry)];
        let mut metrics = Measurements::new(Input::List(&values)).unwrap();
        let empty = Measurements::default();
        let size = metrics.size_with(&empty, false).unwrap();
        metrics.install(empty, false, size);
        assert_eq!(ask(&mut metrics).size.width, 7.);
        let refreshed = Measurements::new(Input::List(&values)).unwrap();
        let duplicate = metrics.size_with(&refreshed, false).unwrap();
        assert_eq!(size, duplicate);
        metrics.install(refreshed, false, duplicate);
        metrics.install(Measurements::default(), true, 0);
        assert!(!ask(&mut metrics).reusable);
        assert!(metrics.missing);
    }
}
