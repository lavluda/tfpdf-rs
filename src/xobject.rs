//! Images and templates as objects of the file.

use crate::copy::Copies;
use crate::image::{ColorSpace, Encoding, ImageData};
use crate::number::{dec2, fixed};
use crate::output::{Output, integer, numbers};
use crate::source::{Content, Rotation};
use crate::template::{Drawing, ImportedPage, StoredTemplate};
use crate::{Error, Result};
use lopdf::{Dictionary, Object, ObjectId, Stream, dictionary};

pub(crate) fn add_image(output: &mut Output, image: &ImageData) -> Result<ObjectId> {
    let color: Object = match &image.color {
        ColorSpace::Gray => "DeviceGray".into(),
        ColorSpace::Rgb => "DeviceRGB".into(),
        ColorSpace::Cmyk => "DeviceCMYK".into(),
        ColorSpace::Indexed(palette) => {
            let last = integer(palette.len() / 3)? - 1;
            let palette = output.add_stream(Dictionary::new(), palette)?;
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
        entries.set(
            "SMask",
            output.pdf.add_object(Stream::new(mask, alpha.clone())),
        );
    }
    Ok(output
        .pdf
        .add_object(Stream::new(entries, image.data.clone())))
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

/// `shared` are the resources of the pages, which drawings use too.
pub(crate) fn add_template(
    output: &mut Output,
    template: &StoredTemplate,
    copies: &mut Copies,
    shared: ObjectId,
) -> Result<ObjectId> {
    match template {
        StoredTemplate::Imported(page) => add_imported(output, page, copies),
        StoredTemplate::Drawn(drawing) => add_drawing(output, drawing, shared),
        StoredTemplate::Open => Err(Error::TemplatePair),
    }
}

fn form(bbox: Object, resources: Object, group: bool) -> Dictionary {
    let mut entries = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Form",
        "FormType" => 1,
        "BBox" => bbox,
        "Resources" => resources,
    };
    if group {
        let group = dictionary! { "Type" => "Group", "S" => "Transparency" };
        entries.set("Group", group);
    }
    entries
}

fn add_drawing(output: &mut Output, drawing: &Drawing, shared: ObjectId) -> Result<ObjectId> {
    let (width, height) = drawing.size;
    let bbox = numbers([0.0, 0.0, width, height].map(dec2))?;
    output.add_stream(form(bbox, shared.into(), drawing.group), &drawing.content)
}

fn add_imported(
    output: &mut Output,
    imported: &ImportedPage,
    copies: &mut Copies,
) -> Result<ObjectId> {
    let page = &imported.page;
    let bbox = numbers(page.bbox.map(|value| output.rules.box_number(value)))?;
    let resources = copies.copy(&mut output.pdf, &imported.source, &page.resources);
    let mut entries = form(bbox, resources, imported.options.group);
    let [left, bottom, ..] = page.bbox;
    if page.rotation != Rotation::None || left != 0.0 || bottom != 0.0 {
        entries.set(
            "Matrix",
            numbers(page.matrix().map(|value| fixed(value, 5)))?,
        );
    }
    match &page.content {
        Content::Plain(content) => output.add_stream(entries, content),
        Content::Packed(stream) => {
            for key in [b"Filter".as_slice(), b"DecodeParms"] {
                if let Ok(value) = stream.dict.get(key) {
                    let value = copies.copy(&mut output.pdf, &imported.source, value);
                    entries.set(key, value);
                }
            }
            let stream = Stream::new(entries, stream.content.clone());
            Ok(output.pdf.add_object(stream))
        }
    }
}
