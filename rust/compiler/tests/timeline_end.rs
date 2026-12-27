#![forbid(unsafe_code)]

use loom_compiler::{Options, Trust, compile, compile_with_performance_checks, libraries::Libraries};

#[test]
fn timeline_ends_match_the_resting_view_or_offer_its_modifier() {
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
    for (modifiers, repair) in [
        (".keyframes(scale: [1, 1.4], duration: 0.2)", Some(".scale(1.4)")),
        (".keyframes(x: [0, 300], duration: 0.2)", Some(".offset(x: 300)")),
        (".offset(y: 12).keyframes(y: [12, -8], duration: 0.2)", Some(".offset(y: -8)")),
        (".keyframes(rotation: [0, 45], duration: 0.2)", Some(".rotation(45)")),
        (".keyframes(blur: [0, 6], duration: 0.2)", Some(".blur(6)")),
        (".opacity(0).keyframes(opacity: [0, 1], duration: 0.2)", Some(".opacity(1)")),
        (".keyframes(opacity: [0, 1], duration: 0.2, autoreverse: true)", Some(".opacity(0)")),
        (".keyframes(opacity: [1, 0], duration: 0.2, repeat: 3)", Some(".opacity(0)")),
        (".keyframes(opacity: [shown, 0], duration: 0.2)", Some(".opacity(0)")),
        (".opacity(0).keyframes(opacity: [1, 0], duration: 0.2)", None),
        (".keyframes(opacity: [1, 0], duration: 0.2).opacity(0)", None),
        (".keyframes(opacity: [0, 1], duration: 0.2, curve: \"easeOut\")", None),
        (".keyframes(opacity: on ? [0, 1] : [], duration: 0.2, restart: run)", None),
        (
            ".keyframes(scale: [1, 1.14, 1], times: [0, 0.45, 1], curves: [\"easeOut\", \"easeInOut\"], duration: 0.4)",
            None,
        ),
        (".keyframes(rotation: [0, 360], duration: 0.4)", None),
        (".keyframes(rotation: [0, -15, 15, 0], duration: 0.4)", None),
        (".offset(x: 40).keyframes(x: [0, 40], duration: 0.4)", None),
        (".keyframes(x: [100, 0], y: [20, 0], duration: 0.4)", None),
        (".keyframes(opacity: [1, 0], duration: 0.4, autoreverse: true)", None),
        (".keyframes(opacity: [1, 0.3], duration: 1, repeat: true)", None),
        (".keyframes(opacity: [1, 0.3], duration: 1, repeat: on)", None),
        (".keyframes(y: [-130, -26], duration: 0.7, repeat: true, curve: \"linear\")", None),
        (".keyframes(opacity: [1, 0.3], duration: 1, repeat: 1.5)", None),
        (".keyframes(opacity: [1, 0], duration: 1, autoreverse: on)", None),
        (".keyframes(opacity: [1, 0], duration: 1).scrub(by: shown)", None),
        (".keyframes(opacity: [1, shown], duration: 1)", None),
        (".keyframes(opacity: map([1, 0], v => v * shown), duration: 1)", None),
        (".opacity(shown).keyframes(opacity: [1, 0], duration: 1)", None),
        (".opacity(on ? 0 : 1).keyframes(opacity: on ? [1, 1, 0] : [], times: [0, 0.625, 1], duration: 0.4)", None),
        (".opacity(0).keyframes(opacity: [1, 0], scale: [1, 0.4, 0.12], y: [0, -20], duration: 0.4)", None),
        (".opacity(shown).keyframes(scale: [1, 2], duration: 0.4)", None),
        (".hidden(on).keyframes(scale: [1, 2], duration: 0.4)", None),
        (".keyframes(shadowOpacity: [0, 0.9, 0], duration: 0.4)", None),
        (".keyframes(opacity: [1], duration: 0.4)", None),
        (".keyframes(opacity: on ? shown : nil, duration: 0.4)", None),
        (".keyframes(opacity: on ? [1, 0] : [], duration: 0.2)", Some(".opacity(condition ? 0 : 1)")),
    ] {
        let source = format!(
            "state on = false\nstate run = 0\nstate shown = 1\nVStack {{\n    Text(\"Saved\")\n        {modifiers}\n}}"
        );
        let plain = compile(&source, &options).unwrap();
        let checked = compile_with_performance_checks(&source, &options).unwrap();
        assert_eq!(plain.document.encoded().unwrap(), checked.document.encoded().unwrap());
        assert!(!plain.warnings.iter().any(|w| w.message.starts_with("these keyframes end at")));
        let found: Vec<_> =
            checked.warnings.iter().filter(|w| w.message.starts_with("these keyframes end at")).collect();
        if let Some(repair) = repair {
            assert_eq!(found.len(), 1, "{modifiers}");
            assert_eq!(found[0].line, 6);
            assert!(found[0].message.contains(repair), "{modifiers}");
        } else {
            assert!(found.is_empty(), "{modifiers}");
        }
    }
}
