use crate::limits::{Budget, Limits, array_memory, dictionary_memory, memory, text_memory};
use crate::reader::{self, Damage, is_known, unpack};
use crate::{Error, Result, Rules};
use lopdf::{Dictionary, Object, ObjectId, Stream};
use std::sync::Arc;

/// Deeper page trees are damaged.
const MAX_TREE_DEPTH: usize = 100;
/// The template and the output have their own copies of links and resources.
const COPIES: usize = 4;
/// Border and color of a link are nested less than this.
const MAX_ENTRY_DEPTH: usize = 8;

/// A PDF whose pages become templates. A clone is cheap. Read a file once: two copies of the same
/// file in one document are stored twice.
#[derive(Clone, Debug)]
pub struct SourcePdf(Arc<SourceData>);

#[derive(Debug)]
struct SourceData {
    pdf: lopdf::Document,
    pages: Vec<ObjectId>,
    version: Version,
    limits: Limits,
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

/// What tells a viewer how to unpack a stream.
pub(crate) const PACKING: [&[u8]; 2] = [b"Filter", b"DecodeParms"];

/// The drawing of a page.
#[derive(Debug)]
pub(crate) enum Content {
    Plain(Vec<u8>),
    /// A stream of the source, with the entries of `PACKING` alone.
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

impl SourceLink {
    fn memory(&self) -> usize {
        let entries = self.entries.iter();
        let entries = entries.map(|(key, value)| text_memory(key.len()) + memory(value));
        size_of::<Self>()
            + self.address.len()
            + size_of_val(self.quads.as_slice())
            + dictionary_memory(self.entries.len())
            + entries.sum::<usize>()
    }
}

impl SourcePage {
    fn memory(&self) -> usize {
        let content = match &self.content {
            Content::Plain(content) => content.len(),
            Content::Packed(stream) => {
                let entries = stream.dict.iter().map(|(_, value)| memory(value));
                stream.content.len() + COPIES * entries.sum::<usize>()
            }
        };
        content
            + COPIES * memory(&self.resources)
            + COPIES * self.links.iter().map(SourceLink::memory).sum::<usize>()
    }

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
    /// Reads a PDF file with the default [`Limits`]. Encrypted files are refused.
    pub fn from_bytes(file: &[u8]) -> Result<Self> {
        Self::with_limits(file, Limits::default())
    }

    /// Reads a PDF file that may need more memory, or less.
    pub fn with_limits(file: &[u8], limits: Limits) -> Result<Self> {
        let pdf = reader::load(file, limits)?;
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
            limits,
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

    pub(crate) fn budget(&self) -> Budget {
        Budget::new(self.0.limits)
    }

    /// `number` starts at 1. The budget is for all pages of this file in one document.
    pub(crate) fn page(
        &self,
        number: u32,
        options: Import,
        rules: Rules,
        budget: &mut Budget,
    ) -> Result<SourcePage> {
        let before = budget.memory();
        let page = self.read_page(number, options, rules, budget);
        budget.reset_memory(before, page.as_ref().map_or(0, SourcePage::memory));
        page
    }

    fn read_page(
        &self,
        number: u32,
        options: Import,
        rules: Rules,
        budget: &mut Budget,
    ) -> Result<SourcePage> {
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
                self.inherited(page, name, budget)?
            } else {
                self.entry(page, name)
            };
            if bbox.is_some() {
                break;
            }
        }
        let bbox = bbox.ok_or(Error::InvalidSource("a page has no size"))?;
        let resources = self.inherited(page, b"Resources", budget)?;
        let size = resources.map_or(0, memory);
        budget.work(size)?;
        keep_copies(budget, size)?;
        let resources = resources.map_or_else(|| Dictionary::new().into(), Object::clone);
        let content = self.content(page, rules, budget)?;
        let links = if options.links {
            self.links(page, budget)?
        } else {
            Vec::new()
        };
        Ok(SourcePage {
            bbox: self.rectangle(bbox)?,
            rotation: self.rotation(page, budget)?,
            resources,
            content,
            links,
        })
    }

