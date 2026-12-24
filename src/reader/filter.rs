use super::predict::{Layout, undo_png, undo_tiff};
use crate::deflate::{inflate, salvage};
use crate::limits::Budget;
use crate::{Error, Result};
use lopdf::{Dictionary, Object, Stream};

/// More filters in a row have no use.
const MAX_FILTERS: usize = 8;

/// Work to start a filter, however short the data is.
const START: usize = 4096;
/// Work for a packed byte, because it can hold tables that take time and give no data.
const PACKED: usize = 16;

/// What happens with data that stops early or has a wrong sum.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Damage {
    Refuse,
    /// Keeps what comes before the damage.
    Keep,
}

const DAMAGED: Error = Error::InvalidSource("a stream is damaged");

/// The names of the filters, or nothing when an entry is no name. Too many are an error.
fn filters(stream: &Stream) -> Result<Option<Vec<&[u8]>>> {
    match stream.dict.get(b"Filter") {
        Err(_) => Ok(Some(Vec::new())),
        Ok(Object::Array(names)) if names.len() > MAX_FILTERS => Err(Error::LimitExceeded),
        Ok(_) => Ok(stream.filters().ok()),
    }
}

/// If all filters of a stream are known.
pub(crate) fn is_known(stream: &Stream) -> Result<bool> {
    let known: [&[u8]; 4] = [
        b"FlateDecode",
        b"LZWDecode",
        b"ASCII85Decode",
        b"ASCIIHexDecode",
    ];
    let filters = filters(stream)?;
    Ok(filters.is_some_and(|filters| filters.iter().all(|filter| known.contains(filter))))
}

/// Unpacks a stream. The result, and what lies between two filters, is at most as long as the
/// budget allows for a stream. The caller counts the memory of the result.
pub(crate) fn unpack(stream: &Stream, damage: Damage, budget: &mut Budget) -> Result<Vec<u8>> {
    let filters = filters(stream)?.ok_or(Error::InvalidSource("a stream has a wrong filter"))?;
    let limit = budget.stream();
    budget.work(stream.content.len())?;
    if filters.is_empty() {
        return if stream.content.len() > limit {
            Err(Error::LimitExceeded)
        } else {
            Ok(stream.content.clone())
        };
    }
    let parameters = stream.dict.get(b"DecodeParms").ok();
    let mut plain: Option<Vec<u8>> = None;
    for (index, filter) in filters.iter().enumerate() {
        let input = plain.as_deref().unwrap_or(stream.content.as_slice());
        let parameters = match parameters {
            Some(Object::Dictionary(entries)) => Some(entries),
            Some(Object::Array(items)) => items.get(index).and_then(|item| item.as_dict().ok()),
            _ => None,
        };
        let strict = damage == Damage::Refuse && filters.len() == 1 && parameters.is_none();
        budget.work(START)?;
        if matches!(*filter, b"FlateDecode" | b"LZWDecode") {
            budget.work(input.len().saturating_mul(PACKED))?;
        }
        let mut output = Vec::new();
        let result = match *filter {
            b"FlateDecode" if strict => inflate(input, limit, &mut output).map_err(flate_error),
            b"FlateDecode" => salvage(input, limit, &mut output).map_err(flate_error),
            b"LZWDecode" => lzw(input, parameters, limit, &mut output),
            b"ASCII85Decode" => ascii85(input, limit, &mut output),
            b"ASCIIHexDecode" => {
                let end = input.iter().position(|byte| *byte == b'>');
                let digits = input.get(..end.unwrap_or(input.len()));
                hexadecimal(digits.unwrap_or(input), &mut output)
            }
            _ => Err(Error::InvalidSource("a stream has an unknown filter")),
        };
        budget.work(output.len())?;
        result?;
        if output.len() > limit {
            return Err(Error::LimitExceeded);
        }
        if matches!(*filter, b"FlateDecode" | b"LZWDecode") {
            output = predict(output, parameters, budget)?;
        }
        output.shrink_to_fit();
        plain = Some(output);
    }
    Ok(plain.unwrap_or_default())
}

