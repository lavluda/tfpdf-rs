use super::filter::hexadecimal;
use crate::limits::{Budget, array_memory, dictionary_memory, text_memory};
use crate::output::string;
use crate::{Error, Result};
use lopdf::{Dictionary, Object, ObjectId, StringFormat};

const DAMAGED: Error = Error::InvalidSource("the file is damaged");

/// Arrays and dictionaries inside each other.
const MAX_DEPTH: usize = 100;

/// Reads values from a file or an object stream. All that it reads counts as work, also
/// when it fails, so many objects at the same place cannot take endless time.
pub(super) struct Parser<'a, 'b> {
    data: &'a [u8],
    pub(super) position: usize,
    budget: &'b mut Budget,
}

impl<'a, 'b> Parser<'a, 'b> {
    pub(super) fn new(data: &'a [u8], position: usize, budget: &'b mut Budget) -> Self {
        Self {
            data,
            position: position.min(data.len()),
            budget,
        }
    }

    fn rest(&self) -> &'a [u8] {
        self.data.get(self.position..).unwrap_or_default()
    }

    fn advance(&mut self, count: usize) -> Result<()> {
        self.position = self.position.saturating_add(count).min(self.data.len());
        self.budget.work(count)
    }

    /// Counts memory for something that the caller keeps.
    pub(super) fn keep(&mut self, bytes: usize) -> Result<()> {
        self.budget.keep(bytes)
    }

    /// Skips white space and comments.
    pub(super) fn skip_space(&mut self) -> Result<()> {
        loop {
            let rest = self.rest();
            let length = match rest.first() {
                Some(b'%') => rest.iter().position(|byte| matches!(byte, b'\r' | b'\n')),
                Some(byte) if is_space(*byte) => rest.iter().position(|byte| !is_space(*byte)),
                _ => return Ok(()),
            };
            self.advance(length.unwrap_or(rest.len()))?;
        }
    }

    /// Takes the text, if it comes next.
    pub(super) fn accept(&mut self, text: &[u8]) -> Result<bool> {
        self.skip_space()?;
        let found = self.rest().starts_with(text);
        if found {
            self.advance(text.len())?;
        }
        Ok(found)
    }

    /// The bytes that come next and belong to a kind.
    fn leading(&mut self, belongs: impl Fn(u8) -> bool) -> Result<&'a [u8]> {
        self.skip_space()?;
        let rest = self.rest();
        let length = rest.iter().position(|byte| !belongs(*byte));
        let word = rest.get(..length.unwrap_or(rest.len())).unwrap_or(rest);
        self.advance(word.len())?;
        Ok(word)
    }

    pub(super) fn unsigned<T: std::str::FromStr>(&mut self) -> Result<T> {
        parse(self.leading(|byte| byte.is_ascii_digit())?).ok_or(DAMAGED)
    }

    /// The number of an object, after which its value follows.
    pub(super) fn header(&mut self) -> Result<ObjectId> {
        let id = (self.unsigned()?, self.unsigned()?);
        if self.accept(b"obj")? {
            Ok(id)
        } else {
            Err(DAMAGED)
        }
    }

    pub(super) fn value(&mut self) -> Result<Object> {
        self.value_at(0)
    }

    fn value_at(&mut self, depth: usize) -> Result<Object> {
        if depth > MAX_DEPTH {
            return Err(Error::LimitExceeded);
        }
        self.skip_space()?;
        Ok(match self.rest() {
            [b'<', b'<', ..] => self.dictionary(depth)?.into(),
            [b'<', ..] => self.hexadecimal()?,
            [b'(', ..] => self.literal()?,
            [b'/', ..] => Object::Name(self.name()?),
            [b'[', ..] => {
                self.advance(1)?;
                let mut items = Vec::new();
                let mut room = 0;
                while !self.accept(b"]")? {
                    if items.len() == room {
                        // The array grows like this by itself, but the budget comes first.
                        let more = room.max(4);
                        self.keep(array_memory(more))?;
                        items.reserve_exact(more);
                        room += more;
                    }
                    items.push(self.value_at(depth + 1)?);
                }
                self.budget.give_back(array_memory(room - items.len()));
                items.shrink_to_fit();
                items.into()
            }
            _ => self.plain()?,
        })
    }

    pub(super) fn dictionary(&mut self, depth: usize) -> Result<Dictionary> {
        if !self.accept(b"<<")? {
            return Err(DAMAGED);
        }
        let mut entries = Dictionary::new();
        while !self.accept(b">>")? {
            let key = self.name()?;
            let length = entries.len();
            self.keep(dictionary_memory(length + 1) - dictionary_memory(length))?;
            entries.set(key, self.value_at(depth + 1)?);
        }
        Ok(entries)
    }

    fn name(&mut self) -> Result<Vec<u8>> {
        if !self.accept(b"/")? {
            return Err(DAMAGED);
        }
        let rest = self.rest();
        let length = rest.iter().position(|byte| !is_regular(*byte));
        let raw = rest.get(..length.unwrap_or(rest.len())).unwrap_or(rest);
        self.advance(raw.len())?;
        let mut name = Vec::with_capacity(raw.len());
        let mut raw = raw;
        while let Some((byte, after)) = raw.split_first() {
            let escaped = match (byte, after) {
                (b'#', [high, low, rest @ ..]) => digit(*high)
                    .zip(digit(*low))
                    .map(|(high, low)| (high << 4 | low, rest)),
                _ => None,
            };
            let (byte, after) = escaped.unwrap_or((*byte, after));
            name.push(byte);
            raw = after;
        }
        self.keep(text_memory(name.len()))?;
        Ok(name)
    }

    fn hexadecimal(&mut self) -> Result<Object> {
        let rest = self.rest();
        let end = rest.iter().position(|byte| *byte == b'>');
        self.advance(end.map_or(rest.len(), |end| end + 1))?;
        let digits = rest.get(1..end.ok_or(DAMAGED)?).unwrap_or_default();
        let mut text = Vec::new();
        hexadecimal(digits, &mut text)?;
        self.keep(text_memory(text.len()))?;
        Ok(Object::String(text, StringFormat::Hexadecimal))
    }

    fn literal(&mut self) -> Result<Object> {
        let mut text = Vec::new();
        let mut open = 0_usize;
        let start = self.rest();
        let mut rest = start;
        loop {
            let Some((byte, after)) = rest.split_first() else {
                self.advance(start.len())?;
                return Err(DAMAGED);
            };
            rest = after;
            match byte {
                b'(' => {
                    open += 1;
                    if open == 1 {
                        continue;
                    }
                }
                b')' => {
                    open -= 1;
                    if open == 0 {
                        break;
                    }
                }
                b'\\' => {
                    rest = escape(rest, &mut text);
                    continue;
                }
                // Every line end counts as a line feed.
                b'\r' => {
                    rest = rest.strip_prefix(b"\n").unwrap_or(rest);
                    text.push(b'\n');
                    continue;
                }
                _ => {}
            }
            text.push(*byte);
        }
        self.advance(start.len() - rest.len())?;
        text.shrink_to_fit();
        self.keep(text_memory(text.len()))?;
        Ok(string(text))
    }

    /// A number, a reference or a keyword. The next value can follow without a space.
    fn plain(&mut self) -> Result<Object> {
        for (word, value) in [
            (b"null".as_slice(), Object::Null),
            (b"true", Object::Boolean(true)),
            (b"false", Object::Boolean(false)),
        ] {
            if self.accept(word)? {
                return Ok(value);
            }
        }
        let word = self.leading(|byte| matches!(byte, b'0'..=b'9' | b'.' | b'-' | b'+'))?;
        let Some(number) = parse::<i64>(word) else {
            return parse(word).map(Object::Real).ok_or(DAMAGED);
        };
        if let Ok(number) = u32::try_from(number)
            && let Some(generation) = self.reference()?
        {
            return Ok(Object::Reference((number, generation)));
        }
        Ok(Object::Integer(number))
    }

    /// The generation, when the number before starts a reference.
    fn reference(&mut self) -> Result<Option<u16>> {
        let start = self.position;
        let generation = parse(self.leading(|byte| byte.is_ascii_digit())?);
        if generation.is_some() && self.accept(b"R")? {
            return Ok(generation);
        }
        self.position = start;
        Ok(None)
    }

    /// The position after the keyword `stream` and its line end.
    pub(super) fn stream_start(&mut self) -> Result<Option<usize>> {
        if !self.accept(b"stream")? {
            return Ok(None);
        }
        while matches!(self.rest(), [b' ', ..]) {
            self.advance(1)?;
        }
        let line_end = match self.rest() {
            [b'\r', b'\n', ..] => 2,
            [b'\r' | b'\n', ..] => 1,
            _ => 0,
        };
        self.advance(line_end)?;
        Ok(Some(self.position))
    }
}

/// Reads what follows a backslash in a string.
fn escape<'a>(rest: &'a [u8], text: &mut Vec<u8>) -> &'a [u8] {
    let Some((byte, mut after)) = rest.split_first() else {
        return rest;
    };
    text.push(match byte {
        b'n' => b'\n',
        b'r' => b'\r',
        b't' => b'\t',
        b'b' => 8,
        b'f' => 12,
        b'\r' => return after.strip_prefix(b"\n").unwrap_or(after),
        b'\n' => return after,
        b'0'..=b'7' => {
            let mut code = byte - b'0';
            for _ in 0..2 {
                if let [next @ b'0'..=b'7', rest @ ..] = after {
                    // A code above 255 loses its first bit, as the standard says.
                    code = code.wrapping_mul(8) | (next - b'0');
                    after = rest;
                }
            }
            code
        }
        _ => *byte,
    });
    after
}

fn parse<T: std::str::FromStr>(word: &[u8]) -> Option<T> {
    std::str::from_utf8(word).ok()?.parse().ok()
}

fn digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16)?.try_into().ok()
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\r' | b'\n' | 0 | 12)
}

fn is_regular(byte: u8) -> bool {
    !is_space(byte) && !b"()<>[]{}/%".contains(&byte)
}
