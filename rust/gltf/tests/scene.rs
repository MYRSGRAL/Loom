#![forbid(unsafe_code)]
use loom_gltf::{Error, Options, encoded_payload, read_scene};
use loom_model_payload::{Limits, decode};
fn opts() -> Options {
    Limits::UNTRUSTED.into()
}

#[test]
fn children_follow_parent_order_and_only_selected_roots_are_active() {
    let json=br#"{"asset":{"version":"2.0"},"nodes":[{"name":"a/b"},{"children":[0],"extensions":{"KHR_node_visibility":{"visible":false}}},{"name":"other"}],"scenes":[{"nodes":[1]}]}"#;
    let scene = read_scene(json, opts(), None).unwrap();
    assert_eq!(scene.order, [1, 0, 2]);
    assert_eq!(scene.nodes[0].name, "a_b");
    assert!(scene.nodes[0].hidden && scene.nodes[0].active);
    assert!(!scene.nodes[2].active);
    assert!(matches!(
        read_scene(
            json,
            Options {
                node_depth: 0,
                ..opts()
            },
            None
        ),
        Err(Error::LimitExceeded(_))
    ));
}
#[test]
fn cyclic_and_shared_children_fail() {
    for nodes in [
        r#"[{"children":[1]},{"children":[0]}]"#,
        r#"[{"children":[2]},{"children":[2]},{}]"#,
        r#"[{"children":[0]}]"#,
    ] {
        let json = format!(r#"{{"asset":{{"version":"2.0"}},"nodes":{nodes}}}"#);
        assert!(matches!(
            read_scene(json.as_bytes(), opts(), None),
            Err(Error::Malformed(_))
        ));
    }
}
#[test]
fn mirrored_triangle_with_implicit_indices_and_no_material() {
    let json=br#"{"asset":{"version":"2.0"},"nodes":[{"mesh":0,"translation":[0,1,0],"scale":[-2,1,1]}],"meshes":[{"primitives":[{"attributes":{"POSITION":0}}]}],"accessors":[{"type":"VEC3","componentType":5126,"count":3,"bufferView":0}],"buffers":[{"uri":"points","byteLength":36}],"bufferViews":[{"buffer":0,"byteLength":36}]}"#;
    let points = |_: &str| {
        Some(
            [0f32, 0., 0., 1., 0., 0., 0., 1., 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect(),
        )
    };
    let bytes = encoded_payload(json, opts(), Some(&points)).unwrap();
    let model = decode(&bytes, Limits::UNTRUSTED).unwrap();
    assert_eq!(model.materials().len(), 1);
    let mesh = &model.meshes()[0];
    assert_eq!(
        mesh.positions.floats().collect::<Vec<_>>(),
        [0., 1., 0., -2., 1., 0., 0., 2., 0.]
    );
    assert_eq!(mesh.indices.integers().collect::<Vec<_>>(), [0, 2, 1]);
    let mut options = opts();
    options.limits.vertices = 2;
    assert!(matches!(
        encoded_payload(json, options, Some(&points)),
        Err(Error::LimitExceeded(_))
    ));
}
