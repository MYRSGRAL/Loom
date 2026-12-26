#![forbid(unsafe_code)]

use loom_runtime::{
    binary::DecodeProfile,
    document::decode,
    model::{SlotId, Trust, Value},
    session::{Event, Input, Session},
};

fn fixture(index: usize) -> Vec<u8> {
    let hex = [
        "4c4f4f4d090006000161056f746865720472756e73047365656e017800000401030002030003030004060000030301000003040602030102000302060003020102000b020102000201010302010300030000050514050015070000000000070000",
        "4c4f4f4d0900050001610162036c6f67017800000301030002030003060000040101000100050101010101000502020101020101010203010300050000050414050015070014050215070100000000070000",
        "4c4f4f4d090006000161047469636b016e0174046c6f6f7000000301030002030a03030000050201010a010101000100030001010203010200030206000201000102010002040303000400010014050115070030000504000300030000050514050315070100000000020001020000070000",
        "4c4f4f4d090005000473686f7701610472756e730178000003010102030203030000030101010301020003020600010100010100020104030003000005041405001507000013000001000f000126010201010000000102030000070000",
        "4c4f4f4d09000300016101780000010103000002010100010003000101000001010300030000050214050015070000000000070000",
        "4c4f4f4d090007000162036c6f67036f6e6505666978656405696e6e6572017800000201030002060000060100030201000503010100010005010100050401000505030101010101010103010101050303000500000506140500150700140502150701000300050000050614050415070214050215070100000000020001020000070000",
        "4c4f4f4d09000500056974656d73026964016e036c6f6701020203000201060208000302030008000304030004060000050101000202000302030200030309010102020003030502000302020302020b030101010104030300040001020b0003281405031507000010000227010028010101000d00000101020000070000",
        "4c4f4f4d090006000873656c6563746564076d656d626572730269640475736572036c6f670102030400030103020206020800030203020800030403040506000005010101020200030303020003040a01040100020003030605040200030302020b0201010102040403000100010200010002140503150700010010000227010028010101010000000102030000070000",
        "4c4f4f4d090006000873656c6563746564076d656d626572730269640475736572036c6f670102030400030103020206020800030203020800030403040506000005010101020200030303020003040a01040100020003040605040200030302020b020101010204030300030001021405031507000010000227010028010101000000000101020000070000",
        "4c4f4f4d090007000873656c6563746564076d656d626572730269640475736572036c6f670664657461696c0102030400030103020206020800030203020800030403040506000008010101020200030303020003040a01020200030404000504020003030b0201010004000501020003030b0204010002000303060502010102040101020608030003000102140503150700000100000100030003000005061405051507010001000001021300000201030f0001260107010410000227010028010101050000000106070000070000",
        "4c4f4f4d090009000873656c6563746564056f74686572036c6f67016101620163016401650000030103020203020306000008010200030100020006050300050402000600030005050200060003000506020006000301010200060503000507020006000300050802000600050101020201010203010102040101020601010207070300030000050414050115070000030003000005051405011507010003000300000506140501150702000300030000050714050515070300030003000005081405051507040010000227000602030203042801000500010203040000000105060000070000",
        "4c4f4f4d09000800086d657373616765730269640673746174757301610473656e74066e6577657374036c6f670102020300030106010800050405050603000706000007010100020200030202020003030502000302020302020b0301020103020101010605040200030202020b02020101020301010206030300070001021405021507001405041507001405051507010010000227010028010101000000000101020000070000",
    ][index];
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

fn open(data: &[u8]) -> Session<'_> {
    Session::open(decode(data, DecodeProfile::Bundled).unwrap(), Trust::App).unwrap()
}

fn set(page: &mut Session<'_>, slot: u32, value: Input<'_>) {
    page.step(&[Event::Set(SlotId(slot), value)]).unwrap();
}

fn log(page: &Session<'_>) -> String {
    page.values().text(*page.state().last().unwrap()).unwrap()
}

#[test]
fn old_and_new_after_changed_values_only() {
    let data = fixture(0);
    let mut p = open(&data);
    assert_eq!(p.state()[2], Value::Int(0));
    set(&mut p, 1, Input::Int(3));
    assert_eq!(p.state()[2], Value::Int(0));
    set(&mut p, 0, Input::Int(1));
    assert_eq!(p.state()[2], Value::Int(1));
    assert_eq!(log(&p), "[[0, 2]]");
    set(&mut p, 0, Input::Int(1));
    assert_eq!(p.state()[2], Value::Int(1));
    set(&mut p, 0, Input::Int(4));
    assert_eq!(log(&p), "[[0, 2], [2, 8]]");
}

#[test]
fn callbacks_keep_their_positions_including_constant_observations() {
    let data = fixture(1);
    let mut p = open(&data);
    set(&mut p, 1, Input::Int(1));
    assert_eq!(log(&p), "[b]");
    set(&mut p, 0, Input::Int(1));
    assert_eq!(log(&p), "[b, a]");
    let data = fixture(5);
    let mut p = open(&data);
    set(&mut p, 0, Input::Int(1));
    assert_eq!(log(&p), "[b, b]");
    let data = fixture(4);
    let p = open(&data);
    assert!(!p.properties().iter().any(|p| p.key == 35));
}

