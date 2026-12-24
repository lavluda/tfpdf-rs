use super::filter::{Damage, unpack};
use super::parser::Parser;
use crate::limits::Budget;
use crate::{Error, Result};
use lopdf::{Dictionary, Object, Stream};
use std::collections::{HashMap, HashSet};

/// Memory of an entry in the maps that hold it while the file is read.
const ENTRY: usize = 96;

const DAMAGED: Error = Error::InvalidSource("the cross-reference table is damaged");

/// Where an object is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Free,
    /// Position in the file.
    At(usize),
    /// Number of the object stream.
    In(u32),
}

#[derive(Default)]
pub(super) struct Table {
    pub(super) places: HashMap<u32, Place>,
    pub(super) trailer: Dictionary,
}

impl Table {
    /// Reads the newest table and all earlier ones that it names.
    pub(super) fn read(file: &[u8], budget: &mut Budget) -> Result<Self> {
        let mut table = Self::default();
        let mut waiting = vec![start(file).ok_or(DAMAGED)?];
        let mut seen = HashSet::new();
        while let Some(position) = waiting.pop() {
            if !seen.insert(position) {
                continue;
            }
            let trailer = table.section(file, position, budget)?;
            if let Some(position) = position_in(&trailer, b"Prev")? {
                waiting.push(position);
            }
            if seen.len() == 1 {
                table.trailer = trailer;
            }
        }
        Ok(table)
    }

    fn section(&mut self, file: &[u8], at: usize, budget: &mut Budget) -> Result<Dictionary> {
        let mut parser = Parser::new(file, at, budget);
        if !parser.accept(b"xref")? {
            let stream = cross_reference_stream(file, at, budget)?;
            self.rows(&stream, budget)?;
            return Ok(stream.dict);
        }
        let mut free = Vec::new();
        let mut number = 0_u32;
        while !parser.accept(b"trailer")? {
            // Either a row, or the first number and the count of the next rows. The count of some
            // files is wrong, so the rows themselves decide.
            let place: usize = parser.unsigned()?;
            let _generation_or_count: u32 = parser.unsigned()?;
            if parser.accept(b"n")? {
                parser.keep(ENTRY)?;
                self.places.entry(number).or_insert(Place::At(place));
            } else if parser.accept(b"f")? {
                parser.keep(ENTRY)?;
                free.push(number);
            } else {
                number = u32::try_from(place).map_err(|_| DAMAGED)?;
                continue;
            }
            number = number.checked_add(1).ok_or(DAMAGED)?;
        }
        let trailer = parser.dictionary(0)?;
        // In a file for old and new readers, the table calls an object free that only the stream
        // holds. A wrong position of the stream hides nothing else.
        if let Ok(Some(position)) = position_in(&trailer, b"XRefStm") {
            let stream = cross_reference_stream(file, position, budget);
            super::skip_damage(stream.and_then(|stream| self.rows(&stream, budget)))?;
        }
        for number in free {
            self.places.entry(number).or_insert(Place::Free);
        }
        Ok(trailer)
    }

    fn rows(&mut self, stream: &Stream, budget: &mut Budget) -> Result<()> {
        let content = unpack(stream, Damage::Keep, budget)?;
        let numbers = |key: &[u8]| -> Result<Vec<usize>> {
            let items = stream.dict.get(key)?.as_array()?.iter();
            let numbers = items.map(|item| item.as_i64().ok()?.try_into().ok());
            numbers.collect::<Option<_>>().ok_or(DAMAGED)
        };
        let widths = numbers(b"W")?;
        // Later versions of PDF may add columns.
        let [kind, place, _, ..] = *widths.as_slice() else {
            return Err(DAMAGED);
        };
        let length = widths
            .iter()
            .fold(0, |sum: usize, width| sum.saturating_add(*width));
        if kind > 8 || place > 8 || length == 0 {
            return Err(DAMAGED);
        }
        let mut rows = content.chunks_exact(length);
        let sections = if stream
            .dict
            .get(b"Index")
            .is_ok_and(|index| index.as_array().is_ok())
        {
            numbers(b"Index")?
        } else {
            vec![0, usize::MAX]
        };
        for [first, count] in sections.as_chunks::<2>().0.iter().copied() {
            for (offset, row) in rows.by_ref().take(count).enumerate() {
                budget.work(row.len())?;
                budget.keep(ENTRY)?;
                let number = first.checked_add(offset).ok_or(DAMAGED)?;
                let number = u32::try_from(number).map_err(|_| DAMAGED)?;
                let (head, tail) = row.split_at_checked(kind).unwrap_or((&[], row));
                let value = big_endian(tail.get(..place).unwrap_or_default());
                let place = match if kind == 0 { 1 } else { big_endian(head) } {
                    1 => Place::At(usize::try_from(value).map_err(|_| DAMAGED)?),
                    2 => Place::In(u32::try_from(value).map_err(|_| DAMAGED)?),
                    _ => Place::Free,
                };
                self.places.entry(number).or_insert(place);
            }
        }
        Ok(())
    }
}

/// The position in an entry of the trailer. A value that is no number is as good as no entry.
fn position_in(trailer: &Dictionary, key: &[u8]) -> Result<Option<usize>> {
    let position = trailer.get(key).and_then(Object::as_i64).ok();
    let position = position.map(usize::try_from).transpose();
    position.map_err(|_| DAMAGED)
}

fn big_endian(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0, |value, byte| value << 8 | u64::from(*byte))
}

fn start(file: &[u8]) -> Option<usize> {
    const KEYWORD: &[u8] = b"startxref";
    let tail = file.get(file.len().saturating_sub(2048)..)?;
    let at = tail
        .windows(KEYWORD.len())
        .rposition(|part| part == KEYWORD)?;
    let after = tail.get(at + KEYWORD.len()..)?.trim_ascii_start();
    let digits = after.split(|byte| !byte.is_ascii_digit()).next()?;
    std::str::from_utf8(digits).ok()?.parse().ok()
}

fn cross_reference_stream(file: &[u8], at: usize, budget: &mut Budget) -> Result<Stream> {
    let mut parser = Parser::new(file, at, budget);
    parser.header()?;
    let entries = parser.dictionary(0)?;
    let start = parser.stream_start()?.ok_or(DAMAGED)?;
    // There is no table yet that could tell where another object is.
    let length = entries.get(b"Length").and_then(Object::as_i64).ok();
    let content = super::stream_content(file, start, length, budget)?.ok_or(DAMAGED)?;
    budget.work(content.len())?;
    Ok(Stream::new(entries, content.to_vec()))
}
