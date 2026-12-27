#![forbid(unsafe_code)]
#![allow(non_snake_case)]
use loom_runtime::display::{MaskKind, MaskOperand};
use loom_runtime::model::Frame;

fn geometry(mode: Option<&str>, scale: Option<f64>, width: usize, height: usize) -> Option<Frame> {
    MaskOperand::Image {
        name: "image".into(),
        slice: mode.map(Into::into),
        asset_scale: scale,
        fallback: None,
    }
    .slice_center(width, height)
}

#[test]
fn testTheCapsKeepTheirSizeAndOnePointBetweenThemStretches() {
    let slice = |mode| geometry(Some(mode), Some(2.), 40, 20).unwrap();
    let r = slice("slice 2 4 3 5");
    for (actual, expected) in [
        (r.x * 20., 4.49),
        (r.width * 20., 10.02),
        (r.y * 10., 2.49),
        (r.height * 10., 4.02),
    ] {
        assert!((actual - expected).abs() < 1e-9);
    }
    assert_eq!(r, slice("slice\t2, 4,3\n5"));
    assert_eq!(slice("slice 0 4 0 5").height, 1.);
    assert_eq!(
        slice("slice 0 0 0 0"),
        Frame {
            x: 0.,
            y: 0.,
            width: 1.,
            height: 1.
        }
    );
}

#[test]
fn testTheCapsMustLeaveOnePointOfThePicture() {
    for (mode, scale, w, h, valid) in [
        ("slice 0 10 0 9", 2., 40, 20, true),
        ("slice 0 10 0 9.5", 2., 40, 20, false),
        ("slice 4 0 5 0", 2., 40, 20, true),
        ("slice 5 0 5 0", 2., 40, 20, false),
        ("slice 2 4 3 5", 4., 40, 20, false),
        ("slice 2 4 3 5", 2., 0, 20, false),
        ("slice 2 4 3 5", 2., 40, 0, false),
    ] {
        assert_eq!(geometry(Some(mode), Some(scale), w, h).is_some(), valid);
    }
}

#[test]
fn testAMaskWithoutFourWholeCapsIsNotSliced() {
    assert!(geometry(None, Some(2.), 40, 20).is_none());
    for mode in [
        "",
        "slice",
        "slice 2",
        "slice 2 4",
        "slice 2 4 3",
        "slice 2 4 3 5 6",
        "slice 2 4 3 x",
        "slice 2 4 -3 5",
        "slice 2 4 3 nan",
        "slice 2 4 3 inf",
        "nine 2 4 3 5",
        "slice2 4 3 5",
    ] {
        assert!(geometry(Some(mode), Some(2.), 40, 20).is_none(), "{mode}");
    }
}

#[test]
fn testTheScaleOfThePictureMustBeAPositiveNumber() {
    use loom_runtime::{
        binary::DecodeProfile,
        document::decode,
        model::{SlotId, Trust},
        session::{Event, Input, Session},
    };
    let bytes: Vec<_> = include_str!("fixtures/looks.txt")
        .trim()
        .as_bytes()
        .chunks_exact(2)
        .map(|s| u8::from_str_radix(std::str::from_utf8(s).unwrap(), 16).unwrap())
        .collect();
    let mut session =
        Session::open(decode(&bytes, DecodeProfile::Bundled).unwrap(), Trust::App).unwrap();
    for scale in [
        None,
        Some(Input::Null),
        Some(Input::Text("2")),
        Some(Input::Bool(true)),
        Some(Input::Int(0)),
        Some(Input::Int(-2)),
        Some(Input::Double(f64::NAN)),
        Some(Input::Double(f64::INFINITY)),
        Some(Input::Double(0.5)),
    ] {
        let valid = matches!(scale, Some(Input::Double(0.5)));
        let mut fields = vec![
            ("image", Input::Text("img")),
            ("slice", Input::Text("slice 2 4 3 5")),
        ];
        if let Some(scale) = scale {
            fields.push(("assetScale", scale));
        }
        session
            .step(&[Event::Set(SlotId(3), Input::Record(&fields))])
            .unwrap();
        let mask = MaskOperand::resolve(session.values(), session.state()[3])
            .unwrap()
            .unwrap();
        assert_eq!(mask.slice_center(40, 20).is_some(), valid);
        if valid {
            assert!(matches!(
                mask,
                MaskOperand::Image {
                    asset_scale: Some(0.5),
                    ..
                }
            ));
        }
    }
}

#[test]
fn testACircleIsCenteredAndACapsuleFillsTheView() {
    for (kind, w, h, x, y, width, height, radius) in [
        (MaskKind::Circle, 40., 20., 10., 0., 20., 20., 10.),
        (MaskKind::Circle, 10., 25., 0., 7.5, 10., 10., 5.),
        (MaskKind::Capsule, 40., 20., 0., 0., 40., 20., 10.),
        (MaskKind::Circle, 0., 0., 0., 0., 0., 0., 0.),
    ] {
        let shell = kind
            .shell(Frame {
                x: 0.,
                y: 0.,
                width: w,
                height: h,
            })
            .unwrap();
        assert_eq!(
            shell.frame,
            Frame {
                x,
                y,
                width,
                height
            }
        );
        assert_eq!(shell.radii, [radius; 4]);
    }
}
