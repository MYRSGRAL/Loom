use super::swipe::{Buttons, Motion, Resume, Run};
use crate::{
    builtins::color::Color,
    model::Value,
    session::EvaluatedProperty,
    values::{Result, Values},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Paint {
    Rgba(u32),
    Token(String),
    Expression(String),
}

impl Paint {
    fn parse(text: &str) -> Option<Self> {
        Some(match Color::parse(text)? {
            Color::Token(name) => Self::Token(name.into()),
            Color::Rgba(c) => Self::Rgba(c),
            _ => Self::Expression(text.into()),
        })
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub color: Option<Paint>,
    pub icon_color: Option<Paint>,
    pub text_color: Option<Paint>,
    pub destructive: bool,
    pub fill: bool,
    pub close_on_update: bool,
    pub animation_group: Option<String>,
}

impl Item {
    pub fn group(&self) -> &str {
        self.animation_group.as_deref().unwrap_or(&self.id)
    }

    pub fn read(values: Values<'_>, value: Value) -> Result<Option<Self>> {
        let Value::Record(record) = value else {
            return Ok(None);
        };
        let (keys, entries) = values.record(record)?;
        let mut item = Self::default();
        let mut title = None;
        for (&key, &v) in keys.iter().zip(entries) {
            let string = || match v {
                Value::String(s) => values.string(s).map(Some),
                _ => Ok(None),
            };
            match values.string(key)? {
                "id" => item.id = values.text(v)?,
                "title" => title = Some(values.text(v)?),
                "icon" => item.icon = string()?.unwrap_or_default().into(),
                "color" => item.color = string()?.and_then(Paint::parse),
                "iconColor" => item.icon_color = string()?.and_then(Paint::parse),
                "textColor" => item.text_color = string()?.and_then(Paint::parse),
                "destructive" => item.destructive = values.truth(v)?,
                "fill" => item.fill = values.truth(v)?,
                "closeOnUpdate" => item.close_on_update = values.truth(v)?,
                "animationGroup" => item.animation_group = string()?.map(String::from),
                _ => (),
            }
        }
        item.title = title.unwrap_or_else(|| item.id.clone());
        Ok(Some(item))
    }
}

#[derive(Clone, Copy, Default)]
pub struct Side {
    pub allowed: bool,
    pub entries: Option<crate::model::TableRange>,
}

#[derive(Clone, Copy, Default)]
pub struct Offer {
    pub edge: Option<f64>,
    pub drag: bool,
    pub leading: Side,
    pub trailing: Side,
}

impl Offer {
    pub fn read(values: Values<'_>, props: &[EvaluatedProperty]) -> Result<Option<Self>> {
        let mut record = None;
        let mut action = false;
        for p in props {
            match p.key {
                58 if values.truth(p.value)? => return Ok(None),
                137 => {
                    if let Value::Record(id) = p.value {
                        record = Some(id)
                    }
                }
                138 => action = p.action.is_some(),
                _ => (),
            }
        }
        let Some(id) = record.filter(|_| action) else {
            return Ok(None);
        };
        let mut offer = Self::default();
        let (keys, entries) = values.record(id)?;
        for (&key, &value) in keys.iter().zip(entries) {
            let side = || -> Result<Side> {
                Ok(Side {
                    allowed: values.truth(value)?,
                    entries: match value {
                        Value::List(r) => Some(r),
                        _ => None,
                    },
                })
            };
            match values.string(key)? {
                "leading" => offer.leading = side()?,
                "trailing" => offer.trailing = side()?,
                "edge" => offer.edge = values.double(value),
                "drag" => offer.drag = values.truth(value)?,
                _ => (),
            }
        }
        Ok(Some(offer))
    }

    pub fn offered(self) -> bool {
        [self.leading, self.trailing].into_iter().any(|side| {
            if self.drag {
                side.allowed
            } else {
                side.entries.is_some_and(|e| e.count != 0)
            }
        })
    }

    pub fn side(self, direction: f64, rtl: bool) -> Side {
        if (direction > 0.) != rtl {
            self.leading
        } else {
            self.trailing
        }
    }

    pub fn options(
        self,
        values: Values<'_>,
        direction: f64,
        rtl: bool,
        out: &mut Vec<Item>,
    ) -> Result<()> {
        out.clear();
        if let Some(r) = self.side(direction, rtl).entries {
            for &v in values.list(r)? {
                if let Some(item) = Item::read(values, v)? {
                    out.push(item);
                }
            }
            if rtl {
                out.reverse();
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Delivery {
    Fill,
    Update,
    Close,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Update {
    Keep,
    Ended,
    Close,
    Replace { close: bool },
}

pub struct Row<M> {
    pub instance: Option<u32>,
    pub buttons: Buttons,
    pub options: Vec<Item>,
    pub run: Run<M>,
    pub delivered: bool,
    pub delivering: bool,
    pub refills: bool,
    pub completion: Option<u32>,
}

impl<M: Motion> Row<M> {
    pub fn new(instance: u32, options: Vec<Item>, run: Run<M>) -> Self {
        let count = options.len();
        Self {
            instance: Some(instance),
            buttons: Buttons {
                active: true,
                count,
                options: count,
                ..Default::default()
            },
            options,
            run,
            delivered: false,
            delivering: false,
            refills: false,
            completion: None,
        }
    }

    pub fn primary(&self) -> Option<&Item> {
        if self.run.direction > 0. {
            self.options.first()
        } else {
            self.options.last()
        }
    }

    pub fn configure(&mut self, parameters: impl FnOnce(bool) -> M::Parameters, animated: bool) {
        let destructive = self.primary().is_some_and(|item| item.destructive);
        self.run.configure(parameters(destructive), animated);
    }

    pub fn begin(&mut self) {
        self.run.begin();
        self.buttons.pressed = None;
        self.delivered = false;
        self.buttons.tracking = true;
    }

    pub fn resume(&mut self, direction: f64, now: f64) -> Resume {
        if self.delivering {
            Resume::Refused
        } else {
            self.run.resume(direction, now)
        }
    }

    pub fn close(&mut self, now: f64, animated: bool) {
        self.buttons.tracking = false;
        self.completion = None;
        self.buttons.pressed = None;
        self.run.close(now, animated);
    }

    pub fn deliver(&mut self, index: usize, busy: bool, has_action: bool) -> Option<Delivery> {
        if self.delivered
            || self.run.awaits_update
            || self.run.motion.filling()
            || busy
            || self.instance.is_none()
            || !has_action
        {
            return None;
        }
        let option = self.options.get(index)?;
        self.delivered = true;
        self.delivering = true;
        Some(if option.fill {
            self.refills = false;
            self.buttons.tracking = false;
            Delivery::Fill
        } else if option.close_on_update {
            self.run.awaits_update = true;
            Delivery::Update
        } else {
            Delivery::Close
        })
    }

    pub fn finish_delivery(&mut self) {
        self.delivering = false;
    }

    pub fn close_after_update(&self, active: bool) -> bool {
        active && self.run.awaits_update
    }

    pub fn update(
        &mut self,
        lists_changed: bool,
        items: &mut Vec<Item>,
        active: bool,
        now: impl FnOnce() -> f64,
    ) -> Update {
        if !lists_changed {
            return Update::Keep;
        }
        if self.options.len() != items.len()
            || self
                .options
                .iter()
                .zip(items.iter())
                .any(|(a, b)| a.group() != b.group() || a.destructive != b.destructive)
        {
            return Update::Ended;
        }
        let close = self.close_after_update(active);
        if self.options == *items {
            return if close { Update::Close } else { Update::Keep };
        }
        self.run.catch_up(now());
        std::mem::swap(&mut self.options, items);
        self.buttons.pressed = None;
        Update::Replace { close }
    }
}
