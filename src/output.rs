use crate::copy::Copies;
use crate::deflate::compress;
use crate::document::Page;
use crate::embed::add_font;
use crate::image::{ColorSpace, Encoding, ImageData};
use crate::number::{dec2, fixed};
use crate::picture::ImportedPage;
use crate::source::{Rotation, Version};
use crate::{Document, Error, Result};
use lopdf::{Dictionary, Object, ObjectId, Stream, dictionary};

/// Document information in bytes, ready for the file. An empty value is left out.
#[derive(Default)]
pub(crate) struct Metadata {
    title: Vec<u8>,
    author: Vec<u8>,
    subject: Vec<u8>,
    keywords: Vec<u8>,
    creator: Vec<u8>,
}

/// UTF-16 with a byte order mark, or the bytes as they are.
fn metadata_value(text: &str, utf8: bool) -> Vec<u8> {
    if utf8 && !text.is_empty() {
        let units = text.encode_utf16().flat_map(u16::to_be_bytes);
        [0xFE, 0xFF].into_iter().chain(units).collect()
    } else {
        text.as_bytes().to_vec()
    }
}

impl Document {
    /// With `utf8` a viewer shows the text right. Without it the bytes go to the file unchanged,
    /// which is right only for ASCII. This holds for all metadata.
    pub fn set_title(&mut self, text: &str, utf8: bool) {
        self.metadata.title = metadata_value(text, utf8);
    }

    pub fn set_author(&mut self, text: &str, utf8: bool) {
        self.metadata.author = metadata_value(text, utf8);
    }

    pub fn set_subject(&mut self, text: &str, utf8: bool) {
        self.metadata.subject = metadata_value(text, utf8);
    }

    pub fn set_keywords(&mut self, text: &str, utf8: bool) {
        self.metadata.keywords = metadata_value(text, utf8);
    }

    pub fn set_creator(&mut self, text: &str, utf8: bool) {
        self.metadata.creator = metadata_value(text, utf8);
    }

