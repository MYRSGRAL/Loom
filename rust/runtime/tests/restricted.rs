#![forbid(unsafe_code)]
use loom_runtime::{
    binary::DecodeProfile,
    document::decode,
    host::{Binding, Kind, Reply},
    model::{SlotId, Trust, Value},
    session::{Event, Input, OpenError, Session},
    values::Error,
};

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn restricted_pages_require_the_checked_byte_path_and_obey_host_access() {
    let data = bytes(
        "4c4f4f4d0400030001730c746578742e6d65617375726500010105000102010301000d00010901010001030001000100000000000700",
    );
    let binding = Binding {
        name: "text.measure",
        kind: Kind::Pure,
        access: Trust::User,
        min_arguments: 1,
        max_arguments: 1,
        replies: &[Reply {
            arguments: &[Input::Text("")],
            value: Input::Int(7),
        }],
    };
    assert!(matches!(
        Session::open(decode(&data, DecodeProfile::Bundled).unwrap(), Trust::User),
        Err(Error::AccessDenied)
    ));
    for trust in [Trust::App, Trust::Untrusted] {
        assert!(matches!(
            Session::open_restricted(&data, trust, &[], &[binding]),
            Err(OpenError::Runtime(Error::AccessDenied))
        ));
    }
    assert!(matches!(
        Session::open_restricted(&data[..data.len() - 1], Trust::User, &[], &[binding]),
        Err(OpenError::Decode(_))
    ));
    let page = Session::open_restricted(&data, Trust::User, &[], &[binding]).unwrap();
    let Value::String(id) = page.properties()[0].value else {
        panic!()
    };
    assert_eq!(page.values().string(id).unwrap(), "7");
    let mut excessive = data[..data.len() - 3].to_vec();
    excessive.push(33);
    for _ in 0..33 {
        excessive.extend_from_slice(&[0, 0, 0]);
    }
    excessive.extend_from_slice(&[7, 0]);
    assert_eq!(
        decode(&excessive, DecodeProfile::Standard)
            .unwrap()
            .sources
            .len(),
        33
    );
    assert!(matches!(
        Session::open_restricted(&excessive, Trust::User, &[], &[]),
        Err(OpenError::Runtime(Error::Limit("source subscriptions")))
    ));
}

#[test]
fn aliases_pay_the_full_state_cost_and_failed_writes_leave_the_page_usable() {
    let data = bytes(
        "4c4f4f4d04000400056c6172676506636f70696573096475706c696361746500020105000206000002030101090001090101100100010001000100010001000100010001000100010001000100010001000b0f010100010101030001000100000001030000000700",
    );
    let text = "x".repeat(1 << 20);
    for trust in [Trust::Untrusted, Trust::User] {
        let mut s = Session::open_restricted(&data, trust, &[(SlotId(0), Input::Text(&text))], &[])
            .unwrap();
        assert_eq!(
            s.step(&[Event::Handler("duplicate", &[])]),
            Err(Error::Limit("state memory limit"))
        );
        assert_eq!(s.revision(), 1);
        assert_eq!(s.values().text(s.state()[1]).unwrap(), "[]");
        s.step(&[
            Event::Set(SlotId(0), Input::Text("small")),
            Event::Handler("duplicate", &[]),
        ])
        .unwrap();
        let Value::List(range) = s.state()[1] else {
            panic!()
        };
        assert_eq!(range.count, 15);
    }
}
