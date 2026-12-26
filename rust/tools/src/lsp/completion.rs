use super::{
    names::Kind,
    server::{Open, range},
};
use crate::{
    Value,
    docs::catalog,
    protocol::{Fields, object},
};
use loom_compiler::{Lexer, TokenKind};

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '@'
}

fn field<'a>(v: &'a Value, key: &str) -> &'a str {
    v.string(key).unwrap_or("")
}
fn parameters(v: &Value) -> &[Value] {
    v.field("parameters").as_list().unwrap_or_default()
}

fn markdown(entry: &Value) -> Value {
    let mut parts = vec![format!("```loom\n{}\n```", field(entry, "signature"))];
    let notes = [
        entry.string("badge").unwrap_or(field(entry, "kind")),
        field(entry, "trust"),
        field(entry, "category"),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>();
    if !notes.is_empty() {
        parts.push(format!("*{}*", notes.join(" · ")))
    }
    if let Some(s) = entry.string("detail").filter(|s| !s.is_empty()) {
        parts.push(s.into())
    }
    if !parameters(entry).is_empty() {
        parts.push(
            parameters(entry)
                .iter()
                .map(|p| {
                    let label = p.string("label").unwrap_or(field(p, "name"));
                    let summary = p
                        .string("summary")
                        .filter(|s| !s.is_empty())
                        .map(|s| format!(" — {s}"))
                        .unwrap_or_default();
                    format!("- `{label}`{summary}")
                })
                .collect::<Vec<_>>()
                .join("\n"),
        )
    }
    if let Some(ty) = entry.string("returnType").filter(|s| !s.is_empty()) {
        parts.push(format!("Returns `{ty}`"))
    }
    if let Some(ex) = entry.string("example").filter(|s| !s.is_empty()) {
        parts.push(format!("```loom\n{ex}\n```"))
    }
    object([
        ("kind", Value::string("markdown")),
        ("value", Value::string(&parts.join("\n\n"))),
    ])
}

fn declarations(doc: &Open, prelude: bool) -> Vec<Value> {
    let mut out = Vec::new();
    let names = doc.names();
    for d in &names.declarations {
        if d.depth != 0 {
            continue;
        }
        let (kind, category, summary) = match d.kind {
            Kind::Component if prelude => ("component", "Prelude", "Loom prelude component."),
            Kind::Component => ("component", "Document", "Document component."),
            Kind::Function => ("function", "Document", "Document function."),
            Kind::State | Kind::Constant => ("state", "Document", "Document state slot."),
            _ => continue,
        };
        let name = &d.name;
        let start = doc.text.byte_at(d.range.end);
        let tail = doc
            .text
            .as_str()
            .get(start..doc.text.byte_at(d.extent.end))
            .unwrap_or_default()
            .trim_start();
        let mut params = Vec::new();
        let mut labels = String::new();
        if tail.starts_with('(') {
            let tokens = Lexer::new(tail, 0, 1).tokens_and_errors().0;
            let mut depth = 0;
            let mut first = 1;
            let units: Vec<_> = tail.encode_utf16().collect();
            for t in tokens {
                if depth == 1 && matches!(t.kind, TokenKind::Symbol("," | ")")) {
                    let Some(slice) = units.get(first..t.loc.offset as usize) else {
                        break;
                    };
                    let label = String::from_utf16_lossy(slice);
                    let label = label.trim();
                    let key = label.split(|c: char| !word(c)).next().unwrap_or("");
                    if !key.is_empty() {
                        params.push(object([
                            ("name", Value::string(key)),
                            ("label", Value::string(label)),
                        ]))
                    }
                    first = t.end as usize;
                }
                match t.kind {
                    TokenKind::Symbol("(" | "[" | "{") => depth += 1,
                    TokenKind::Symbol(")" | "]" | "}") => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            labels = format!(
                "({})",
                params
                    .iter()
                    .map(|p| field(p, "label"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let insert = if kind == "component" {
            format!(
                "{name}({})",
                params
                    .iter()
                    .map(|p| format!("{}: ", field(p, "name")))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else if kind == "function" {
            format!("{name}()")
        } else {
            name.clone()
        };
        let mut entry = object([
            ("name", Value::string(name)),
            ("kind", Value::string(kind)),
            ("signature", Value::string(&format!("{name}{labels}"))),
            ("summary", Value::string(summary)),
            ("detail", Value::string(summary)),
            ("category", Value::string(category)),
            ("insert", Value::string(&insert)),
            ("parameters", Value::list(params)),
        ]);
        if kind == "component"
            && let Value::Record(r) = &mut entry
        {
            let example = r
                .get("parameters")
                .and_then(Value::as_list)
                .and_then(|p| p.first())
                .map(|p| format!("{}: …", field(p, "name")))
                .unwrap_or_default();
            r.set("example", Value::string(&format!("{name}({example})")))
        }
        out.push(entry)
    }
    out
}

fn entry(doc: &Open, prelude: Option<&Open>, name: &str, modifier: bool) -> Option<Value> {
    let matches =
        |v: &Value| field(v, "name") == name && (field(v, "kind") == "modifier") == modifier;
    if !modifier {
        if let Some(item) = doc.entries(false).iter().find(|v| matches(v)) {
            return Some(item.clone());
        }
        if let Some(item) = prelude.and_then(|d| d.entries(true).iter().find(|v| matches(v))) {
            return Some(item.clone());
        }
    }
    catalog::with(|catalog| catalog.entries.iter().find(|v| matches(v)).cloned())
}

fn rank(name: &str, partial: &str, lower: &str) -> Option<usize> {
    if partial.is_empty() {
        return Some(0);
    }
    let folded = name.to_lowercase();
    if folded == lower {
        return Some(0);
    }
    if name.starts_with(partial) {
        return Some(1);
    }
    if folded.starts_with(lower) {
        return Some(2);
    }
    if lower.len() >= 2
        && name
            .chars()
            .enumerate()
            .filter_map(|(i, c)| (i == 0 || c.is_uppercase()).then_some(c.to_ascii_lowercase()))
            .collect::<String>()
            .starts_with(lower)
    {
        return Some(3);
    }
    folded.contains(lower).then_some(4)
}

fn kind(v: &Value) -> i64 {
    match field(v, "kind") {
        "view" | "component" => 7,
        "modifier" => 2,
        "function" | "timer" => 3,
        "state" => 6,
        "field" => 5,
        "library" => 9,
        "type" => 22,
        "enumCase" => 20,
        "keyword" => 14,
        "token" => 21,
        _ => 12,
    }
}

pub(super) fn complete(
    doc: &Open,
    prelude: Option<&Open>,
    offset: usize,
    saved: &mut Vec<Value>,
) -> Value {
    let source = doc.text.as_str();
    let at = doc.text.byte_at(offset);
    let before = &source[..at];
    let head = before.trim_end_matches(word);
    let partial = &before[head.len()..];
    let lower = partial.to_lowercase();
    let start = offset.saturating_sub(partial.encode_utf16().count());
    let modifier = head.ends_with('.');
    let expression = head
        .trim_end()
        .ends_with(['(', ',', '=', '[', ':', '+', '-']);
    saved.clear();
    let mut ranked = Vec::new();
    let mut add = |item: &Value| {
        let k = field(item, "kind");
        if modifier != (k == "modifier")
            || expression && matches!(k, "view" | "component" | "keyword")
        {
            return;
        }
        if let Some(score) = rank(field(item, "name"), partial, &lower) {
            ranked.push((score, item.clone()))
        }
    };
    for item in doc.entries(false) {
        add(item)
    }
    if let Some(prelude) = prelude {
        for item in prelude.entries(true) {
            add(item)
        }
    }
    catalog::with(|c| {
        for item in &c.entries {
            add(item)
        }
    });
    ranked.sort_by_key(|p| p.0);
    let mut items = Vec::new();
    let edit_range = range(&doc.text, start, offset);
    for (_, item) in ranked.into_iter().take(300) {
        let name = field(&item, "name");
        let label = Value::string(name);
        let i = items.len();
        let inserted = if source[at..].starts_with('(') {
            name.into()
        } else if let Some(insert) = item.string("insert") {
            insert.into()
        } else if matches!(field(&item, "kind"), "modifier" | "function" | "timer") {
            format!("{name}()")
        } else {
            name.into()
        };
        let edit = object([
            ("range", edit_range.clone()),
            ("newText", Value::string(&inserted)),
        ]);
        items.push(object([
            ("label", label.clone()),
            ("kind", Value::Int(kind(&item))),
            ("detail", Value::string(field(&item, "summary"))),
            ("sortText", Value::string(&format!("{i:04}"))),
            ("filterText", label),
            ("data", Value::Int(i as i64)),
            ("textEdit", edit),
        ]));
        saved.push(item)
    }
    object([
        ("isIncomplete", Value::Bool(true)),
        ("items", Value::list(items)),
    ])
}

pub(super) fn resolve(params: &Value, saved: &[Value]) -> Value {
    let mut out = params.clone();
    if let Some(i) = params.integer("data")
        && let Some(entry) = saved.get(i as usize)
        && params.string("label") == entry.string("name")
        && let Value::Record(r) = &mut out
    {
        r.set("documentation", markdown(entry))
    }
    out
}

pub(super) fn hover(doc: &Open, prelude: Option<&Open>, offset: usize) -> Option<Value> {
    let at = doc.text.byte_at(offset);
    let source = doc.text.as_str();
    let before = source[..at].trim_end_matches(word);
    let after = source[at..].trim_start_matches(word);
    let name = &source[before.len()..source.len() - after.len()];
    let item = entry(doc, prelude, name, before.ends_with('.'))?;
    let start = before.encode_utf16().count();
    let end = start + name.encode_utf16().count();
    Some(object([
        ("range", range(&doc.text, start, end)),
        ("contents", markdown(&item)),
    ]))
}

pub(super) fn signature(doc: &Open, prelude: Option<&Open>, offset: usize) -> Option<Value> {
    let before = &doc.text.as_str()[..doc.text.byte_at(offset)];
    let tokens = Lexer::new(before, 0, 1).tokens_and_errors().0;
    let mut stack = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        match t.kind {
            TokenKind::Symbol("(" | "[" | "{") => stack.push((i, 0i64)),
            TokenKind::Symbol(")" | "]" | "}") => {
                stack.pop();
            }
            TokenKind::Symbol(",") => {
                if let Some((_, n)) = stack.last_mut() {
                    *n += 1
                }
            }
            _ => {}
        }
    }
    let (i, n) = stack
        .into_iter()
        .rev()
        .find(|(i, _)| matches!(tokens[*i].kind, TokenKind::Symbol("(")))?;
    let TokenKind::Ident(name) = &tokens.get(i.checked_sub(1)?)?.kind else {
        return None;
    };
    let modifier = i >= 2 && matches!(tokens[i - 2].kind, TokenKind::Symbol("."));
    let item = entry(doc, prelude, name, modifier)?;
    let signature = field(&item, "signature");
    let mut params = Vec::new();
    for p in parameters(&item) {
        let name = field(p, "name");
        let label = p
            .string("label")
            .filter(|s| signature.contains(s))
            .unwrap_or(name);
        let mut param = object([("label", Value::string(label))]);
        if let Some(s) = p.string("summary")
            && let Value::Record(r) = &mut param
        {
            r.set("documentation", Value::string(s))
        }
        params.push(param)
    }
    let sig = object([
        ("label", Value::string(signature)),
        ("documentation", Value::string(field(&item, "summary"))),
        ("parameters", Value::list(params)),
    ]);
    Some(object([
        ("signatures", Value::list(vec![sig])),
        ("activeSignature", Value::Int(0)),
        ("activeParameter", Value::Int(n)),
    ]))
}

impl Open {
    fn entries(&self, prelude: bool) -> &[Value] {
        self.entries.get_or_init(|| declarations(self, prelude))
    }
}
