use super::{ColorSpace, Encoding, ImageData};
use crate::deflate::{compress, inflate};
use crate::{Error, Result};

pub(super) const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

const TRUNCATED: Error = Error::InvalidImage("the PNG is cut off");

struct Header {
    width: u32,
    height: u32,
    bits: u8,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gray,
    Rgb,
    Palette,
    GrayAlpha,
    RgbAlpha,
}

/// Contents of the chunks that a PDF needs.
#[derive(Default)]
struct Chunks {
    palette: Vec<u8>,
    transparency: Option<Vec<u8>>,
    data: Vec<u8>,
}

/// A PDF accepts the compressed rows of a PNG as they are, so only images with alpha are repacked.
pub(super) fn read(file: &[u8]) -> Result<ImageData> {
    let mut rest = file.get(SIGNATURE.len()..).ok_or(TRUNCATED)?;
    let header = match next_chunk(&mut rest)? {
        (b"IHDR", content) => Header::read(content)?,
        _ => return Err(Error::InvalidImage("the PNG has no header")),
    };
    let chunks = Chunks::read(rest)?;
    let rows = header.rows(&chunks.data)?;
    let color_key = match &chunks.transparency {
        Some(content) => header.color_key(content)?,
        None => None,
    };
    let (data, alpha) = match header.kind {
        Kind::GrayAlpha => split_alpha(&rows, header.row_length()?, 1)?,
        Kind::RgbAlpha => split_alpha(&rows, header.row_length()?, 3)?,
        _ => (chunks.data, None),
    };
    let color = match header.kind {
        Kind::Gray | Kind::GrayAlpha => ColorSpace::Gray,
        Kind::Rgb | Kind::RgbAlpha => ColorSpace::Rgb,
        Kind::Palette => palette(chunks.palette)?,
    };
    Ok(ImageData {
        width: header.width,
        height: header.height,
        bits: header.bits,
        color,
        encoding: Encoding::Png,
        color_key,
        data,
        alpha,
    })
}

fn next_chunk<'a>(rest: &mut &'a [u8]) -> Result<(&'a [u8; 4], &'a [u8])> {
    let (length, after) = rest.split_first_chunk::<4>().ok_or(TRUNCATED)?;
    let (name, after) = after.split_first_chunk::<4>().ok_or(TRUNCATED)?;
    let length = usize::try_from(u32::from_be_bytes(*length)).map_err(|_| TRUNCATED)?;
    let (content, after) = after.split_at_checked(length).ok_or(TRUNCATED)?;
    // Four bytes of checksum. The compressed data has its own.
    *rest = after.get(4..).ok_or(TRUNCATED)?;
    Ok((name, content))
}

impl Chunks {
    fn read(mut rest: &[u8]) -> Result<Self> {
        let mut chunks = Self::default();
        loop {
            match next_chunk(&mut rest)? {
                (b"PLTE", content) => chunks.palette = content.to_vec(),
                (b"tRNS", content) => chunks.transparency = Some(content.to_vec()),
                (b"IDAT", content) => chunks.data.extend_from_slice(content),
                (b"IEND", _) => return Ok(chunks),
                _ => {}
            }
        }
    }
}

impl Header {
    fn read(content: &[u8]) -> Result<Self> {
        let [
            w1,
            w2,
            w3,
            w4,
            h1,
            h2,
            h3,
            h4,
            bits,
            color,
            compression,
            filter,
            interlace,
        ] = *content
        else {
            return Err(Error::InvalidImage("the PNG header has a wrong length"));
        };
        let kind = match (color, bits) {
            (_, 16) => {
                return Err(Error::InvalidImage(
                    "PNG files with 16 bits are not supported",
                ));
            }
            (0, 1 | 2 | 4 | 8) => Kind::Gray,
            (2, 8) => Kind::Rgb,
            (3, 1 | 2 | 4 | 8) => Kind::Palette,
            (4, 8) => Kind::GrayAlpha,
            (6, 8) => Kind::RgbAlpha,
            _ => return Err(Error::InvalidImage("unknown PNG color type")),
        };
        if (compression, filter) != (0, 0) {
            return Err(Error::InvalidImage("unknown PNG compression or filter"));
        }
        if interlace != 0 {
            return Err(Error::InvalidImage(
                "interlaced PNG files are not supported",
            ));
        }
        let header = Self {
            width: u32::from_be_bytes([w1, w2, w3, w4]),
            height: u32::from_be_bytes([h1, h2, h3, h4]),
            bits,
            kind,
        };
        if header.width == 0 || header.height == 0 {
            return Err(Error::InvalidImage("the image is empty"));
        }
        Ok(header)
    }

