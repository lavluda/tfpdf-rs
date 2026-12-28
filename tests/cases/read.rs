//! Reads a finished PDF back into the form of the recorded values.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use lopdf::{Dictionary, Document, LoadOptions, Object, Stream};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;

/// Each byte becomes one character.
fn latin1(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `new_format` adds what only the recordings of tFPDF 1.33 hold.
struct Reader {
    pdf: Document,
    new_format: bool,
}

/// `expected` decides only which optional groups the recorded values have.
pub fn document(file: &[u8], password: &str, expected: &Value, new_format: bool) -> Value {
    let mut found = json!({});
    if expected.get("encryption").is_some() {
        found["encryption"] = encryption(file);
    }
    let pdf = if expected.get("encryption").is_some() {
        if password.is_ascii() {
            let password = LoadOptions::with_password(password);
            let pdf = Document::load_mem_with_options(file, password).unwrap();
            assert_eq!(
                pdf.get_pages().len(),
                expected["pages"].as_array().unwrap().len()
            );
        }
        crate::decrypt::open(file, password)
    } else {
        Document::load_mem(file).unwrap()
    };
    assert!(!pdf.is_encrypted());
    let reader = Reader { pdf, new_format };
    let pages: Vec<Value> = reader.pdf.page_iter().map(|id| reader.page(id)).collect();
    found["pdf_version"] = json!(reader.pdf.version);
    found["page_count"] = json!(pages.len());
    found["pages"] = Value::Array(pages);
    found["metadata"] = reader.metadata();
    let catalog = reader.pdf.catalog().unwrap();
    if let Some(action) = reader.entry(catalog, b"OpenAction") {
        found["open_action"] = reader.destination(action);
    }
    if catalog.has(b"PageLayout") {
        found["page_layout"] = reader.name(catalog, b"PageLayout");
    }
    let resources = reader.resources();
    for (group, value) in [
        ("fonts", reader.fonts(resources)),
        ("images", reader.objects(resources, b"Image", Reader::image)),
        (
            "templates",
            reader.objects(resources, b"Form", Reader::template),
        ),
    ] {
        if !value.is_empty() {
            found[group] = Value::Object(value);
        }
    }
    found
}

/// The entries of the encryption dictionary, read without lopdf's own decryption.
fn encryption(file: &[u8]) -> Value {
    let text = latin1(file);
    let start = text.rfind("/Filter/Standard").unwrap();
    let entry = |key: &str| {
        let after = &text[start..].split_once(key).unwrap().1;
        let end = after.find(['/', '>']).unwrap();
        after[..end].trim_matches(['<', '>', ' ']).to_owned()
    };
    assert!(text.contains("/ID[()()]"));
    json!({
        "V": entry("/V").parse::<i64>().unwrap(),
        "R": entry("/R").parse::<i64>().unwrap(),
        "P": entry("/P").parse::<i64>().unwrap(),
        "O_hex": entry("/O").to_lowercase(),
        "U_hex": entry("/U").to_lowercase(),
    })
}

/// Content with the usual filter, or without one.
fn unpack(stream: &Stream) -> Vec<u8> {
    match stream.dict.get(b"Filter") {
        Ok(Object::Name(filter)) if filter == b"FlateDecode" => inflate(&stream.content),
        _ => stream.content.clone(),
    }
}

fn inflate(data: &[u8]) -> Vec<u8> {
    let mut plain = Vec::new();
    flate2::read::ZlibDecoder::new(data)
        .read_to_end(&mut plain)
        .unwrap();
    plain
}

/// The shortest decimal form of a 32-bit number.
fn number(object: &Object) -> Value {
    match object {
        Object::Integer(value) => json!(value),
        Object::Real(value) => json!(value.to_string().parse::<f64>().unwrap()),
        other => panic!("{other:?} is not a number"),
    }
}

impl Reader {
    fn follow<'a>(&'a self, object: &'a Object) -> &'a Object {
        self.pdf.dereference(object).unwrap().1
    }

    fn entry<'a>(&'a self, dictionary: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
        dictionary.get(key).ok().map(|object| self.follow(object))
    }

    fn dictionary<'a>(&'a self, parent: &'a Dictionary, key: &[u8]) -> &'a Dictionary {
        self.entry(parent, key).unwrap().as_dict().unwrap()
    }

    fn name(&self, dictionary: &Dictionary, key: &[u8]) -> Value {
        self.entry(dictionary, key).map_or(Value::Null, |object| {
            json!(format!("/{}", latin1(object.as_name().unwrap())))
        })
    }

    fn numbers(&self, object: &Object) -> Vec<Value> {
        self.follow(object)
            .as_array()
            .unwrap()
            .iter()
            .map(number)
            .collect()
    }

    fn page(&self, id: lopdf::ObjectId) -> Value {
        let page = self.pdf.get_dictionary(id).unwrap();
        let content = self.entry(page, b"Contents").unwrap().as_stream().unwrap();
        let links = self.entry(page, b"Annots").map_or(Vec::new(), |links| {
            links
                .as_array()
                .unwrap()
                .iter()
                .map(|link| self.link(link))
                .collect()
        });
        let mut found = json!({
            "media_box": self.numbers(page.get(b"MediaBox").unwrap()),
            "links": links,
            "content": latin1(&unpack(content)),
        });
        if self.new_format {
            if let Some(rotation) = self.entry(page, b"Rotate") {
                found["rotate"] = number(rotation);
            }
            if let Some(group) = self.entry(page, b"Group") {
                found["group"] = self.plain(group);
            }
            if content.dict.has(b"Filter") {
                found["compressed"] = json!(true);
            }
        }
        found
    }

    fn link(&self, link: &Object) -> Value {
        let link = self.follow(link).as_dict().unwrap();
        if self.new_format {
            return self.new_link(link);
        }
        let action = self.dictionary(link, b"A");
        json!({
            "rect": self.numbers(link.get(b"Rect").unwrap()),
            "uri": latin1(action.get(b"URI").unwrap().as_str().unwrap()),
        })
    }

    fn new_link(&self, link: &Dictionary) -> Value {
        let mut found = json!({ "rect": self.numbers(link.get(b"Rect").unwrap()) });
        if let Some(target) = self.entry(link, b"Dest") {
            let destination = self.destination(target);
            found["page"] = destination["page"].clone();
            found["destination"] = destination["destination"].clone();
        } else {
            let address = self.dictionary(link, b"A").get(b"URI").unwrap();
            found["uri"] = json!(latin1(address.as_str().unwrap()));
        }
        let mut link = link.clone();
        // A destination leads to the page and from there back to the link.
        for key in ["Type", "Subtype", "Rect", "A", "Dest"] {
            link.remove(key.as_bytes());
        }
        let entries = self.plain_entries(&link);
        found["entries"] = entries;
        found
    }

    fn destination(&self, target: &Object) -> Value {
        let parts = target.as_array().unwrap();
        let id = parts[0].as_reference().unwrap();
        let page = self.pdf.page_iter().position(|page| page == id).unwrap() + 1;
        let rest: Vec<Value> = parts[1..].iter().map(|part| self.plain(part)).collect();
        json!({ "page": page, "destination": rest })
    }

    fn metadata(&self) -> Value {
        let information = self.dictionary(&self.pdf.trailer, b"Info");
        let mut found = Map::new();
        for (key, value) in information.iter() {
            let value = latin1(value.as_str().unwrap());
            if key == b"CreationDate" {
                assert_eq!(value, "D:20240229123059");
            } else {
                found.insert(latin1(key), json!(value));
            }
        }
        Value::Object(found)
    }

    fn resources(&self) -> &Dictionary {
        let pages = self.dictionary(self.pdf.catalog().unwrap(), b"Pages");
        self.dictionary(pages, b"Resources")
    }

    fn objects(
        &self,
        resources: &Dictionary,
        subtype: &[u8],
        read: fn(&Self, &Stream) -> Value,
    ) -> Map<String, Value> {
        let mut found = Map::new();
        for (name, object) in self.dictionary(resources, b"XObject").iter() {
            let stream = self.follow(object).as_stream().unwrap();
            if stream.dict.get(b"Subtype").unwrap().as_name().unwrap() == subtype {
                found.insert(latin1(name), read(self, stream));
            }
        }
        found
    }

    fn image(&self, stream: &Stream) -> Value {
        let entries = &stream.dict;
        let filter = self.name(entries, b"Filter");
        let data = if filter == "/FlateDecode" {
            inflate(&stream.content)
        } else {
            stream.content.clone()
        };
        let parameters = self.entry(entries, b"DecodeParms").map(|parameters| {
            let parameters = parameters.as_dict().unwrap().iter();
            let numbers = parameters.map(|(key, value)| (latin1(key), number(value)));
            Value::Object(numbers.collect())
        });
        let mask = self.entry(entries, b"Mask").map(|mask| self.numbers(mask));
        let mut found = json!({
            "width": number(entries.get(b"Width").unwrap()),
            "height": number(entries.get(b"Height").unwrap()),
            "bits": number(entries.get(b"BitsPerComponent").unwrap()),
            "filter": filter,
            "decode_parms": parameters,
            "mask": mask,
            "data_base64": BASE64_STANDARD.encode(data),
        });
        if self.new_format && entries.has(b"Decode") {
            found["decode"] = json!(self.numbers(entries.get(b"Decode").unwrap()));
        }
        match self.entry(entries, b"ColorSpace").unwrap() {
            Object::Array(space) => {
                let name = |index: usize| format!("/{}", latin1(space[index].as_name().unwrap()));
                let palette = self.follow(&space[3]).as_stream().unwrap();
                found["color_space"] = json!(name(0));
                found["palette_base"] = json!(name(1));
                found["palette_last_index"] = number(&space[2]);
                found["palette_hex"] = json!(hex(&unpack(palette)));
            }
            space => found["color_space"] = json!(format!("/{}", latin1(space.as_name().unwrap()))),
        }
        if let Some(mask) = self.entry(entries, b"SMask") {
            found["soft_mask"] = self.image(mask.as_stream().unwrap());
        }
        found
    }

    fn template(&self, stream: &Stream) -> Value {
        let entries = &stream.dict;
        let numbers = |key: &[u8]| entries.get(key).ok().map(|object| self.numbers(object));
        let pages = self.dictionary(self.pdf.catalog().unwrap(), b"Pages");
        let resources = entries.get(b"Resources").unwrap();
        let shared = resources == pages.get(b"Resources").unwrap();
        let mut found = json!({
            "bbox": numbers(b"BBox"),
            "matrix": numbers(b"Matrix"),
            "group": entries.get(b"Group").map_or(Value::Null, |group| self.plain(group)),
            "resources": if shared { json!("shared") } else { self.plain(resources) },
            "content": latin1(&unpack(stream)),
        });
        let filter = self
            .entry(entries, b"Filter")
            .map(|filter| self.plain(filter));
        if let Some(filter) = filter.filter(|_| self.new_format) {
            found["filter"] = filter;
        }
        found
    }

    /// An object with all references followed.
    fn plain(&self, object: &Object) -> Value {
        match self.follow(object) {
            Object::Null => Value::Null,
            Object::Boolean(value) => json!(value),
            Object::Name(name) => json!(format!("/{}", latin1(name))),
            Object::String(text, _) => json!({ "string": latin1(text) }),
            Object::Array(items) => items.iter().map(|item| self.plain(item)).collect(),
            Object::Dictionary(entries) => self.plain_entries(entries),
            Object::Stream(stream) => {
                let mut found = self.plain_entries(&stream.dict);
                found.as_object_mut().unwrap().remove("Length");
                found["stream"] = json!({ "sha256": hex(&Sha256::digest(&stream.content)) });
                found
            }
            value => number(value),
        }
    }

    fn plain_entries(&self, entries: &Dictionary) -> Value {
        if self.new_format && entries.is_empty() {
            // PHP writes an empty map as a list.
            return json!([]);
        }
        let entries = entries.iter();
        let plain = entries.map(|(key, value)| (latin1(key), self.plain(value)));
        Value::Object(plain.collect())
    }

    fn fonts(&self, resources: &Dictionary) -> Map<String, Value> {
        let fonts = self.dictionary(resources, b"Font").iter();
        fonts
            .map(|(name, font)| {
                let font = self.follow(font).as_dict().unwrap();
                (latin1(name), self.font(font))
            })
            .collect()
    }

    fn font(&self, font: &Dictionary) -> Value {
        if font.has(b"FontDescriptor") {
            // From a font definition file.
            let base_font = self.name(font, b"BaseFont");
            return json!({ "base_font": base_font, "entries": self.plain_entries(font) });
        }
        let mut found = json!({
            "subtype": self.name(font, b"Subtype"),
            "base_font": self.name(font, b"BaseFont"),
            "encoding": self.name(font, b"Encoding"),
        });
        if found["subtype"] != "/Type0" {
            return found;
        }
        let descendants = self.entry(font, b"DescendantFonts").unwrap();
        let descendant = self.follow(&descendants.as_array().unwrap()[0]);
        let descendant = descendant.as_dict().unwrap();
        let descriptor = self.dictionary(descendant, b"FontDescriptor");
        let program = self.entry(descriptor, b"FontFile2").unwrap();
        let program = inflate(&program.as_stream().unwrap().content);
        let map = self.entry(descendant, b"CIDToGIDMap").unwrap();
        let map = inflate(&map.as_stream().unwrap().content);

        found["default_width"] = number(descendant.get(b"DW").unwrap());
        found["font_program_starts_with"] = json!(hex(&program[..4]));
        found["descriptor"] = self.plain_entries(descriptor);
        let entries = found["descriptor"].as_object_mut().unwrap();
        entries.remove("FontFile2");
        entries.remove("Type");
        found["widths_of_embedded_characters"] = self.widths(descendant, &map, &program);
        found
    }

    /// Widths by character. Also checks that the subset draws each character.
    fn widths(&self, font: &Dictionary, map: &[u8], program: &[u8]) -> Value {
        assert_eq!(map.len(), 0x2_0000);
        let maxp = ttf_parser::RawFace::parse(program, 0)
            .unwrap()
            .table(ttf_parser::Tag::from_bytes(b"maxp"))
            .unwrap();
        let glyphs = u16::from_be_bytes([maxp[4], maxp[5]]);
        let mut found = Map::new();
        let entries = self.entry(font, b"W").unwrap().as_array().unwrap();
        for entry in entries.chunks(2) {
            let code = usize::try_from(entry[0].as_i64().unwrap()).unwrap();
            for (code, width) in (code..).zip(entry[1].as_array().unwrap()) {
                let glyph = u16::from_be_bytes([map[2 * code], map[2 * code + 1]]);
                assert!(glyph != 0 && glyph < glyphs);
                found.insert(code.to_string(), number(width));
            }
        }
        let mapped = map.chunks(2).filter(|glyph| *glyph != [0, 0]).count();
        assert_eq!(mapped, found.len());
        Value::Object(found)
    }
}
