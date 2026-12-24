use crate::deflate::inflate;
use crate::{Error, Result, Rules, guard};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use std::sync::Arc;

/// Deeper page trees are damaged.
const MAX_TREE_DEPTH: usize = 100;
/// Border and color of a link are nested less than this.
const MAX_ENTRY_DEPTH: usize = 8;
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

/// The part of a page that is imported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageBox {
    Media,
    /// The part that a viewer shows.
    #[default]
    Crop,
    Bleed,
    Trim,
    Art,
}

impl PageBox {
    /// The box and what replaces it when the page lacks it.
    fn names(self) -> &'static [&'static [u8]] {
        match self {
            Self::Media => &[b"MediaBox"],
            Self::Crop => &[b"CropBox", b"MediaBox"],
            Self::Bleed => &[b"BleedBox", b"CropBox", b"MediaBox"],
            Self::Trim => &[b"TrimBox", b"CropBox", b"MediaBox"],
            Self::Art => &[b"ArtBox", b"CropBox", b"MediaBox"],
        }
    }
}

/// How a page is imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Import {
    pub page_box: PageBox,
    /// Draws the page as one transparent group. It needs PDF 1.4.
    pub group: bool,
    /// Copies the links to web addresses, each time the page is drawn.
    pub links: bool,
}

impl Default for Import {
    fn default() -> Self {
        Self {
            page_box: PageBox::Crop,
            group: true,
            links: false,
        }
    }
}

/// The drawing of a page.
#[derive(Debug)]
pub(crate) enum Content {
    Plain(Vec<u8>),
    /// A stream of the source with its filter.
    Packed(Stream),
}

/// A link to a web address, in the positions of the source page.
#[derive(Debug)]
pub(crate) struct SourceLink {
    pub(crate) rectangle: [f64; 4],
    pub(crate) address: Vec<u8>,
    pub(crate) quads: Vec<f64>,
    pub(crate) entries: Dictionary,
}

