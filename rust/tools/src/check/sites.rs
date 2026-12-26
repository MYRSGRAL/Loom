use super::Issue;
use crate::{
    Value as LoomValue,
    cost::Site,
    repair::{Edit, Fix},
};
use loom_compiler::{
    Document, Node, NodeKind, PropKey, PropValue,
    syntax::{Modifier, View},
};
use std::path::Path;

pub(super) fn collect(
    file: &Path,
    source: &str,
    doc: &Document,
    issues: &mut Vec<Issue>,
    resolve: loom_compiler::Resolver<'_>,
) -> Vec<Option<Site>> {
    let mut map = SourceMap {
        doc,
        sites: vec![None; doc.nodes.len()],
        issues,
        components: Default::default(),
        remaining: doc.nodes.len().saturating_mul(4) + 32,
    };
    let Ok(ast) = loom_compiler::parse(source) else {
        return map.sites;
    };
    for (name, component) in &ast.components {
        map.components
            .insert(name.clone(), (file.to_owned(), component.clone()));
    }
    let mut budget = 4 << 20;
    for module in &ast.module_imports {
        if let Ok(input) = resolve(&module.path, file.to_str()) {
            if input.text.len() > budget {
                break;
            }
            budget -= input.text.len();
            if let Ok(loaded) = loom_compiler::parse(&input.text) {
                for (name, component) in loaded.components {
                    let name = module
                        .alias
                        .as_ref()
                        .map(|a| format!("{a}.{name}"))
                        .unwrap_or(name);
                    map.components
                        .entry(name)
                        .or_insert_with(|| (input.id.clone().into(), component));
                }
            }
        }
    }
    map.roots(file, &ast.roots, doc.root, true, 0);
    map.sites
}

