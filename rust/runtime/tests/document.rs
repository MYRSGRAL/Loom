#![forbid(unsafe_code)]
use loom_runtime::{binary::DecodeProfile, document::decode, model::Value};

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn swift_documents_and_truncated_tables() {
    let cases = [
        (
            "4c4f4f4d0400030001610162000000000003030001000005010003000100000502000000000200010200000700",
            3,
            0,
        ),
        (
            "4c4f4f4d0600040001780161016201020203000101080003020200010301000302090101000103000100010000000000070000",
            1,
            1,
        ),
        (
            "4c4f4f4d0a000200017800000101030200010801000003000609120b0701000003060607090101000103000100010000000000070000",
            1,
            1,
        ),
    ];
    for (hex, nodes, expressions) in cases {
        let input = bytes(hex);
        let d = decode(&input, DecodeProfile::Standard).unwrap();
        assert_eq!(d.tree.nodes.len(), nodes);
        assert_eq!(d.program.expressions.len(), expressions);
        for length in 0..input.len() {
            assert!(
                decode(&input[..length], DecodeProfile::Standard).is_err(),
                "{length} of {hex}"
            );
        }
        if input[4] >= 7 {
            let mut explicit = input.clone();
            explicit.push(0);
            assert!(decode(&explicit, DecodeProfile::Standard).is_ok());
        }
        let mut extra = input;
        extra.push(1);
        assert!(decode(&extra, DecodeProfile::Standard).is_err());
    }
}

#[test]
fn shaped_record_shares_keys_and_preserves_typed_fields() {
    let input = bytes(
        "4c4f4f4d0600040001780161016201020203000101080003020200010301000302090101000103000100010000000000070000",
    );
    let d = decode(&input, DecodeProfile::Bundled).unwrap();
    let Value::Record(record) = d.slots[0].initial else {
        panic!()
    };
    let (keys, values) = d.constants.record(record).unwrap();
    assert_eq!(
        keys.iter()
            .map(|id| d.constants.string(*id).unwrap())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(values, &[Value::Int(1), Value::Bool(true)]);
}

#[test]
fn swift_embedded_pictures_share_node_and_coordinate_limits() {
    use loom_runtime::document::{VectorLimits, decode_with_vector_limits};
    let data = bytes(
        "4c4f4f4d050001000000000000031d000170000300001d00017000030200000000020001020000070002000000c0410000804100000000000000000000c0410000804105000400010104060000803f000000400000a0400000c040000010410000000000000000000100000000803f0000040001000000ff0000803f0000000080410000c0410000000000000000000080410000c041050004000101040600000040000040400000a0400000c040000010410000000000000000000100000000803f0000040001000000ff0000803f00",
    );
    let doc = decode(&data, DecodeProfile::Bundled).unwrap();
    let pictures = doc.vectors();
    assert_eq!(pictures.len(), 2);
    assert_eq!((pictures[0].width, pictures[0].height), (24.0, 16.0));
    assert_eq!((pictures[1].width, pictures[1].height), (16.0, 24.0));
    let mut limits = VectorLimits::UNTRUSTED;
    limits.max_nodes = pictures
        .iter()
        .map(|v| v.nodes.len() + v.clip_nodes.len())
        .sum();
    limits.max_points = pictures.iter().map(|v| v.point_count()).sum();
    assert!(decode_with_vector_limits(&data, DecodeProfile::Standard, limits).is_ok());
    for bound in [
        VectorLimits {
            max_nodes: limits.max_nodes - 1,
            ..limits
        },
        VectorLimits {
            max_points: limits.max_points - 1,
            ..limits
        },
    ] {
        assert_eq!(
            decode_with_vector_limits(&data, DecodeProfile::Standard, bound)
                .unwrap_err()
                .message,
            "vectors over limit"
        );
    }
    for end in 0..data.len() {
        assert!(decode(&data[..end], DecodeProfile::Standard).is_err());
    }
}
