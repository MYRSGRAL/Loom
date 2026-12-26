use super::{ArgValue, Ast, Codegen, Modifier, Prop, PropKey, Result, Scope, Value, error};

const BODY: &[&str] = &[
    "acceleration",
    "airControl",
    "airJumps",
    "angularDamping",
    "breakImpulse",
    "buffer",
    "bullet",
    "category",
    "collide",
    "collidesWith",
    "compressibility",
    "coyote",
    "density",
    "drag",
    "events",
    "fallGravity",
    "fixedRotation",
    "friction",
    "gravityScale",
    "jumpHeight",
    "keys",
    "layer",
    "linearDamping",
    "lowJumpGravity",
    "mask",
    "material",
    "maxFall",
    "minArea",
    "oneWay",
    "particles",
    "pinned",
    "pressure",
    "radius",
    "restitution",
    "rolling",
    "sensor",
    "shape",
    "slope",
    "snap",
    "speed",
    "spin",
    "stiffness",
    "tear",
    "type",
    "velocity",
];
const TYPES: &[&str] = &[
    "breakable",
    "chain",
    "cloth",
    "custom",
    "dynamic",
    "fluid",
    "kinematic",
    "particles",
    "platformer",
    "rope",
    "sensor",
    "soft",
    "static",
];
const MATERIALS: &[&str] = &["ice", "jelly", "metal", "rubber", "wood"];
const JOINT: &[&str] = &[
    "anchor",
    "at",
    "axis",
    "breakImpulse",
    "collide",
    "color",
    "damping",
    "force",
    "hertz",
    "kind",
    "length",
    "links",
    "lower",
    "max",
    "min",
    "motor",
    "pulleyAnchor",
    "ratio",
    "to",
    "torque",
    "upper",
    "width",
];
const KINDS: &[&str] =
    &["distance", "gear", "motor", "mouse", "prismatic", "pulley", "revolute", "rope", "spring", "weld", "wheel"];
const LETTERS: &[&str] = &[
    "angularDamping",
    "catchAfter",
    "collide",
    "damping",
    "density",
    "friction",
    "gravityScale",
    "hertz",
    "linearDamping",
    "restitution",
];

impl Codegen<'_> {
    pub(super) fn physics_modifier(&mut self, m: &Modifier, props: &mut Vec<Prop>, scope: &Scope) -> Result<()> {
        let name = m.name.as_str();
        let joint = name == "joint";
        let letters = name == "letters";
        let mut fields = Vec::with_capacity(m.args.len() + 2);
        let word = |text: &str| Ast::Literal(Value::string(text));
        if letters {
            fields.push(("type".into(), word("dynamic")));
            fields.push(("letters".into(), Ast::Literal(Value::Bool(true))));
        }
        let labels = if joint {
            JOINT
        } else if letters {
            LETTERS
        } else {
            BODY
        };
        for (index, arg) in m.args.iter().enumerate() {
            let at = Some(arg.loc.unwrap_or(m.loc));
            let ArgValue::Expr(value) = &arg.value else {
                return Err(error(format!("{name} takes values, not actions"), at));
            };
            let default = if index != 0 || letters {
                ""
            } else if joint {
                "to"
            } else {
                "type"
            };
            let label = arg.label.as_deref().unwrap_or(default);
            if !labels.contains(&label) {
                if letters {
                    return Err(error(format!("letters takes {}:", LETTERS.join(":, ")), at));
                }
                let shown = if label.is_empty() { format!("#{}", index + 1) } else { label.to_owned() };
                return Err(error(format!("unknown {name} argument {shown} ({})", labels.join(", ")), at));
            }
            let allowed = match (name, label) {
                ("body", "type") => TYPES,
                ("body", "shape") => &["box", "capsule", "circle", "rounded"][..],
                ("body", "material") => MATERIALS,
                ("joint", "kind") => KINDS,
                _ => &[],
            };
            if !allowed.is_empty()
                && let Ast::EnumCase(case) = value
                && !allowed.contains(&case.as_str())
            {
                return Err(error(format!("{name} {label} is one of .{}", allowed.join(", .")), at));
            }
            fields.push((label.to_owned(), value.clone()));
        }
        let (key, default) = if joint { ("kind", "spring") } else { ("type", "dynamic") };
        if !fields.iter().any(|(k, _)| k == key) {
            fields.push((key.to_owned(), word(default)))
        }
        let expression = Ast::Record(fields);
        if !joint {
            props.push(Prop::new(PropKey::Body, self.prop_value(&expression, scope)?));
            return Ok(());
        }
        let mut sources = if let Some(index) = props.iter().rposition(|p| p.key == PropKey::Joint) {
            let previous = props.remove(index);
            self.joint_sources.get(&previous.value).cloned().unwrap_or_default()
        } else {
            Vec::new()
        };
        if sources.len() >= 16 {
            return Err(error("at most 16 joints per element", Some(m.loc)));
        }
        sources.push((expression, scope.clone()));
        let merged = scope.child();
        let mut items = Vec::with_capacity(sources.len());
        for (index, (expr, origin)) in sources.iter().enumerate() {
            if scope.same(origin) {
                items.push(expr.clone());
            } else {
                let name = format!("$joint{index}");
                merged.set_param(&name, expr.clone(), origin.clone());
                items.push(Ast::Ident(name, m.loc));
            }
        }
        let value = self.prop_value(&Ast::List(items), &merged)?;
        self.joint_sources.insert(value.clone(), sources);
        props.push(Prop::new(PropKey::Joint, value));
        Ok(())
    }
}
