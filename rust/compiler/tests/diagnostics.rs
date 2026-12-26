#![forbid(unsafe_code)]

use loom_compiler::libraries::Libraries;
use loom_compiler::{CompileError, Compiled, Options, compile};

fn compiled(source: &str) -> Result<Compiled, CompileError> {
    let libraries = Libraries::standard();
    compile(
        source,
        &Options {
            trust: loom_compiler::Trust::App,
            prelude: None,
            libraries: &libraries,
            resolver: None,
            source_id: None,
            lints: false,
            pixels: false,
        },
    )
}

#[test]
fn a_block_in_a_color_is_an_error_at_its_modifier() {
    for (name, arguments) in [
        ("background", ".accent, opacity: {}"),
        ("color", ".text, alpha: {}"),
        ("tint", "light: {}, dark: .accent"),
        ("border", "light: .text, dark: {}, width: 1"),
    ] {
        let error = compiled(&format!("VStack {{\n    Rect().{name}({arguments})\n}}")).err().unwrap();
        assert!(error.message.starts_with(&format!("unknown action modifier .{name}")), "{}", error.message);
        assert_eq!((error.line, error.column), (2, 12));
    }
    assert!(compiled("VStack {\n    Rect().background(.accent, opacity: 0.5)\n}").is_ok());
}

#[test]
fn either_branch_can_be_nil_for_an_optional_type() {
    let page = |value: &str| {
        format!(
            "type Row {{ title: string, footer: string? }}\n\
             component Cell(row: Row) {{ Text(row.footer ?? row.title) }}\n\
             state on = true\n\
             VStack {{\n    let a: string? = {value}\n    Text(a ?? \"\")\n    Cell(row: [\"title\": \"a\", \"footer\": {value}])\n}}"
        )
    };
    for value in ["on ? \"x\" : nil", "on ? nil : \"x\"", "on ? nil : on ? \"x\" : nil", "on ? \"x\" : \"y\"", "nil"] {
        assert!(compiled(&page(value)).is_ok(), "{value}");
    }
    let error = compiled(&page("on ? 3 : nil")).err().unwrap();
    assert_eq!(error.message, "expected string, got int");
}

#[test]
fn reorderable_keys_do_not_enable_unsupported_mutations() {
    for (items, key) in [
        ("[1, 2]", ""),
        ("[[n: 1], [n: 2]]", ""),
        ("[]", ""),
        ("[1, 2]", " key x"),
        ("[[id: 1], [id: 2]]", ""),
        ("[[key: 1], [key: 2]]", ""),
        ("[[n: 1]]", " key x.n"),
    ] {
        let source = format!(
            "state xs = {items}\nVStack {{\n    for x in xs{key} {{ Text(\"a\") }}.onMove {{ xs.move(from: from, to: to) }}\n}}"
        );
        let error = compiled(&source).err().unwrap();
        assert_eq!(error.message, move_error("xs"));
        assert_eq!((error.line, error.column), (3, 47 + key.len() as u32));
        assert!(compiled(&source.replace("xs.move(from: from, to: to)", "emit(\"move\", from, to)")).is_ok());
    }
}

#[test]
fn a_hold_to_move_accepts_a_value_and_rejects_a_block() {
    let source = "state xs = [1]\nVStack {\n    for x in xs key x { Text(\"a\") }.onMove(hold: true) { }\n}";
    assert!(compiled(source).is_ok());
    let error = compiled(&source.replace("true", "{}")).err().unwrap();
    assert_eq!(error.message, ".onMove takes only hold: and exclusive:");
    assert_eq!((error.line, error.column), (3, 37));
}

fn move_error(target: &str) -> String {
    format!(
        "unknown mutation .move(): {target} takes = value, += value, -= value, *= value, .toggle(), .append(value) or .remove(at: index)"
    )
}

#[test]
fn move_is_not_a_state_mutation() {
    for change in ["xs.move(0, 1)", "xs.move(to: 1, from: 0)", "xs.move(from: 0)", "xs.move(from: 0, to: 1, by: 2)"] {
        let error = compiled(&format!("state xs = [1, 2]\non go() {{ {change} }}\nText(\"a\")")).err().unwrap();
        assert_eq!(error.message, move_error("xs"));
        assert_eq!((error.line, error.column), (2, 18));
    }
    let error = compiled("state xs = [[tags: [1, 2]]]\non go(i) { xs[i].tags.move(from: 0, to: 1) }\nText(\"a\")")
        .err()
        .unwrap();
    assert_eq!(error.message, move_error("xs[…].tags"));
    assert_eq!((error.line, error.column), (2, 27));
}

