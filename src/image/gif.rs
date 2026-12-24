use super::{ColorSpace, Encoding, ImageData};
use crate::deflate::compress;
use crate::{Error, Result};
use ::gif::{ColorOutput, DecodeOptions};

/// Reads the first frame at its own size. Its position in an animation does not count.
pub(super) fn read(file: &[u8]) -> Result<ImageData> {
    const DAMAGED: Error = Error::InvalidImage("the GIF is damaged");
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::Indexed);
    let mut decoder = options.read_info(file).map_err(|_| DAMAGED)?;
    let frame = decoder.read_next_frame().map_err(|_| DAMAGED)?;
    let frame = frame.ok_or(DAMAGED)?.clone();
    let palette = decoder.palette().map_err(|_| DAMAGED)?;

    let colors = palette.len() / 3;
    let inside = frame
        .buffer
        .iter()
        .all(|index| usize::from(*index) < colors);
    let row = usize::from(frame.width);
    if row == 0 || frame.height == 0 || !inside {
        return Err(DAMAGED);
    }
    let mut rows = Vec::with_capacity(frame.buffer.len() + usize::from(frame.height));
    for pixels in frame.buffer.chunks(row) {
        // PNG filter 0: the bytes as they are.
        rows.push(0);
        rows.extend_from_slice(pixels);
    }
    let transparent = frame
        .transparent
        .filter(|index| usize::from(*index) < colors);
    Ok(ImageData {
        width: frame.width.into(),
        height: frame.height.into(),
        bits: 8,
        color: ColorSpace::Indexed(palette.get(..colors * 3).unwrap_or(palette).to_vec()),
        encoding: Encoding::Png,
        color_key: transparent.map(|index| vec![index]),
        data: compress(&rows)?,
        alpha: None,
    })
}
