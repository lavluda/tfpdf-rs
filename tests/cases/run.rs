//! Turns the recorded calls into calls of this library.

use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;
use tfpdf::{
    Align, Border, Cell, Color, CreationDate, Document, Font, FontStyle, Image, Next, Orientation,
    PageBreak, PageSize, Paint, Permission, Sides, SourcePdf, Template, Unit,
};

static DEJAVU: LazyLock<Font> =
    LazyLock::new(|| Font::from_bytes(read("files/DejaVuSans.ttf")).unwrap());

pub struct Output {
    pub file: Vec<u8>,
    pub after_each_call: Vec<Value>,
}

pub struct Failure {
    pub call: u64,
    pub reason: String,
}

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

pub fn read(file: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::read(folder.join(file)).unwrap()
}

pub fn run(case: &Value) -> Result<Output, Failure> {
    let mut pdf = document(&case["document"]);
    if let Some(calls) = case["footer"].as_array() {
        let calls = calls.clone();
        let mut player = Player::default();
        pdf.on_footer(move |pdf| {
            for call in &calls {
                let page = pdf.page_number().to_string();
                let text = call.to_string().replace("{page}", &page);
                let call = serde_json::from_str(&text).unwrap();
                player.play(pdf, &call).map_err(|_| tfpdf::Error::NoFont)?;
            }
            Ok(())
        });
    }
    if let Some(rule) = case["page_break"].as_object() {
        let mut hook = break_hook(rule);
        pdf.on_page_break(move |pdf| hook(pdf));
    }

    let mut player = Player::default();
    let mut after_each_call = Vec::new();
    for (index, call) in case["calls"].as_array().unwrap().iter().enumerate() {
        let returned = player.play(&mut pdf, call).map_err(|error| Failure {
            call: index as u64,
            reason: error.to_string(),
        })?;
        let mut state = Map::new();
        if !returned.is_null() {
            state.insert("returns".into(), returned);
        }
        if pdf.page_number() > 0 {
            state.insert("x".into(), json!(pdf.x()));
            state.insert("y".into(), json!(pdf.y()));
        }
        state.insert("page".into(), json!(pdf.page_number()));
        after_each_call.push(Value::Object(state));
    }
    let file = pdf.finish().map_err(|error| Failure {
        call: u64::MAX,
        reason: error.to_string(),
    })?;
    Ok(Output {
        file,
        after_each_call,
    })
}

fn document(arguments: &Value) -> Document {
    let created = CreationDate::new(2024, 2, 29, 12, 30, 59).unwrap();
    if arguments.is_null() {
        return Document::new(created);
    }
    let unit = match arguments[1].as_str().unwrap() {
        "mm" => Unit::Millimetre,
        "pt" => Unit::Point,
        other => panic!("unit {other}"),
    };
    let orientation = orientation(&arguments[0]).unwrap();
    Document::with_page(created, orientation, unit, size(&arguments[2]).unwrap()).unwrap()
}

type Hook = Box<dyn FnMut(&mut Document) -> tfpdf::Result<PageBreak> + Send>;

fn break_hook(rule: &Map<String, Value>) -> Hook {
    if rule.contains_key("accept") {
        assert_eq!(rule["accept"], false);
        return Box::new(|_| Ok(PageBreak::Stay));
    }
    let top = rule["top"].as_f64().unwrap();
    if let Some(columns) = rule.get("columns") {
        let columns: Vec<f64> = serde_json::from_value(columns.clone()).unwrap();
        let mut current = 0;
        return Box::new(move |pdf| {
            current = (current + 1) % columns.len();
            pdf.set_x(columns[current]);
            pdf.set_y_only(top);
            Ok(if current == 0 {
                PageBreak::NewPage
            } else {
                PageBreak::Stay
            })
        });
    }
    let source = SourcePdf::from_bytes(&read(rule["template"][0].as_str().unwrap())).unwrap();
    let number = u32::try_from(rule["template"][1].as_u64().unwrap()).unwrap();
    Box::new(move |pdf| {
        let x = pdf.x();
        let template = pdf.import_page(&source, number)?;
        use_imported(pdf, &template)?;
        pdf.set_xy(x, top);
        Ok(PageBreak::Stay)
    })
}

