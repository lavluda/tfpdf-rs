use crate::copy::Copies;
use crate::deflate::compress;
use crate::document::Page;
use crate::embed::add_font;
use crate::number::dec2;
use crate::source::Version;
use crate::template::StoredTemplate;
use crate::text::FontKind;
use crate::xobject::{add_image, add_template};
use crate::{Document, Error, FontDefinition, InfoText, Result, Rules};
use lopdf::{Dictionary, Object, ObjectId, Stream, StringFormat, dictionary};

/// Document information in bytes, in the order of the calls.
#[derive(Default)]
pub(crate) struct Metadata(Vec<(&'static str, Vec<u8>)>);

/// The file that is being put together.
pub(crate) struct Output {
    pub(crate) pdf: lopdf::Document,
    pub(crate) rules: Rules,
    compression: bool,
}

impl Output {
    /// Adds a stream that follows the compression setting.
    pub(crate) fn add_stream(&mut self, entries: Dictionary, content: &[u8]) -> Result<ObjectId> {
        let stream = if self.compression {
            compressed(entries, content)?
        } else {
            Stream::new(entries, content.to_vec())
        };
        Ok(self.pdf.add_object(stream))
    }
}

impl Document {
    /// Shown by a viewer as the title of the document.
    pub fn set_title<'a>(&mut self, text: impl Into<InfoText<'a>>) {
        self.set_information("Title", text.into());
    }

    pub fn set_author<'a>(&mut self, text: impl Into<InfoText<'a>>) {
        self.set_information("Author", text.into());
    }

    pub fn set_subject<'a>(&mut self, text: impl Into<InfoText<'a>>) {
        self.set_information("Subject", text.into());
    }

    pub fn set_keywords<'a>(&mut self, text: impl Into<InfoText<'a>>) {
        self.set_information("Keywords", text.into());
    }

    pub fn set_creator<'a>(&mut self, text: impl Into<InfoText<'a>>) {
        self.set_information("Creator", text.into());
    }

    fn set_information(&mut self, key: &'static str, text: InfoText<'_>) {
        let values = &mut self.metadata.0;
        let known = values.iter().position(|(known, _)| *known == key);
        match (known, self.rules.information(text)) {
            (Some(index), Some(value)) => {
                if let Some(slot) = values.get_mut(index) {
                    slot.1 = value;
                }
            }
            (Some(index), None) => drop(values.remove(index)),
            (None, Some(value)) => values.push((key, value)),
            (None, None) => {}
        }
    }

    /// Runs the last footer and returns the file. A document without a page gets one.
    pub fn finish(mut self) -> Result<Vec<u8>> {
        if self.in_template() {
            return Err(Error::TemplatePair);
        }
        if self.pages.is_empty() {
            self.add_page(None, None)?;
        }
        self.end_word_spacing()?;
        self.run_footer()?;
        self.replace_page_count_alias();

        let (major, minor) = self.version();
        let mut output = Output {
            pdf: lopdf::Document::with_version(format!("{major}.{minor}")),
            rules: self.rules,
            compression: self.compression,
        };
        let resources = self.add_resources(&mut output)?;
        let tree = output.pdf.new_object_id();
        let ids: Vec<ObjectId> = self
            .pages
            .iter()
            .map(|_| output.pdf.new_object_id())
            .collect();
        for (page, id) in self.pages.iter().zip(&ids) {
            let entries = self.page_entries(&mut output, page, tree, &ids)?;
            output.pdf.set_object(*id, entries);
        }
        let count = integer(ids.len())?;
        let kids: Vec<Object> = ids.iter().copied().map(Object::from).collect();
        output.pdf.set_object(
            tree,
            dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => count, "Resources" => resources,
            },
        );
        let catalog = self.catalog(tree, &ids)?;
        let mut pdf = output.pdf;
        let catalog = pdf.add_object(catalog);
        let information = pdf.add_object(self.information());
        pdf.trailer.set("Root", catalog);
        pdf.trailer.set("Info", information);
        self.protect(&mut pdf);
        let mut file = Vec::new();
        pdf.save_to(&mut file)?;
        Ok(file)
    }

    fn catalog(&self, tree: ObjectId, pages: &[ObjectId]) -> Result<Dictionary> {
        let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => tree };
        let (zoom, layout) = self.view;
        let first = pages.first().copied().ok_or(Error::NoPage)?;
        if let Some(action) = zoom.action(first)? {
            catalog.set("OpenAction", action);
        }
        if let Some(layout) = layout.name() {
            catalog.set("PageLayout", layout);
        }
        Ok(catalog)
    }

    fn replace_page_count_alias(&mut self) {
        let Some(alias) = &self.page_count_alias else {
            return;
        };
        let count = self.pages.len().to_string();
        let utf16 = |text: &str| -> Vec<u8> {
            let units = text.encode_utf16();
            units.flat_map(u16::to_be_bytes).collect()
        };
        for page in &mut self.pages {
            // The longer form first, because it can hold the bytes of the shorter one.
            replace(&mut page.content, &utf16(alias), &utf16(&count));
            replace(&mut page.content, alias.as_bytes(), count.as_bytes());
        }
        for font in &mut self.fonts {
            font.kind.use_digits();
        }
    }

    fn is_transparent(&self) -> bool {
        self.images.iter().any(|image| image.data().alpha.is_some())
    }

    fn version(&self) -> Version {
        let mut version = if self.is_transparent() {
            (1, 4)
        } else {
            (1, 3)
        };
        for template in &self.templates {
            let (group, source) = match template {
                StoredTemplate::Imported(page) => (page.options.group, page.source.version()),
                StoredTemplate::Drawn(drawing) => (drawing.group, version),
                StoredTemplate::Open => continue,
            };
            version = version.max(source);
            if group {
                version = version.max((1, 4));
            }
        }
        version
    }

    fn add_resources(&self, output: &mut Output) -> Result<ObjectId> {
        let resources = output.pdf.new_object_id();
        let mut fonts = Dictionary::new();
        let mut defined: Vec<(&FontDefinition, ObjectId)> = Vec::new();
        for (index, font) in self.fonts.iter().enumerate() {
            // One font under several names is embedded once.
            let known = defined.iter().find(
                |(known, _)| matches!(&font.kind, FontKind::Defined(font) if font.is_same(known)),
            );
            let id = match known {
                Some((_, id)) => *id,
                None => add_font(output, &font.kind)?,
            };
            if let FontKind::Defined(font) = &font.kind {
                defined.push((font, id));
            }

            fonts.set(format!("F{}", index + 1), id);
        }
        let mut objects = Dictionary::new();
        for (index, image) in self.images.iter().enumerate() {
            let image = add_image(output, image.data())?;
            objects.set(format!("I{}", index + 1), image);
        }
        let mut copies = Copies::default();
        for (index, template) in self.templates.iter().enumerate() {
            let template = add_template(output, template, &mut copies, resources)?;
            objects.set(self.rules.template_name(index), template);
        }
        output.pdf.set_object(
            resources,
            dictionary! { "Font" => fonts, "XObject" => objects },
        );
        Ok(resources)
    }

    fn information(&self) -> Dictionary {
        let producer = Object::string_literal(self.rules.producer());
        let mut information = dictionary! { "Producer" => producer };
        for (key, value) in &self.metadata.0 {
            information.set(*key, string(value.clone()));
        }
        let created = Object::string_literal(self.created.pdf());
        information.set("CreationDate", created);
        information
    }

    fn page_entries(
        &self,
        output: &mut Output,
        page: &Page,
        tree: ObjectId,
        ids: &[ObjectId],
    ) -> Result<Dictionary> {
        let content = output.add_stream(Dictionary::new(), &page.content)?;
        let (width, height) = page.size;
        let mut entries = dictionary! {
            "Type" => "Page",
            "Parent" => tree,
            "MediaBox" => numbers([0.0, 0.0, width, height].map(dec2))?,
            "Contents" => content,
        };
        if page.rotation != 0 {
            entries.set("Rotate", i64::from(page.rotation));
        }
        if self.is_transparent() {
            let group = dictionary! {
                "Type" => "Group", "S" => "Transparency", "CS" => "DeviceRGB",
            };
            entries.set("Group", group);
        }
        if !page.areas.is_empty() {
            entries.set("Annots", self.annotations(page, ids)?);
        }
        Ok(entries)
    }

    fn protect(&self, pdf: &mut lopdf::Document) {
        let Some(protection) = &self.protection else {
            return;
        };
        for (id, object) in &mut pdf.objects {
            protection.encrypt(*id, object);
        }
        let id = pdf.add_object(protection.dictionary());
        pdf.trailer.set("Encrypt", id);
        let empty = || Object::string_literal("");
        pdf.trailer.set("ID", vec![empty(), empty()]);
    }
}

