use crate::binary::Constants;
use crate::builtins::{
    batch::{Host, Reply, Request},
    canonical::Forms,
    graphemes::Cluster,
};
use crate::model::Value;
use crate::session::Input;
use crate::values::{Arena, COLLECTION_LIMIT, Error, Result, STATE_BYTES, STRING_BYTES, Values};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub enum Answer<'a> {
    Value(Input<'a>),
    Format(&'a [Input<'a>]),
    Graphemes(&'a [(u32, u32, bool)], &'a [(u32, u32, bool)]),
    Emoji(&'a [u8]),
    Canonical(&'a [(&'a str, &'a str)]),
}

#[derive(Clone, Copy, Debug)]
pub struct Fact<'a> {
    pub opcode: u8,
    pub arguments: &'a [Input<'a>],
    pub answer: Answer<'a>,
}

#[derive(Clone, Copy, Debug)]
pub struct LibraryFact<'a> {
    pub name: &'a str,
    pub arguments: &'a [Input<'a>],
    pub facts: &'a [Input<'a>],
}

#[derive(Default)]
pub struct Environment<'a> {
    pub(crate) forms: Option<std::sync::Arc<Forms>>,
    pub(crate) pure: Option<&'a dyn crate::host::PureHost>,
    libraries: HashMap<&'a str, Vec<LibraryFact<'a>>>,
    strings: HashMap<&'a str, &'a str>,
    facts: HashMap<u8, Vec<Fact<'a>>>,
}

impl<'a> Environment<'a> {
    pub fn new(strings: &[(&'a str, &'a str)], facts: &[Fact<'a>]) -> Result<Self> {
        let mut env = Self::default();
        let mut budget = STATE_BYTES;
        if strings.len() > COLLECTION_LIMIT || facts.len() > COLLECTION_LIMIT {
            return Err(Error::Limit("environment entries"));
        }
        for &(key, value) in strings {
            if key.len() > STRING_BYTES || value.len() > STRING_BYTES {
                return Err(Error::Limit("environment string"));
            }
            budget = budget
                .checked_sub(key.len() + value.len() + 32)
                .ok_or(Error::Limit("environment bytes"))?;
            if env.strings.insert(key, value).is_some() {
                return Err(Error::InvalidReference);
            }
        }
        for fact in facts {
            if fact.opcode > 112 || fact.arguments.len() > 255 {
                return Err(Error::InvalidReference);
            }
            env.facts.entry(fact.opcode).or_default().push(*fact);
        }
        Ok(env)
    }

    pub fn with_canonical_forms(mut self, pairs: &[(&str, &str)]) -> Result<Self> {
        if pairs.len() > COLLECTION_LIMIT
            || pairs
                .iter()
                .any(|(k, v)| k.len() > STRING_BYTES || v.len() > STRING_BYTES)
        {
            return Err(Error::Limit("Unicode forms"));
        }
        let forms = Forms::new(pairs.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())))?;
        self.forms = Some(std::sync::Arc::new(forms));
        Ok(self)
    }

    pub fn with_pure_host(mut self, host: &'a dyn crate::host::PureHost) -> Self {
        self.pure = Some(host);
        self
    }

    pub fn with_library_facts(mut self, entries: &[LibraryFact<'a>]) -> Result<Self> {
        if entries.len() > COLLECTION_LIMIT {
            return Err(Error::Limit("library entries"));
        }
        self.libraries.clear();
        let mut remaining = STATE_BYTES;
        for entry in entries {
            if entry.arguments.len() > 16
                || entry.facts.len() > COLLECTION_LIMIT
                || entry.name.len() > STRING_BYTES
            {
                return Err(Error::InvalidReference);
            }
            remaining = remaining
                .checked_sub(
                    entry.name.len() + size_of_val(entry.arguments) + size_of_val(entry.facts),
                )
                .ok_or(Error::Limit("library facts"))?;
            self.libraries.entry(entry.name).or_default().push(*entry);
        }
        Ok(self)
    }

    pub(crate) fn library(
        &self,
        c: &Constants<'_>,
        a: &mut Arena,
        name: &str,
        args: &[Value],
    ) -> Result<Option<Value>> {
        let Some(entries) = self.libraries.get(name) else {
            return Ok(None);
        };
        for entry in entries {
            if crate::host::arguments_match(c, a, entry.arguments, args)? {
                let facts = entry
                    .facts
                    .iter()
                    .map(|v| v.value(c, a))
                    .collect::<Result<Vec<_>>>()?;
                if matches!(name, "text.measure" | "text.size" | "text.drawingSize") {
                    return measurement(c, a, name, &facts).map(Some);
                }
                return crate::builtins::standard::resolve(c, a, name, args, &facts).map(Some);
            }
        }
        Ok(None)
    }

    pub(crate) fn handles(&self, op: u8) -> bool {
        matches!(op, 13 | 61) && !self.strings.is_empty() || self.facts.contains_key(&op)
    }

    fn localize(&self, c: &Constants<'_>, a: &mut Arena, req: Request<'_>) -> Result<Value> {
        let v = Values {
            constants: c,
            arena: a,
        };
        let first = req.arguments.first().copied().unwrap_or(Value::Null);
        let mut args = Vec::with_capacity(req.arguments.len() + 1);
        let (key, skip) = if req.opcode == 61 {
            let (Value::String(id), Some(n)) =
                (first, req.arguments.get(1).and_then(|&n| v.integer(n)))
            else {
                return Ok(Value::Null);
            };
            let name = v.string(id)?;
            let base = name.strip_suffix("_other").unwrap_or(name);
            let singular = format!("{base}_one");
            let other = format!("{base}_other");
            args.push(Value::Int(n));
            let key = if n.unsigned_abs() == 1
                && self
                    .strings
                    .get(singular.as_str())
                    .is_some_and(|s| *s != singular)
            {
                singular
            } else {
                other
            };
            (key, 2)
        } else {
            (v.text(first)?, 1)
        };
        let template = self.strings.get(key.as_str()).copied().unwrap_or(&key);
        if template.len() > STRING_BYTES {
            return Ok(Value::Null);
        }
        let format = a.string(template.to_owned())?;
        if req.opcode == 13 && req.arguments.len() == 1 {
            return Ok(format);
        }
        args.insert(0, format);
        args.extend(req.arguments.iter().skip(skip).copied());
        crate::builtin_table::call(c, a, 48, &args)
    }
}

