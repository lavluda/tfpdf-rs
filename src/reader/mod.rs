//! Reads the objects of a PDF file within a budget. lopdf has no limits: it unpacks every object
//! stream to the end, and copies an object as often as the table names it.

mod filter;
mod parser;
mod predict;
mod xref;

pub(crate) use filter::{Damage, is_known, unpack};

use crate::limits::{Budget, Limits};
use crate::{Error, Result};
use lopdf::{Document, Object, ObjectId, Stream};
use parser::Parser;
use std::collections::{BTreeMap, HashSet};
use xref::{Place, Table};

/// Memory of an object in the tree of all objects, whose nodes are at least half full.
const OBJECT: usize = 2 * size_of::<(ObjectId, Object)>();

/// A stream whose length is not known yet.
struct Waiting {
    id: ObjectId,
    start: usize,
}

struct Reader<'a> {
    file: &'a [u8],
    pdf: Document,
    budget: Budget,
    waiting: Vec<Waiting>,
    /// Bytes of streams that may still be copied.
    copies: usize,
}

pub(crate) fn load(file: &[u8], limits: Limits) -> Result<Document> {
    let header = file.windows(5).position(|part| part == b"%PDF-");
    let header = header.ok_or(Error::InvalidSource("the file has no PDF header"))?;
    let file = file.get(header..).unwrap_or_default();
    let mut budget = Budget::new(limits);
    let table = Table::read(file, &mut budget)?;
    let version: String = file
        .iter()
        .skip(5)
        .take(3)
        .copied()
        .map(char::from)
        .collect();
    let mut pdf = Document::with_version(version);
    pdf.trailer = table.trailer;
    if pdf.trailer.has(b"Encrypt") {
        return Err(Error::InvalidSource("the file is encrypted"));
    }

    let mut reader = Reader {
        file,
        pdf,
        budget,
        waiting: Vec::new(),
        copies: file.len(),
    };
    let mut containers: BTreeMap<u32, HashSet<u32>> = BTreeMap::new();
    let mut positions = Vec::new();
    for (number, place) in table.places {
        match place {
            Place::Free => {}
            Place::At(position) => positions.push(position),
            Place::In(container) => {
                containers.entry(container).or_default().insert(number);
            }
        }
    }
    positions.sort_unstable();
    positions.dedup();
    for position in positions {
        skip_damage(reader.object(position))?;
    }
    reader.finish_streams(false)?;
    for (container, numbers) in containers {
        skip_damage(reader.object_stream(container, numbers))?;
    }
    // A length can be in an object stream.
    reader.finish_streams(true)?;
    Ok(reader.pdf)
}

/// An object that cannot be read is missing, as if the file did not have it.
fn skip_damage(result: Result<()>) -> Result<()> {
    match result {
        Err(Error::LimitExceeded) => Err(Error::LimitExceeded),
        _ => Ok(()),
    }
}

impl Reader<'_> {
    fn object(&mut self, position: usize) -> Result<()> {
        let mut parser = Parser::new(self.file, position, &mut self.budget);
        let id = parser.header()?;
        parser.keep(OBJECT)?;
        let object = parser.value()?;
        if matches!(object, Object::Dictionary(_))
            && let Some(start) = parser.stream_start()?
        {
            self.waiting.push(Waiting { id, start });
        }
        self.pdf.objects.entry(id).or_insert(object);
        Ok(())
    }

    /// Copies the content of streams. Without `last`, a stream whose length is not known yet waits.
    fn finish_streams(&mut self, last: bool) -> Result<()> {
        for stream in std::mem::take(&mut self.waiting) {
            let Some(Object::Dictionary(entries)) = self.pdf.objects.get(&stream.id) else {
                continue;
            };
            let length = entries.get(b"Length").and_then(|length| {
                let length = self.pdf.dereference(length)?.1;
                length.as_i64()
            });
            if length.is_err() && !last {
                self.waiting.push(stream);
                continue;
            }
            let content = stream_content(self.file, stream.start, length.ok(), &mut self.budget)?;
            let Some(content) = content else {
                continue;
            };
            // More than the file has means that streams lie inside each other.
            let left = self.copies.checked_sub(content.len());
            self.copies = left.ok_or(Error::LimitExceeded)?;
            if let Some(object) = self.pdf.objects.get_mut(&stream.id)
                && let Object::Dictionary(entries) = object
            {
                *object = Stream::new(std::mem::take(entries), content.to_vec()).into();
            }
        }
        Ok(())
    }

    /// Reads the objects that the table expects in this stream.
    fn object_stream(&mut self, container: u32, mut numbers: HashSet<u32>) -> Result<()> {
        let stream = self.pdf.get_object((container, 0))?.as_stream()?;
        let first = usize::try_from(stream.dict.get(b"First")?.as_i64()?)
            .map_err(|_| Error::InvalidSource("an object stream is damaged"))?;
        let content = unpack(stream, Damage::Keep, &mut self.budget)?;
        self.budget.keep(content.len())?;
        let index = content.get(..first).unwrap_or_default();
        let mut position = 0;
        while !numbers.is_empty() {
            let mut parser = Parser::new(index, position, &mut self.budget);
            let (number, offset): (u32, usize) = (parser.unsigned()?, parser.unsigned()?);
            position = parser.position;
            if numbers.remove(&number) {
                let start = first.saturating_add(offset);
                self.budget.keep(OBJECT)?;
                match Parser::new(&content, start, &mut self.budget).value() {
                    Ok(object) => drop(self.pdf.objects.entry((number, 0)).or_insert(object)),
                    Err(error) => skip_damage(Err(error))?,
                }
            }
        }
        self.budget.give_back(content.len());
        Ok(())
    }
}

/// The content of a stream. When the length is missing or wrong, the keyword `endstream` ends it.
fn stream_content<'a>(
    file: &'a [u8],
    start: usize,
    length: Option<i64>,
    budget: &mut Budget,
) -> Result<Option<&'a [u8]>> {
    const END: &[u8] = b"endstream";
    let rest = file.get(start..).unwrap_or_default();
    let length = length.and_then(|length| usize::try_from(length).ok());
    if let Some((content, after)) = length.and_then(|length| rest.split_at_checked(length)) {
        // One line end may stand before the keyword. Some programs write more.
        let after = after.get(..32).unwrap_or(after).trim_ascii_start();
        if after.starts_with(END) {
            return Ok(Some(content));
        }
    }
    let end = rest.windows(END.len()).position(|part| part == END);
    budget.work(end.unwrap_or(rest.len()))?;
    let content = end.and_then(|end| rest.get(..end)).map(|content| {
        let content = content.strip_suffix(b"\n").unwrap_or(content);
        content.strip_suffix(b"\r").unwrap_or(content)
    });
    Ok(content)
}
