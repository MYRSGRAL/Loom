use crate::{Value, fixture::Block};
use loom_compiler::{
    ActionOp, Document, Options,
    syntax::{Expr, Stmt},
};
use loom_runtime::model::ExprId;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

#[derive(Clone, Copy)]
pub(super) enum Function {
    Pure(ExprId, usize),
    Action(bool),
    HigherOrder,
}

pub(super) type Functions = BTreeMap<String, Function>;

fn requests<'a>(expr: &'a Expr, names: &mut BTreeSet<&'a str>) {
    match expr {
        Expr::Call(name, items, _) => {
            if name == "call" {
                if let Some(Expr::Literal(Value::String(s))) = items.first() {
                    names.insert(s);
                }
            } else if !matches!(name.as_str(), "element" | "state" | "imageSize") {
                names.insert(name);
            }
            for e in items {
                requests(e, names)
            }
        }
        Expr::List(items) | Expr::Interpolation(items) => {
            for e in items {
                requests(e, names)
            }
        }
        Expr::Record(items) => {
            for (_, e) in items {
                requests(e, names)
            }
        }
        Expr::Unary(_, e) | Expr::Field(e, ..) => requests(e, names),
        Expr::Index(a, b) | Expr::Binary(_, a, b) => {
            requests(a, names);
            requests(b, names)
        }
        Expr::Ternary(a, b, c) => {
            requests(a, names);
            requests(b, names);
            requests(c, names)
        }
        _ => {}
    }
}

pub(super) fn prepare(
    source: &str,
    blocks: &[Block],
    options: &Options<'_>,
) -> (Functions, Option<Document>) {
    let mut functions = Functions::new();
    let mut names = BTreeSet::new();
    for block in blocks {
        for step in &block.steps {
            for (_, expr) in &step.arguments {
                requests(expr, &mut names)
            }
        }
    }
    if names.is_empty() || (!source.contains("func") && !source.contains("import")) {
        return (functions, None);
    }
    let Ok(file) = loom_compiler::parse(source) else {
        return (functions, None);
    };
    let mut probes = Vec::new();
    let mut collect = |module: &loom_compiler::syntax::FileAst, alias: Option<&str>| {
        for f in &module.functions {
            let name = match alias {
                Some(alias) => format!("{alias}.{}", f.name),
                None if !names.contains(f.name.as_str()) => continue,
                None => f.name.clone(),
            };
            if !names.contains(name.as_str()) {
                continue;
            }
            if module
                .function_types
                .get(&f.name)
                .is_some_and(|t| t.is_higher_order())
            {
                functions.insert(name, Function::HigherOrder);
            } else {
                probes.push((name, f.params.len()))
            }
        }
    };
    collect(&file, None);
    if let Some(resolve) = options.resolver {
        let mut remaining = 4 << 20;
        for import in &file.module_imports {
            if let Ok(module) = resolve(&import.path, options.source_id) {
                if module.text.len() > remaining {
                    break;
                }
                remaining -= module.text.len();
                if let Ok(module) = loom_compiler::parse(&module.text) {
                    collect(&module, import.alias.as_deref());
                }
            }
        }
    }
    for f in file
        .action_functions
        .values()
        .filter(|f| names.contains(f.name.as_str()))
    {
        functions.insert(f.name.clone(), Function::Action(f.is_async));
        if !f.is_async
            && matches!(
                f.body.as_slice(),
                [Stmt::Host(..)] | [Stmt::CallAction { .. }]
            )
        {
            probes.push((f.name.clone(), f.params.len()));
        }
    }
    if probes.is_empty() {
        return (functions, None);
    }
    let mut text = source.to_owned();
    if file.roots.is_empty() && crate::files::is_module(source) {
        text.push_str("\nSpacer()\n")
    }
    let prefix = format!("loomTestProbe{}_", source.len());
    if source.contains(&prefix) {
        return (functions, None);
    }
    probes.sort_unstable();
    probes.dedup();
    for (index, (name, n)) in probes.iter().enumerate() {
        let args = (0..*n)
            .map(|i| format!("{prefix}Arg{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let _ = writeln!(
            text,
            "\non {prefix}{index}({args}) {{ emit(\"{prefix}\", {name}({args})) }}"
        );
    }
    let Ok(c) = loom_compiler::compile(&text, options) else {
        return (functions, None);
    };
    let mut doc = c.document;
    for h in &doc.handlers {
        let Some((name, n)) = h
            .name
            .strip_prefix(&prefix)
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|i| probes.get(i))
        else {
            continue;
        };
        if let Some([ActionOp::Emit { args, .. }]) =
            doc.actions.get(h.action as usize).map(|a| a.ops.as_slice())
            && let [expr] = args.as_slice()
        {
            functions.insert(name.to_string(), Function::Pure(ExprId(*expr as u32), *n));
        }
    }
    doc.handlers.retain(|h| !h.name.starts_with(&prefix));
    (functions, Some(doc))
}
