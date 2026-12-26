#![forbid(unsafe_code)]

use loom_gltf::{Error, Options, encoded_payload, read_buffers};
use loom_model_payload::{Limits, decode};

const TRIANGLE: &[u8] = br#"{
    "asset":{"version":"2.0"},
    "buffers":[{"uri":"xyz","byteLength":36}],
    "bufferViews":[{"buffer":0,"byteLength":36}],
    "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}],
    "meshes":[{"primitives":[{"attributes":{"POSITION":0}},{"attributes":{"POSITION":0}}]}],
    "nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0
}"#;

fn positions(first: f32) -> Vec<u8> {
    [first, -0.0, f32::from_bits(1), 1., 0., -0., 0., 1., 0.]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect()
}

fn options() -> Options {
    Options {
        components: 9,
        ..Limits::UNTRUSTED.into()
    }
}

#[test]
fn packed_accessor_debits_once_without_sharing_edits() {
    let resolver = |_: &str| Some(positions(-0.0));
    let mut store = read_buffers(TRIANGLE, options(), Some(&resolver)).unwrap();
    let mut first = store.editable(0, &["VEC3"], "x").unwrap();
    first.fill(2.);
    let second = store.editable(0, &["VEC3"], "x").unwrap();
    assert_eq!(second[0].to_bits(), (-0.0f32).to_bits());
    let shared = store.floats(0, &["VEC3"], "x").unwrap();
    assert_eq!(shared[0].to_bits(), second[0].to_bits());
    assert_eq!(shared[2].to_bits(), 1);
    assert!(store.editable(0, &["VEC2"], "x").is_err());
    let mut small = options();
    small.components -= 1;
    assert!(matches!(
        encoded_payload(TRIANGLE, small, Some(&resolver)),
        Err(Error::LimitExceeded(_))
    ));
}

#[test]
fn identity_preserves_subnormal_bits_and_adds_positive_zero() {
    let resolver = |_: &str| Some(positions(-0.0));
    let bytes = encoded_payload(TRIANGLE, options(), Some(&resolver)).unwrap();
    let model = decode(&bytes, Limits::UNTRUSTED).unwrap();
    assert_eq!(model.meshes().len(), 2);
    for mesh in model.meshes() {
        assert_eq!(
            mesh.positions
                .floats()
                .map(f32::to_bits)
                .collect::<Vec<_>>(),
            [0, 0, 1, 1f32.to_bits(), 0, 0, 0, 1f32.to_bits(), 0]
        );
    }
    let mut exact = options();
    exact.limits.payload_bytes = bytes.len();
    exact.limits.vertices = 6;
    exact.limits.triangles = 2;
    exact.limits.meshes = 2;
    assert_eq!(
        encoded_payload(TRIANGLE, exact, Some(&resolver)).unwrap(),
        bytes
    );
    for adjust in [
        |l: &mut Limits| l.payload_bytes -= 1,
        |l: &mut Limits| l.vertices -= 1,
        |l: &mut Limits| l.triangles -= 1,
        |l: &mut Limits| l.meshes -= 1,
    ] {
        let mut small = exact;
        adjust(&mut small.limits);
        assert!(matches!(
            encoded_payload(TRIANGLE, small, Some(&resolver)),
            Err(Error::LimitExceeded(_))
        ));
    }
}

#[test]
fn packed_position_bounds_and_nonfinite_precedence() {
    let run = |x| encoded_payload(TRIANGLE, options(), Some(&|_| Some(positions(x))));
    for sign in [1., -1.] {
        assert!(run(sign * 1e9).is_ok());
        assert!(matches!(
            run(sign * f32::from_bits(1e9f32.to_bits() + 1)),
            Err(Error::LimitExceeded(_))
        ));
        assert!(matches!(
            run(sign * f32::INFINITY),
            Err(Error::Malformed(_))
        ));
        assert!(matches!(run(sign * f32::NAN), Err(Error::Malformed(_))));
    }
}

#[test]
fn resolved_buffers_fit_the_remaining_budget_before_copying() {
    use loom_gltf::encoded_payload_with_budget;
    let mut opts = options();
    opts.buffer_bytes = 36;
    let expected = encoded_payload(TRIANGLE, opts, Some(&|_| Some(positions(0.)))).unwrap();
    let actual = encoded_payload_with_budget(TRIANGLE, opts, &|name, room| {
        assert_eq!((name, room), ("xyz", 36));
        Ok(Some(positions(0.)))
    })
    .unwrap();
    assert_eq!(actual, expected);
    let large = encoded_payload_with_budget(TRIANGLE, opts, &|_, room| {
        Err(Error::LimitExceeded(format!(
            "external resource is larger than {room} bytes"
        )))
    });
    assert_eq!(
        large.unwrap_err(),
        Error::LimitExceeded("external resource is larger than 36 bytes".into())
    );
}
