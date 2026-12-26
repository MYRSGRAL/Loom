use crate::document::Document;
use crate::model::{SlotId, StringId, Trust, Value};
use crate::session::Input;
use crate::values::{Arena, Error, Result, Values};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pure,
    Action,
    Source,
    Async,
}

#[derive(Clone, Copy, Debug)]
pub struct Reply<'a> {
    pub arguments: &'a [Input<'a>],
    pub value: Input<'a>,
}

#[derive(Clone, Copy, Debug)]
pub struct Binding<'a> {
    pub name: &'a str,
    pub kind: Kind,
    pub access: Trust,
    pub min_arguments: u8,
    pub max_arguments: u8,
    pub replies: &'a [Reply<'a>],
}

pub trait PureHost: Sync {
    fn reply(&self, name: &str, values: Values<'_>, args: &[Value]) -> Result<Option<Input<'_>>>;
}

#[derive(Clone, Copy)]
struct Resolved<'a> {
    binding: Binding<'a>,
    standard: bool,
}

fn standard(name: &str) -> Option<Resolved<'_>> {
    let (min_arguments, max_arguments) = match name {
        "format.bytes"
        | "format.duration"
        | "format.number"
        | "format.dateTime"
        | "format.time"
        | "format.double"
        | "text.withoutEmoji"
        | "text.trimCharacters"
        | "text.double"
        | "text.digits"
        | "text.number" => (1, 1),
        "format.percent" | "format.languageName" | "format.regionName" | "format.scriptName" => {
            (1, 2)
        }
        "format.currency" => (2, 3),
        "text.find" => (2, 2),
        "text.measure" | "text.size" => (1, 4),
        "text.drawingSize" => (1, 2),
        "text.replacing" | "time.dayStart" => (3, 3),
        "time.dateParts" => (1, 2),
        "time.tzOffset" => (0, 1),
        _ => return None,
    };
    Some(Resolved {
        binding: Binding {
            name,
            kind: Kind::Pure,
            access: Trust::Untrusted,
            min_arguments,
            max_arguments,
            replies: &[],
        },
        standard: true,
    })
}

pub(crate) struct Hosts<'a> {
    functions: Vec<std::ops::Range<usize>>,
    overloads: Vec<Resolved<'a>>,
    pub(crate) environment: Option<Box<crate::environment::Environment<'a>>>,
}

impl<'a> Hosts<'a> {
    pub(crate) fn resolve(document: &Document<'a>, bindings: &[Binding<'a>]) -> Result<Self> {
        let mut names = std::collections::HashMap::<&str, Vec<Binding<'a>>>::new();
        for &binding in bindings {
            let group = names.entry(binding.name).or_default();
            if binding.min_arguments > binding.max_arguments
                || binding.max_arguments > 16
                || group.iter().any(|other| other.kind == binding.kind)
            {
                return Err(Error::InvalidReference);
            }
            group.push(binding);
        }
        let mut functions = Vec::with_capacity(document.functions.len());
        let mut overloads = Vec::new();
        for &id in &document.functions {
            let start = overloads.len();
            let name = document
                .constants
                .string(id)
                .ok_or(Error::InvalidReference)?;
            if let Some(group) = names.get(name) {
                overloads.extend(group.iter().map(|&binding| Resolved {
                    binding,
                    standard: false,
                }));
            } else if let Some(builtin) = standard(name) {
                overloads.push(builtin);
            }
            functions.push(start..overloads.len());
        }
        Ok(Self {
            functions,
            overloads,
            environment: None,
        })
    }

    fn resolve_call(
        &self,
        function: u32,
        kind: Kind,
        arity: usize,
        trust: Trust,
    ) -> Result<Resolved<'a>> {
        let range = self
            .functions
            .get(function as usize)
            .filter(|r| !r.is_empty())
            .ok_or(Error::UnboundFunction(function))?;
        let entry = self.overloads[range.clone()]
            .iter()
            .find(|f| f.binding.kind == kind)
            .ok_or(Error::AccessDenied)?;
        let b = entry.binding;
        if b.access > trust {
            return Err(Error::AccessDenied);
        }
        if !(b.min_arguments as usize..=b.max_arguments as usize).contains(&arity) {
            return Err(Error::InvalidReference);
        }
        Ok(*entry)
    }

    pub(crate) fn get(
        &self,
        function: u32,
        kind: Kind,
        arity: usize,
        trust: Trust,
    ) -> Result<Binding<'a>> {
        Ok(self.resolve_call(function, kind, arity, trust)?.binding)
    }

    pub(crate) fn pure(
        &self,
        doc: &Document<'_>,
        arena: &mut Arena,
        function: u32,
        args: &[Value],
        trust: Trust,
    ) -> Result<Value> {
        let entry = self.resolve_call(function, Kind::Pure, args.len(), trust)?;
        let b = entry.binding;
        if entry.standard {
            let result = crate::builtins::standard::call(&doc.constants, arena, b.name, args);
            if matches!(result, Err(Error::Unsupported(_)))
                && let Some(env) = self.environment.as_deref()
                && let Some(value) = env.library(&doc.constants, arena, b.name, args)?
            {
                return Ok(value);
            }
            return result;
        }
        for reply in b.replies {
            if arguments_match(&doc.constants, arena, reply.arguments, args)? {
                return reply.value.value(&doc.constants, arena);
            }
        }
        if let Some(host) = self.environment.as_deref().and_then(|env| env.pure)
            && let Some(input) = host.reply(
                b.name,
                Values {
                    constants: &doc.constants,
                    arena,
                },
                args,
            )?
        {
            return input.value(&doc.constants, arena);
        }
        Err(Error::MissingReply(function))
    }
}