fn use_imported(pdf: &mut Document, template: &Template) -> tfpdf::Result<()> {
    let (width, height) = (template.width(), template.height());
    let orientation = if width > height {
        Orientation::Landscape
    } else {
        Orientation::Portrait
    };
    pdf.add_page(orientation, PageSize::Custom(width, height))?;
    pdf.use_template(template, 0.0, 0.0, width, height)?;
    Ok(())
}

/// Files and templates that later calls refer to.
#[derive(Default)]
struct Player {
    images: HashMap<String, Image>,
    sources: HashMap<String, SourcePdf>,
    source: Option<SourcePdf>,
    templates: Vec<Template>,
    last: usize,
}

/// Arguments after the name of the call.
struct Arguments<'a>(&'a [Value]);

impl Arguments<'_> {
    fn get(&self, index: usize) -> &Value {
        self.0.get(index).unwrap_or(&Value::Null)
    }

    fn number(&self, index: usize) -> f64 {
        self.get(index).as_f64().unwrap_or(0.0)
    }

    fn text(&self, index: usize) -> &str {
        self.get(index).as_str().unwrap_or_default()
    }

    fn link(&self, index: usize) -> Option<&str> {
        self.get(index).as_str().filter(|link| !link.is_empty())
    }

    fn flag(&self, index: usize) -> bool {
        self.get(index).as_bool().unwrap_or(false)
    }

    fn bytes(&self, index: usize) -> Vec<u8> {
        let value = self.get(index);
        let Some(hex) = value["bytes_hex"].as_str() else {
            return value.as_str().unwrap_or_default().into();
        };
        let digits = (0..hex.len()).step_by(2);
        digits
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    fn color(&self) -> Color {
        let level = |index| u8::try_from(self.get(index).as_u64().unwrap()).unwrap();
        match self.0.len() {
            1 => Color::gray(level(0)),
            3 => Color::rgb(level(0), level(1), level(2)),
            other => panic!("{other} colors"),
        }
    }

    fn border(&self, index: usize) -> Border {
        match self.get(index) {
            Value::Null => Border::None,
            Value::Number(number) if number.as_u64() == Some(0) => Border::None,
            Value::Number(number) if number.as_u64() == Some(1) => Border::Frame,
            Value::String(letters) => letters
                .chars()
                .map(|letter| match letter {
                    'L' => Sides::LEFT,
                    'T' => Sides::TOP,
                    'R' => Sides::RIGHT,
                    'B' => Sides::BOTTOM,
                    other => panic!("side {other}"),
                })
                .reduce(|all, side| all | side)
                .map_or(Border::None, Border::Sides),
            other => panic!("border {other}"),
        }
    }

    fn align(&self, index: usize, default: Align) -> Align {
        match self.get(index).as_str() {
            None => default,
            Some("C") => Align::Center,
            Some("R") => Align::Right,
            Some("J") => Align::Justify,
            Some(_) => Align::Left,
        }
    }
}

fn orientation(value: &Value) -> Option<Orientation> {
    match value.as_str().unwrap_or_default() {
        "" => None,
        "P" => Some(Orientation::Portrait),
        "L" => Some(Orientation::Landscape),
        other => panic!("orientation {other}"),
    }
}

fn size(value: &Value) -> Option<PageSize> {
    if let Some(sides) = value.as_array() {
        let side = |index: usize| sides[index].as_f64().unwrap();
        return Some(PageSize::Custom(side(0), side(1)));
    }
    match value.as_str()?.to_lowercase().as_str() {
        "a3" => Some(PageSize::A3),
        "a4" => Some(PageSize::A4),
        "a5" => Some(PageSize::A5),
        "letter" => Some(PageSize::Letter),
        "legal" => Some(PageSize::Legal),
        other => panic!("size {other}"),
    }
}