#[test]
fn lifted_is_known_only_in_the_rows_of_a_reorderable_loop() {
    let error =
        compiled("state xs = [1]\nVStack {\n    for x in xs key x { Text(lifted ? \"a\" : \"b\") }\n}").err().unwrap();
    assert!(error.message.contains("lifted"), "{}", error.message);
    let error = compiled(
        "state xs = [1]\nVStack {\n    for x in xs key x { Text(\"a\") }.onMove { }\n    Text(lifted ? \"a\" : \"b\")\n}",
    )
    .err()
    .unwrap();
    assert!(error.message.contains("lifted"), "{}", error.message);
    let page = "state xs = [1]\nstate ys = [[id: 1, zs: [1]]]\nVStack {\n    for y in ys {\n        \
                for z in y.zs key z { Text(lifted ? \"a\" : \"b\") }.onMove { }\n        Text(lifted ? \"c\" : \"d\")\n    \
                }.onMove { }\n}";
    assert!(compiled(page).is_ok());
    let shadowed = "state xs = [1]\nVStack {\n    for x in xs key x {\n        let lifted = 3\n        \
                    Text(\"\\(lifted + 1)\")\n    }.onMove { }\n}";
    assert!(compiled(shadowed).is_ok());
}

#[test]
fn modifier_failures_point_at_the_invalid_argument() {
    for (modifier, expected) in [
        ("crossfade(host: true)", "1:21: crossfade takes seconds and hosted:"),
        ("counter(mode: \"b\")", "1:11: counter() has one behaviour; it takes count:, kerned: and reversed:"),
        ("glassGroup(4, 5)", "1:11: glassGroup takes one value, spacing:"),
        ("aboveNatives(bad: true)", "1:24: aboveNatives takes a condition and inScroll:"),
    ] {
        let diagnostic = compiled(&format!("Text(\"a\").{modifier}")).err().unwrap();
        assert_eq!(diagnostic.to_string(), expected);
    }
}

#[test]
fn inline_loops_require_a_bounded_literal() {
    let message = "inline for repeats a list literal when compiling: write the list in place or pass it through component parameters and record fields, with at most 256 items; use for to repeat a list that is known only at run time";
    let source = "state rows = []\ninline for row in rows { Text(row) }";
    assert_eq!(compiled(source).err().unwrap().to_string(), format!("2:1: {message}"));
    let source = "inline for x in [] { Text(x) }.id(\"x\")";
    assert_eq!(compiled(source).err().unwrap().to_string(), "1:31: an inline for takes no modifiers");
    let page = |n| format!("inline for x in [{}] {{ Text(str(x)) }}", vec!["0"; n].join(","));
    assert!(compiled(&page(256)).is_ok());
    assert_eq!(compiled(&page(257)).err().unwrap().to_string(), format!("1:1: {message}"));
}

#[test]
fn host_growing_lists_make_expensive_loop_warning_opt_in() {
    let libraries = Libraries::standard();
    let options = Options {
        trust: loom_compiler::Trust::App,
        prelude: None,
        libraries: &libraries,
        resolver: None,
        source_id: None,
        lints: true,
        pixels: false,
    };
    let page = "state items = []\non update(rows) { items = rows }\nVStack { for item in items { Text(str(item)) } }";
    let standalone = compile(page, &options).unwrap();
    assert!(standalone.warnings.iter().any(|w| w.message.contains("builds every row")));
    let prelude = loom_compiler::Prelude::parse("let growingLists = [\"items\"]").unwrap();
    let options = Options { prelude: Some(&prelude), ..options };
    let regular = compile(page, &options).unwrap();
    let checked = loom_compiler::compile_with_performance_checks(page, &options).unwrap();
    assert_eq!(regular.document.encoded().unwrap(), checked.document.encoded().unwrap());
    assert!(!regular.warnings.iter().any(|w| w.message.contains("builds every row")));
    assert!(checked.warnings.iter().any(|w| w.message.contains("builds every row")));
}

