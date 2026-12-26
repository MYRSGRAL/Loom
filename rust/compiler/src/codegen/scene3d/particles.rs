use super::{Arg, ArgValue, Ast, Fields, Location, Result, Value, error, sorted};
pub(super) fn emitter(args: &[Arg], loc: Location) -> Result<Ast> {
    const LABELS: &[&str] = &[
        "image",
        "frames",
        "fps",
        "rate",
        "life",
        "velocity",
        "direction",
        "across",
        "spread",
        "area",
        "from",
        "gravity",
        "fields",
        "size",
        "sizeCurve",
        "color",
        "variation",
        "colorCurve",
        "opacityCurve",
        "intensity",
        "angle",
        "stretch",
        "facing",
        "blend",
        "warmUp",
        "speed",
        "seed",
    ];
    let mut fields = Fields::new();
    for a in args {
        let loc = a.loc.unwrap_or(loc);
        let (label, mut e) = match (a.label.as_deref(), &a.value) {
            (Some(label), ArgValue::Expr(e)) if LABELS.contains(&label) && !fields.iter().any(|(k, _)| k == label) => {
                (label, e.clone())
            }
            _ => return Err(error(format!("Emitter3D takes {}:", sorted(LABELS).join(":, ")), Some(loc))),
        };
        let fail = |msg: String| error(msg, Some(loc));
        let choices = match label {
            "blend" => Some(["additive", "alpha"]),
            "from" => Some(["surface", "volume"]),
            _ => None,
        };
        if let Some([first, second]) = choices {
            if let Ast::EnumCase(name) = &e {
                e = Ast::Literal(Value::string(name));
            }
            if let Ast::Literal(v) = &e
                && ![Some(first), Some(second)].contains(&v.as_str())
            {
                return Err(fail(format!("Emitter3D({label}:) is \"{first}\" or \"{second}\"")));
            }
        }
        let max = match label {
            "fps" => Some(120),
            "rate" => Some(10000),
            "spread" => Some(180),
            "stretch" => Some(10),
            "warmUp" => Some(30),
            "speed" => Some(20),
            _ => None,
        };
        if let (Some(max), Ast::Literal(v)) = (max, &e)
            && !v.as_double().is_some_and(|d| (0.0..=f64::from(max)).contains(&d))
        {
            return Err(fail(format!("Emitter3D({label}:) is 0…{max}")));
        }
        if label == "direction"
            && let Ast::Literal(v) = &e
            && v.as_str() != Some("random")
        {
            return Err(fail("Emitter3D(direction:) is [x, y, z] or \"random\"".into()));
        }
        if label == "fields"
            && let Ast::List(items) = &e
        {
            if items.len() > 4 {
                return Err(fail(format!("Emitter3D takes at most 4 fields, got {}", items.len())));
            }
            for item in items {
                let Ast::Record(field) = item else { continue };
                for (key, value) in field {
                    if !matches!(key.as_str(), "kind" | "at" | "axis" | "strength" | "size") {
                        return Err(fail("Emitter3D fields take at, axis, kind, size, strength".into()));
                    }
                    if key == "kind"
                        && let Ast::Literal(v) = value
                        && !matches!(v.as_str(), Some("radial" | "vortex"))
                    {
                        return Err(fail("Emitter3D field kind is \"radial\" or \"vortex\"".into()));
                    }
                }
            }
        }
        if label.ends_with("Curve")
            && let Ast::List(keys) = &e
            && keys.len() > 16
        {
            return Err(fail(format!("Emitter3D({label}:) takes at most 16 [time, value] keys, got {}", keys.len())));
        }
        fields.push((label.to_owned(), e));
    }
    if !fields.iter().any(|(label, _)| label == "image") {
        return Err(error("Emitter3D needs image: the name of a picture", Some(loc)));
    }
    Ok(Ast::Record(fields))
}

const GRASS: &[&str] = &[
    "area",
    "colors",
    "density",
    "glyphs",
    "height",
    "holes",
    "live",
    "patches",
    "paths",
    "push",
    "pushRadius",
    "seed",
    "sway",
    "weight",
];

const PARTICLES: &[&str] = &[
    "area", "at", "bounce", "collide", "color", "count", "cycle", "drag", "farFade", "follow", "glyphs", "gravity",
    "life", "lit", "rings", "seed", "size", "spin", "splash", "stretch", "velocity", "wander", "wind",
];

pub(super) const GLYPHS: &str = "ASCII or Unicode symbols (Latin-1, punctuation, currency, letterlike symbols, arrows, math operators, box drawing, block elements, geometric shapes, miscellaneous symbols, dingbats, braille)";

