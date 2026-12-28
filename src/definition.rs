//! Reads the font definition files that the `makefont` tool of FPDF writes. They are PHP, but only
//! assignments of plain values, so nothing runs here.

use crate::deflate::inflate;
use crate::{Error, Result};
use lopdf::Object;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// `$uv` holds arrays inside an array. Nothing holds more levels.
const MAX_DEPTH: usize = 4;

/// `makefont` writes about 5 KB. The values take much more memory than the text.
const MAX_DEFINITION: usize = 1 << 20;

/// Far above the largest fonts.
const MAX_FONT_FILE: usize = 64 << 20;

/// Bytes before each part of a Type1 file (`.pfb`).
const SEGMENT_HEADER: usize = 6;

const DAMAGED: Error = Error::InvalidFont("the definition file is damaged");

/// A Type1 or TrueType font with one byte for each character, from a font definition file of FPDF.
/// A clone is cheap, so read a font once and share it.
///
/// For new programs, [`Font`](crate::Font) is simpler: it takes a TrueType file and Unicode text.
#[derive(Clone)]
pub struct FontDefinition(Arc<Definition>);

pub(crate) struct Definition {
    pub(crate) is_type1: bool,
    pub(crate) name: String,
    /// Entries of the font descriptor.
    pub(crate) descriptor: Vec<(String, Object)>,
    pub(crate) underline_position: f64,
    pub(crate) underline_thickness: f64,
    pub(crate) widths: Vec<f64>,
    pub(crate) has_encoding: bool,
    /// Differences from the WinAnsi encoding.
    pub(crate) differences: Option<Vec<Object>>,
    /// First code, number of codes when it is a range, and first Unicode character.
    pub(crate) unicode: Option<Vec<(i64, Option<i64>, i64)>>,
    pub(crate) program: Option<Program>,
}

pub(crate) struct Program {
    pub(crate) bytes: Vec<u8>,
    pub(crate) is_compressed: bool,
    pub(crate) length1: i64,
    /// Only a Type1 font has a second part.
    pub(crate) length2: Option<i64>,
}

impl fmt::Debug for FontDefinition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("FontDefinition").field(&self.0.name).finish()
    }
}

impl FontDefinition {
    /// Reads a definition file (`.php`) and the font file that its `$file` names (`.z`, `.pfb` or
    /// `.ttf`). A definition without `$file` needs no font file: the viewer then looks for the font.
    ///
    /// The font file goes into the document as it is, so take both from a source that you trust.
    pub fn from_bytes(definition: &[u8], font_file: Option<&[u8]>) -> Result<Self> {
        if definition.len() > MAX_DEFINITION {
            return Err(Error::InvalidFont("the definition file is too large"));
        }
        let mut values = Parser { rest: definition }.assignments()?;
        let is_type1 = match values.remove("type") {
            Some(Value::Text(kind)) if kind == b"Type1" => true,
            Some(Value::Text(kind)) if kind == b"TrueType" => false,
            _ => return Err(Error::InvalidFont("the definition has no known type")),
        };
        let name = values.remove("name").ok_or(DAMAGED)?.name()?;
        let is_subset = matches!(values.remove("subsetted"), Some(Value::True));
        let mut number = |key| values.remove(key).map(|value| value.number()).transpose();
        let underline_position = number("up")?.unwrap_or(-100.0);
        let underline_thickness = number("ut")?.unwrap_or(50.0);
        let sizes = [number("originalsize")?, number("size1")?, number("size2")?];
        let file = match values.remove("file") {
            Some(Value::Text(file)) if !file.is_empty() => Some(file),
            _ => None,
        };
        let program = file
            .map(|file| {
                let bytes = font_file.ok_or(Error::InvalidFont("the font file is missing"))?;
                Program::read(bytes, file.ends_with(b".z"), is_type1, sizes)
            })
            .transpose()?;
        let differences = values.remove("diff").map(differences).transpose()?;
        Ok(Self(Arc::new(Definition {
            is_type1,
            name: if is_subset {
                format!("AAAAAA+{name}")
            } else {
                name
            },
            descriptor: descriptor(values.remove("desc").ok_or(DAMAGED)?)?,
            underline_position,
            underline_thickness,
            widths: widths(values.remove("cw").ok_or(DAMAGED)?)?,
            has_encoding: matches!(values.remove("enc"), Some(Value::Text(name)) if !name.is_empty()),
            differences,
            unicode: values.remove("uv").map(unicode).transpose()?,
            program,
        })))
    }