#[test]
fn emitter_limits_report_the_offending_argument() {
    for (arg, message) in [
        ("rate: 10001", "Emitter3D(rate:) is 0…10000"),
        ("fields: [1,2,3,4,5]", "Emitter3D takes at most 4 fields, got 5"),
        ("blend: .bad", "Emitter3D(blend:) is \"additive\" or \"alpha\""),
        (
            "sizeCurve: [0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]",
            "Emitter3D(sizeCurve:) takes at most 16 [time, value] keys, got 17",
        ),
    ] {
        let source = format!("Scene3D(camera: [0, 0, 5]) {{ Emitter3D(image: \"x\", {arg}) }}");
        let error = compiled(&source).err().unwrap();
        assert_eq!((error.line, error.column), (1, 52));
        assert_eq!(error.message, message);
    }
}

#[test]
fn shader_calls_match_swift_diagnostics() {
    for (kind, body, view, expected) in [
        (
            "FILL",
            "return loom_color(u.args[0]);",
            "MetalView(\"draw\", 2)",
            "4:1: argument 1 of shader draw is a colour (loom_color(u.args[0])); got a number",
        ),
        (
            "FILL",
            "return u.args[1];",
            "Text(\"a\").shader(\"draw\")",
            "4:11: draw is a LOOM_FILL shader; use it with MetalView(\"draw\")",
        ),
        (
            "COLOR_EFFECT",
            "return color;",
            "Text(\"a\").layerEffect(\"draw\")",
            "4:11: .layerEffect needs a layer shader; draw is a color shader",
        ),
        ("FILL", "return u.args[0];", "MetalView(\"draw\", 2, 3)", "4:1: shader draw reads 1 argument but gets 2"),
        (
            "INSTANCE",
            "return u.args[0];",
            "MetalView(\"draw\", instances: 3, place: \"draw\")",
            "4:33: place: needs a LOOM_PLACE shader; draw is a instance shader",
        ),
        (
            "PLACE",
            "return u.args[1];",
            "MetalView(\"draw\")",
            "4:1: draw is a LOOM_PLACE shader; name it in place: of an instanced MetalView",
        ),
    ] {
        let source = format!("shader draw \"\"\"\nLOOM_{kind}(draw) {{ {body} }}\n\"\"\"\n{view}\n");
        assert_eq!(compiled(&source).err().unwrap().to_string(), expected);
    }
}

#[test]
fn document_errors_identify_the_unclosed_token() {
    for (source, expected) in [
        ("VStack {\n    HStack {\n Text(\"x\")\n}", "2:12: expected '}': this { is never closed"),
        ("VStack {\nstate a = 1\n}", "1:8: expected '}': this { is never closed"),
        (
            "VStack {\n    state a = 1\n}",
            "2:5: state belongs at the top level of the document, outside views, components and actions",
        ),
        ("Text(\"a\") }", "1:11: unexpected '}': every { is already closed"),
        ("VStack { /*", "1:10: unterminated comment"),
        ("Text(\"a\nText(\"b\")", "1:6: unterminated string"),
    ] {
        assert_eq!(compiled(source).err().unwrap().to_string(), expected);
    }
}

#[test]
fn warnings_keep_escape_and_trailing_comment_locations() {
    let libraries = Libraries::standard();
    let options = Options {
        trust: loom_compiler::Trust::App,
        prelude: None,
        libraries: &libraries,
        resolver: None,
        source_id: None,
        lints: true,
        pixels: false,
    };
    let warnings = compile(r#"Text("\(str("x\q"))")"#, &options).unwrap().warnings;
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0].to_string(),
        r#"1:15: \q is not a string escape: the backslash is dropped and the text keeps "q". For a regular expression write \\q; for a character by its code use fromCodepoints([113])"#
    );
    let warnings = compile("Text(\"a\") /*", &options).unwrap().warnings;
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].strict);
    assert_eq!(warnings[0].to_string(), "1:11: this /* has no */, so the rest of the document is a comment");
}

#[test]
fn mixed_records_fail_at_the_first_incompatible_entry() {
    for (source, column) in [("state a = [1, 2: 3]", 16), ("state a = [k: 1, 2]", 19)] {
        let error = compiled(source).err().unwrap();
        assert_eq!(error.message, "record fields cannot mix with list items");
        assert_eq!((error.line, error.column), (1, column));
    }
    assert!(compiled("state a = true ? 1.2% : 2.5%\nText(str(a))").is_ok());
}

