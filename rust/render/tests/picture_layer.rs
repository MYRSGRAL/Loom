use loom_render::{
    Frame,
    geometry::Affine,
    picture::PictureBitmap,
    picture_layer::{CornerClip, PictureLayer},
};

fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn masks_use_alpha_and_absolute_device_coordinates() {
    let f = frame(-1., 3., 2., 1.);
    let a = Affine::IDENTITY;
    let mut layer = PictureLayer::covering(f).unwrap();
    let mut mask = layer.empty();
    let src = PictureBitmap::from_bgra(2, 1, 8, vec![3, 2, 1, 255, 8, 6, 4, 255]).unwrap();
    let alpha = PictureBitmap::from_bgra(2, 1, 8, vec![40, 0, 0, 128, 0, 0, 0, 0]).unwrap();
    layer.draw_image(&src, f, a, true, None, None).unwrap();
    mask.draw_image(&alpha, f, a, true, None, None).unwrap();
    layer.keep_alpha(&mask).unwrap();
    assert_eq!(layer.bgra(), [2, 1, 1, 128, 0, 0, 0, 0]);
    assert!(
        layer
            .keep_alpha(&PictureLayer::covering(frame(0., 0., 2., 1.)).unwrap())
            .is_err()
    );
}

#[test]
fn corner_masks_select_each_corner_at_both_device_scales() {
    let image = PictureBitmap::from_bgra(1, 1, 4, vec![255; 4]).unwrap();
    let f = frame(0., 0., 8., 8.);
    for scale in [1., 2.] {
        let place = Affine {
            a: scale,
            d: scale,
            ..Affine::IDENTITY
        };
        let side = (8. * scale) as usize;
        for corner in 0..4 {
            let clip = CornerClip {
                frame: f,
                radius: 4.,
                corners: std::array::from_fn(|i| i == corner),
            };
            let mut layer = PictureLayer::covering(place.bounds(f)).unwrap();
            let mut cut = layer.empty();
            layer
                .draw_image(&image, f, place, false, Some(0xff0000ff), Some(clip))
                .unwrap();
            cut.draw_image(&image, f, place, false, Some(0xff0000ff), None)
                .unwrap();
            cut.keep_corners(clip, place).unwrap();
            assert_eq!(layer.bgra(), cut.bgra());
            for (i, pixel) in [0, side - 1, side * (side - 1), side * side - 1]
                .into_iter()
                .enumerate()
            {
                assert_eq!(
                    &layer.bgra()[4 * pixel..4 * pixel + 4],
                    if i == corner {
                        &[0; 4]
                    } else {
                        &[0, 0, 255, 255]
                    }
                );
            }
        }
    }
}

#[test]
fn canvas_dimensions_are_checked_before_allocation() {
    assert!(PictureLayer::covering(frame(0., 0., 4097., 4096.)).is_err());
    assert!(PictureLayer::covering(frame(0.1, 0., 8192., 1.)).is_err());
    assert!(PictureLayer::covering(frame(1e9, 0., 1., 1.)).is_err());
}