    /// If both are clones of one font.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    pub(crate) fn data(&self) -> &Definition {
        &self.0
    }

    pub(crate) fn width(&self, byte: u8) -> f64 {
        self.0.widths.get(usize::from(byte)).copied().unwrap_or(0.0)
    }
}

impl Program {
    fn read(
        bytes: &[u8],
        is_compressed: bool,
        is_type1: bool,
        [original, size1, size2]: [Option<f64>; 3],
    ) -> Result<Self> {
        let (length1, length2) = if is_type1 {
            let size2 = whole(size2.ok_or(DAMAGED)?)?;
            (whole(size1.ok_or(DAMAGED)?)?, Some(size2))
        } else {
            (whole(original.ok_or(DAMAGED)?)?, None)
        };
        if bytes.is_empty() || length1 <= 0 || length2.is_some_and(|length| length <= 0) {
            return Err(Error::InvalidFont("the font file is empty"));
        }
        if is_compressed {
            let mut plain = Vec::new();
            inflate(bytes, MAX_FONT_FILE, &mut plain)
                .map_err(|_| Error::InvalidFont("the font file is damaged"))?;
            if plain.is_empty() {
                return Err(Error::InvalidFont("the font file is empty"));
            }
        }
        let bytes = match length2 {
            Some(length2) if !is_compressed => {
                let first = part(bytes, 0, length1)?;
                let second = part(bytes, SEGMENT_HEADER + first.len(), length2)?;
                [first, second].concat()
            }
            _ => bytes.to_vec(),
        };
        Ok(Self {
            bytes,
            is_compressed,
            length1,
            length2,
        })
    }
}

/// A part of a Type1 file, after its header.
fn part(file: &[u8], start: usize, length: i64) -> Result<&[u8]> {
    let length = usize::try_from(length).map_err(|_| DAMAGED)?;
    let after = file.get(start + SEGMENT_HEADER..);
    after
        .and_then(|after| after.get(..length))
        .ok_or(Error::InvalidFont("the font file is too short"))
}

fn descriptor(value: Value) -> Result<Vec<(String, Object)>> {
    let entry = |(key, value): (Value, Value)| {
        let value = match value {
            Value::Number(number) => pdf_number(number),
            // The box of the font: `[-42 -237 1427 806]`.
            Value::Text(text) => {
                let numbers = text
                    .strip_prefix(b"[")
                    .and_then(|text| text.strip_suffix(b"]"))
                    .and_then(|text| std::str::from_utf8(text).ok())
                    .ok_or(DAMAGED)?;
                let numbers = numbers.split_ascii_whitespace();
                let numbers = numbers.map(|number| parse_number(number).map(pdf_number));
                Object::Array(numbers.collect::<Result<_>>()?)
            }
            _ => return Err(DAMAGED),
        };
        let key = key.name()?;
        // The document writes these itself.
        if key == "Type" || key == "FontName" || key.starts_with("FontFile") {
            return Err(DAMAGED);
        }
        Ok((key, value))
    };
    value.entries()?.into_iter().map(entry).collect()
}

fn widths(value: Value) -> Result<Vec<f64>> {
    let mut widths = vec![0.0; 256];
    for (key, width) in value.entries()? {
        let Value::Text(key) = key else {
            return Err(DAMAGED);
        };
        let [byte] = *key.as_slice() else {
            return Err(DAMAGED);
        };
        if let Some(slot) = widths.get_mut(usize::from(byte)) {
            *slot = width.number()?;
        }
    }
    Ok(widths)
}