    /// Value of the page or of the nearest parent that has it.
    fn inherited<'a>(
        &'a self,
        page: &'a Dictionary,
        key: &[u8],
        budget: &mut Budget,
    ) -> Result<Option<&'a Object>> {
        let mut node = page;
        for _ in 0..MAX_TREE_DEPTH {
            if let Ok(value) = node.get(key) {
                budget.work(steps(value))?;
                let value = self.pdf().dereference(value)?.1;
                if !value.is_null() {
                    return Ok(Some(value));
                }
            }
            match node.get(b"Parent") {
                Ok(parent) => {
                    budget.work(steps(parent))?;
                    node = self.pdf().dereference(parent)?.1.as_dict()?;
                }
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

    fn rotation(&self, page: &Dictionary, budget: &mut Budget) -> Result<Rotation> {
        let degrees = match self.inherited(page, b"Rotate", budget)? {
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
    fn content(&self, page: &Dictionary, rules: Rules, budget: &mut Budget) -> Result<Content> {
        let mut parts = Vec::new();
        let mut contents = self.entry(page, b"Contents");
        if let Some(Object::Array(streams)) = contents
            && let [stream] = streams.as_slice()
        {
            contents = Some(self.pdf().dereference(stream)?.1);
        }
        match contents {
            None => {}
            Some(Object::Array(streams)) => {
                for part in streams {
                    budget.work(steps(part))?;
                    let stream = self.pdf().dereference(part)?.1.as_stream()?;
                    if is_known(stream)? {
                        parts.push(unpack(stream, Damage::Refuse, budget)?);
                        budget.keep(parts.last().map_or(0, Vec::len))?;
                    }
                }
            }
            Some(object) => {
                let stream = object.as_stream()?;
                if rules.copies_single_stream() && stream.dict.has(b"Filter") {
                    // Damaged data fails here and not in the viewer.
                    if is_known(stream)? {
                        unpack(stream, Damage::Refuse, budget)?;
                    }
                    budget.work(stream.content.len())?;
                    budget.keep(stream.content.len())?;
                    let mut entries = Dictionary::new();
                    for key in PACKING {
                        if let Ok(value) = stream.dict.get(key) {
                            let size = memory(value);
                            budget.work(size)?;
                            keep_copies(budget, size)?;
                            entries.set(key, value.clone());
                        }
                    }
                    let content = stream.content.clone();
                    return Ok(Content::Packed(Stream::new(entries, content)));
                }
                parts.push(unpack(stream, Damage::Refuse, budget)?);
                budget.keep(parts.last().map_or(0, Vec::len))?;
            }
        }
        // The parts and the result are in memory together.
        let size = parts.iter().map(Vec::len).sum();
        budget.work(size)?;
        budget.keep(size)?;
        Ok(Content::Plain(rules.join(&parts)))
    }

    /// The value of an entry, or nothing when it is missing, null or refers to nothing.
    fn entry<'a>(&'a self, dictionary: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
        let object = self.pdf().dereference(dictionary.get(key).ok()?).ok()?.1;
        (!object.is_null()).then_some(object)
    }

    /// Links to web addresses. Damaged ones are left out.
    fn links(&self, page: &Dictionary, budget: &mut Budget) -> Result<Vec<SourceLink>> {
        let annotations = self.entry(page, b"Annots");
        let annotations = annotations.and_then(|annotations| annotations.as_array().ok());
        let annotations = annotations.into_iter().flatten();
        let links = annotations.map(|link| self.link(link, budget).transpose());
        links.flatten().collect()
    }

    fn link(&self, annotation: &Object, budget: &mut Budget) -> Result<Option<SourceLink>> {
        budget.work(steps(annotation))?;
        keep_copies(budget, size_of::<SourceLink>())?;
        let link = self.annotated(annotation, budget);
        // Damaged links are left out, but an empty budget is an error.
        budget.work(1)?;
        budget.keep(1)?;
        Ok(link)
    }

    fn annotated(&self, annotation: &Object, budget: &mut Budget) -> Option<SourceLink> {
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
                entries.set(key, self.resolved(value, 0, budget)?);
            }
        }
        let quads = match self.entry(annotation, b"QuadPoints") {
            Some(points) => {
                let points = points.as_array().ok()?;
                budget.work(points.iter().map(steps).sum()).ok()?;
                keep_copies(budget, size_of::<f64>() * points.len()).ok()?;
                let numbers = points.iter().map(|point| self.number(point).ok());
                numbers.collect::<Option<Vec<_>>>()?
            }
            None => Vec::new(),
        };
        if quads.len() % 8 != 0 {
            return None;
        }
        let address = self.entry(action, b"URI")?.as_str().ok()?;
        budget.work(address.len()).ok()?;
        keep_copies(budget, address.len()).ok()?;
        Some(SourceLink {
            rectangle: self.rectangle(self.entry(annotation, b"Rect")?).ok()?,
            address: address.to_vec(),
            quads,
            entries,
        })
    }

    /// A copy without references, because their numbers mean nothing in another file.
    fn resolved(&self, object: &Object, depth: usize, budget: &mut Budget) -> Option<Object> {
        if depth > MAX_ENTRY_DEPTH {
            return None;
        }
        budget.work(steps(object)).ok()?;
        Some(match self.pdf().dereference(object).ok()?.1 {
            Object::Array(items) => {
                keep_copies(budget, array_memory(items.len())).ok()?;
                let items = items
                    .iter()
                    .map(|item| self.resolved(item, depth + 1, budget));
                items.collect::<Option<Vec<_>>>()?.into()
            }
            Object::Dictionary(entries) => {
                keep_copies(budget, dictionary_memory(entries.len())).ok()?;
                let mut copy = Dictionary::new();
                for (key, value) in entries {
                    budget.work(key.len()).ok()?;
                    keep_copies(budget, text_memory(key.len())).ok()?;
                    copy.set(key.as_slice(), self.resolved(value, depth + 1, budget)?);
                }
                copy.into()
            }
            Object::Stream(_) => return None,
            value => {
                budget.work(memory(value)).ok()?;
                keep_copies(budget, memory(value)).ok()?;
                value.clone()
            }
        })
    }
}

/// Work to look at a value. A reference can lead over many others.
fn steps(object: &Object) -> usize {
    match object {
        Object::Reference(_) => 1024,
        _ => size_of::<Object>(),
    }
}

fn keep_copies(budget: &mut Budget, bytes: usize) -> Result<()> {
    budget.keep(bytes.saturating_mul(COPIES))
}

fn parse_version(text: &[u8]) -> Version {
    match text {
        [major @ b'0'..=b'9', b'.', minor @ b'0'..=b'9', ..] => (major - b'0', minor - b'0'),
        _ => (1, 0),
    }
}
