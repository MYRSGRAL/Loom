use super::Codegen;
use super::known_part::{Part, Parts};
use crate::{NodeKind, PropKey as P, PropValue, Value};

fn effect(key: P, part: &Part<'_>, parts: &Parts<'_>) -> Option<&'static str> {
    if let Part::Value(v) = part {
        return (key == P::Blur && v.as_finite_double().is_some_and(|n| n > 0.)).then_some(BLUR);
    }
    let Part::Record(fields) = part else { return None };
    if fields
        .iter()
        .any(|&(name, value)| matches!(name, "look" | "material") && !matches!(parts.get(value), Part::Value(_)))
    {
        return None;
    }
    let field = |name| {
        fields.iter().rev().find_map(|&(k, i)| match parts.get(i) {
            Part::Value(v) if k == name => Some(*v),
            _ => None,
        })
    };
    match key {
        P::Backdrop if field("look").and_then(Value::as_str) != Some("baked") => match field("material") {
            Some(Value::String(s)) if s.as_ref() == "glass" => Some(GLASS),
            None if field("blur").and_then(Value::as_finite_double).is_some_and(|r| r > 0.) => Some(BACKDROP),
            _ => None,
        },
        P::ShadowStyle if matches!(field("path"), Some(Value::Bool(false))) => Some(CONTENT_SHADOW),
        P::Shader if matches!(field("animated"), Some(Value::Bool(true))) => Some(ANIMATED_SHADER),
        _ => None,
    }
}

impl Codegen<'_> {
    pub(super) fn row_effects(&self, rows: &[i32], found: &mut Vec<(i32, String)>) {
        let mut pending = rows.to_vec();
        while let Some(i) = pending.pop() {
            let node = &self.nodes[i as usize];
            if node.kind == NodeKind::Conditional || self.dynamic_repeat_warnings.contains_key(&i) {
                continue;
            }
            if node.props.iter().any(|p| match (&p.key, &p.value) {
                (P::Hidden, PropValue::Constant(v)) => v.is_truthy(),
                (P::Opacity, PropValue::Constant(v)) => v.as_finite_double() == Some(0.0),
                (P::Hidden | P::Opacity | P::Sticky, _) => true,
                _ => false,
            }) {
                continue;
            }
            pending.extend_from_slice(&node.children);
            for prop in &node.props {
                if !matches!(prop.key, P::Backdrop | P::Blur | P::ShadowStyle | P::Shader) {
                    continue;
                }
                let Some(parts) = Parts::read(&prop.value, &self.exprs) else { continue };
                let mut choices = parts.choices(&parts.root).iter().map(|&i| effect(prop.key, parts.get(i), &parts));
                if let Some(Some(message)) = choices.next()
                    && choices.all(|choice| choice.is_some())
                {
                    found.push((i, message.to_owned()));
                }
            }
        }
    }
}

const GLASS: &str = "glass in every row of a List: each visible row blurs what is behind it again on every frame of a scroll, so a long list can drop frames. Give the row a plain .background(.card), put one .glass around the list, or keep the look as a still picture with .glass(look: \"baked\")";

const BACKDROP: &str = "a backdrop in every row of a List: each visible row blurs what is behind it again on every frame of a scroll, so a long list can drop frames. Give the row a plain or half-transparent .background, or put one .backdrop behind the list";

const BLUR: &str = "blur in every row of a List: each visible row is blurred again on every frame of a scroll, so a long list can drop frames. .layerEffect(\"identity\", passes: [[\"blur\": 6]]) blurs a row once and keeps the picture, cut off at the edges of the row";

const CONTENT_SHADOW: &str = "shadow(path: false) in every row of a List: the shadow of each visible row is made from its picture again on every frame of a scroll, so a long list can drop frames. Without path: false the shadow follows the row's rounded rectangle and costs little";

const ANIMATED_SHADER: &str = "an animated shader in every row of a List: each visible row is drawn again on every frame, also while nothing scrolls, so the list can drop frames and uses the battery. Animate only the row that needs it, or leave out animated: true";
