use flate2::Compression;
use flate2::read::{DeflateDecoder, ZlibDecoder};
use flate2::write::ZlibEncoder;
use std::io::{self, Read, Write};

pub(crate) fn compress(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    encoder.finish()
}

/// Fails when the data is damaged, or longer than `limit` (`FileTooLarge`). `plain` then holds what
/// was unpacked before.
pub(crate) fn inflate(data: &[u8], limit: usize, plain: &mut Vec<u8>) -> io::Result<()> {
    read_all(ZlibDecoder::new(data), limit, plain)
}

/// Like `inflate`, but keeps what comes before damaged data, and reads data with a wrong header.
pub(crate) fn salvage(data: &[u8], limit: usize, plain: &mut Vec<u8>) -> io::Result<()> {
    let mut result = read_all(ZlibDecoder::new(data), limit, plain);
    if result.is_err() && plain.is_empty() {
        let raw = data.get(2..).unwrap_or_default();
        result = read_all(DeflateDecoder::new(raw), limit, plain);
    }
    match result {
        Err(error) if error.kind() == io::ErrorKind::FileTooLarge => Err(error),
        _ => Ok(()),
    }
}

fn read_all(decoder: impl Read, limit: usize, plain: &mut Vec<u8>) -> io::Result<()> {
    let most = u64::try_from(limit).unwrap_or(u64::MAX);
    decoder.take(most.saturating_add(1)).read_to_end(plain)?;
    if plain.len() > limit {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(())
}
