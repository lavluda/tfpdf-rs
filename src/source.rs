use crate::deflate::inflate;
use crate::{Error, Result, guard};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use std::sync::Arc;

/// Deeper page trees are damaged.
const MAX_TREE_DEPTH: usize = 100;
/// Limit for one content stream, against files that unpack to fill the memory.
const MAX_CONTENT: u64 = 256 * 1024 * 1024;

/// A PDF whose pages become templates. A clone is cheap. Read a file once: two copies of the same
/// file in one document are stored twice.
#[derive(Clone, Debug)]
pub struct SourcePdf(Arc<SourceData>);

#[derive(Debug)]
struct SourceData {
    pdf: lopdf::Document,
    pages: Vec<ObjectId>,
    version: Version,
}

/// Major and minor PDF version.
pub(crate) type Version = (u8, u8);

/// What a template takes from a page.
#[derive(Debug)]
pub(crate) struct SourcePage {
    /// Left, bottom, right, top.
    pub(crate) bbox: [f64; 4],
    pub(crate) rotation: Rotation,
    pub(crate) resources: Object,
    pub(crate) content: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rotation {
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl SourcePage {
    /// Width and height in points, after the rotation.
    pub(crate) fn size(&self) -> (f64, f64) {
        let [left, bottom, right, top] = self.bbox;
        let (width, height) = (right - left, top - bottom);
        match self.rotation {
            Rotation::None | Rotation::Half => (width, height),
            Rotation::Quarter | Rotation::ThreeQuarters => (height, width),
        }
    }

    /// Moves the corner to zero and turns the page clockwise.
    pub(crate) fn matrix(&self) -> [f64; 6] {
        let [left, bottom, right, top] = self.bbox;
        match self.rotation {
            Rotation::None => [1.0, 0.0, 0.0, 1.0, -left, -bottom],
            Rotation::Quarter => [0.0, -1.0, 1.0, 0.0, -bottom, right],
            Rotation::Half => [-1.0, 0.0, 0.0, -1.0, right, top],
            Rotation::ThreeQuarters => [0.0, 1.0, -1.0, 0.0, top, -left],
        }
    }
}

impl SourcePdf {
    /// Reads a PDF file. Encrypted files are refused.
    pub fn from_bytes(file: &[u8]) -> Result<Self> {
        let pdf = guard::load(file)?;
        if pdf.is_encrypted() || pdf.was_encrypted() {
            return Err(Error::InvalidSource("the file is encrypted"));
        }
        let pages: Vec<ObjectId> = pdf.page_iter().collect();
        if pages.is_empty() {
            return Err(Error::InvalidSource("the file has no pages"));
        }
        let catalog = pdf.catalog()?.get(b"Version").and_then(Object::as_name);
        let version =
            parse_version(pdf.version.as_bytes()).max(catalog.map_or((1, 0), parse_version));
        Ok(Self(Arc::new(SourceData {
            pdf,
            pages,
            version,
        })))
    }

    /// Number of pages.
    pub fn page_count(&self) -> usize {
        self.0.pages.len()
    }

    pub(crate) fn version(&self) -> Version {
        self.0.version
    }

    pub(crate) fn pdf(&self) -> &lopdf::Document {
        &self.0.pdf
    }

    pub(crate) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// `number` starts at 1.
    pub(crate) fn page(&self, number: u32) -> Result<SourcePage> {
        let id = usize::try_from(number)
            .ok()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| self.0.pages.get(index))
            .ok_or(Error::NoSuchPage(number))?;
        let page = self.pdf().get_dictionary(*id)?;
        let bbox = match self.inherited(page, b"CropBox")? {
            Some(object) => object,
            None => self
                .inherited(page, b"MediaBox")?
                .ok_or(Error::InvalidSource("a page has no size"))?,
        };
        let resources = self.inherited(page, b"Resources")?;
        Ok(SourcePage {
            bbox: self.rectangle(bbox)?,
            rotation: self.rotation(page)?,
            resources: resources.map_or_else(|| Dictionary::new().into(), Object::clone),
            content: self.content(page)?,
        })
    }

    /// Value of the page or of the nearest parent that has it.
    fn inherited<'a>(&'a self, page: &'a Dictionary, key: &[u8]) -> Result<Option<&'a Object>> {
        let mut node = page;
        for _ in 0..MAX_TREE_DEPTH {
            if let Ok(value) = node.get(key) {
                let value = self.pdf().dereference(value)?.1;
                if !value.is_null() {
                    return Ok(Some(value));
                }
            }
            match node.get(b"Parent") {
                Ok(parent) => node = self.pdf().dereference(parent)?.1.as_dict()?,
                Err(_) => return Ok(None),
            }
        }
        Err(Error::InvalidSource("the page tree is too deep"))
    }

    fn rectangle(&self, object: &Object) -> Result<[f64; 4]> {
        const INVALID: Error = Error::InvalidSource("a page has an invalid size");
        let [a, b, c, d] = object.as_array()?.as_slice() else {
            return Err(INVALID);
        };
        let (x1, y1, x2, y2) = (
            self.number(a)?,
            self.number(b)?,
            self.number(c)?,
            self.number(d)?,
        );
        let [left, bottom, right, top] = [x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)];
        // A NaN fails this test too.
        if right - left > 0.0 && top - bottom > 0.0 && (right - left + top - bottom).is_finite() {
            Ok([left, bottom, right, top])
        } else {
            Err(INVALID)
        }
    }

