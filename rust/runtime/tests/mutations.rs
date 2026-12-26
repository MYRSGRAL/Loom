#![forbid(unsafe_code)]

use loom_runtime::{
    binary::DecodeProfile,
    document::decode,
    model::{SlotId, Trust},
    session::{Event, Input, Session},
};

fn exercise(data: &[u8], profile: DecodeProfile) -> bool {
    let Ok(document) = decode(data, profile) else {
        return false;
    };
    let Ok(mut page) = Session::open(document, Trust::App) else {
        return false;
    };
    drive(&mut page);
    true
}

fn drive(page: &mut Session<'_>) {
    let action = page
        .instances()
        .iter()
        .enumerate()
        .find_map(|(index, instance)| {
            instance
                .properties
                .slice(page.properties())?
                .iter()
                .find(|p| p.action.is_some())
                .map(|p| Event::Activate {
                    instance: index as u32,
                    property: p.key,
                })
        });
    if let Some(event) = action {
        let _ = page.step(&[event]);
    }
    let _ = page.step(&[Event::Handler("go", &[]), Event::Clock(1.0)]);
    let _ = page.step(&[Event::Set(SlotId(0), Input::Int(-1))]);
    let _ = page.step(&[Event::Set(
        SlotId(0),
        Input::List(&[Input::Text("é"), Input::Int(i64::MAX)]),
    )]);
}

#[test]
fn mutate_swift_programs_and_drive_surviving_actions_and_expressions() {
    let seeds = [
        "4c4f4f4d04000300017804646f6e650001010500000201010001000502010100000101030002000100230300000000000700",
        "4c4f4f4d0a000200017800000101030200010801000003000609120b0701000003060607090101000103000100010000000000070000",
        "4c4f4f4d06000500057461626c6501610162036b6579010202030001010800030203040002010100020200030400030300010001010010000227010028010101000000000101020000070000",
        "4c4f4f4d0700080005746f74616c04726f7773046974656d016e07656e61626c6564047365656e02676f01010400040103000206020302030403080003000501000f02010009010101000300010003040302000003060600010200030100000302060001000312010100010000010003140200030205010102010101010201020304010103010d09010a00020a00030000040000050101060201010b010107050208040403030c000900010100000a0d0b0406030c0d0e0103000100010000000107000000070000",
    ];
    let mut accepted = 0;
    let mut attempts = 0;
    let mut restricted = 0;
    for seed in seeds {
        let mut data = (0..seed.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&seed[i..i + 2], 16).unwrap())
            .collect::<Vec<_>>();
        assert!(exercise(&data, DecodeProfile::Standard));
        for i in 0..data.len() {
            let original = data[i];
            for mask in [1, 2, 4, 8, 16, 32, 64, 128, 255] {
                data[i] = original ^ mask;
                if let Ok(mut page) = Session::open_restricted(&data, Trust::Untrusted, &[], &[]) {
                    restricted += 1;
                    drive(&mut page);
                }
                for profile in [DecodeProfile::Standard, DecodeProfile::Bundled] {
                    attempts += 1;
                    accepted += usize::from(exercise(&data, profile));
                }
            }
            data[i] = original;
        }
    }
    assert!(accepted > 100);
    assert!(restricted > 100);
    eprintln!("{restricted} opened with restricted trust");
    eprintln!("{accepted} opened in {attempts} mutations");
}
