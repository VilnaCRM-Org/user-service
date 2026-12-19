//! The EXIF orientation of an upload and what it means for the crop and the rotation.

use std::io::Cursor;

use image::RgbaImage;
use image::imageops;

/// The turn that makes the stored pixels upright, counter-clockwise, as the PHP table has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

/// The mirror that follows the turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mirror {
    None,
    Horizontal,
    Vertical,
}

/// The transformation that an EXIF orientation value asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Orientation {
    turn: Turn,
    mirror: Mirror,
}

impl Orientation {
    /// The pixels are upright already.
    const UPRIGHT: Self = Self::new(Turn::None, Mirror::None);

    const fn new(turn: Turn, mirror: Mirror) -> Self {
        Self { turn, mirror }
    }

    /// The orientation that the EXIF value of the first image describes; a missing, malformed or
    /// unknown value means upright.
    pub(super) fn read(contents: &[u8]) -> Self {
        exif::Reader::new()
            .read_from_container(&mut Cursor::new(contents))
            .ok()
            .and_then(|exif| {
                exif.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                    .and_then(|field| field.value.get_uint(0))
            })
            .map_or(Self::UPRIGHT, Self::from_exif)
    }

    /// The orientation of an EXIF value; 1 and every unknown value are upright.
    const fn from_exif(value: u32) -> Self {
        match value {
            2 => Self::new(Turn::None, Mirror::Horizontal),
            3 => Self::new(Turn::Half, Mirror::None),
            4 => Self::new(Turn::None, Mirror::Vertical),
            5 => Self::new(Turn::Quarter, Mirror::Vertical),
            6 => Self::new(Turn::ThreeQuarters, Mirror::None),
            7 => Self::new(Turn::ThreeQuarters, Mirror::Vertical),
            8 => Self::new(Turn::Quarter, Mirror::None),
            _ => Self::UPRIGHT,
        }
    }

    /// Whether the turn exchanges width and height.
    const fn swaps_sides(self) -> bool {
        matches!(self.turn, Turn::Quarter | Turn::ThreeQuarters)
    }

    /// The centred square of the upright image, as `(x, y, side)` in the coordinates of the stored
    /// pixels of a `width` × `height` image.
    pub(super) fn square_in_source(self, width: u32, height: u32) -> (u32, u32, u32) {
        let side = width.min(height);
        let (upright_width, upright_height) = if self.swaps_sides() {
            (height, width)
        } else {
            (width, height)
        };
        let spare_x = upright_width.saturating_sub(side);
        let spare_y = upright_height.saturating_sub(side);
        let x = spare_x / 2;
        let y = spare_y / 2;
        let x = if self.mirror == Mirror::Horizontal {
            spare_x.saturating_sub(x)
        } else {
            x
        };
        let y = if self.mirror == Mirror::Vertical {
            spare_y.saturating_sub(y)
        } else {
            y
        };
        self.unturn((x, y, side), (width, height))
    }

    /// Moves a square `(x, y, side)` from upright coordinates back to the coordinates of the stored
    /// `(width, height)` image.
    fn unturn(self, upright: (u32, u32, u32), stored: (u32, u32)) -> (u32, u32, u32) {
        let (x, y, side) = upright;
        let (width, height) = stored;
        let beyond = |extent: u32, start: u32| extent.saturating_sub(start).saturating_sub(side);
        match self.turn {
            Turn::None => (x, y, side),
            Turn::Quarter => (beyond(width, y), x, side),
            Turn::Half => (beyond(width, x), beyond(height, y), side),
            Turn::ThreeQuarters => (y, beyond(height, x), side),
        }
    }

    /// Makes the stored pixels upright: the turn first, then the mirror.
    pub(super) fn apply(self, image: &RgbaImage) -> RgbaImage {
        let turned = match self.turn {
            Turn::None => image.clone(),
            // The turns of the table are counter-clockwise, those of `imageops` clockwise.
            Turn::Quarter => imageops::rotate270(image),
            Turn::Half => imageops::rotate180(image),
            Turn::ThreeQuarters => imageops::rotate90(image),
        };
        match self.mirror {
            Mirror::None => turned,
            Mirror::Horizontal => imageops::flip_horizontal(&turned),
            Mirror::Vertical => imageops::flip_vertical(&turned),
        }
    }
}

#[cfg(test)]
mod tests;