fn measurement(c: &Constants<'_>, a: &mut Arena, name: &str, facts: &[Value]) -> Result<Value> {
    let [width, height, rest @ ..] = facts else {
        return Err(Error::InvalidReference);
    };
    let values = Values {
        constants: c,
        arena: a,
    };
    let dimension = |value| {
        values
            .double(value)
            .filter(|v| v.is_finite() && *v >= 0.)
            .ok_or(Error::InvalidReference)
    };
    let width = dimension(*width)?;
    let height = Value::Double(dimension(*height)?);
    match (name, rest) {
        ("text.drawingSize", []) => a.list(&[Value::Double(width), height]),
        ("text.size" | "text.measure", [Value::Int(lines)]) if *lines >= 0 => {
            let width = if name == "text.measure" {
                width.ceil()
            } else {
                width
            };
            a.list(&[Value::Double(width), height, Value::Int(*lines)])
        }
        _ => Err(Error::InvalidReference),
    }
}

fn clusters(input: &[(u32, u32, bool)]) -> Result<Vec<Cluster>> {
    if input.len() > STRING_BYTES {
        return Err(Error::Limit("grapheme reply"));
    }
    Ok(input
        .iter()
        .map(|&(end, spelling, whitespace)| Cluster {
            end,
            spelling,
            whitespace,
        })
        .collect())
}

fn answer(
    c: &Constants<'_>,
    a: &mut Arena,
    facts: Answer<'_>,
    remaining: &mut usize,
) -> Result<Reply> {
    let mut charge = |size: usize| -> Result<()> {
        *remaining = remaining
            .checked_sub(size)
            .ok_or(Error::Limit("environment answer bytes"))?;
        Ok(())
    };
    match facts {
        Answer::Value(_) => charge(size_of::<Value>())?,
        Answer::Format(items) => charge(size_of_val(items))?,
        Answer::Graphemes(source, part) => {
            charge(size_of_val(source))?;
            charge(size_of_val(part))?;
        }
        Answer::Emoji(bytes) => charge(bytes.len())?,
        Answer::Canonical(pairs) => {
            charge(size_of_val(pairs))?;
            for (source, canonical) in pairs {
                charge(source.len())?;
                charge(canonical.len())?;
            }
        }
    }
    Ok(match facts {
        Answer::Value(input) => Reply::Value(input.value(c, a)?),
        Answer::Format(items) if items.len() <= COLLECTION_LIMIT => {
            Reply::Format(items.iter().map(|v| v.value(c, a)).collect::<Result<_>>()?)
        }
        Answer::Graphemes(source, part) => Reply::Graphemes(clusters(source)?, clusters(part)?),
        Answer::Emoji(bytes) if bytes.len() <= STATE_BYTES => Reply::Emoji(bytes.to_vec()),
        Answer::Canonical(pairs) if pairs.len() <= COLLECTION_LIMIT => {
            if pairs
                .iter()
                .any(|(k, v)| k.len() > STRING_BYTES || v.len() > STRING_BYTES)
            {
                return Err(Error::Limit("Unicode forms"));
            }
            Reply::Canonical(Forms::new(
                pairs.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())),
            )?)
        }
        _ => return Err(Error::Limit("environment answer")),
    })
}

impl Host for &Environment<'_> {
    fn provides_localization(&self) -> bool {
        self.handles(13) || self.handles(61)
    }
    fn observes_seeds(&self) -> bool {
        self.handles(40)
    }

    fn resolve(
        &mut self,
        c: &Constants<'_>,
        a: &mut Arena,
        requests: &[Request<'_>],
        out: &mut Vec<Reply>,
    ) -> Result<()> {
        let mut remaining = STATE_BYTES;
        for &req in requests {
            let mut matched = None;
            if let Some(entries) = self.facts.get(&req.opcode) {
                for fact in entries {
                    if crate::host::arguments_match(c, a, fact.arguments, req.arguments)? {
                        matched = Some(fact.answer);
                        break;
                    }
                }
            }
            out.push(match matched {
                Some(Answer::Value(input))
                    if matches!(req.opcode, 13 | 61)
                        && !matches!(input, Input::Text(_) | Input::Null) =>
                {
                    return Err(Error::InvalidReference);
                }
                Some(facts) => answer(c, a, facts, &mut remaining)?,
                None if matches!(req.opcode, 13 | 61) => Reply::Value(self.localize(c, a, req)?),
                None => return Err(Error::Unsupported("missing environment answer")),
            });
        }
        Ok(())
    }
}