    fn number(&self, object: &Object) -> Result<f64> {
        // The reader keeps 32 bits. Its shortest decimal form is the number in the file.
        let value = self.pdf().dereference(object)?.1.as_float()?.to_string();
        value
            .parse()
            .map_err(|_| Error::InvalidSource("a page has an invalid number"))
    }

    fn rotation(&self, page: &Dictionary) -> Result<Rotation> {
        let degrees = match self.inherited(page, b"Rotate")? {
            Some(object) => object.as_i64()?,
            None => 0,
        };
        Ok(match degrees.rem_euclid(360) {
            90 => Rotation::Quarter,
            180 => Rotation::Half,
            270 => Rotation::ThreeQuarters,
            _ => Rotation::None,
        })
    }

    /// All content streams of the page, unpacked, each followed by a space.
    fn content(&self, page: &Dictionary) -> Result<Vec<u8>> {
        let mut content = Vec::new();
        let Ok(object) = page.get(b"Contents") else {
            return Ok(content);
        };
        match self.pdf().dereference(object)?.1 {
            Object::Null => {}
            Object::Array(parts) => {
                for part in parts {
                    let stream = self.pdf().dereference(part)?.1.as_stream()?;
                    content.append(&mut unpack(stream)?);
                    content.push(b' ');
                }
            }
            object => {
                content = unpack(object.as_stream()?)?;
                content.push(b' ');
            }
        }
        Ok(content)
    }
}

fn unpack(stream: &Stream) -> Result<Vec<u8>> {
    let filters = match stream.dict.get(b"Filter") {
        Ok(_) => stream.filters()?,
        Err(_) => return Ok(stream.content.clone()),
    };
    // lopdf only logs damaged data. The usual filter gets a strict check.
    if filters == [b"FlateDecode"] && stream.dict.get(b"DecodeParms").is_err() {
        return inflate(&stream.content, MAX_CONTENT)
            .map_err(|_| Error::InvalidSource("a content stream is damaged"));
    }
    guard::no_panic(|| stream.decompressed_content())
}

fn parse_version(text: &[u8]) -> Version {
    match text {
        [major @ b'0'..=b'9', b'.', minor @ b'0'..=b'9', ..] => (major - b'0', minor - b'0'),
        _ => (1, 0),
    }
}
