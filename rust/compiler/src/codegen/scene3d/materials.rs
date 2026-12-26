use super::{Ast, Codegen, Fields, Location, Result, Value, case_of, error, particles};
use crate::Trust;
use particles::{GLYPHS, rejection};

const ALPHABETS: &[&str] = &["cloth", "foliage", "metal", "skin", "soil", "stone", "wood"];
const VARIANTS: &[&str] = &["alphabet", "cutout", "fill", "grain", "ink", "inkFloor", "live", "scale", "weight"];
const GLOSS: &[&str] =
    &["clearcoat", "coatRoughness", "color", "emission", "emissive", "fill", "metalness", "roughness", "texture"];
const MAP: &[&str] = &["asset", "filter", "offset", "scale", "slide", "wrap"];
const SLIDE: &[&str] = &["back", "by", "every", "from", "power", "span", "wait"];

impl Codegen<'_> {
    pub(super) fn material(&mut self, expr: &Ast, loc: Location) -> Result<Ast> {
        let Ast::Record(fields) = expr else { return Ok(expr.clone()) };
        match case_of(fields) {
            Some("shader") => self.shader_material(fields, loc)?,
            Some("gloss") => self.gloss(fields, loc)?,
            Some(name @ ("water" | "glyphs")) => return glyph_material(fields, name, loc),
            _ => {}
        }
        Ok(expr.clone())
    }

    fn shader_material(&mut self, fields: &Fields, loc: Location) -> Result<()> {
        let fail = |s: &str| error(s, Some(loc));
        let mut name = None;
        let mut args = &[][..];
        for (label, value) in fields {
            match label.as_str() {
                "case" => {}
                "_0" | "name" => name = Some(value),
                "args" => {
                    let Ast::List(items) = value else { return Err(fail(".shader(args:) takes a list")) };
                    if items.len() > 8 {
                        return Err(fail(".shader takes at most 8 arguments"));
                    }
                    args = items;
                }
                "textures" => {
                    if matches!(value,Ast::List(items) if items.len()>2) {
                        return Err(fail(".shader takes at most two textures"));
                    }
                    self.note_texture_sources(value);
                }
                _ => return Err(fail(".shader takes a shader name, then args: and textures:")),
            }
        }
        let name = name.ok_or_else(|| fail(".shader needs a LOOM_MATERIAL shader name"))?;
        if self.trust != Trust::App && !matches!(name,Ast::Literal(Value::String(n)) if self.is_portable_shader(n)) {
            return Err(fail(&format!(
                ".shader materials below app trust name a Loom shader block of this document; custom Metal needs app trust, and this document is {}",
                self.trust.name()
            )));
        }
        if let Ast::Literal(Value::String(n)) = name
            && let Some(info) = self.shader(n)
        {
            if info.kind != "material" {
                return Err(fail(&format!(
                    ".shader materials need a LOOM_MATERIAL shader; {n} is a {} shader",
                    info.kind
                )));
            }
            info.arguments(n, args, true, loc)?;
        }
        Ok(())
    }

    fn gloss(&mut self, fields: &Fields, loc: Location) -> Result<()> {
        for (label, value) in fields {
            if !matches!(label.as_str(), "case" | "_0") && !GLOSS.contains(&label.as_str()) {
                return Err(error(format!(".gloss takes a color, then {}:", GLOSS.join(":, ")), Some(loc)));
            }
            if matches!(label.as_str(), "texture" | "emissive")
                && let Ast::Record(map) = value
            {
                if map.iter().any(|(k, _)| !MAP.contains(&k.as_str())) {
                    return Err(error(
                        format!(".gloss({label}:) is a picture name or a record of {}", MAP.join(", ")),
                        Some(loc),
                    ));
                }
                if let Some((_, Ast::Record(slide))) = map.iter().find(|(k, _)| k == "slide")
                    && let Some((key, _)) = slide.iter().find(|(k, _)| !SLIDE.contains(&k.as_str()))
                {
                    return Err(error(
                        format!("{key}: a slide in .gloss({label}:) takes {}", SLIDE.join(", ")),
                        Some(loc),
                    ));
                }
                self.note_texture_sources(value);
            }
            if matches!(label.as_str(), "metalness" | "roughness" | "clearcoat" | "coatRoughness")
                && let Ast::Literal(v) = value
                && !v.as_double().is_some_and(|x| (0.0..=1.0).contains(&x))
            {
                return Err(error(format!(".gloss({label}:) is 0…1"), Some(loc)));
            }
        }
        Ok(())
    }
}