#[test]
fn only_declarations_can_be_skipped_as_viewless_modules() {
    let empty = compiled("").err().unwrap();
    assert!(empty.module_warnings.is_none());
    let module = compiled("func f() = 1").err().unwrap();
    assert_eq!(module.module_warnings.as_deref(), Some(&[][..]));
}

#[test]
fn argument_errors_and_keyword_subscripts_use_their_own_locations() {
    for (source, diagnostic) in
        [("Text(st: 1)", "1:6: unknown argument st"), (r#"Text("a").onTap { emit["a"}"#, "1:27: expected ']'")]
    {
        assert_eq!(compiled(source).err().unwrap().to_string(), diagnostic);
    }
}

#[test]
fn a_value_is_not_a_missing_library() {
    for (source, message) in [
        (
            "func f(a) = a.ext(1)\nText(f(2))",
            "unknown function ext on a: a value takes only functions of the standard library, as in a.upper()",
        ),
        ("func ext(x) = x\nstate n = 1\nText(n.ext())", "unknown function ext on n; write ext(n)"),
        ("Text(text.measure(1))", "add `import text` to use text.measure"),
    ] {
        assert_eq!(compiled(source).err().unwrap().message, message);
    }
}

fn theme_lints(source: &str) -> Vec<CompileError> {
    let libraries = Libraries::standard();
    let theme = loom_compiler::ThemeVocabulary {
        colors: ["accent", "background", "card", "secondary", "text", "clear"].map(String::from).into(),
        fonts: ["body", "title", "largeTitle"].map(String::from).into(),
    };
    let options = Options {
        trust: loom_compiler::Trust::App,
        prelude: None,
        libraries: &libraries,
        resolver: None,
        source_id: None,
        lints: true,
        pixels: false,
    };
    loom_compiler::compile_with_theme(source, &options, &theme, false).unwrap().warnings
}

#[test]
fn unknown_colours_and_font_styles_are_strict() {
    let found = theme_lints(
        r#"state on = false
VStack {
    Text("a").color(.nonexistentToken).background(on ? .card : .bacground)
    Text("b").font(.hugeTitle)
    Text("c", color: .secondry)
}"#,
    );
    assert_eq!(found.iter().map(|w| w.line).collect::<Vec<_>>(), [3, 3, 4, 5]);
    assert!(found.iter().all(|w| w.strict));
    assert_eq!(
        found[0].message,
        "unknown colour token .nonexistentToken; the theme's colour tokens: accent, background, card, clear, secondary, text"
    );
    assert_eq!(found[1].message, "unknown colour token .bacground (did you mean .background?)");
    assert_eq!(
        found[2].message,
        "unknown font style .hugeTitle (did you mean .largeTitle?). For a size write .font(size: 15, weight: .semibold)"
    );
    assert_eq!(found[3].message, "unknown colour token .secondry (did you mean .secondary?)");
}

#[test]
fn declared_token_layers_extend_the_theme() {
    assert!(
        theme_lints(
            r#"meta tokens = ["listGray": "secondary", "highlight": "background@0.25"]
Text("Archive").color(.listGray).background(.highlight)"#
        )
        .is_empty()
    );
    assert!(
        theme_lints(
            r#"meta tokensState = "palette"
state palette = ["listGray": "secondary"]
Text("Archive").color(.listGray)"#
        )
        .is_empty()
    );
    assert_eq!(
        theme_lints(
            r#"meta tokens = ["listGray": "secondary"]
Text("Archive").color(.listGrey)"#
        )
        .len(),
        1
    );
}

#[test]
fn invalid_values_and_constants_have_different_severities() {
    for (modifier, diagnostic, strict) in [
        (
            ".padding(.horizontal)",
            "1:20: .padding needs a number, so .horizontal has no effect; write .padding(horizontal: 16)",
            true,
        ),
        (
            ".fontWeight(700)",
            r#"1:23: .fontWeight doesn't know the weight "700" and shows regular text (did you mean bold?)"#,
            false,
        ),
        (
            ".keyframes(curve: .spring)",
            r#"1:22: .keyframes doesn't know the curve "spring" and runs with "linear"; it knows linear, easeIn, easeOut, easeInOut, default"#,
            false,
        ),
    ] {
        let found = theme_lints(&format!(r#"Text("hi"){modifier}"#));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].to_string(), diagnostic);
        assert_eq!(found[0].strict, strict);
    }
}