/// What a template takes from a page.
#[derive(Debug)]
pub(crate) struct SourcePage {
    /// Left, bottom, right, top.
    pub(crate) bbox: [f64; 4],
    pub(crate) rotation: Rotation,
    pub(crate) resources: Object,
    pub(crate) content: Content,
    pub(crate) links: Vec<SourceLink>,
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
        let version = parse_version(catalog.unwrap_or(pdf.version.as_bytes()));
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
    pub(crate) fn page(&self, number: u32, options: Import, rules: Rules) -> Result<SourcePage> {
        let id = usize::try_from(number)
            .ok()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| self.0.pages.get(index))
            .ok_or(Error::NoSuchPage(number))?;
        let page = self.pdf().get_dictionary(*id)?;
        let mut bbox = None;
        for name in options.page_box.names() {
            // Only these two pass from a parent to its pages.
            bbox = if matches!(*name, b"MediaBox" | b"CropBox") {
                self.inherited(page, name)?
            } else {
                self.entry(page, name)
            };
            if bbox.is_some() {
                break;
            }
        }
        let bbox = bbox.ok_or(Error::InvalidSource("a page has no size"))?;
        let resources = self.inherited(page, b"Resources")?;
        Ok(SourcePage {
            bbox: self.rectangle(bbox)?,
            rotation: self.rotation(page)?,
            resources: resources.map_or_else(|| Dictionary::new().into(), Object::clone),
            content: self.content(page, rules)?,
            links: if options.links {
                self.links(page)
            } else {
                Vec::new()
            },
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

    /// The content streams of the page.
    fn content(&self, page: &Dictionary, rules: Rules) -> Result<Content> {
        let mut parts = Vec::new();
        let mut contents = self.entry(page, b"Contents");
        if let Some(Object::Array(streams)) = contents {
            if let [stream] = streams.as_slice() {
                contents = Some(self.pdf().dereference(stream)?.1);
            }
        }
        match contents {
            None => {}
            Some(Object::Array(streams)) => {
                for part in streams {
                    let stream = self.pdf().dereference(part)?.1.as_stream()?;
                    if has_known_filters(stream) {
                        parts.push(unpack(stream)?);
                    }
                }
            }
            Some(object) => {
                let stream = object.as_stream()?;
                if rules.copies_single_stream() && stream.dict.has(b"Filter") {
                    // Damaged data fails here and not in the viewer.
                    if has_known_filters(stream) {
                        unpack(stream)?;
                    }
                    return Ok(Content::Packed(stream.clone()));
                }
                parts.push(unpack(stream)?);
            }
        }
        Ok(Content::Plain(rules.join(&parts)))
    }

    /// The value of an entry, or nothing when it is missing, null or refers to nothing.
    fn entry<'a>(&'a self, dictionary: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
        let object = self.pdf().dereference(dictionary.get(key).ok()?).ok()?.1;
        (!object.is_null()).then_some(object)
    }

    /// Links to web addresses. Damaged ones are left out.
    fn links(&self, page: &Dictionary) -> Vec<SourceLink> {
        let annotations = self.entry(page, b"Annots");
        let annotations = annotations.and_then(|annotations| annotations.as_array().ok());
        let annotations = annotations.into_iter().flatten();
        annotations.filter_map(|link| self.link(link)).collect()
    }

    fn link(&self, annotation: &Object) -> Option<SourceLink> {
        let annotation = self.pdf().dereference(annotation).ok()?.1.as_dict().ok()?;
        let action = self.entry(annotation, b"A")?.as_dict().ok()?;
        if self.entry(annotation, b"Subtype")?.as_name().ok()? != b"Link"
            || self.entry(action, b"S")?.as_name().ok()? != b"URI"
        {
            return None;
        }
        let mut entries = Dictionary::new();
        for key in [b"Border".as_slice(), b"BS", b"C", b"H", b"F"] {
            if let Ok(value) = annotation.get(key) {
                entries.set(key, self.resolved(value, 0)?);
            }
        }
        let quads = match self.entry(annotation, b"QuadPoints") {
            Some(points) => points
                .as_array()
                .ok()?
                .iter()
                .map(|point| self.number(point).ok())
                .collect::<Option<Vec<_>>>()?,
            None => Vec::new(),
        };
        if quads.len() % 8 != 0 {
            return None;
        }
        Some(SourceLink {
            rectangle: self.rectangle(self.entry(annotation, b"Rect")?).ok()?,
            address: self.entry(action, b"URI")?.as_str().ok()?.to_vec(),
            quads,
            entries,
        })
    }

    /// A copy without references, because their numbers mean nothing in another file.
    fn resolved(&self, object: &Object, depth: usize) -> Option<Object> {
        if depth > MAX_ENTRY_DEPTH {
            return None;
        }
        Some(match self.pdf().dereference(object).ok()?.1 {
            Object::Array(items) => {
                let items = items.iter().map(|item| self.resolved(item, depth + 1));
                items.collect::<Option<Vec<_>>>()?.into()
            }
            Object::Dictionary(entries) => {
                let mut copy = Dictionary::new();
                for (key, value) in entries {
                    copy.set(key.as_slice(), self.resolved(value, depth + 1)?);
                }
                copy.into()
            }
            Object::Stream(_) => return None,
            value => value.clone(),
        })
    }
}

fn has_known_filters(stream: &Stream) -> bool {
    let known: [&[u8]; 4] = [
        b"FlateDecode",
        b"LZWDecode",
        b"ASCII85Decode",
        b"ASCIIHexDecode",
    ];
    match stream.filters() {
        Ok(filters) => filters.iter().all(|filter| known.contains(filter)),
        Err(_) => !stream.dict.has(b"Filter"),
    }
}

fn unpack(stream: &Stream) -> Result<Vec<u8>> {
    let filters = match stream.dict.get(b"Filter") {
        Ok(_) => stream.filters()?,
        Err(_) => return Ok(stream.content.clone()),
    };
    // lopdf does not know this filter. It can only stand in front of the compression.
    if let [b"ASCIIHexDecode", rest @ ..] = filters.as_slice() {
        let mut inner = stream.clone();
        inner.set_content(decode_hex(&stream.content)?);
        let rest: Vec<Object> = rest
            .iter()
            .map(|name| Object::Name(name.to_vec()))
            .collect();
        if rest.is_empty() {
            return Ok(inner.content);
        }
        inner.dict.set("Filter", rest);
        return unpack(&inner);
    }
    // lopdf only logs damaged data. The usual filter gets a strict check.
    if filters == [b"FlateDecode"] && stream.dict.get(b"DecodeParms").is_err() {
        return inflate(&stream.content, MAX_CONTENT)
            .map_err(|_| Error::InvalidSource("a content stream is damaged"));
    }
    guard::no_panic(|| stream.decompressed_content())
}

/// Digits up to `>`. A missing last digit is 0.
fn decode_hex(text: &[u8]) -> Result<Vec<u8>> {
    let end = text.iter().position(|byte| *byte == b'>');
    let digits = text.get(..end.unwrap_or(text.len())).unwrap_or(text).iter();
    let digits: Vec<u8> = digits
        .filter(|byte| !byte.is_ascii_whitespace())
        .map(|byte| {
            char::from(*byte)
                .to_digit(16)
                .and_then(|digit| u8::try_from(digit).ok())
        })
        .collect::<Option<_>>()
        .ok_or(Error::InvalidSource("a content stream is damaged"))?;
    let bytes = digits.chunks(2);
    Ok(bytes
        .map(|pair| pair.iter().fold(0, |byte, digit| byte << 4 | digit) << (4 * (2 - pair.len())))
        .collect())
}

fn parse_version(text: &[u8]) -> Version {
    match text {
        [major @ b'0'..=b'9', b'.', minor @ b'0'..=b'9', ..] => (major - b'0', minor - b'0'),
        _ => (1, 0),
    }
}