fn variants(entries: &Fields, loc: Location) -> Result<()> {
    if entries.len() > 32 {
        let names = entries.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", ");
        return Err(error(
            format!(".glyphs(alphabets:) takes at most 32 materials, got {}: {names}", entries.len()),
            Some(loc),
        ));
    }
    for (material, entry) in entries {
        if let Ast::Literal(Value::String(a)) = entry
            && !ALPHABETS.contains(&a.as_ref())
            && let Some(reason) = rejection(a)
        {
            return Err(error(
                format!(
                    ".glyphs(alphabets:) for \"{material}\" is an alphabet name or up to 16 glyphs, {GLYPHS}: {reason}"
                ),
                Some(loc),
            ));
        }
        if let Ast::Record(fields) = entry {
            for (key, field) in fields {
                if !VARIANTS.contains(&key.as_str()) {
                    return Err(error(
                        format!(".glyphs(alphabets:) for \"{material}\" takes {}", VARIANTS.join(", ")),
                        Some(loc),
                    ));
                }
                if key == "alphabet"
                    && let Ast::Literal(v @ Value::String(a)) = field
                    && !ALPHABETS.contains(&a.as_ref())
                {
                    particles::glyphs(v, &format!(".glyphs(alphabets:) for \"{material}\""), loc)?;
                }
            }
        }
    }
    Ok(())
}

fn glyph_material(fields: &Fields, name: &str, loc: Location) -> Result<Ast> {
    let mut out = Vec::with_capacity(fields.len());
    for (key, expr) in fields {
        let label = key.as_str();
        if !matches!(label, "case" | "_0" | "color" | "alphabet" | "live" | "weight" | "ink" | "scale") {
            if name == "water" && label != "ripples" {
                return Err(error(".water takes a color, then alphabet:, scale:, ink: and ripples: [ids]", Some(loc)));
            }
            if name == "glyphs" && label != "alphabets" && !VARIANTS.contains(&label) {
                return Err(error(".glyphs takes a color, then alphabet:, scale:, fill:, ink: and grain:", Some(loc)));
            }
        }
        let value = match (label, expr) {
            ("alphabet" | "weight", Ast::EnumCase(s)) => Ast::Literal(Value::string(s)),
            _ => expr.clone(),
        };
        match (label, &value) {
            ("live", Ast::Record(map)) => particles::live(map, ".glyphs", loc)?,
            ("alphabets", Ast::Record(entries)) => variants(entries, loc)?,
            ("alphabet", Ast::Literal(v)) => {
                let reason = match v.as_str() {
                    Some(a) if ALPHABETS.contains(&a) => None,
                    Some(a) => rejection(a),
                    None => Some("a string".into()),
                };
                if let Some(reason) = reason {
                    let names = ALPHABETS.join("\", \"");
                    return Err(error(
                        format!(
                            ".{name}(alphabet:) is \"{names}\" or up to 16 glyphs, {GLYPHS} (spaces leave cells blank): {reason}"
                        ),
                        Some(loc),
                    ));
                }
            }
            ("weight", Ast::Literal(v)) if !matches!(v.as_str(), Some("regular" | "bold" | "heavy")) => {
                return Err(error(format!(".{name}(weight:) is \"regular\", \"bold\" or \"heavy\""), Some(loc)));
            }
            (_, Ast::Literal(v)) => {
                let range = match label {
                    "scale" => Some((0.05..=20.0, "0.05…20")),
                    "ink" => Some((0.5..=4.0, "0.5…4")),
                    "grain" | "fill" | "inkFloor" | "cutout" => Some((0.0..=1.0, "0…1")),
                    _ => None,
                };
                if let Some((bounds, description)) = range
                    && !v.as_double().is_some_and(|x| bounds.contains(&x))
                {
                    return Err(error(format!(".{name}({label}:) is {description}"), Some(loc)));
                }
            }
            _ => {}
        }
        out.push((key.clone(), value));
    }
    Ok(Ast::Record(out))
}