    /// Length of a row in bytes, with its filter byte.
    fn row_length(&self) -> Result<usize> {
        let channels = match self.kind {
            Kind::Gray | Kind::Palette => 1,
            Kind::GrayAlpha => 2,
            Kind::Rgb => 3,
            Kind::RgbAlpha => 4,
        };
        let bits = u64::from(self.width) * channels * u64::from(self.bits);
        usize::try_from(bits.div_ceil(8) + 1).map_err(|_| Error::InvalidImage("too wide"))
    }

    /// Unpacks the rows, so that damaged data fails here and not in the viewer.
    fn rows(&self, data: &[u8]) -> Result<Vec<u8>> {
        const DAMAGED: Error = Error::InvalidImage("the PNG data is damaged");
        let row = self.row_length()?;
        let length = u64::try_from(row)
            .ok()
            .and_then(|row| row.checked_mul(u64::from(self.height)))
            .ok_or(DAMAGED)?;
        let rows = inflate(data, length).map_err(|_| DAMAGED)?;
        let complete = u64::try_from(rows.len()).is_ok_and(|found| found == length);
        if !complete || rows.iter().step_by(row).any(|filter| *filter > 4) {
            return Err(DAMAGED);
        }
        Ok(rows)
    }

    fn color_key(&self, content: &[u8]) -> Result<Option<Vec<u8>>> {
        const SHORT: Error = Error::InvalidImage("the PNG transparency is cut off");
        // Each value has two bytes, and the first is zero up to 8 bits.
        match (self.kind, content) {
            (Kind::Gray, [_, gray, ..]) => Ok(Some(vec![*gray])),
            (Kind::Rgb, [_, red, _, green, _, blue, ..]) => Ok(Some(vec![*red, *green, *blue])),
            (Kind::Gray | Kind::Rgb, _) => Err(SHORT),
            (Kind::Palette, _) => {
                let entry = content.iter().position(|opacity| *opacity == 0);
                Ok(entry
                    .and_then(|entry| u8::try_from(entry).ok())
                    .map(|entry| vec![entry]))
            }
            (Kind::GrayAlpha | Kind::RgbAlpha, _) => Ok(None),
        }
    }
}

fn palette(colors: Vec<u8>) -> Result<ColorSpace> {
    if colors.is_empty() || colors.len() > 256 * 3 || !colors.len().is_multiple_of(3) {
        return Err(Error::InvalidImage("the PNG palette is missing or damaged"));
    }
    Ok(ColorSpace::Indexed(colors))
}

/// PNG filters work on each channel alone, so the filtered bytes can be separated without decoding.
fn split_alpha(rows: &[u8], row: usize, colors: usize) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let mut color = Vec::with_capacity(rows.len());
    let mut alpha = Vec::with_capacity(rows.len() / (colors + 1));
    for row in rows.chunks_exact(row) {
        let (filter, pixels) = row.split_at(1);
        color.extend_from_slice(filter);
        alpha.extend_from_slice(filter);
        for pixel in pixels.chunks_exact(colors + 1) {
            let (channels, opacity) = pixel.split_at(colors);
            color.extend_from_slice(channels);
            alpha.extend_from_slice(opacity);
        }
    }
    Ok((compress(&color)?, Some(compress(&alpha)?)))
}
