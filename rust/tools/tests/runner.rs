#![forbid(unsafe_code)]

use loom_tools::{check::Environment, runner};
use std::fs;

#[test]
fn runner_isolates_cases_and_preserves_failed_command_locations() {
    let dir = std::env::temp_dir().join(format!("loom-run-tests-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("counter.loom");
    fs::write(
        &path,
        r#"state count = 1
on add(n) { count = count + n }
Text(count).id("title").onTap { count = count + 1 }
"#,
    )
    .unwrap();
    fs::write(
        path.with_extension("test.loom"),
        r#"test "handler" {
    handle("add", args: [2])
    expect(count == 3)
    expect(element("title").text == "3")
}
test "tap" { tap("title") expect(count == 2) }
test "setup" { scenario("large") expect(count == 10) }
test "comparison" { expect(count == 4) }
test "query" { expect(!element("absent").exists) }
"#,
    )
    .unwrap();
    fs::write(
        path.with_extension("mock.json"),
        r#"{"scenarios":{"large":{"state":{"count":10}}}}"#,
    )
    .unwrap();
    let env = Environment::default();
    let report = runner::run(&dir, &env, None, None).unwrap();
    assert_eq!(
        report.summary(),
        format!(
            "4 passed, 1 failed\n{}:8 comparison: expectation failed: count == 4: count is 1, expected 4",
            path.with_extension("test.loom").display()
        )
    );
    assert!(report.json().contains(r#""scenario":"large""#));
    assert_eq!(
        runner::run(&path, &env, Some("TAP"), None)
            .unwrap()
            .summary(),
        "1 passed, 0 failed"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn fixture_only_calls_keep_local_and_imported_functions_without_exposing_handlers() {
    let dir = std::env::temp_dir().join(format!("loom-test-functions-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("math.loom"), "func product(a,b) = a*b").unwrap();
    fs::write(
        dir.join("test.loom"),
        r#"import "./math.loom"
state amount = 2
func tally(a,b) = amount + a + b
func name() = "user"
func clear() { amount = 0 }
on changeAmount(x) { amount = x }
Text(amount)"#,
    )
    .unwrap();
    fs::write(
        dir.join("test.test.loom"),
        r#"test "document" {
        expect(tally(1,2) == 5)
        handle("changeAmount",args:[8])
        expect(call("tally",[1,2]) == 11)
        expect(product(3,4) == 12)
        expect(name() == "user")
    }
    test "action" { expect(clear() == nil) }
    test "arity" { expect(tally(1) == 3) }
    "#,
    )
    .unwrap();
    let report = runner::run(&dir, &Environment::default(), None, None)
        .unwrap()
        .summary();
    fs::remove_dir_all(dir).unwrap();
    assert!(report.starts_with("1 passed, 2 failed"), "{report}");
    assert!(report.contains("tally takes 2 arguments, the test passes 1"));
    assert!(report.contains("clear is an action function"));
}

#[test]
fn geometry_and_visibility_follow_the_clamped_scroll_position() {
    let dir = std::env::temp_dir().join(format!("loom-test-scroll-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("page.loom"),
        r#"meta width = 300
meta height = 200
Scroll {
    VStack(spacing: 0) {
        Rect().width(80).height(120).id("one")
        Rect().width(120).height(200).id("two")
        Rect().width(80).height(120).id("three")
    }
}.id("scroll")"#,
    )
    .unwrap();
    fs::write(
        dir.join("page.test.loom"),
        r#"test "scroll" {
    expect(element("one").frame.x == 20)
    expect(!element("three").visible)
    scroll(150)
    expect(element("three").frame.y == 170)
    expect(!element("one").visible)
    scroll(id: "scroll", to: 2000)
    expect(element("scroll").scrollOffset == 240)
    scroll(-1000)
    expect(element("scroll").scrollOffset == 0)
}"#,
    )
    .unwrap();
    let report = runner::run(&dir, &Environment::default(), None, None)
        .unwrap()
        .summary();
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(report, "1 passed, 0 failed");
}
