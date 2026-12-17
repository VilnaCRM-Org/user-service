use image::{Rgba, RgbaImage};
use rstest::rstest;

use super::{Mirror, Orientation, Turn};
use crate::avatar::tests::{jpeg, png, quadrants};

#[rstest]
#[case(1, Orientation::UPRIGHT)]
#[case(2, Orientation::new(Turn::None, Mirror::Horizontal))]
#[case(3, Orientation::new(Turn::Half, Mirror::None))]
#[case(4, Orientation::new(Turn::None, Mirror::Vertical))]
#[case(5, Orientation::new(Turn::Quarter, Mirror::Vertical))]
#[case(6, Orientation::new(Turn::ThreeQuarters, Mirror::None))]
#[case(7, Orientation::new(Turn::ThreeQuarters, Mirror::Vertical))]
#[case(8, Orientation::new(Turn::Quarter, Mirror::None))]
#[case(0, Orientation::UPRIGHT)]
#[case(9, Orientation::UPRIGHT)]
fn maps_the_exif_values_to_the_php_table(#[case] value: u32, #[case] expected: Orientation) {
    assert_eq!(Orientation::from_exif(value), expected);
}

#[rstest]
#[case(1, Orientation::UPRIGHT)]
#[case(3, Orientation::new(Turn::Half, Mirror::None))]
#[case(6, Orientation::new(Turn::ThreeQuarters, Mirror::None))]
#[case(8, Orientation::new(Turn::Quarter, Mirror::None))]
fn reads_the_orientation_of_a_jpeg(#[case] value: u16, #[case] expected: Orientation) {
    let upload = jpeg(&quadrants(32, 32), Some(value));

    assert_eq!(Orientation::read(&upload), expected);
}

#[rstest]
#[case::jpeg_without_exif(jpeg(&quadrants(32, 32), None))]
#[case::png_without_exif(png(&quadrants(32, 32)))]
#[case::not_an_image(b"plain text".to_vec())]
#[case::empty(vec![])]
fn reads_upright_when_there_is_no_orientation(#[case] upload: Vec<u8>) {
    assert_eq!(Orientation::read(&upload), Orientation::UPRIGHT);
}

#[rstest]
#[case::landscape_upright(1, 96, 64, (16, 0, 64))]
#[case::landscape_quarter(8, 96, 64, (16, 0, 64))]
#[case::portrait_upright(1, 64, 96, (0, 16, 64))]
#[case::portrait_three_quarters(6, 64, 96, (0, 16, 64))]
#[case::square(1, 50, 50, (0, 0, 50))]
fn cuts_the_centre_of_the_stored_pixels(
    #[case] value: u32,
    #[case] width: u32,
    #[case] height: u32,
    #[case] expected: (u32, u32, u32),
) {
    assert_eq!(
        Orientation::from_exif(value).square_in_source(width, height),
        expected
    );
}

/// The pixel at `(x, y)` carries its own coordinates, so a test can tell where it went.
fn numbered(width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        Rgba([u8::try_from(x).unwrap(), u8::try_from(y).unwrap(), 0, 255])
    })
}

#[test]
fn the_square_cut_before_the_turn_is_the_centre_of_the_upright_image_for_every_size() {
    for value in 1..=8 {
        let orientation = Orientation::from_exif(value);
        for width in 1..=9 {
            for height in 1..=9 {
                let stored = numbered(width, height);
                let (x, y, side) = orientation.square_in_source(width, height);
                let cut_then_turned = orientation
                    .apply(&image::imageops::crop_imm(&stored, x, y, side, side).to_image());

                let upright = orientation.apply(&stored);
                let left = upright.width().saturating_sub(side) / 2;
                let top = upright.height().saturating_sub(side) / 2;
                let centre = image::imageops::crop_imm(&upright, left, top, side, side).to_image();

                assert_eq!(
                    cut_then_turned, centre,
                    "orientation {value}, {width}x{height}"
                );
            }
        }
    }
}

#[rstest]
#[case::upright(1, [[0, 0], [1, 0], [0, 1], [1, 1]])]
#[case::mirrored_horizontally(2, [[1, 0], [0, 0], [1, 1], [0, 1]])]
#[case::turned_half(3, [[1, 1], [0, 1], [1, 0], [0, 0]])]
#[case::mirrored_vertically(4, [[0, 1], [1, 1], [0, 0], [1, 0]])]
#[case::transposed(5, [[0, 0], [0, 1], [1, 0], [1, 1]])]
#[case::turned_clockwise(6, [[0, 1], [0, 0], [1, 1], [1, 0]])]
#[case::transversed(7, [[1, 1], [1, 0], [0, 1], [0, 0]])]
#[case::turned_counter_clockwise(8, [[1, 0], [1, 1], [0, 0], [0, 1]])]
fn moves_the_pixels_of_a_two_by_two_image_as_exif_says(
    #[case] value: u32,
    #[case] expected: [[u8; 2]; 4],
) {
    let upright = Orientation::from_exif(value).apply(&numbered(2, 2));

    let seen = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| {
        let pixel = upright.get_pixel(x, y);
        [pixel[0], pixel[1]]
    });
    assert_eq!(seen, expected);
}
