//! Protection against files on which lopdf 0.42 panics or does not end.

use crate::{Error, Result};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Reads a PDF file with lopdf.
pub(crate) fn load(file: &[u8]) -> Result<lopdf::Document> {
    check_field_widths(file)?;
    no_panic(|| lopdf::Document::load_mem(file))
}

/// Turns a panic into an error. lopdf multiplies numbers from the file without a check.
pub(crate) fn no_panic<T>(read: impl FnOnce() -> lopdf::Result<T>) -> Result<T> {
    match catch_unwind(AssertUnwindSafe(read)) {
        Ok(result) => Ok(result?),
        Err(_) => Err(Error::InvalidSource("the file is damaged")),
    }
}

/// A cross-reference stream gives the lengths of its fields in `/W`. lopdf reserves memory for any
/// length, and with three zeros it reads as many entries as the file claims.
fn check_field_widths(file: &[u8]) -> Result<()> {
    const DAMAGED: Error = Error::InvalidSource("the cross-reference stream is damaged");
    let mut start = 0;
    for (at, _) in file.windows(6).enumerate().filter(|(_, w)| *w == b"stream") {
        let dictionary = file.get(start..at).unwrap_or_default();
        start = at + 6;
        if dictionary.ends_with(b"end") {
            continue;
        }
        // Only the last object before the keyword belongs to this stream.
        let object = dictionary.windows(4).rposition(|w| w == b" obj");
        let dictionary = dictionary.get(object.unwrap_or(0)..).unwrap_or_default();
        for (at, _) in dictionary
            .windows(2)
            .enumerate()
            .filter(|(_, w)| *w == b"/W")
        {
            let value = dictionary
                .get(at + 2..)
                .unwrap_or_default()
                .trim_ascii_start();
            // Another name such as /Width.
            if value.first().is_some_and(u8::is_ascii_alphabetic) {
                continue;
            }
            let lengths = value
                .strip_prefix(b"[")
                .and_then(|value| value.split(|byte| *byte == b']').next())
                .and_then(|numbers| std::str::from_utf8(numbers).ok())
                .ok_or(DAMAGED)?;
            let lengths: Vec<u8> = lengths
                .split_ascii_whitespace()
                .map(|length| length.parse().map_err(|_| DAMAGED))
                .collect::<Result<_>>()?;
            if lengths.iter().all(|length| *length == 0) || lengths.iter().any(|l| *l > 8) {
                return Err(DAMAGED);
            }
        }
    }
    Ok(())
}
