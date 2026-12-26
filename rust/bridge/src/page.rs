#![forbid(unsafe_code)]

mod frame;
mod input;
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
struct Measurements<'a> {
    texts: HashMap<(u32, &'a str, i64, u64), TextAnswer>,
    images: HashMap<&'a str, Size>,
    missing: bool,
}

impl<'a> Measurements<'a> {
    fn new(value: Input<'a>) -> Option<Self> {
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
                    let key = (integer(instance)?, s, integer(lines)?, width.to_bits());
                    if host
                        .texts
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
                    if host.images.insert(name, size(w, h)?).is_some() {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        Some(host)
    }
}

impl AccessHost for Measurements<'_> {}
impl TextHost for Measurements<'_> {
    fn text(&mut self, item: TextItem<'_>, width: f64) -> TextAnswer {
        self.texts
            .get(&(item.instance, item.text, item.line_limit, width.to_bits()))
            .copied()
            .unwrap_or_else(|| {
                self.missing = true;
                TextAnswer {
                    size: Size::default(),
                    reusable: false,
                }
            })
    }

    fn image(&mut self, name: &str) -> Size {
        self.images.get(name).copied().unwrap_or_else(|| {
            self.missing = true;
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

fn configured(
    document: Option<&[u8]>,
    access: u32,
    config: Option<&[u8]>,
) -> Option<(LivePage, bool)> {
    let document = document?;
    let access = trust(access)?;
    packet(config?, |root| {
        let &[settings, metrics, bindings, slots] = list(root)? else {
            return None;
        };
        let surface = surface(settings)?;
        let mut host = Measurements::new(metrics)?;
        let bindings = list(bindings)?
            .iter()
            .copied()
            .map(binding)
            .collect::<Option<Vec<_>>>()?;
        let initial = list(slots)?
            .iter()
            .map(|&slot| {
                let &[id, value] = list(slot)? else {
                    return None;
                };
                Some((SlotId(integer(id)?), value))
            })
            .collect::<Option<Vec<_>>>()?;
        let page =
            Page::open_owned(document, access, &initial, &bindings, surface, &mut host).ok()?;
        Some((LivePage { page, surface }, host.missing))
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
            let (live, missing) = configured(document, access, config)?;
            (!missing).then(|| Mutex::new(Some(live)))
        },
    )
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

pub(crate) fn frame(id: u64) -> LoomBridgeAnswer {
    bytes(|| {
        let page = find::<PageHandle>(id)?;
        let guard = page.lock().ok()?;
        frame::encode(guard.as_ref()?.page.snapshot().ok()?)
    })
}

pub(crate) fn step(id: u64, commands: Option<&[u8]>) -> LoomBridgeAnswer {
    let result = (|| {
        let data = commands?;
        let handle = find::<PageHandle>(id)?;
        let mut guard = handle.lock().ok()?;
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
                &mut Measurements::default(),
            )
        } else {
            let result = packet(data, |root| {
                let &[settings, metrics, events, scrolls] = list(root)? else {
                    return None;
                };
                let surface = surface(settings)?;
                let mut host = Measurements::new(metrics)?;
                let events = list(events)?
                    .iter()
                    .copied()
                    .map(event)
                    .collect::<Option<Vec<_>>>()?;
                let scrolls = list(scrolls)?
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
                Some(perform(live, surface, &events, &scrolls, &mut host))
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
    host: &mut Measurements<'_>,
) -> Option<Option<Vec<u8>>> {
    let before = live.page.snapshot().ok()?.revision;
    let snap = live.page.step(events, scrolls, surface, host).ok()?;
    if host.missing {
        return None;
    }
    live.surface = surface;
    if before == snap.revision && snap.session.effects().is_empty() {
        return Some(None);
    }
    frame::encode(snap).map(Some)
}