use loom_compiler::syntax::Component;
use std::{collections::BTreeMap, path::PathBuf, rc::Rc};
struct SourceMap<'a> {
    doc: &'a Document,
    sites: Vec<Option<Site>>,
    issues: &'a mut Vec<Issue>,
    components: BTreeMap<String, (PathBuf, Rc<Component>)>,
    remaining: usize,
}
impl SourceMap<'_> {
    fn roots(&mut self, file: &Path, views: &[View], root: i32, visible: bool, depth: usize) {
        let Some(node) = self.doc.nodes.get(root as usize) else {
            return;
        };
        if node.kind == NodeKind::Bind
            || views
                .iter()
                .filter(|v| !matches!(v, View::Local(..)))
                .count()
                > 1
        {
            self.group(file, views, &node.children, visible, depth)
        } else {
            self.group(file, views, &[root], visible, depth)
        }
    }
    fn group(&mut self, file: &Path, views: &[View], indices: &[i32], visible: bool, depth: usize) {
        if depth > 192 || self.remaining == 0 {
            return;
        }
        self.remaining -= 1;
        let mut flattened = Vec::new();
        let mut pending = indices.iter().rev().copied().collect::<Vec<_>>();
        while let Some(i) = pending.pop() {
            let Some(node) = self.doc.nodes.get(i as usize) else {
                return;
            };
            if node.kind == NodeKind::Bind {
                pending.extend(node.children.iter().rev().copied())
            } else {
                flattened.push(i)
            }
        }
        let views = views.iter().filter(|v| !matches!(v, View::Local(..)));
        if views.clone().count() != flattened.len() {
            return;
        }
        for (view, i) in views.zip(flattened) {
            let node = &self.doc.nodes[i as usize];
            match view {
                View::Conditional(_, yes, no) if node.kind == NodeKind::Conditional => {
                    for (branch, index) in std::iter::once(yes).chain(no.iter()).zip(&node.children)
                    {
                        if let Some(group) = self.doc.nodes.get(*index as usize) {
                            self.group(file, branch, &group.children, false, depth + 1);
                        }
                    }
                }
                View::ForEach { body, .. } if node.kind == NodeKind::ForEach => {
                    self.group(file, body, &node.children, false, depth + 1);
                }
                View::Call {
                    name,
                    loc,
                    modifiers,
                    children,
                    ..
                } => {
                    if let Some((path, component)) = self.components.get(name).cloned() {
                        self.roots(&path, &component.body, i, false, depth + 1);
                        continue;
                    }
                    if NodeKind::named(name) != Some(node.kind) {
                        continue;
                    }
                    self.sites[i as usize] = Some(Site {
                        file: file
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        line: loc.line,
                        column: loc.column,
                    });
                    if visible
                        && let Some(m) = modifiers.iter().rev().find(|m| m.name == "keyframes")
                        && let Some(issue) = timeline(file, node, m)
                    {
                        self.issues.push(issue)
                    }
                    if let Some(children) = children {
                        let visible = visible
                            && !node.props.iter().any(|p| {
                                matches!(
                                    p.key,
                                    PropKey::Hidden | PropKey::Keyframes | PropKey::Opacity
                                )
                            });
                        self.group(file, children, &node.children, visible, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
}

fn property(node: &Node, key: PropKey) -> Option<&PropValue> {
    node.props
        .iter()
        .rev()
        .find(|p| p.key == key)
        .map(|p| &p.value)
}
fn own(node: &Node, key: PropKey, rest: f64) -> Option<f64> {
    match property(node, key) {
        None => Some(rest),
        Some(PropValue::Constant(v)) => v.as_finite_double(),
        _ => None,
    }
}

fn timeline(file: &Path, node: &Node, modifier: &Modifier) -> Option<Issue> {
    use PropKey::*;
    if node.children.is_empty()
        && matches!(
            node.kind,
            NodeKind::Spacer
                | NodeKind::Vstack
                | NodeKind::Hstack
                | NodeKind::Zstack
                | NodeKind::Group
        )
        && !node.props.iter().any(|p| {
            matches!(
                p.key,
                Background
                    | Gradient
                    | Backdrop
                    | BorderColor
                    | BorderWidth
                    | Shader
                    | Shadow
                    | ShadowStyle
                    | Particles
                    | Mask
            )
        })
    {
        return None;
    }
    if property(node, Scrub).is_some()
        || property(node, Transform).is_some()
        || property(node, Hidden)
            .is_some_and(|p| !matches!(p,PropValue::Constant(v) if !v.is_truthy()))
    {
        return None;
    }
    let PropValue::Constant(LoomValue::Record(fields)) = property(node, Keyframes)? else {
        return None;
    };
    if fields.iter().any(|(name, _)| {
        matches!(
            name.as_ref(),
            "sampled"
                | "timeline"
                | "phase"
                | "offset"
                | "settle"
                | "matrix"
                | "fall"
                | "copies"
                | "scaleX"
                | "scaleY"
        )
    }) {
        return None;
    }
    if let Some(v) = fields.get("repeat")
        && v.is_truthy()
        && (matches!(v, LoomValue::Bool(_))
            || !v.as_finite_double().is_some_and(|n| n.fract() == 0.))
    {
        return None;
    }
    let backwards = fields.get("autoreverse").is_some_and(LoomValue::is_truthy);
    let opacity = own(node, Opacity, 1.)?;
    let mut message = None;
    let mut edits = String::new();
    let mut certain = true;
    let number = |v: f64| LoomValue::Double((v * 1000.).round() / 1000.).text();
    for (track, key, rest, tolerance) in [
        ("opacity", Opacity, 1., 0.02),
        ("scale", Scale, 1., 0.02),
        ("x", OffsetX, 0., 1.),
        ("y", OffsetY, 0., 1.),
        ("rotation", Rotation, 0., 1.),
        ("blur", Blur, 0., 1.),
    ] {
        if opacity <= 0. && key != Opacity
            || key == Scale
                && (property(node, ScaleX).is_some() || property(node, ScaleY).is_some())
        {
            continue;
        }
        let Some(values) = fields
            .get(track)
            .and_then(LoomValue::as_list)
            .filter(|list| list.len() >= 2)
        else {
            continue;
        };
        let v = if backwards {
            values.first()?
        } else {
            values.last()?
        };
        if matches!(v, LoomValue::Bool(_)) {
            continue;
        }
        let Some(end) = v.as_finite_double() else {
            continue;
        };
        let Some(own) = own(node, key, rest) else {
            continue;
        };
        let delta = match key {
            Opacity => end.clamp(0., 1.) - own.clamp(0., 1.),
            Rotation => (end - own + 180.).rem_euclid(360.) - 180.,
            _ => end - own,
        };
        if delta.abs() <= tolerance {
            continue;
        }
        let apply = |value: f64| {
            if matches!(key, OffsetX | OffsetY) {
                format!(".offset({track}: {})", number(value))
            } else {
                format!(".{track}({})", number(value))
            }
        };
        if message.is_none() {
            let vanished = key == Opacity && end <= tolerance;
            let seen = if vanished {
                "the view is visible again as soon as they end"
            } else {
                "the view jumps as soon as they end"
            };
            let other = if vanished {
                String::new()
            } else {
                format!(" or end them at {}", number(own))
            };
            message = Some(format!(
                "these keyframes end at {track} {}, but the view itself has {track} {}, so {seen}. Add {} to the view (the keyframes play as before){other} (loom docs specialised)",
                number(end),
                number(own),
                apply(end)
            ));
        }
        certain &= property(node, key).is_none()
            && (!matches!(key, OffsetX | OffsetY)
                || property(node, OffsetX).is_none() && property(node, OffsetY).is_none());
        edits.push_str(&apply(if key == Opacity {
            end.clamp(0., 1.)
        } else {
            end
        }));
    }
    let mut issue = Issue::new(file, "warning", message?);
    issue.line = Some(modifier.loc.line);
    issue.column = Some(modifier.loc.column);
    if certain {
        issue.fix = Some(Fix(vec![Edit {
            offset: modifier.loc.offset as usize,
            old: "keyframes".into(),
            new: format!("{}.keyframes", edits.trim_start_matches('.')),
        }]))
    }
    Some(issue)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conditional_loop_and_imported_component_recover_their_definition_sites() {
        let source = r#"import "./row.loom"
state open = true
state items = [1,2]
VStack {
    if open {
        let title = count(items)
        Text(title)
        for item in items key item {
            Badge(value: item)
        }
    } else {
        Text("Empty")
    }
}"#;
        let module = "component Badge(value) {\n    Text(value)\n}";
        let resolve = |_: &str, _: Option<&str>| {
            Ok(loom_compiler::ModuleSource {
                id: "row.loom".into(),
                text: module.into(),
            })
        };
        let libraries = loom_compiler::libraries::Libraries::standard();
        let options = loom_compiler::Options {
            libraries: &libraries,
            trust: loom_compiler::Trust::App,
            prelude: None,
            resolver: Some(&resolve),
            source_id: Some("root.loom"),
            lints: true,
            pixels: false,
        };
        let doc = loom_compiler::compile(source, &options).unwrap().document;
        let sites = collect(
            Path::new("root.loom"),
            source,
            &doc,
            &mut Vec::new(),
            &resolve,
        );
        let mut text = doc
            .nodes
            .iter()
            .zip(sites)
            .filter_map(|(node, site)| {
                let site = site?;
                (node.kind == NodeKind::Text).then_some((site.file, site.line, site.column))
            })
            .collect::<Vec<_>>();
        text.sort();
        assert_eq!(
            text,
            [
                ("root.loom".into(), 7, 9),
                ("root.loom".into(), 12, 9),
                ("row.loom".into(), 2, 5)
            ]
        );
    }
}