fn style(letters: &str) -> FontStyle {
    match (letters.contains('B'), letters.contains('I')) {
        (false, false) => FontStyle::Regular,
        (true, false) => FontStyle::Bold,
        (false, true) => FontStyle::Italic,
        (true, true) => FontStyle::BoldItalic,
    }
}

impl Player {
    fn play(&mut self, pdf: &mut Document, call: &Value) -> Outcome<Value> {
        let (name, arguments) = call.as_array().unwrap().split_first().unwrap();
        let a = Arguments(arguments);
        match name.as_str().unwrap() {
            "Image" => self.image(pdf, &a)?,
            "AddFont" => Self::add_font(pdf, &a)?,
            "setSourceFile" => return self.set_source(a.text(0)),
            "importPage" => {
                let source = self.source.as_ref().ok_or("no source")?;
                let number = u32::try_from(a.get(0).as_u64().unwrap())?;
                let template = pdf.import_page(source, number)?;
                self.last = template.number();
                if template.number() > self.templates.len() {
                    self.templates.push(template);
                }
                return Ok(json!(template.number()));
            }
            "UseImportedPage" => use_imported(pdf, &self.templates[self.last - 1])?,
            "getTemplateSize" => {
                let template = &self.templates[a.get(0).as_u64().unwrap() as usize - 1];
                let (w, h) = template.scaled(a.number(1), a.number(2));
                return Ok(json!({ "w": w, "h": h }));
            }
            "useTemplate" => {
                let template = &self.templates[a.get(0).as_u64().unwrap() as usize - 1];
                let [x, y, w, h] = [1, 2, 3, 4].map(|index| a.number(index));
                let (w, h) = pdf.use_template(template, x, y, w, h)?;
                return Ok(json!({ "w": w, "h": h }));
            }
            name if name.starts_with("Get") || name == "PageNo" => return query(pdf, name, &a),
            name => play_state(pdf, name, &a).unwrap_or_else(|| play_drawing(pdf, name, &a))?,
        }
        Ok(Value::Null)
    }

    fn add_font(pdf: &mut Document, a: &Arguments) -> Outcome<()> {
        assert!(a.flag(3));
        assert_eq!(a.text(2), "DejaVuSans.ttf");
        pdf.add_font(a.text(0), style(a.text(1)), &DEJAVU);
        Ok(())
    }

    fn image(&mut self, pdf: &mut Document, a: &Arguments) -> Outcome<()> {
        let file = a.text(0);
        if !self.images.contains_key(file) {
            let image = Image::from_bytes(&read(file))?;
            self.images.insert(file.to_owned(), image);
        }
        let (x, y) = (a.get(1).as_f64(), a.get(2).as_f64());
        let (w, h) = (a.number(3), a.number(4));
        Ok(pdf.image(&self.images[file], x, y, w, h, a.link(6))?)
    }

    fn set_source(&mut self, file: &str) -> Outcome<Value> {
        if !self.sources.contains_key(file) {
            let source = SourcePdf::from_bytes(&read(file))?;
            self.sources.insert(file.to_owned(), source);
        }
        let source = &self.sources[file];
        self.source = Some(source.clone());
        Ok(json!(source.page_count()))
    }
}

fn query(pdf: &Document, name: &str, a: &Arguments) -> Outcome<Value> {
    Ok(match name {
        "GetX" => json!(pdf.x()),
        "GetY" => json!(pdf.y()),
        "PageNo" => json!(pdf.page_number()),
        "GetStringWidth" => json!(pdf.string_width(a.bytes(0))?),
        other => panic!("call {other}"),
    })
}

