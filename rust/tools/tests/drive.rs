#![forbid(unsafe_code)]

use loom_tools::{Value, check::Environment, json, protocol::Fields, runner::drive::serve};
use std::fs;

fn drive(id: &str, source: &str, steps: &str) -> Result<Vec<Value>, String> {
    let file = std::env::temp_dir().join(format!("loom-drive-{id}-{}.loom", std::process::id()));
    fs::write(&file, source).unwrap();
    let mut replies = vec![];
    let result = serve(
        &file,
        &Environment::default(),
        "default",
        steps.as_bytes(),
        &mut replies,
    );
    fs::remove_file(file).unwrap();
    result?;
    Ok(String::from_utf8(replies)
        .unwrap()
        .lines()
        .map(|s| json::parse(s).unwrap())
        .collect())
}

#[test]
fn press_and_advance_report_only_new_effects() {
    let replies = drive(
        "changes",
        r#"state ticks = 0
Button("Start") { emit("started"); after(0.1) { ticks = 1 } }.id("action")
"#,
        r#"{}
{"action":"tap","target":"@0"}
{"action":"advance","value":99}
{"action":"advance","value":1}
"#,
    )
    .unwrap();
    assert_eq!(replies.len(), 4);
    assert_eq!(replies[0].field("events").as_list().unwrap().len(), 0);
    assert_eq!(
        replies[1].field("events").as_list().unwrap(),
        &[Value::string("started")]
    );
    assert_eq!(replies[2].field("changed").as_list().unwrap().len(), 0);
    assert_eq!(
        replies[3].field("changed").as_list().unwrap(),
        &[Value::string("ticks")]
    );
}
#[test]
fn secrets_are_omitted_even_when_reused_as_a_label() {
    let replies = drive(
        "secure",
        r#"state phrase = "sensitive"
VStack {
    TextField("Passcode", text: $phrase).secure(true)
    Text("Showing " + phrase)
}"#,
        "{}\n",
    )
    .unwrap();
    let text = loom_tools::protocol::encode(&replies[0]);
    assert!(!text.contains("sensitive"), "{text}");
    assert!(text.contains("<redacted>"));
}
#[test]
fn malformed_setup_and_stale_targets_fail() {
    for (command, error) in [
        ("[]", "expected a JSON object"),
        ("{\"state\":{},\"state\":{}}", "expected a JSON object"),
        ("{\"actions\":[]}", "supply actions as driver steps"),
        (
            "{\"state\":{\"absent\":3}}",
            "unknown scenario state slot absent",
        ),
        (
            "{}\n{\"action\":\"tap\",\"target\":\"@0.0\"}",
            "stale element @0.0",
        ),
    ] {
        assert!(
            drive("invalid", r#"Text("Safe")"#, command)
                .unwrap_err()
                .starts_with(error)
        );
    }
}
