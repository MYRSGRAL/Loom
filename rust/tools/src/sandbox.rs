use crate::{Value, json, protocol::Fields};
use loom_compiler::{Document, Instr, NodeKind, PropKey, PropValue};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::OnceLock,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Plugin,
    Background,
    Widget,
    Overlay,
}

pub struct Rules {
    pub views: Vec<String>,
    audience: &'static str,
    materials: String,
    names: BTreeMap<&'static str, String>,
    allowed: BTreeSet<&'static str>,
    denied_props: BTreeMap<String, String>,
    denied_kinds: BTreeMap<String, String>,
}

impl Profile {
    pub fn rules(self) -> &'static Rules {
        static CACHE: [OnceLock<Rules>; 4] = [const { OnceLock::new() }; 4];
        CACHE[self as usize].get_or_init(|| Rules::load(self))
    }
}

impl Rules {
    fn load(profile: Profile) -> Self {
        let data = json::read(include_bytes!("../resources/sandbox.json"), 8192, 16, true).unwrap();
        let (key, audience) = match profile {
            Profile::Plugin => ("plugin", "add-ons"),
            Profile::Background => ("pluginBackground", "background add-on entries"),
            Profile::Widget => ("widget", "message widgets"),
            Profile::Overlay => ("overlay", "screen overlays"),
        };
        let strings = |name: &str| {
            data.field(name)
                .as_list()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let mut views = if profile == Profile::Overlay {
            strings("overlayViews")
        } else {
            strings("views")
        };
        match profile {
            Profile::Plugin => views.extend(strings("foregroundViews")),
            Profile::Widget => views.extend(strings("widgetViews")),
            _ => {}
        }
        let mut allowed = BTreeSet::from(["conditional", "forEach", "bind"]);
        for name in &views {
            if let Some(kind) = NodeKind::named(name) {
                allowed.insert(kind.name());
            }
        }
        let mut names = BTreeMap::new();
        let mut denied_kinds = BTreeMap::new();
        let mut denied_props = BTreeMap::new();
        let mut candidates = strings("views");
        candidates.extend(strings("widgetViews"));
        for v in data.field("blocked").as_list().unwrap() {
            let name = v.string("name").unwrap();
            candidates.push(name.to_owned());
            if !v
                .field("profiles")
                .as_list()
                .unwrap()
                .iter()
                .any(|k| k.as_str() == Some(key))
            {
                continue;
            }
            let reason = v.string("reason").unwrap();
            for (group, table) in [("props", &mut denied_props), ("kinds", &mut denied_kinds)] {
                for item in v
                    .field(group)
                    .as_list()
                    .unwrap()
                    .iter()
                    .filter_map(Value::as_str)
                {
                    table.entry(item.to_owned()).or_insert_with(|| {
                        format!("{name} is one of the unsupported views in {audience}: {reason}")
                    });
                }
            }
        }
        for name in candidates {
            if let Some(kind) = NodeKind::named(&name) {
                names.entry(kind.name()).or_insert(name);
            }
        }
        Self {
            views,
            audience,
            materials: strings("materials")[1..].join(", "),
            names,
            allowed,
            denied_kinds,
            denied_props,
        }
    }

    pub fn violation(&self, doc: &Document) -> Option<String> {
        self.check(doc, false)
    }
    pub(crate) fn skin_violation(&self, doc: &Document, replacing: bool) -> Option<String> {
        self.check(doc, !replacing)
    }
    fn check(&self, doc: &Document, skin_status: bool) -> Option<String> {
        for node in &doc.nodes {
            let k = if skin_status
                && node.kind == NodeKind::Media
                && matches!(node.prop(PropKey::Image),Some(PropValue::Constant(Value::String(name))) if &**name=="skin.status")
            {
                NodeKind::Image.name()
            } else {
                node.kind.name()
            };
            if !self.allowed.contains(k) {
                let name = self.names.get(k).map_or(k, String::as_str);
                return Some(self.denied_kinds.get(k).cloned().unwrap_or_else(|| {
                    format!(
                        "{name} is one of the unsupported views in {}; use {}",
                        self.audience,
                        self.views.join(", ")
                    )
                }));
            }
            for prop in &node.props {
                if let Some(message) = self.denied_props.get(prop.key.name()) {
                    return Some(message.clone());
                }
            }
        }
        self.surface_violation(doc)
    }

    fn surface_violation(&self, doc: &Document) -> Option<String> {
        let mut count = 0;
        for node in &doc.nodes {
            let mut surface = false;
            for prop in node.props.iter().filter(|p| p.key == PropKey::Backdrop) {
                let named = match &prop.value {
                    PropValue::Constant(Value::Record(fields)) => fields.get("material").is_some(),
                    PropValue::Expr(i) => {
                        matches!(doc.exprs.get(*i as usize).and_then(|e|e.code.last()),Some(Instr::MakeRecord(keys)) if keys.iter().any(|k|&**k=="material"))
                    }
                    _ => false,
                };
                if !named {
                    return Some(format!(
                        "Raw backdrop filters are one of the unsupported views in {}; use .glass(…) or .backdrop(material:) with {}",
                        self.audience, self.materials
                    ));
                }
                surface = true;
            }
            count += usize::from(surface);
        }
        if count == 0 {
            return None;
        }
        if count > 16 {
            return Some(
                "Glass and material backgrounds are limited to 16 views per document".into(),
            );
        }
        let mut seen = vec![false; doc.nodes.len()];
        let mut pending = doc
            .nodes
            .iter()
            .filter(|n| matches!(n.kind, NodeKind::List | NodeKind::Hlist | NodeKind::ForEach))
            .flat_map(|n| n.children.iter().copied())
            .collect::<Vec<_>>();
        while let Some(index) = pending.pop() {
            let Some(node) = doc.nodes.get(index as usize) else {
                continue;
            };
            if std::mem::replace(&mut seen[index as usize], true) {
                continue;
            }
            if node.props.iter().any(|p| p.key == PropKey::Backdrop) {
                return Some("Glass and material backgrounds can't repeat inside for loops or lists; put one behind the whole list".into());
            }
            pending.extend_from_slice(&node.children);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use loom_compiler::{Node, Options, Prop, Trust, libraries::Libraries};
    fn document() -> Document {
        let libs = Libraries::standard();
        let options = Options {
            trust: Trust::App,
            libraries: &libs,
            prelude: None,
            resolver: None,
            source_id: None,
            lints: false,
            pixels: false,
        };
        loom_compiler::compile("Text(1)", &options)
            .unwrap()
            .document
    }
    #[test]
    fn foreground_background_widget_and_overlay() {
        let mut d = document();
        d.nodes[0].kind = NodeKind::Scene3D;
        for profile in [Profile::Plugin, Profile::Widget, Profile::Overlay] {
            assert_eq!(profile.rules().violation(&d), None)
        }
        assert!(
            Profile::Background
                .rules()
                .violation(&d)
                .unwrap()
                .contains("background entries have no visible view")
        );
        d.nodes[0].kind = NodeKind::Media;
        assert!(
            Profile::Plugin
                .rules()
                .violation(&d)
                .unwrap()
                .contains("host data")
        );
        d.nodes[0].kind = NodeKind::Text;
        d.nodes[0].props.push(Prop::new(
            PropKey::Physics,
            PropValue::Constant(Value::Bool(true)),
        ));
        assert_eq!(Profile::Plugin.rules().violation(&d), None);
        assert_eq!(Profile::Widget.rules().violation(&d), None);
        for profile in [Profile::Overlay, Profile::Background] {
            assert!(profile.rules().violation(&d).unwrap().contains("Physics"))
        }
    }
    #[test]
    fn raw_filters_and_repeated_or_excess_surfaces() {
        let mut doc = document();
        let rules = Profile::Widget.rules();
        let mut surface = Node::new(
            NodeKind::Text,
            vec![Prop::new(
                PropKey::Backdrop,
                PropValue::Constant(Value::Bool(true)),
            )],
            vec![],
        );
        doc.nodes = vec![surface.clone()];
        assert!(rules.violation(&doc).unwrap().starts_with("Raw backdrop"));
        surface.props[0].value = PropValue::Constant(crate::protocol::object([(
            "material",
            Value::string("menu"),
        )]));
        doc.nodes = vec![surface.clone(); 16];
        assert_eq!(rules.violation(&doc), None);
        doc.nodes.push(surface);
        assert!(rules.violation(&doc).unwrap().contains("limited to 16"));
        doc.nodes.truncate(1);
        for kind in [NodeKind::List, NodeKind::ForEach, NodeKind::Hlist] {
            doc.nodes.truncate(1);
            doc.nodes.push(Node::new(kind, vec![], vec![0, 1]));
            assert!(rules.violation(&doc).unwrap().contains("can't repeat"))
        }
    }
}
