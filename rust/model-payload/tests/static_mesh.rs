#![forbid(unsafe_code)]

use loom_model_payload::{Error, Limits, decode};

fn fixture() -> Vec<u8> {
    let header = [0x334d4754, 1, 1, 1, 1];
    let material = [0, 0, 0, 0x3f800000, 0, 0, 0, 3, 1];
    let texture = [1, 1, 0xaabbccdd];
    let mesh = [1, 1, 0, 0, 0x80000000, 1, 0, 0, 0, 0];
    [header.as_slice(), &material, &texture, &mesh]
        .concat()
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect()
}

#[test]
fn exact_bounds_and_float_bits() {
    let bytes = fixture();
    let limits = Limits {
        materials: 1,
        textures: 1,
        meshes: 1,
        vertices: 1,
        triangles: 1,
        texture_dimension: 1,
        texture_bytes: 4,
        payload_bytes: bytes.len(),
        ..Limits::UNTRUSTED
    };
    let model = decode(&bytes, limits).unwrap();
    assert_eq!(model.encoded(), bytes);
    assert_eq!(model.textures()[0].rgba, &[0xdd, 0xcc, 0xbb, 0xaa]);
    assert_eq!(
        model.meshes()[0].positions.integers().collect::<Vec<_>>(),
        [0x80000000, 1, 0]
    );
    for below in [
        Limits {
            materials: 0,
            ..limits
        },
        Limits {
            textures: 0,
            ..limits
        },
        Limits {
            meshes: 0,
            ..limits
        },
        Limits {
            vertices: 0,
            ..limits
        },
        Limits {
            triangles: 0,
            ..limits
        },
        Limits {
            texture_dimension: 0,
            ..limits
        },
        Limits {
            texture_bytes: 3,
            ..limits
        },
        Limits {
            payload_bytes: bytes.len() - 1,
            ..limits
        },
    ] {
        assert_eq!(decode(&bytes, below).unwrap_err(), Error::LimitExceeded);
    }
}

#[test]
fn malformed_values_and_precedence() {
    let limits = Limits::STANDARD;
    let mut bytes = fixture();
    for end in 0..bytes.len() {
        assert_eq!(decode(&bytes[..end], limits).unwrap_err(), Error::Malformed);
    }
    bytes[20..24].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(decode(&bytes, limits).unwrap_err(), Error::Malformed);
    bytes[56..60].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(decode(&bytes, limits).unwrap_err(), Error::LimitExceeded);
    let mut bytes = fixture();
    bytes[84..88].copy_from_slice(&f32::INFINITY.to_le_bytes());
    assert_eq!(decode(&bytes, limits).unwrap_err(), Error::Malformed);
    let mut bytes = fixture();
    let end = bytes.len();
    bytes[end - 4..].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(decode(&bytes, limits).unwrap_err(), Error::Malformed);
}

#[test]
fn signed_budgets_retain_the_first_applicable_refusal() {
    use loom_model_payload::{SignedLimits, decode_with_signed_limits};
    let bytes = fixture();
    let normal = SignedLimits::from(Limits::STANDARD);
    let empty_bytes = SignedLimits {
        payload_bytes: -1,
        ..normal
    };
    assert_eq!(
        decode_with_signed_limits(&[], empty_bytes).unwrap_err(),
        Error::LimitExceeded
    );
    let no_joints = SignedLimits {
        joints: -1,
        ..normal
    };
    assert_eq!(
        decode_with_signed_limits(&bytes[..8], no_joints).unwrap_err(),
        Error::Malformed
    );
    assert_eq!(
        decode_with_signed_limits(&bytes, no_joints).unwrap_err(),
        Error::LimitExceeded
    );
    let no_names = SignedLimits {
        name_bytes: -1,
        ..normal
    };
    assert_eq!(
        decode_with_signed_limits(&bytes, no_names).unwrap_err(),
        Error::LimitExceeded
    );
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert_eq!(
        decode_with_signed_limits(&trailing, no_names).unwrap_err(),
        Error::Malformed
    );
    let no_file = SignedLimits {
        file_bytes: -1,
        events: -1,
        ..normal
    };
    let model = decode_with_signed_limits(&bytes, no_file).unwrap();
    assert_eq!(model.encoded(), bytes);
    assert_eq!(
        model.meshes()[0].positions.little_endian_bytes(),
        [0, 0, 0, 128, 1, 0, 0, 0, 0, 0, 0, 0]
    );
}
