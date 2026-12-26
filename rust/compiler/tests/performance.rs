#![forbid(unsafe_code)]

use loom_compiler::libraries::Libraries;
use loom_compiler::{CompileError, Options, Trust, compile, compile_with_performance_checks};

fn warnings(source: &str, performance: bool) -> Vec<CompileError> {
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
    let run = if performance { compile_with_performance_checks } else { compile };
    run(source, &options).unwrap_or_else(|e| panic!("{source}: {e}")).warnings
}

#[test]
fn idle_clocks_only_warn_when_no_screen_dependency_can_follow() {
    for source in [
        "state now = 0 from time.now(1000)\nText(\"a\")",
        "state now = 0 from time.now()\nText(\"a\")",
        "state ticks = 0 from time.tick(1000)\nText(\"a\")",
        "state ticks = 0 from time.tick(1000, 0, 0)\nText(\"a\")",
        "state ticks = 0 from time.tick(1000, 0.0)\nText(\"a\")",
        "state ticks = 0 from time.tick(1000, nil)\nText(\"a\")",
        "state now = 0 from time.now(1000)\nstate at = 0\non poll() { at = now }\non save() { emit(\"poll\") }\nButton(\"\\(at)\") { emit(\"save\") }",
        "state now = 0 from time.now(1000)\non save() { emit(\"saved\", now) }\nText(\"a\")",
        "state now = 0 from time.now(1000)\nfunc late() = now > 10\non save() { if late() { emit(\"saved\") } }\nButton(\"Save\") { emit(\"save\") }",
        "state now = 0 from time.now(1000)\nstate at = 0\non save() { at = now }\nText(\"\\(at)\")",
        "state now = 0 from time.now(1000)\nstate source = 0\non change(name) { if name == \"source\" && source > 0 { emit(\"loaded\") } else if name == \"at\" { emit(\"at\") } }\nText(\"\\(source)\")",
    ] {
        let got = warnings(&format!("import time\n{source}"), false);
        let lines: Vec<_> = got.iter().filter(|w| w.message.contains("keeps waking the app")).map(|w| w.line).collect();
        assert_eq!(lines, [2], "{source}");
    }
    for source in [
        "state now = 0 from time.now(1000)\nText(\"\\(now)\")",
        "state now = 0 from time.now(1000)\nfunc left() = 100 - now\nfunc label() = \"\\(left())\"\nText(label())",
        "state now = 0 from time.now(1000)\ncomponent Row(at) { Text(\"\\(at)\") }\nRow(at: now)",
        "state now = 0 from time.now(1000)\nVStack { let left = 100 - now\nText(\"\\(left)\") }",
        "state now = 0 from time.now(1000)\nfor row in [1, 2] { Text(\"\\(row + now)\") }",
        "state ticks = 0 from time.tick(1000)\nRect().opacity(ticks % 2 == 0 ? 1 : 0.5)",
        "state now = 0 from time.now(1000)\nstate seen = 0\nText(\"\\(seen)\").onChange(of: now) { seen += 1 }",
        "state now = 0 from time.now(1000)\nstate seen = 0\nButton(\"\\(seen)\") { seen = now }",
        "state now = 0 from time.now(1000)\nstate seen = 0\non appear() { every(1000) { seen = now } }\nText(\"\\(seen)\")",
        "state now = 0 from time.now(1000)\nstate seen = 0\non save() { await time.sleep(5000); seen = now }\nText(\"\\(seen)\")",
        "state now = 0 from time.now(1000)\nstate seen = 0\non appear() { every(1) { emit(\"poll\") } }\non poll() { seen = now }\nText(\"\\(seen)\")",
        "state now = 0 from time.now(1000)\nstate seen = 0\non appear() { every(1) { emit(\"poll\") } }\non poll() { emit(\"look\") }\non look() { seen = now; emit(\"poll\") }\nText(\"\\(seen)\")",
        "state now = 0 from time.now(1000)\nstate seen = 0\non save() { await time.sleep(5000); emit(\"poll\") }\non poll() { seen = now }\nText(\"\\(seen)\")",
        "state now = 0 from time.now(1000)\nstate seen = 0\non poll() { seen = now }\nButton(\"\\(seen)\") { after(1) { emit(\"poll\") } }",
        "state now = 0 from time.now(1000)\nstate open = false\nstate seen = 0\non poll() { seen = now }\nText(\"\\(seen)\").onChange(of: open) { emit(\"poll\") }",
        "state ticks = 0 from time.tick(1000)\nstate seen = 0\non change(name) { if name == \"ticks\" { seen += 1 } }\nText(\"\\(seen)\")",
        "state ticks = 0 from time.tick(1000)\nstate seen = 0\non change(name) { seen += 1 }\nText(\"\\(seen)\")",
        "state ticks = 0 from time.tick(1000)\nstate seen = 0\non change(name) { if name != \"seen\" { seen += 1 } }\nText(\"\\(seen)\")",
        "state ticks = 0 from time.tick(1000)\nstate age = 0 from time.tick(1000, 0, ticks)\nText(\"\\(age)\")",
        "meta ready = \"ticks\"\nstate ticks = 0 from time.tick(1000)\nText(\"a\")",
        "meta stamp = now\nstate now = 0 from time.now(1000)\nText(\"a\")",
        "state now = 0 from time.now(1000, false)\nText(\"a\")",
        "state open = true\nstate now = 0 from time.now(1000, open)\nText(\"a\")",
        "state ticks = 0 from time.tick(1000, 5)\nText(\"a\")",
        "state count = 3\nstate ticks = 0 from time.tick(1000, count)\nText(\"a\")",
        "state ticks = 0 from time.tick(1000, 0, 0, false)\nText(\"a\")",
    ] {
        let got = warnings(&format!("import time\n{source}"), false);
        let lines: Vec<_> = got.iter().filter(|w| w.message.contains("keeps waking the app")).map(|w| w.line).collect();
        assert_eq!(lines, [], "{source}");
    }
}

