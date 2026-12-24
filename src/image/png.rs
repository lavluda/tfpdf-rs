use super::{ColorSpace, Encoding, ImageData};
use crate::{Error, Result};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::io::{Read, Write};

pub(super) const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

const TRUNCATED: Error = Error::InvalidImage("the PNG is cut off");

/// Bytes of all unpacked rows. A page of A4 with 600 dots per inch and alpha needs 140 MB.
const MAX_SIZE: usize = 256 * 1024 * 1024;
/// Bytes of one row, which is in memory three times: four million pixels with alpha.
const MAX_ROW: usize = 16 * 1024 * 1024;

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
    let color_key = match &chunks.transparency {
        Some(content) => header.color_key(content)?,
        None => None,
    };
    let (data, alpha) = match header.kind {
        Kind::GrayAlpha => split_alpha(&header, &chunks.data, 1)?,
        Kind::RgbAlpha => split_alpha(&header, &chunks.data, 3)?,
        _ => {
            header.rows(&chunks.data, |_| Ok(()))?;
            (chunks.data, None)
        }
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

    /// Unpacks one row after the other, so that damaged data fails here and not in the viewer.
    fn rows(&self, data: &[u8], mut take: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        const DAMAGED: Error = Error::InvalidImage("the PNG data is damaged");
        let length = self.row_length()?;
        let height = usize::try_from(self.height).map_err(|_| DAMAGED)?;
        if length
            .checked_mul(height)
            .is_none_or(|size| size > MAX_SIZE)
        {
            return Err(Error::InvalidImage("the image is too large"));
        }
        if length > MAX_ROW {
            return Err(Error::InvalidImage("the image is too wide"));
        }
        let mut row = vec![0; length];
        let mut rows = ZlibDecoder::new(data);
        for _ in 0..height {
            rows.read_exact(&mut row).map_err(|_| DAMAGED)?;
            if row.first().is_none_or(|filter| *filter > 4) {
                return Err(DAMAGED);
            }
            take(&row)?;
        }
        // Reading to the end also checks the sum.
        match rows.read(&mut [0]) {
            Ok(0) => Ok(()),
            _ => Err(DAMAGED),
        }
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
fn split_alpha(header: &Header, data: &[u8], colors: usize) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let encoder = || ZlibEncoder::new(Vec::new(), Compression::default());
    let (mut color, mut alpha) = (encoder(), encoder());
    let (mut color_row, mut alpha_row) = (Vec::new(), Vec::new());
    header.rows(data, |row| {
        let (filter, pixels) = row.split_at(1);
        color_row.clear();
        alpha_row.clear();
        color_row.extend_from_slice(filter);
        alpha_row.extend_from_slice(filter);
        for pixel in pixels.chunks_exact(colors + 1) {
            let (channels, opacity) = pixel.split_at(colors);
            color_row.extend_from_slice(channels);
            alpha_row.extend_from_slice(opacity);
        }
        color.write_all(&color_row)?;
        Ok(alpha.write_all(&alpha_row)?)
    })?;
    Ok((color.finish()?, Some(alpha.finish()?)))
}
