use super::*;
use loom_render::{
    bindings::{Content, Instance, Prepared},
    vector::{VectorDrawing, VectorLimits, VectorPicture},
};

#[test]
#[ignore = "requires Swift vector captures from proof/vectors"]
fn swift_vectors_match_rust() {
    let _guard = media::tests::exclusive();
    let dir = PathBuf::from(std::env::var_os("LOOM_SWIFT_RENDER_SHOTS").unwrap());
    let frame = Frame {
        x: 8.,
        y: 6.,
        width: 80.,
        height: 60.,
    };
    let full = Frame {
        x: 0.,
        y: 0.,
        width: 96.,
        height: 72.,
    };
    let mut display = Display::default();
    let current = [51. / 255., 153. / 255., 68. / 255., 1.];
    display.layers.push(DisplayLayer {
        element: 0,
        instance: 0,
        clip: full,
        frame: full,
        opacity: 1.,
        ops: 0,
    });
    display.ops.push(Op::Fill {
        frame: full,
        color: [38. / 255., 51. / 255., 68. / 255., 1.],
        radius: 0.,
        ellipse: false,
    });
    display.ops.push(Op::Vector {
        frame,
        picture: 0,
        color: current,
        tint: None,
    });
    let instances = [Instance {
        content: Content::Vector {
            picture: 0,
            drawing: 0,
        },
        ..Default::default()
    }];
    let mut differences = Vec::new();
    for scale in [1., 1.5, 2.] {
        let mut capture = Capture::open(96., 72., scale).unwrap();
        for index in 0..12 {
            let bytes = std::fs::read(dir.join(format!("vector-{index}.bin"))).unwrap();
            let vector = VectorPicture::decode(&bytes, &VectorLimits::APP).unwrap();
            let drawing = VectorDrawing::new(&vector, frame, current, None, Trust::App).unwrap();
            let prepared = Prepared {
                instances: &instances,
                drawings: &[drawing.list()],
                ..Default::default()
            };
            let input = RuntimeFrame {
                display: &display,
                resources: &prepared,
            };
            let revision = Revision {
                session: index + 1,
                display: 0,
                resources: 0,
            };
            let candidate = capture.render(revision, input).unwrap().unwrap();
            let name = format!("vectors-{index}-{scale}.png");
            let expected = image::open(dir.join(&name)).unwrap().into_rgba8();
            assert_eq!(candidate.dimensions(), expected.dimensions());
            let different = candidate
                .pixels()
                .zip(expected.pixels())
                .filter(|(a, b)| a != b)
                .count();
            if different != 0 {
                differences.push((name, different));
            }
        }
    }
    assert!(differences.is_empty(), "{differences:?}");
}