#[test]
fn remove_only_an_unused_unambiguous_clock_declaration() {
    let prefix = "import time\n// 🍋\n";
    let line = "state ticks = 0 from time.tick(1000)\r\n";
    let source = format!("{prefix}{line}Text(\"a\")");
    assert!(warnings(&source, false)[0].fix.is_none());
    let found = warnings(&source, true);
    let fix = found.iter().find_map(|w| w.fix.as_ref()).unwrap();
    assert_eq!(fix.0.len(), 1);
    assert_eq!(fix.0[0].offset, prefix.encode_utf16().count());
    assert_eq!(fix.0[0].old, line);
    assert_eq!(fix.0[0].new, "");
    for source in
        [source.replace("1000", "1000 /* keep */"), source.replace("🍋", "ticks"), source.replace(")\r", ") // note\r")]
    {
        let found = warnings(&source, true);
        assert!(found.iter().any(|w| w.message.contains("keeps waking") && w.fix.is_none()));
    }
}

fn scans(source: &str, performance: bool) -> Vec<CompileError> {
    let input = format!("state items = []\nstate others = []\nstate me = 1\nstate open = false\n{source}");
    warnings(&input, performance).into_iter().filter(|w| w.message.contains("goes through the whole list ")).collect()
}

#[test]
fn repeated_search_analysis_honors_work_limits() {
    for (count, depth, expected) in [(8, 4, 1), (33, 60, 0)] {
        let mut source = String::from("func f0(a) = sum(items, x => x.size)\n");
        for i in (1..count).rev() {
            source += &format!("func f{i}(a) = {}f{}(a){}\n", "abs(".repeat(depth), i - 1, ")".repeat(depth));
        }
        source += &format!(
            "ScrollView {{ List {{ for row in items key row.id {{ Text(str(f{}(row.id - row.id)))\nText(str(sum(items, x => x.size))) }} }} }}",
            count - 1
        );
        assert_eq!(scans(&source, true).len(), expected);
        assert!(scans(&source, false).is_empty());
    }
    let terms = (0..70).map(|n| n.to_string()).collect::<Vec<_>>().join(" + ");
    let source = format!(
        "ScrollView {{ List {{ for row in items key row.id {{ Text(str(sum(items, x => x.size)))\nText(str({terms})) }} }} }}"
    );
    assert!(scans(&source, true).is_empty());
}

#[test]
fn control_bytes_preclude_suggesting_source_offsets() {
    let search = "str(count(filter(items, x => any(items, y => y.parent == x.id))))";
    assert_eq!(scans(&format!(r#"VStack {{ Text("\({search}) \(me)") }}"#), true).len(), 1);
    assert!(scans(&format!("VStack {{ Text(\"\u{1}{search}\u{2} \\(me)\") }}"), true).is_empty());
}
