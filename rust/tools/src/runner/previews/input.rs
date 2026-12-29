use crate::{
    Value,
    profile::Profile,
    protocol::{Fields, object},
};
use loom_compiler::edit::{Change, plan, validate_count};

pub(super) fn edit(source: &str, changes: &[Value]) -> Result<String, String> {
    validate_count(changes.len())?;
    let mut current = source.to_owned();
    for (index, change) in changes.iter().enumerate() {
        if change.as_record().is_none() {
            return Err(format!("edit {} must be an object", index + 1));
        }
        let Change::Text(range, new) = plan(&current, change, index + 1)? else {
            current = crate::runner::ast::apply(&current, std::slice::from_ref(change))?;
            continue;
        };
        let old = &current[range.clone()];
        if old.starts_with(char::is_uppercase) && new.starts_with(char::is_uppercase) {
            let offset = current[..range.start].encode_utf16().count();
            let structural = object([
                ("op", Value::string("replace")),
                ("offset", Value::string(&offset.to_string())),
                ("old", Value::string(old)),
                ("value", Value::string(new)),
            ]);
            if let Ok(replacement) =
                crate::runner::ast::apply(&current, std::slice::from_ref(&structural))
            {
                current = replacement;
                continue;
            }
        }

        current.replace_range(range, new);
    }

    if loom_strings::equal(&current, source) {
        return Err("the edits change nothing".into());
    }
    Ok(current)
}

pub(super) fn component(profile: Option<&Profile>, name: &str) -> Result<String, String> {
    let contract = profile
        .and_then(|profile| profile.contracts.get(name))
        .ok_or_else(|| format!("Unknown contract sample {name}"))?;
    let component = contract
        .string("name")
        .filter(|component| !component.is_empty())
        .ok_or_else(|| format!("Invalid contract sample {name}"))?;
    let sample = contract
        .string("sample")
        .ok_or_else(|| format!("Invalid contract sample {name}"))?;
    crate::runner::contracts::probe_component(component, sample).map(|(source, _)| source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row<const N: usize>(fields: [(&'static str, Value); N]) -> Value {
        object(fields)
    }

    #[test]
    fn applies_text_edits_in_order() {
        let edits = [
            row([
                ("old", Value::string("before")),
                ("new", Value::string("after")),
            ]),
            row([
                ("old", Value::string("caption")),
                ("new", Value::string("title")),
            ]),
        ];
        assert_eq!(
            edit("Text(\"before\").id(\"caption\")", &edits).unwrap(),
            "Text(\"after\").id(\"title\")"
        );
    }

    #[test]
    fn preview_edits_replace_whole_characters_in_the_current_source() {
        let edits = [
            row([("old", Value::string("Café")), ("new", Value::string("茶"))]),
            row([("old", Value::string("茶")), ("new", Value::string("Tea"))]),
        ];
        assert_eq!(
            edit("Text(\"a\u{301} Cafe\u{301} 뒤\")\r\n", &edits).unwrap(),
            "Text(\"a\u{301} Tea 뒤\")\r\n"
        );
    }

    #[test]
    fn preview_edits_mix_unicode_view_replacement_and_modifiers() {
        let edits = [
            row([
                ("old", Value::string(r#"Text("Café")"#)),
                ("new", Value::string(r#"Text("Tea").id("cup")"#)),
            ]),
            row([
                ("op", Value::string("addModifier")),
                ("element", Value::string("cup")),
                ("value", Value::string("padding(8)")),
            ]),
        ];
        let source = "VStack { Text(\"🚀\")\nText(\"Cafe\u{301}\") }";
        assert_eq!(
            edit(source, &edits).unwrap(),
            "VStack { Text(\"🚀\")\nText(\"Tea\").id(\"cup\").padding(8) }"
        );
    }

    #[test]
    fn preview_edits_reject_ambiguous_partial_and_equivalent_matches() {
        for (text, old, new, error) in [
            ("Café Cafe\u{301}", "Café", "Tea", "occurs more than once"),
            ("u\u{301}", "u", "x", "not in the screen"),
            ("👩‍💻", "👩", "x", "not in the screen"),
            ("Café", "Café", "Cafe\u{301}", "the edits change nothing"),
        ] {
            let change = row([("old", Value::string(old)), ("new", Value::string(new))]);
            let result = edit(&format!("Text(\"{text}\")"), &[change]);
            assert!(result.unwrap_err().contains(error), "{text}");
        }
    }

    #[test]
    fn prefers_a_structural_replacement_for_uppercase_views() {
        let edits = [row([
            ("old", Value::string("Text(\"old\")")),
            ("new", Value::string("Text(\"new\")")),
        ])];
        assert_eq!(edit("Text(\"old\")", &edits).unwrap(), "Text(\"new\")");
    }

    #[test]
    fn component_contract_probe_is_bare_and_declares_sample_state() {
        let contract = row([
            ("name", Value::string("Badge")),
            ("sample", Value::string("title: $label")),
        ]);
        let mut contracts = crate::catalog::Catalog::new();
        contracts.insert("Badge".into(), contract);
        let profile = Profile {
            name: "test".into(),
            prelude: None,
            prelude_path: None,
            reference_prelude: None,
            prelude_docs: None,
            docs: Default::default(),
            modules: Default::default(),
            module_paths: Default::default(),
            icons: None,
            contracts,
            libraries: Vec::new(),
            theme_directory: None,
        };
        assert_eq!(
            component(Some(&profile), "Badge").unwrap(),
            "state label = \"\"\nBadge(title: $label)"
        );
    }

    #[test]
    fn rejects_ambiguous_text_edits() {
        let overlap = row([("old", Value::string("aa")), ("new", Value::string("z"))]);
        assert!(
            edit("Text(\"aaa\")", &[overlap])
                .unwrap_err()
                .contains("more than once")
        );
        let repeated = row([
            ("old", Value::string("item")),
            ("new", Value::string("row")),
        ]);
        assert!(
            edit("item + item", &[repeated])
                .unwrap_err()
                .contains("more than once")
        );
        let missing = row([("old", Value::string("absent"))]);
        assert!(
            edit("Text(\"item\")", &[missing])
                .unwrap_err()
                .contains("not in the screen")
        );
    }
}
