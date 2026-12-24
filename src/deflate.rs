use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::io::{self, Read, Write};

pub(crate) fn compress(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    encoder.finish()
}

/// Fails when the data is damaged or longer than `limit`.
pub(crate) fn inflate(data: &[u8], limit: u64) -> io::Result<Vec<u8>> {
    let mut plain = Vec::new();
    ZlibDecoder::new(data)
        .take(limit.saturating_add(1))
        .read_to_end(&mut plain)?;
    if u64::try_from(plain.len()).map_or(true, |length| length > limit) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "too much data"));
    }
    Ok(plain)
}