pub(super) fn glyphs(value: &Value, subject: &str, loc: Location) -> Result<()> {
    let Some(s) = value.as_str() else {
        return Err(error(format!("{subject} is a string of up to 16 glyphs: {GLYPHS}"), Some(loc)));
    };
    let reject = |problem: &str| error(format!("{subject} is up to 16 glyphs, {GLYPHS}: {problem}"), Some(loc));
    match rejection(s) {
        Some(reason) => Err(reject(&reason)),
        None => Ok(()),
    }
}

pub(super) fn rejection(s: &str) -> Option<String> {
    let mut ink = false;
    for (i, c) in s.chars().enumerate() {
        let v = c as u32;
        if !matches!(v,32..=126|0xa1..=0xac|0xae..=0xff|0x2010..=0x2027|0x2030..=0x205e|0x20a0..=0x20c0|0x2100..=0x214f|0x2190..=0x22ff|0x2500..=0x27bf|0x2800..=0x28ff)
        {
            if matches!(v,0x1f000..|0xfe0f|0xfe0e|0x200d|0x20e3|0x2b00..=0x2bff|0x3030..=0x303d) {
                return Some(format!("U+{v:04X} is an emoji or part of one; glyphs are {GLYPHS}, never emoji"));
            }
            return Some(format!("U+{v:04X} is not a glyph Loom draws; glyphs are {GLYPHS}"));
        }
        if i >= 16 {
            return Some("at most 16 glyphs".into());
        }
        ink |= c != ' ';
    }
    if !ink {
        return Some("at least one glyph that is not a space".into());
    }
    None
}

fn literal(name: &str, label: &str, value: &Value, loc: Location) -> Result<()> {
    let fail = |message: &str| error(format!("{name}({label}:) is {message}"), Some(loc));
    let (min, max, message) = match label {
        "glyphs" => return glyphs(value, &format!("{name}(glyphs:)"), loc),
        "follow" if !matches!(value.as_str(), Some("camera" | "node")) => return Err(fail("\"camera\" or \"node\"")),
        "weight" if !matches!(value.as_str(), Some("regular" | "bold" | "heavy")) => {
            return Err(fail("\"regular\", \"bold\" or \"heavy\""));
        }
        "density" => (0., 400., "0…400 cards per square unit"),
        "height" => (0.02, 10., "0.02…10"),
        "sway" => (0., 4., "0…4"),
        "patches" => (0., 0.95, "0…0.95"),
        "count" => (0., 20000., "0…20000 (trust budgets cap the scene at 3000, 8000 or 20000)"),
        "stretch" => (0., 1., "0…1 seconds of motion"),
        "bounce" | "rings" | "farFade" => (0., 1., "0…1"),
        "wind" => (0., 4., "0…4 (share of the scene wind)"),
        "drag" => (0., 20., "0…20"),
        _ => return Ok(()),
    };
    if !value.as_double().is_some_and(|d| (min..=max).contains(&d)) {
        return Err(fail(message));
    }
    Ok(())
}

pub(super) fn arguments(name: &str, args: &[Arg], loc: Location) -> Result<Ast> {
    let labels = if name == "GlyphGrass" { GRASS } else { PARTICLES };
    let mut fields = Fields::new();
    for a in args {
        let loc = a.loc.unwrap_or(loc);
        let (label, e) = match (a.label.as_deref(), &a.value) {
            (Some(label), ArgValue::Expr(e))
                if labels.contains(&label) && !fields.iter().any(|(key, _)| key == label) =>
            {
                (label, e)
            }
            _ => return Err(error(format!("{name} takes {}:", labels.join(":, ")), Some(loc))),
        };
        if let Ast::Literal(value) = e {
            literal(name, label, value, loc)?;
        }
        match (label, e) {
            ("splash", Ast::Literal(v @ Value::String(_))) => glyphs(v, "Particles3D(splash:)", loc)?,
            ("splash", Ast::Record(map)) => {
                for (key, v) in map {
                    if key == "glyphs"
                        && let Ast::Literal(v) = v
                    {
                        glyphs(v, "Particles3D(splash: [\"glyphs\": …])", loc)?;
                    }
                }
            }
            ("live", Ast::Record(map)) => live(map, "GlyphGrass", loc)?,
            _ => {}
        }
        fields.push((label.to_owned(), e.clone()));
    }
    Ok(Ast::Record(fields))
}

pub(super) fn live(map: &Fields, subject: &str, loc: Location) -> Result<()> {
    for (key, v) in map {
        if !matches!(key.as_str(), "rate" | "motion" | "wind" | "light") {
            return Err(error(
                format!("{subject}(live:) is true, false or [\"rate\": 0.15, \"motion\": 1, \"wind\": 1]"),
                Some(loc),
            ));
        }
        if let Ast::Literal(v) = v
            && let Some(n) = v.as_double()
            && !(0.0..=20.).contains(&n)
        {
            return Err(error(format!("{subject}(live: [\"{key}\": …]) is 0…20 re-rolls a second"), Some(loc)));
        }
    }

    Ok(())
}
