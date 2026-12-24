use super::{ColorSpace, Encoding, ImageData};
use crate::{Error, Result};

const TRUNCATED: Error = Error::InvalidImage("the JPEG header is cut off");

/// Reads the size and the colors from the frame header. The file itself goes to the PDF.
pub(super) fn read(file: &[u8]) -> Result<ImageData> {
    let mut rest = file.get(2..).ok_or(TRUNCATED)?;
    loop {
        let [0xFF, marker, after @ ..] = rest else {
            return Err(TRUNCATED);
        };
        match marker {
            // A marker can have more than one leading 0xFF.
            0xFF => rest = rest.get(1..).ok_or(TRUNCATED)?,
            // Markers without a length.
            0x01 | 0xD0..=0xD7 => rest = after,
            // Frame headers. C4, C8 and CC are other tables in the same range.
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return frame(after, file);
            }
            0xD9 | 0xDA => return Err(Error::InvalidImage("the JPEG has no frame header")),
            _ => {
                let [high, low, ..] = after else {
                    return Err(TRUNCATED);
                };
                let length = usize::from(u16::from_be_bytes([*high, *low]));
                if length < 2 {
                    return Err(Error::InvalidImage("a JPEG segment has no length"));
                }
                rest = after.get(length..).ok_or(TRUNCATED)?;
            }
        }
    }
}

fn frame(segment: &[u8], file: &[u8]) -> Result<ImageData> {
    let [_, _, bits, h1, h2, w1, w2, channels, ..] = segment else {
        return Err(TRUNCATED);
    };
    let width = u32::from(u16::from_be_bytes([*w1, *w2]));
    let height = u32::from(u16::from_be_bytes([*h1, *h2]));
    if width == 0 || height == 0 {
        return Err(Error::InvalidImage("the image is empty"));
    }
    if *bits != 8 {
        return Err(Error::InvalidImage(
            "only JPEG files with 8 bits are supported",
        ));
    }
    let color = match channels {
        1 => ColorSpace::Gray,
        3 => ColorSpace::Rgb,
        4 => ColorSpace::Cmyk,
        _ => return Err(Error::InvalidImage("unknown number of JPEG channels")),
    };
    Ok(ImageData {
        width,
        height,
        bits: *bits,
        color,
        encoding: Encoding::Jpeg,
        color_key: None,
        data: file.to_vec(),
        alpha: None,
    })
}