fn flate_error(error: std::io::Error) -> Error {
    match error.kind() {
        std::io::ErrorKind::FileTooLarge => Error::LimitExceeded,
        _ => DAMAGED,
    }
}

fn number(parameters: Option<&Dictionary>, key: &[u8], default: i64) -> i64 {
    let value = parameters.and_then(|entries| entries.get(key).ok());
    value
        .and_then(|value| value.as_i64().ok())
        .unwrap_or(default)
}

fn lzw(
    input: &[u8],
    parameters: Option<&Dictionary>,
    limit: usize,
    plain: &mut Vec<u8>,
) -> Result<()> {
    use weezl::{BitOrder, LzwStatus, decode::Decoder};
    let mut decoder = if number(parameters, b"EarlyChange", 1) == 0 {
        Decoder::new(BitOrder::Msb, 8)
    } else {
        Decoder::with_tiff_size_switch(BitOrder::Msb, 8)
    };
    let mut input = input;
    let mut part = vec![0; 32 * 1024];
    loop {
        let step = decoder.decode_bytes(input, &mut part);
        input = input.get(step.consumed_in..).unwrap_or_default();
        plain.extend_from_slice(part.get(..step.consumed_out).unwrap_or_default());
        if plain.len() > limit {
            return Err(Error::LimitExceeded);
        }
        // Data after an error is lost, and what came before it stays.
        if step.consumed_in + step.consumed_out == 0 || !matches!(step.status, Ok(LzwStatus::Ok)) {
            return Ok(());
        }
    }
}

fn predict(
    mut rows: Vec<u8>,
    parameters: Option<&Dictionary>,
    budget: &mut Budget,
) -> Result<Vec<u8>> {
    let predictor = number(parameters, b"Predictor", 1);
    if !matches!(predictor, 2 | 10..=15) {
        return Ok(rows);
    }
    budget.work(rows.len().saturating_mul(4))?;
    let size = |key: &[u8], default| {
        let number = usize::try_from(number(parameters, key, default));
        number.unwrap_or(0).max(1)
    };
    let layout = Layout {
        columns: size(b"Columns", 1),
        colors: size(b"Colors", 1),
        bits: size(b"BitsPerComponent", 8),
    };
    if predictor == 2 {
        undo_tiff(&mut rows, &layout)?;
        return Ok(rows);
    }
    undo_png(&rows, &layout)
}

fn ascii85(input: &[u8], limit: usize, plain: &mut Vec<u8>) -> Result<()> {
    let mut group = Vec::with_capacity(5);
    for byte in input.iter().filter(|byte| !byte.is_ascii_whitespace()) {
        match byte {
            b'z' if group.is_empty() => plain.extend([0; 4]),
            b'!'..=b'u' => group.push(byte - b'!'),
            _ => break,
        }
        if group.len() == 5 {
            plain.extend(ascii85_group(&group).ok_or(DAMAGED)?);
            group.clear();
        }
        if plain.len() > limit {
            return Err(Error::LimitExceeded);
        }
    }
    let count = group.len();
    if count > 0 {
        group.resize(5, 84);
        let bytes = ascii85_group(&group).ok_or(DAMAGED)?;
        plain.extend(bytes.iter().take(count - 1));
    }
    Ok(())
}

fn ascii85_group(digits: &[u8]) -> Option<[u8; 4]> {
    let value = digits.iter().try_fold(0_u32, |value, digit| {
        value.checked_mul(85)?.checked_add(u32::from(*digit))
    });
    value.map(u32::to_be_bytes)
}

/// A missing last digit is 0.
pub(super) fn hexadecimal(text: &[u8], plain: &mut Vec<u8>) -> Result<()> {
    let mut first: Option<u8> = None;
    for byte in text.iter().filter(|byte| !byte.is_ascii_whitespace()) {
        let digit = char::from(*byte).to_digit(16);
        let digit = digit.and_then(|digit| u8::try_from(digit).ok());
        let digit = digit.ok_or(DAMAGED)?;
        match first.take() {
            Some(first) => plain.push(first << 4 | digit),
            None => first = Some(digit),
        }
    }
    plain.extend(first.map(|digit| digit << 4));
    Ok(())
}