/// Codes and glyph names: `128 /Euro 130 /quotesinglbase`.
fn differences(value: Value) -> Result<Vec<Object>> {
    let Value::Text(text) = value else {
        return Err(DAMAGED);
    };
    let text = std::str::from_utf8(&text).map_err(|_| DAMAGED)?;
    let object = |word: &str| match word.strip_prefix('/') {
        Some(name) => Ok(Object::Name(name.into())),
        None => parse_number(word).and_then(whole).map(Object::Integer),
    };
    text.split_ascii_whitespace().map(object).collect()
}

fn unicode(value: Value) -> Result<Vec<(i64, Option<i64>, i64)>> {
    let entry = |(code, target): (Value, Value)| {
        let code = whole(code.number()?)?;
        let (target, count) = match target {
            Value::Array(range) => match <[_; 2]>::try_from(range) {
                Ok([(_, target), (_, count)]) => (target, Some(whole(count.number()?)?)),
                Err(_) => return Err(DAMAGED),
            },
            target => (target, None),
        };
        let target = whole(target.number()?)?;
        let last = code + count.unwrap_or(1) - 1;
        if code < 0 || last < code || last > 255 || !(0..=0xFFFF).contains(&target) {
            return Err(DAMAGED);
        }
        Ok((code, count, target))
    };
    value.entries()?.into_iter().map(entry).collect()
}

fn parse_number(text: &str) -> Result<f64> {
    let number = text.parse::<f64>().map_err(|_| DAMAGED)?;
    // Far above any size in a font, and exact as a whole number.
    if number.abs() < 1e9 {
        Ok(number)
    } else {
        Err(DAMAGED)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "parse_number keeps numbers below 1e9"
)]
fn whole(number: f64) -> Result<i64> {
    if number.fract() == 0.0 {
        Ok(number as i64)
    } else {
        Err(DAMAGED)
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a PDF number has 32 bits in lopdf"
)]
pub(crate) fn pdf_number(number: f64) -> Object {
    whole(number).map_or(Object::Real(number as f32), Object::Integer)
}

#[derive(Debug, PartialEq)]
enum Value {
    True,
    /// `false` and `null`.
    Nothing,
    Number(f64),
    Text(Vec<u8>),
    Array(Vec<(Value, Value)>),
}

impl Value {
    fn number(self) -> Result<f64> {
        match self {
            Self::Number(number) => Ok(number),
            _ => Err(DAMAGED),
        }
    }

    fn entries(self) -> Result<Vec<(Value, Value)>> {
        match self {
            Self::Array(entries) => Ok(entries),
            _ => Err(DAMAGED),
        }
    }

    /// A text that can be a name in a PDF.
    fn name(self) -> Result<String> {
        match self {
            Self::Text(text) if !text.is_empty() && text.iter().all(u8::is_ascii_graphic) => {
                String::from_utf8(text).map_err(|_| DAMAGED)
            }
            _ => Err(DAMAGED),
        }
    }
}

struct Parser<'a> {
    rest: &'a [u8],
}