#[derive(Debug)]
pub enum Effect {
    Await {
        request: u64,
        branch: u8,
        function: u32,
        args: Vec<Value>,
        deadline: f64,
    },
    CancelAwait {
        request: u64,
        branch: u8,
    },
    Action {
        function: u32,
        args: Vec<Value>,
    },
    Emit {
        name: StringId,
        args: Vec<Value>,
    },
    Subscribe {
        slot: SlotId,
        function: u32,
        args: Vec<Value>,
        generation: u64,
    },
}

#[derive(Debug)]
pub(crate) struct Subscription {
    pub args: Vec<Value>,
    pub generation: u64,
}

pub(crate) fn arguments_match(
    constants: &crate::binary::Constants<'_>,
    arena: &mut Arena,
    expected_args: &[Input<'_>],
    args: &[Value],
) -> Result<bool> {
    if expected_args.len() != args.len() {
        return Ok(false);
    }
    let mark = arena.mark();
    let matched = (|| {
        for (&expected, &actual) in expected_args.iter().zip(args) {
            let expected = expected.value(constants, arena)?;
            if !(Values {
                constants: constants,
                arena,
            })
            .equal(expected, actual)?
            {
                return Ok(false);
            }
        }
        Ok(true)
    })();
    arena.rewind(mark);
    matched
}

impl Effect {
    pub(crate) fn transfer(&self, values: Values<'_>, arena: &mut Arena) -> Result<Self> {
        let mut copy = |args: &[Value]| {
            args.iter()
                .map(|&v| values.transfer(v, arena, 0))
                .collect::<Result<Vec<_>>>()
        };
        Ok(match *self {
            Self::Await {
                request,
                branch,
                function,
                ref args,
                deadline,
            } => Self::Await {
                request,
                branch,
                function,
                args: copy(args)?,
                deadline,
            },
            Self::CancelAwait { request, branch } => Self::CancelAwait { request, branch },
            Self::Action { function, ref args } => Self::Action {
                function,
                args: copy(args)?,
            },
            Self::Emit { name, ref args } => Self::Emit {
                name,
                args: copy(args)?,
            },
            Self::Subscribe {
                slot,
                function,
                ref args,
                generation,
            } => Self::Subscribe {
                slot,
                function,
                args: copy(args)?,
                generation,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{binary::DecodeProfile, document::decode};
    #[test]
    fn same_name_action_and_async_keep_independent_access_and_arity() {
        let hex = "4c4f4f4d0400060005636f756e740c666f726d61742e62797465730f666f726d61742e6475726174696f6e0b746578742e646967697473046132623300010103801803020304030201000d00010201000d0101020005050d02010004030001000100000300010001010003000100010200000000030001020300000700";
        let bytes: Vec<_> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let doc = decode(&bytes, DecodeProfile::Bundled).unwrap();
        let name = doc.constants.string(doc.functions[0]).unwrap();
        let action = Binding {
            name,
            kind: Kind::Action,
            access: Trust::Untrusted,
            min_arguments: 0,
            max_arguments: 0,
            replies: &[],
        };
        let asynchronous = Binding {
            kind: Kind::Async,
            access: Trust::App,
            min_arguments: 1,
            max_arguments: 1,
            ..action
        };
        let hosts = Hosts::resolve(&doc, &[asynchronous, action]).unwrap();
        assert_eq!(
            hosts
                .get(0, Kind::Action, 0, Trust::Untrusted)
                .unwrap()
                .kind,
            Kind::Action
        );
        assert_eq!(
            hosts.get(0, Kind::Async, 1, Trust::App).unwrap().kind,
            Kind::Async
        );
        assert!(matches!(
            hosts.get(0, Kind::Async, 1, Trust::User),
            Err(Error::AccessDenied)
        ));
        assert!(matches!(
            hosts.get(0, Kind::Async, 0, Trust::App),
            Err(Error::InvalidReference)
        ));
        assert!(matches!(
            Hosts::resolve(&doc, &[action, action]),
            Err(Error::InvalidReference)
        ));
    }
}