#[test]
fn synchronous_callbacks_update_text_and_stop_after_eight_passes() {
    let data = fixture(2);
    let mut p = open(&data);
    set(&mut p, 0, Input::Int(1));
    assert_eq!(p.state()[1], Value::Int(0));
    assert!(
        p.properties()
            .iter()
            .any(|v| v.key == 0 && p.values().text(v.value).unwrap() == "0")
    );
    set(&mut p, 2, Input::Int(1));
    assert_eq!(p.state()[2], Value::Int(9));
}

#[test]
fn inserting_a_conditional_view_skips_its_initial_value() {
    let data = fixture(3);
    let mut p = open(&data);
    set(&mut p, 0, Input::Bool(true));
    assert_eq!(p.state()[2], Value::Int(0));
    set(&mut p, 1, Input::Int(2));
    assert_eq!(p.state()[2], Value::Int(1));
}

#[test]
fn keyed_lazy_rows_retain_their_observations() {
    let data = fixture(6);
    let mut p = open(&data);
    let id = p
        .instances()
        .iter()
        .find(|i| i.kind == 16)
        .unwrap()
        .identity;
    p.step(&[Event::Rows(id, 0..2)]).unwrap();
    for _ in 0..2 {
        set(
            &mut p,
            0,
            Input::List(&[
                Input::Record(&[("id", Input::Int(1)), ("n", Input::Int(0))]),
                Input::Record(&[("id", Input::Int(2)), ("n", Input::Int(5))]),
            ]),
        );
        assert_eq!(log(&p), "[[2, 0, 5]]");
    }
}

#[test]
fn removed_rows_and_newly_shown_rows_skip_callbacks() {
    let data = fixture(7);
    let mut p = open(&data);
    p.step(&[
        Event::Set(
            SlotId(1),
            Input::List(&[Input::Record(&[
                ("id", Input::Int(2)),
                ("user", Input::Int(2)),
            ])]),
        ),
        Event::Set(SlotId(0), Input::Int(2)),
    ])
    .unwrap();
    assert_eq!(log(&p), "[[2, true]]");
    let data = fixture(9);
    let mut p = open(&data);
    for n in [7, 8] {
        p.step(&[
            Event::Set(
                SlotId(1),
                Input::List(&[
                    Input::Record(&[("id", Input::Int(1)), ("user", Input::Int(1))]),
                    Input::Record(&[("id", Input::Int(2)), ("user", Input::Int(n))]),
                ]),
            ),
            Event::Set(SlotId(0), Input::Int(2)),
        ])
        .unwrap();
        assert_eq!(log(&p), if n == 7 { "[]" } else { "[[user, 2]]" });
    }
}

#[test]
fn simultaneous_changes_compare_final_values_and_keep_selection_order() {
    let data = fixture(8);
    let mut p = open(&data);
    p.step(&[
        Event::Set(
            SlotId(1),
            Input::List(&[
                Input::Record(&[("id", Input::Int(1)), ("user", Input::Int(5))]),
                Input::Record(&[("id", Input::Int(2)), ("user", Input::Int(2))]),
            ]),
        ),
        Event::Set(SlotId(0), Input::Int(5)),
    ])
    .unwrap();
    assert_eq!(log(&p), "[]");
    set(&mut p, 0, Input::Int(2));
    assert_eq!(log(&p), "[[1, false], [2, true]]");
    let data = fixture(10);
    let mut p = open(&data);
    p.step(&[
        Event::Set(SlotId(1), Input::Int(2)),
        Event::Set(SlotId(0), Input::Int(2)),
    ])
    .unwrap();
    assert_eq!(log(&p), "[a1, b1, c1, a2, b2, c2, d1, e1, d2, e2]");
}

#[test]
fn surviving_rows_observe_index_selection_and_item_fields() {
    let data = fixture(11);
    let mut p = open(&data);
    for (a, b, status, expected) in [
        ("a", "b", "sent", "[]"),
        ("b", "c", "sending", "[[b, 1, 0], [b, true]]"),
        (
            "b",
            "c",
            "sent",
            "[[b, 1, 0], [b, true], [c, sending, sent]]",
        ),
    ] {
        set(
            &mut p,
            0,
            Input::List(&[
                Input::Record(&[("id", Input::Text(a)), ("status", Input::Text("sent"))]),
                Input::Record(&[("id", Input::Text(b)), ("status", Input::Text(status))]),
            ]),
        );
        assert_eq!(log(&p), expected);
    }
}

#[test]
fn refresh_environment_observes_translations_and_formats_live_arguments() {
    use loom_runtime::environment::Environment;
    let hex = "4c4f4f4d090005000472756e73084772656574696e6703416461034b6579000001010300000303000502000503090d0202000504090d01030100000302060001010000020103000300010014050115070000000000070000";
    let data = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect::<Vec<_>>();
    let env = |key| Environment::new(&[("Key", key), ("Greeting", "Hello, %@")], &[]).unwrap();
    let mut s = Session::open_with_environment(
        decode(&data, DecodeProfile::Standard).unwrap(),
        Trust::App,
        &[],
        &[],
        env("one"),
    )
    .unwrap();
    assert_eq!(
        s.values().text(s.properties()[0].value).unwrap(),
        "Hello, Ada"
    );
    assert_eq!(s.state()[0], Value::Int(0));
    s.refresh_environment(env("two")).unwrap();
    assert_eq!(s.state()[0], Value::Int(1));
    s.refresh_environment(env("two")).unwrap();
    assert_eq!(s.state()[0], Value::Int(1));
}
