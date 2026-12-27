#![forbid(unsafe_code)]

use loom_compiler::{
    Options, Trust, compile, compile_with_performance_checks,
    libraries::{Libraries, Library},
};

#[test]
fn costly_row_effects_report_the_compiled_site() {
    let libraries = Libraries::standard();
    let options = Options {
        trust: Trust::App,
        prelude: None,
        libraries: &libraries,
        resolver: None,
        source_id: None,
        lints: true,
        pixels: false,
    };
    let declarations = r#"state rows = []
state selected = ""
state strength = 4
component Badge(title) { Text(title).glass(radius: 9) }
component Tile(row, lit = false) { VStack { Text(row.name) }.glass(radius: row.radius, tint: lit ? "accent" : "card") }"#;
    for (row, expected) in [
        ("Text(row.name).glass(radius: 12)", Some("glass in every row")),
        ("Tile(row)", Some("glass in every row")),
        ("HStack { Text(row.name); Badge(title: row.time) }", Some("glass in every row")),
        ("Text(row.name).backdrop(blur: 20)", Some("a backdrop in every row")),
        ("Text(row.name).backdrop(tint: row.dark ? \"black\" : row.tint, blur: 20)", Some("a backdrop in every row")),
        ("Text(row.name).glass(radius: row.big ? 20 : 9, tint: row.tint)", Some("glass in every row")),
        ("Text(row.name).glass(radius: row.size / 2, tint: row.tint)", Some("glass in every row")),
        ("Image(row.image).blur(6)", Some("blur in every row")),
        ("Text(row.name).shadow(radius: 4, path: false)", Some("shadow(path: false) in every row")),
        ("Text(row.name).colorEffect(\"shimmer\", \"white\", animated: true)", Some("an animated shader in every row")),
        ("Text(row.name).colorEffect(\"tint\", row.tint, animated: true)", Some("an animated shader in every row")),
        ("Text(row.name).glass(radius: 12, tint: map(row.tags, t => t)[0])", Some("glass in every row")),
        ("if row.id == selected { Text(row.name).glass() } else { Text(row.name) }", None),
        ("ZStack { if row.id == selected { Rect().backdrop(blur: 20) }; Text(row.name) }", None),
        ("Text(row.name).glass().opacity(row.id == selected ? 1 : 0)", None),
        ("ZStack { Rect().glass() }.hidden(row.id != selected)", None),
        ("Image(row.image).blur(row.locked ? 6 : 0)", None),
        ("Text(row.name).backdrop(blur: row.id == selected ? 20 : 0)", None),
        ("Text(row.name).colorEffect(\"shimmer\", \"white\", animated: row.id == selected)", None),
        ("Text(row.name).sticky(row.header).glass()", None),
        ("HStack { Text(row.name); for tag in row.tags { Text(tag).glass() } }", None),
        ("Text(row.name).backdrop(blur: 20 * row.strength, tint: row.tint)", None),
        ("Text(row.name).backdrop(tint: row.tint, blur: row.id == selected ? 0 : 20)", None),
        ("Text(row.name).glass(radius: row.radius, look: row.look)", None),
        ("Text(row.name).colorEffect(\"shimmer\", row.tint, animated: row.live && true)", None),
        ("Text(row.name).background(.card).cornerRadius(12).shadow(6)", None),
        ("Text(row.name).shadow(color: \"black\", radius: 3, y: 1, opacity: 0.08)", None),
        ("Text(row.name).glass(radius: 9, look: \"baked\")", None),
        ("Text(row.name).glass(radius: row.radius, look: \"baked\")", None),
        ("Text(row.name).backdrop(material: \"menu\", tint: row.tint)", None),
        ("Text(row.name).backdrop(material: row.material, blur: 20)", None),
        ("Text(row.name).backdrop(material: \"variableBlur\", blur: 1, fade: \"bottom\")", None),
        ("Text(row.name).colorEffect(\"tint\", \"accent\", 0.5)", None),
        ("Image(row.image).layerEffect(\"identity\", passes: [[\"blur\": 6]])", None),
        ("Text(row.name).blur(0).gradient(colors: [\"accent\", \"purple\"])", None),
    ] {
        let source = format!("{declarations}\nScrollView {{ List {{ for row in rows key row.id {{\n{row}\n}} }} }}");
        for run in [compile, compile_with_performance_checks] {
            let result = run(&source, &options).unwrap();
            let found: Vec<_> =
                result.warnings.iter().filter(|w| w.message.contains("in every row of a List")).collect();
            if let Some(expected) = expected {
                assert_eq!(found.len(), 1, "{row}");
                assert!(found[0].message.starts_with(expected), "{row}");
                assert!(found[0].file.is_none() && !found[0].strict);
            } else {
                assert!(found.is_empty(), "{row}");
            }
        }
    }
}

#[test]
fn row_height_requires_a_request_with_a_value_and_a_measured_difference() {
    for result in ["string", "void", "nil", ""] {
        let return_type = if result == "" { String::new() } else { format!(r#","returnType":"{result}""#) };
        let library = format!(
            r#"{{"name":"sample","functions":[{{"name":"fetch","kind":"async","parameters":["id"]{return_type}}}]}}"#
        );
        let mut libraries = Libraries::standard();
        libraries.declare(Library::from_json(&library).unwrap());
        let options = Options {
            trust: Trust::App,
            prelude: None,
            libraries: &libraries,
            resolver: None,
            source_id: None,
            lints: true,
            pixels: false,
        };
        for (second, expected_height) in [(24, false), (25, false), (64, true)] {
            let source = format!(
                "import sample\nstate rows = [1, 2]\nstate result = nil\nScrollView {{\n  List(spacing: 0) {{\n    for row in rows key row {{\n      VStack {{ if result == nil {{ Rect().frame(height: 24).onAppear {{ result = await sample.fetch(row) }} }} else {{ Rect().frame(height: {second}) }} }}.glass(radius: 12)\n    }}\n  }}\n}}.frame(height: 200)"
            );
            let ordinary = compile(&source, &options).unwrap();
            let checked = compile_with_performance_checks(&source, &options).unwrap();
            assert_eq!(ordinary.document.encoded().unwrap(), checked.document.encoded().unwrap());
            assert!(!ordinary.warnings.iter().any(|w| w.message.starts_with("This list row changes height")));
            let found: Vec<_> =
                checked.warnings.iter().filter(|w| w.message.starts_with("This list row changes height")).collect();
            if expected_height && result == "string" {
                assert_eq!(found.len(), 1);
                assert_eq!(found[0].line, 6);
                assert!(found[0].message.contains("24.0 to 64.0"));
            } else {
                assert!(found.is_empty());
            }
            for warnings in [&ordinary.warnings, &checked.warnings] {
                let found: Vec<_> = warnings.iter().filter(|w| w.message.starts_with("glass in every row")).collect();
                assert_eq!(found.len(), 1);
                assert_eq!(found[0].line, 7);
            }
        }
    }
}