/// Calls that set a value. `None` when the call is not one of them.
fn play_state(pdf: &mut Document, name: &str, a: &Arguments) -> Option<Outcome<()>> {
    match name {
        "SetFont" => {
            pdf.set_underline(a.text(1).contains('U'));
            let result = pdf.set_font(a.text(0), style(a.text(1)), a.number(2));
            return Some(result.map_err(Into::into));
        }
        "SetFontSize" => return Some(pdf.set_font_size(a.number(0)).map_err(Into::into)),
        "SetTextColor" => pdf.set_text_color(a.color()),
        "SetFillColor" => return Some(pdf.set_fill_color(a.color()).map_err(Into::into)),
        "SetDrawColor" => return Some(pdf.set_draw_color(a.color()).map_err(Into::into)),
        "SetLineWidth" => return Some(pdf.set_line_width(a.number(0)).map_err(Into::into)),
        "SetLeftMargin" => pdf.set_left_margin(a.number(0)),
        "SetTopMargin" => pdf.set_top_margin(a.number(0)),
        "SetRightMargin" => pdf.set_right_margin(a.number(0)),
        "SetAutoPageBreak" => pdf.set_auto_page_break(a.flag(0), a.number(1)),
        "SetX" => pdf.set_x(a.number(0)),
        "SetY" => pdf.set_y(a.number(0)),
        "SetXY" => pdf.set_xy(a.number(0), a.number(1)),
        "Ln" => pdf.ln(a.get(0).as_f64()),
        "SetTitle" => pdf.set_title(a.text(0), a.flag(1)),
        "SetAuthor" => pdf.set_author(a.text(0), a.flag(1)),
        "SetSubject" => pdf.set_subject(a.text(0), a.flag(1)),
        "SetKeywords" => pdf.set_keywords(a.text(0), a.flag(1)),
        "SetCreator" => pdf.set_creator(a.text(0), a.flag(1)),
        "SetProtection" => return Some(protect(pdf, a)),
        _ => return None,
    }
    Some(Ok(()))
}

fn protect(pdf: &mut Document, a: &Arguments) -> Outcome<()> {
    let mut allowed = Vec::new();
    for right in a.get(0).as_array().unwrap() {
        allowed.push(match right.as_str().unwrap() {
            "print" => Permission::Print,
            "modify" => Permission::Modify,
            "copy" => Permission::Copy,
            "annot-forms" => Permission::AnnotForms,
            // The library takes an enum, so an unknown right cannot reach it.
            other => return Err(format!("no permission {other}").into()),
        });
    }
    let owner = a.get(2).as_str();
    Ok(pdf.set_protection(&allowed, a.text(1), owner)?)
}

fn play_drawing(pdf: &mut Document, name: &str, a: &Arguments) -> Outcome<()> {
    let [n0, n1, n2, n3] = [0, 1, 2, 3].map(|index| a.number(index));
    match name {
        "AddPage" => pdf.add_page(orientation(a.get(0)), size(a.get(1)))?,
        "Text" => pdf.text(n0, n1, a.bytes(2))?,
        "Line" => pdf.line(n0, n1, n2, n3)?,
        "Rect" => {
            let paint = match a.text(4) {
                "F" => Paint::Fill,
                "DF" | "FD" => Paint::FillAndStroke,
                _ => Paint::Stroke,
            };
            pdf.rect(n0, n1, n2, n3, paint)?;
        }
        "Cell" => {
            let cell = Cell {
                border: a.border(3),
                next: match a.number(4) as u8 {
                    0 => Next::Right,
                    1 => Next::Line,
                    _ => Next::Below,
                },
                align: a.align(5, Align::Left),
                fill: a.flag(6),
                link: a.link(7),
            };
            pdf.cell(n0, n1, a.bytes(2), cell)?;
        }
        "MultiCell" => {
            let align = a.align(4, Align::Justify);
            pdf.multi_cell(n0, n1, a.bytes(2), a.border(3), align, a.flag(5))?;
        }
        "Write" => pdf.write_text(n0, a.bytes(1), a.link(2))?,
        other => panic!("call {other}"),
    }
    Ok(())
}