    /// Runs the last footer and returns the file. A document without a page gets one.
    pub fn finish(mut self) -> Result<Vec<u8>> {
        if self.pages.is_empty() {
            self.add_page(None, None)?;
        }
        self.end_word_spacing()?;
        self.run_footer()?;

        let (major, minor) = self.version();
        let mut pdf = lopdf::Document::with_version(format!("{major}.{minor}"));
        let resources = self.add_resources(&mut pdf)?;
        let transparent = self.images.iter().any(|image| image.data().alpha.is_some());
        let tree = pdf.new_object_id();
        let mut kids = Vec::with_capacity(self.pages.len());
        for page in &self.pages {
            let page = add_page(&mut pdf, page, tree, transparent)?;
            kids.push(Object::Reference(page));
        }
        let count = integer(kids.len())?;
        pdf.set_object(
            tree,
            dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => count, "Resources" => resources,
            },
        );
        let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
        let information = pdf.add_object(self.information());
        pdf.trailer.set("Root", catalog);
        pdf.trailer.set("Info", information);
        self.protect(&mut pdf);
        let mut file = Vec::new();
        pdf.save_to(&mut file)?;
        Ok(file)
    }

    fn version(&self) -> Version {
        let transparent = self.images.iter().any(|image| image.data().alpha.is_some());
        let own = if transparent || !self.templates.is_empty() {
            (1, 4)
        } else {
            (1, 3)
        };
        let sources = self.templates.iter().map(|page| page.source.version());
        sources.fold(own, Version::max)
    }

    fn add_resources(&mut self, pdf: &mut lopdf::Document) -> Result<ObjectId> {
        let mut fonts = Dictionary::new();
        for (index, font) in self.fonts.iter().enumerate() {
            fonts.set(format!("F{}", index + 1), add_font(pdf, &font.kind)?);
        }
        let mut objects = Dictionary::new();
        for (index, image) in self.images.iter().enumerate() {
            objects.set(format!("I{}", index + 1), add_image(pdf, image.data())?);
        }
        let mut copies = Copies::default();
        for (index, imported) in self.templates.iter().enumerate() {
            let template = add_template(pdf, imported, &mut copies)?;
            objects.set(format!("TPL{}", index + 1), template);
        }
        Ok(pdf.add_object(dictionary! { "Font" => fonts, "XObject" => objects }))
    }

    fn information(&self) -> Dictionary {
        let mut information = dictionary! {
            "Producer" => Object::string_literal("1.7"),
            "CreationDate" => Object::string_literal(self.created.pdf()),
        };
        let metadata = &self.metadata;
        for (key, value) in [
            ("Title", &metadata.title),
            ("Author", &metadata.author),
            ("Subject", &metadata.subject),
            ("Keywords", &metadata.keywords),
            ("Creator", &metadata.creator),
        ] {
            if !value.is_empty() {
                information.set(key, Object::string_literal(value.clone()));
            }
        }
        information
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

pub(crate) fn compressed(mut dictionary: Dictionary, content: &[u8]) -> Result<Stream> {
    dictionary.set("Filter", "FlateDecode");
    Ok(Stream::new(dictionary, compress(content)?))
}

/// lopdf keeps 32 bits, enough for the sizes that a page can have.
fn numbers(texts: impl IntoIterator<Item = String>) -> Result<Object> {
    let reals = texts
        .into_iter()
        .map(|text| text.parse().map(Object::Real))
        .collect::<std::result::Result<Vec<_>, _>>();
    reals.map(Object::Array).map_err(|_| Error::InvalidNumber)
}

fn add_page(
    pdf: &mut lopdf::Document,
    page: &Page,
    tree: ObjectId,
    transparent: bool,
) -> Result<ObjectId> {
    let content = pdf.add_object(compressed(Dictionary::new(), &page.content)?);
    let (width, height) = page.size;
    let mut entries = dictionary! {
        "Type" => "Page",
        "Parent" => tree,
        "MediaBox" => numbers([0.0, 0.0, width, height].map(dec2))?,
        "Contents" => content,
    };
    if transparent {
        let group = dictionary! {
            "Type" => "Group", "S" => "Transparency", "CS" => "DeviceRGB",
        };
        entries.set("Group", group);
    }
    if !page.links.is_empty() {
        let mut links = Vec::with_capacity(page.links.len());
        for link in &page.links {
            let action = dictionary! {
                "S" => "URI", "URI" => Object::string_literal(link.address.as_bytes()),
            };
            links.push(Object::Dictionary(dictionary! {
                "Type" => "Annot",
                "Subtype" => "Link",
                "Rect" => numbers(link.rectangle.map(dec2))?,
                "Border" => vec![0.into(), 0.into(), 0.into()],
                "A" => action,
            }));
        }
        entries.set("Annots", links);
    }
    Ok(pdf.add_object(entries))
}

fn add_image(pdf: &mut lopdf::Document, image: &ImageData) -> Result<ObjectId> {
    let color: Object = match &image.color {
        ColorSpace::Gray => "DeviceGray".into(),
        ColorSpace::Rgb => "DeviceRGB".into(),
        ColorSpace::Cmyk => "DeviceCMYK".into(),
        ColorSpace::Indexed(palette) => {
            let last = integer(palette.len() / 3)? - 1;
            let palette = pdf.add_object(compressed(Dictionary::new(), palette)?);
            vec![
                "Indexed".into(),
                "DeviceRGB".into(),
                last.into(),
                palette.into(),
            ]
            .into()
        }
    };
    let mut entries = image_entries(image, color, image.color.channels());
    if image.color == ColorSpace::Cmyk {
        // Programs that write such files store the inverse values.
        let inverted = [1, 0, 1, 0, 1, 0, 1, 0].map(Object::from);
        entries.set("Decode", inverted.to_vec());
    }
    if let Some(key) = &image.color_key {
        let range = key.iter().flat_map(|value| [*value, *value]);
        let range: Vec<Object> = range.map(|value| i64::from(value).into()).collect();
        entries.set("Mask", range);
    }
    if let Some(alpha) = &image.alpha {
        let mask = image_entries(image, "DeviceGray".into(), 1);
        entries.set("SMask", pdf.add_object(Stream::new(mask, alpha.clone())));
    }
    Ok(pdf.add_object(Stream::new(entries, image.data.clone())))
}

fn image_entries(image: &ImageData, color: Object, channels: u8) -> Dictionary {
    let mut entries = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => image.width,
        "Height" => image.height,
        "ColorSpace" => color,
        "BitsPerComponent" => i64::from(image.bits),
    };
    match image.encoding {
        Encoding::Jpeg => entries.set("Filter", "DCTDecode"),
        Encoding::Png => {
            entries.set("Filter", "FlateDecode");
            let parameters = dictionary! {
                "Predictor" => 15,
                "Colors" => i64::from(channels),
                "BitsPerComponent" => i64::from(image.bits),
                "Columns" => image.width,
            };
            entries.set("DecodeParms", parameters);
        }
    }
    entries
}

fn add_template(
    pdf: &mut lopdf::Document,
    imported: &ImportedPage,
    copies: &mut Copies,
) -> Result<ObjectId> {
    let page = &imported.page;
    let mut entries = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Form",
        "FormType" => 1,
        "BBox" => numbers(page.bbox.map(dec2))?,
        "Group" => dictionary! { "Type" => "Group", "S" => "Transparency" },
        "Resources" => copies.copy(pdf, &imported.source, &page.resources),
    };
    let [left, bottom, ..] = page.bbox;
    if page.rotation != Rotation::None || left != 0.0 || bottom != 0.0 {
        entries.set(
            "Matrix",
            numbers(page.matrix().map(|value| fixed(value, 5)))?,
        );
    }
    Ok(pdf.add_object(compressed(entries, &page.content)?))
}
