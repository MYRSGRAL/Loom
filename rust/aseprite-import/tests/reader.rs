#![forbid(unsafe_code)]

use loom_aseprite_import::{Layout, parse};

const ABCD: &[u8] = include_bytes!("../../../Tests/Fixtures/aseprite/abcd.aseprite");
const TAGS: &[u8] = include_bytes!("../../../Tests/Fixtures/aseprite/tags3.aseprite");

#[test]
fn real_indexed_and_animated_files() {
    let d = parse(ABCD).unwrap();
    assert_eq!((d.width(), d.height(), d.depth()), (32, 32, 8));
    assert_eq!(d.layers().len(), 4);
    let s = d.make_sprite_sheet("abcd", Layout::default()).unwrap();
    assert_eq!(s.palette.len(), 5);
    assert_eq!(s.indices.len(), 1024);
    assert_eq!(s.clips[0].fps, 0.0);
    let d = parse(TAGS).unwrap();
    assert_eq!(d.frames().len(), 12);
    let s = d.make_sprite_sheet("tags", Layout::default()).unwrap();
    assert_eq!((s.width, s.height, s.columns), (12, 16, 3));
    assert_eq!(s.clips[0].frames, [0, 1, 2, 3]);
    assert_eq!(s.clips[1].frames, [7, 6, 5, 4]);
    assert_eq!(s.clips[2].frames, [8, 9, 10, 11, 10, 9]);
    assert_eq!(s.clips[2].fps, 10.0);
}

#[test]
fn sizes_are_checked_before_allocation() {
    for end in 0..ABCD.len() {
        assert!(parse(&ABCD[..end]).is_err());
    }
    let mut file = TAGS.to_vec();
    file[8..10].copy_from_slice(&4097u16.to_le_bytes());
    assert_eq!(
        parse(&file).unwrap_err(),
        "aseprite canvas is 4097 by 4, limit 4096"
    );
    file[8..10].copy_from_slice(&4096u16.to_le_bytes());
    file[10..12].copy_from_slice(&4096u16.to_le_bytes());
    let doc = parse(&file).unwrap();
    assert_eq!(
        doc.compose_frames(|_, _| panic!()).unwrap_err(),
        "aseprite frames composite to more than 256 MB"
    );
    assert!(doc.make_sprite_sheet("x", Layout::default()).is_err());
    let doc = parse(TAGS).unwrap();
    for layout in [
        Layout {
            columns: Some(0),
            ..Layout::default()
        },
        Layout {
            spacing: usize::MAX,
            ..Layout::default()
        },
        Layout {
            margin: usize::MAX,
            ..Layout::default()
        },
    ] {
        assert!(doc.make_sprite_sheet("x", layout).is_err());
    }
}