impl<'a> Parser<'a> {
    fn assignments(mut self) -> Result<HashMap<String, Value>> {
        // Some editors write a byte order mark.
        self.take(b"\xEF\xBB\xBF");
        self.skip_space()?;
        if !(self.take(b"<?php") || self.take(b"<?")) {
            return Err(Error::InvalidFont("not a font definition file"));
        }
        let mut values = HashMap::new();
        loop {
            self.skip_space()?;
            if self.rest.is_empty() || self.take(b"?>") {
                return Ok(values);
            }
            self.need(b"$")?;
            let name = String::from_utf8_lossy(self.word()).into_owned();
            self.need(b"=")?;
            let value = self.value(0)?;
            self.need(b";")?;
            // In PHP, a variable that is null is not set.
            if value == Value::Nothing {
                values.remove(&name);
            } else {
                values.insert(name, value);
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        self.skip_space()?;
        match self.rest.first() {
            Some(quote @ (b'\'' | b'"')) => return self.text(*quote).map(Value::Text),
            Some(b'0'..=b'9' | b'-' | b'+' | b'.') => return self.number().map(Value::Number),
            Some(b'[') => return self.array(b"[", b"]", depth),
            _ => {}
        }
        match self.word().to_ascii_lowercase().as_slice() {
            b"true" => Ok(Value::True),
            b"false" | b"null" => Ok(Value::Nothing),
            b"array" => self.array(b"(", b")", depth),
            b"chr" => {
                self.need(b"(")?;
                self.skip_space()?;
                let code = whole(self.number()?)?;
                self.need(b")")?;
                let byte = u8::try_from(code).map_err(|_| DAMAGED)?;
                Ok(Value::Text(vec![byte]))
            }
            _ => Err(DAMAGED),
        }
    }

    fn array(&mut self, open: &[u8], close: &[u8], depth: usize) -> Result<Value> {
        if depth == MAX_DEPTH {
            return Err(DAMAGED);
        }
        self.need(open)?;
        let mut entries = Vec::new();
        let mut next = 0.0;
        loop {
            self.skip_space()?;
            if self.take(close) {
                return Ok(Value::Array(entries));
            }
            let value = self.value(depth + 1)?;
            self.skip_space()?;
            if self.take(b"=>") {
                entries.push((value, self.value(depth + 1)?));
            } else {
                entries.push((Value::Number(next), value));
                next += 1.0;
            }
            self.skip_space()?;
            if !self.take(b",") {
                self.need(close)?;
                return Ok(Value::Array(entries));
            }
        }
    }

    fn text(&mut self, quote: u8) -> Result<Vec<u8>> {
        let mut text = Vec::new();
        let mut rest = self.rest.get(1..).unwrap_or_default();
        loop {
            rest = match rest {
                [b'\\', byte, after @ ..] if *byte == quote || *byte == b'\\' => {
                    text.push(*byte);
                    after
                }
                // PHP would replace these in double quotes. `makefont` never writes them.
                [b'\\' | b'$', ..] if quote == b'"' => return Err(DAMAGED),
                [byte, after @ ..] if *byte == quote => {
                    self.rest = after;
                    return Ok(text);
                }
                [byte, after @ ..] => {
                    text.push(*byte);
                    after
                }
                [] => return Err(DAMAGED),
            };
        }
    }

    fn number(&mut self) -> Result<f64> {
        let text = self.take_while(|byte| byte.is_ascii_digit() || b"+-.eE".contains(&byte));
        parse_number(std::str::from_utf8(text).map_err(|_| DAMAGED)?)
    }

    fn word(&mut self) -> &'a [u8] {
        self.take_while(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    }

    fn take_while(&mut self, accept: impl Fn(u8) -> bool) -> &'a [u8] {
        let end = self.rest.iter().position(|byte| !accept(*byte));
        let (taken, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        self.rest = rest;
        taken
    }

    fn take(&mut self, token: &[u8]) -> bool {
        let after = self.rest.strip_prefix(token);
        self.rest = after.unwrap_or(self.rest);
        after.is_some()
    }

    fn need(&mut self, token: &[u8]) -> Result<()> {
        self.skip_space()?;
        if self.take(token) {
            Ok(())
        } else {
            Err(DAMAGED)
        }
    }

    /// Skips white space and comments.
    fn skip_space(&mut self) -> Result<()> {
        loop {
            self.rest = self.rest.trim_ascii_start();
            if self.take(b"//") || self.take(b"#") {
                self.take_while(|byte| byte != b'\n');
            } else if self.take(b"/*") {
                let end = self.rest.windows(2).position(|bytes| bytes == b"*/");
                let after = end.and_then(|end| self.rest.get(end + 2..));
                self.rest = after.ok_or(DAMAGED)?;
            } else {
                return Ok(());
            }
        }
    }
}