pub(crate) fn integer(value: usize) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::InvalidNumber)
}

/// A text for the output. For each byte, lopdf searches all bytes that need a backslash, so a text with
/// many of them is written in hexadecimal digits.
pub(crate) fn string(text: Vec<u8>) -> Object {
    let escapes = text.iter().filter(|byte| b"()\\\r".contains(byte)).count();
    let format = if escapes.saturating_mul(text.len()) > 1 << 16 {
        StringFormat::Hexadecimal
    } else {
        StringFormat::Literal
    };
    Object::String(text, format)
}

pub(crate) fn compressed(mut dictionary: Dictionary, content: &[u8]) -> Result<Stream> {
    dictionary.set("Filter", "FlateDecode");
    Ok(Stream::new(dictionary, compress(content)?))
}

/// lopdf keeps 32 bits, enough for the sizes that a page can have.
pub(crate) fn numbers(texts: impl IntoIterator<Item = String>) -> Result<Object> {
    let reals = texts
        .into_iter()
        .map(|text| text.parse().map(Object::Real))
        .collect::<std::result::Result<Vec<_>, _>>();
    reals.map(Object::Array).map_err(|_| Error::InvalidNumber)
}

/// Replaces every occurrence, from the start on.
fn replace(content: &mut Vec<u8>, old: &[u8], new: &[u8]) {
    let mut result = Vec::with_capacity(content.len());
    let mut rest = content.as_slice();
    while let Some((byte, after)) = rest.split_first() {
        if let Some(after) = rest.strip_prefix(old) {
            result.extend_from_slice(new);
            rest = after;
        } else {
            result.push(*byte);
            rest = after;
        }
    }
    *content = result;
}
