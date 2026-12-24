mod gif;
mod jpeg;
mod png;

use crate::{Error, Result};
use std::sync::Arc;

/// A PNG, JPEG or GIF image. A clone is cheap, so read an image once and share it between documents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image(Arc<ImageData>);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ImageData {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) bits: u8,
    pub(crate) color: ColorSpace,
    pub(crate) encoding: Encoding,
    /// The one color that is transparent, one value for each channel.
    pub(crate) color_key: Option<Vec<u8>>,
    pub(crate) data: Vec<u8>,
    /// Compressed opacity, with the same filter bytes as the color data.
    pub(crate) alpha: Option<Vec<u8>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ColorSpace {
    Gray,
    Rgb,
    Cmyk,
    /// RGB bytes of the palette.
    Indexed(Vec<u8>),
}

impl ColorSpace {
    pub(crate) fn channels(&self) -> u8 {
        match self {
            Self::Gray | Self::Indexed(_) => 1,
            Self::Rgb => 3,
            Self::Cmyk => 4,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Encoding {
    /// Deflate with a PNG filter byte before each row.
    Png,
    Jpeg,
}

impl Image {
    /// Reads a PNG, JPEG or GIF file, of a GIF only the first frame. PNG files that are interlaced or have 16 bits are refused.
    pub fn from_bytes(file: &[u8]) -> Result<Self> {
        let data = if file.starts_with(png::SIGNATURE) {
            png::read(file)?
        } else if file.starts_with(&[0xFF, 0xD8]) {
            jpeg::read(file)?
        } else if file.starts_with(b"GIF8") {
            gif::read(file)?
        } else {
            return Err(Error::InvalidImage("neither PNG, JPEG nor GIF"));
        };
        Ok(Self(Arc::new(data)))
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.0.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.0.height
    }

    pub(crate) fn data(&self) -> &ImageData {
        &self.0
    }
}
