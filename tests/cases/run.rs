//! Turns the recorded calls into calls of this library.

use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use tfpdf::{
    Align, Border, Cell, Color, CreationDate, Document, Font, FontDefinition, FontStyle, Image,
    Import, InfoText, Layout, Link, LinkId, Next, Orientation, PageBox, PageBreak, PageSize, Paint,
    Permission, Rules, Setup, Sides, SourcePdf, Template, Unit, Zoom,
};

static FONTS: LazyLock<HashMap<&str, Font>> = LazyLock::new(|| {
    let names = [
        "DejaVuSans.ttf",
        "DejaVuSansMono-Oblique.ttf",
        "DejaVuSansMono-BoldOblique.ttf",
    ];
    let font = |name| Font::from_bytes(read(&format!("files/{name}"))).unwrap();
    names.map(|name| (name, font(name))).into()
});

/// Font definition files, with the font files that they name.
const DEFINITIONS: [(&str, Option<&str>); 3] = [
    ("CevicheOne-Regular.php", Some("CevicheOne-Regular.z")),
    ("cmtt8.php", Some("cmtt8.pfb")),
    ("not-embedded.php", None),
];

pub struct Output {
    pub file: Vec<u8>,
    pub after_each_call: Vec<Value>,
}

pub struct Failure {
    /// -1 is the constructor, and the number of calls is the end of the document.
    pub call: i64,
    pub reason: String,
}

type Outcome<T> = Result<T, Box<dyn std::error::Error>>;

pub fn read(file: &str) -> Vec<u8> {
    std::fs::read(path(file)).unwrap()
}

fn path(file: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    folder.join(file)
}

fn page_box(name: &str) -> Outcome<PageBox> {
    Ok(match name.trim_start_matches('/') {
        "" | "CropBox" => PageBox::Crop,
        "MediaBox" => PageBox::Media,
        "BleedBox" => PageBox::Bleed,
        "TrimBox" => PageBox::Trim,
        "ArtBox" => PageBox::Art,
        other => return Err(format!("no box {other}").into()),
    })
}

pub fn run(case: &Value, rules: Rules) -> Result<Output, Failure> {
    let calls = case["calls"].as_array().unwrap();
    let failure = |call: usize, error: Box<dyn std::error::Error>| Failure {
        call: i64::try_from(call).unwrap(),
        reason: error.to_string(),
    };
    let mut player = Player {
        rules,
        ..Player::default()
    };
    let created = document(case, &player).map_err(|error| Failure {
        call: -1,
        reason: error.to_string(),
    })?;
    // `finish` takes the document, so calls after it have none.
    let mut pdf = Some(created);
    let mut file = Vec::new();
    let mut results = Results::default();
    for (index, call) in calls.iter().enumerate() {
        let name = call[0].as_str().unwrap();
        let mut state = Map::new();
        let returned = if name == "Close" || name == "Output" {
            check_destination(call).map_err(|error| failure(index, error))?;
            if let Some(pdf) = pdf.take() {
                results.page = pdf.page_number().max(1);
                results.position = (pdf.x(), pdf.y());
                file = pdf.finish().map_err(|error| failure(index, error.into()))?;
            }
            match name {
                "Output" => json!({ "pdf": true }),
                _ => Value::Null,
            }
        } else if let Some(pdf) = &mut pdf {
            let call = results.fill_in(call);
            let returned = player.play(pdf, &call);
            let returned = returned.map_err(|error| failure(index, error))?;
            results.page = pdf.page_number();
            results.position = (pdf.x(), pdf.y());
            returned
        } else if name == "PageNo" {
            json!(results.page)
        } else {
            return Err(failure(index, "`finish` took the document".into()));
        };
        if !returned.is_null() {
            let shown = if name == "importPage" && rules == Rules::Tfpdf133 {
                results.page_id(index, &returned)
            } else {
                returned.clone()
            };
            state.insert("returns".into(), shown);
        }
        results.returned.push(returned);
        if results.page > 0 || player.begun > 0 {
            state.insert("x".into(), json!(results.position.0));
            state.insert("y".into(), json!(results.position.1));
        }
        state.insert("page".into(), json!(results.page));
        results.states.push(Value::Object(state));
    }
    if let Some(pdf) = pdf {
        file = pdf
            .finish()
            .map_err(|error| failure(calls.len(), error.into()))?;
    }
    Ok(Output {
        file,
        after_each_call: results.states,
    })
}

/// What the calls returned, for later calls and for the comparison.
#[derive(Default)]
struct Results {
    returned: Vec<Value>,
    states: Vec<Value>,
    page: usize,
    position: (f64, f64),
}

impl Results {
    /// Replaces `{"result_of": n}` in the arguments.
    fn fill_in(&self, call: &Value) -> Value {
        let parts = call.as_array().unwrap().iter();
        parts
            .map(|part| match part["result_of"].as_u64() {
                Some(call) => self.returned[usize::try_from(call).unwrap()].clone(),
                None => part.clone(),
            })
            .collect()
    }

    /// The first call that returned the same id.
    fn page_id(&self, index: usize, id: &Value) -> Value {
        let earlier = self.returned.iter().zip(&self.states);
        let first = earlier
            .enumerate()
            .find(|(_, (returned, state))| {
                *returned == id && state["returns"]["page_id_of_call"].is_u64()
            })
            .map_or(index, |(first, _)| first);
        json!({ "page_id_of_call": first })
    }
}

fn check_destination(call: &Value) -> Outcome<()> {
    let is_known = |value: &Value| value.as_str().is_some_and(|text| "sS".contains(text));
    let arguments = &call.as_array().unwrap()[1..];
    if call[0] == "Close" || arguments.iter().any(is_known) {
        Ok(())
    } else {
        Err("the library has no output destinations".into())
    }
}

fn document(case: &Value, player: &Player) -> Outcome<Document> {
    let created = CreationDate::new(2024, 2, 29, 12, 30, 59).unwrap();
    let arguments = &case["document"];
    let rules = player.rules;
    let mut pdf = if arguments.is_null() && rules == Rules::default() {
        Document::new(created)
    } else {
        let unit = match arguments[1].as_str() {
            None | Some("mm") => Unit::Millimetre,
            Some("cm") => Unit::Centimetre,
            Some("in") => Unit::Inch,
            Some("pt") => Unit::Point,
            Some(other) => return Err(format!("no unit {other}").into()),
        };
        let setup = Setup {
            orientation: orientation(&arguments[0])?.unwrap_or_default(),
            unit,
            size: size(&arguments[2])?.unwrap_or_default(),
            rules,
        };
        Document::with_setup(created, setup)?
    };
    if rules == Rules::Tfpdf133 {
        // The recorder does the same.
        pdf.set_compression(false);
    }
    if let Some(calls) = case["footer"].as_array() {
        pdf.on_footer(page_hook(calls, player));
    }
    if let Some(calls) = case["header"].as_array() {
        pdf.on_header(page_hook(calls, player));
    }
    if let Some(rule) = case["page_break"].as_object() {
        let mut hook = break_hook(rule);
        pdf.on_page_break(move |pdf| hook(pdf));
    }
    Ok(pdf)
}

fn page_hook(
    calls: &[Value],
    player: &Player,
) -> impl FnMut(&mut Document) -> tfpdf::Result<()> + Send + 'static {
    let calls = calls.to_vec();
    let mut player = Player {
        rules: player.rules,
        links: Arc::clone(&player.links),
        ..Player::default()
    };
    move |pdf| {
        for call in &calls {
            let page = pdf.page_number().to_string();
            let text = call.to_string().replace("{page}", &page);
            let call = serde_json::from_str(&text).unwrap();
            player.play(pdf, &call).map_err(|_| tfpdf::Error::NoFont)?;
        }
        Ok(())
    }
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
    let size = PageSize::Custom(template.width(), template.height());
    pdf.add_page(template.orientation(), size)?;
    pdf.use_template(template, 0.0, 0.0, None, None)?;
    Ok(())
}

/// Files and templates that later calls refer to.
#[derive(Default)]
struct Player {
    images: HashMap<String, Image>,
    sources: HashMap<String, SourcePdf>,
    source: Option<SourcePdf>,
    /// By their index.
    templates: HashMap<usize, Template>,
    last: usize,
    /// Templates without an end.
    begun: usize,
    /// The hooks use the same links.
    links: Arc<Mutex<Vec<LinkId>>>,
    rules: Rules,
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

    fn link(&self, index: usize, links: &[LinkId]) -> Option<Link<'_>> {
        match self.get(index) {
            Value::Number(number) => {
                let number = usize::try_from(number.as_u64().unwrap()).unwrap();
                number.checked_sub(1).map(|index| links[index].into())
            }
            address => address
                .as_str()
                .filter(|address| !address.is_empty())
                .map(Link::Address),
        }
    }

    /// A size in the old version is 0 when it is missing.
    fn side(&self, index: usize, rules: Rules) -> Option<f64> {
        let side = self.get(index).as_f64();
        side.filter(|side| rules == Rules::Tfpdf133 || *side != 0.0)
    }

    fn flag(&self, index: usize) -> bool {
        self.get(index).as_bool().unwrap_or(false)
    }

    fn bytes(&self, index: usize) -> Vec<u8> {
        let value = self.get(index);
        if value.is_number() {
            return value.to_string().into();
        }
        let Some(hex) = value["bytes_hex"].as_str() else {
            return value.as_str().unwrap_or_default().into();
        };
        let digits = (0..hex.len()).step_by(2);
        digits
            .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
            .collect()
    }

    fn information<'b>(&self, bytes: &'b [u8]) -> InfoText<'b> {
        if self.flag(1) {
            InfoText::Unicode(std::str::from_utf8(bytes).unwrap())
        } else {
            InfoText::Latin1(bytes)
        }
    }

    /// PHP takes any number. The library takes only the levels that exist.
    fn color(&self) -> Outcome<Color> {
        let level = |index: usize| match self.0.get(index) {
            Some(level) => level
                .as_u64()
                .and_then(|level| u8::try_from(level).ok())
                .ok_or_else(|| format!("no color level {level}")),
            None => Ok(0),
        };
        Ok(match self.0.len() {
            1 => Color::gray(level(0)?),
            _ => Color::rgb(level(0)?, level(1)?, level(2)?),
        })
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

fn orientation(value: &Value) -> Outcome<Option<Orientation>> {
    match value.as_str().unwrap_or_default().to_lowercase().as_str() {
        "" => Ok(None),
        "p" | "portrait" => Ok(Some(Orientation::Portrait)),
        "l" | "landscape" => Ok(Some(Orientation::Landscape)),
        other => Err(format!("no orientation {other}").into()),
    }
}

fn size(value: &Value) -> Outcome<Option<PageSize>> {
    if let Some(sides) = value.as_array() {
        let side = |index: usize| sides[index].as_f64().unwrap();
        return Ok(Some(PageSize::Custom(side(0), side(1))));
    }
    Ok(Some(
        match value.as_str().unwrap_or_default().to_lowercase().as_str() {
            "" => return Ok(None),
            "a3" => PageSize::A3,
            "a4" => PageSize::A4,
            "a5" => PageSize::A5,
            "letter" => PageSize::Letter,
            "legal" => PageSize::Legal,
            other => return Err(format!("no size {other}").into()),
        },
    ))
}

fn style(letters: &str) -> FontStyle {
    let letters = letters.to_uppercase();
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
                let number = u32::try_from(a.get(0).as_i64().unwrap_or(1))?;
                let options = Import {
                    page_box: page_box(a.text(1))?,
                    group: a.get(2).as_bool().unwrap_or(true),
                    links: a.flag(3),
                };
                let template = pdf.import_page_with(source, number, options)?;
                self.last = template.index();
                self.templates.insert(template.index(), template);
                return Ok(self.number(template));
            }
            "beginTemplate" => {
                let (width, height) = (a.get(0).as_f64(), a.get(1).as_f64());
                pdf.begin_template(width, height, a.flag(2))?;
                self.begun += 1;
                return Ok(json!(self.templates.len() + self.begun - 1));
            }
            "endTemplate" => {
                if self.begun == 0 {
                    return Ok(json!(false));
                }
                let template = pdf.end_template()?;
                self.begun -= 1;
                self.templates.insert(template.index(), template);
                return Ok(json!(template.index()));
            }
            "UseImportedPage" => use_imported(pdf, &self.templates[&self.last])?,
            "getTemplateSize" | "getImportedPageSize" => {
                let Some(template) = self.template(a.get(0)) else {
                    return Ok(json!(false));
                };
                let sides = [1, 2].map(|index| a.side(index, self.rules));
                return Ok(self.size(template.scaled(sides[0], sides[1])?));
            }
            "useTemplate" | "useImportedPage" => {
                let template = self.template(a.get(0)).ok_or("no such template")?;
                let named = a.get(1);
                let position = |index: usize, name: &str| {
                    named[name].as_f64().unwrap_or_else(|| a.number(index))
                };
                let (x, y) = (position(1, "x"), position(2, "y"));
                let w = named["width"].as_f64().or(a.side(3, self.rules));
                let h = a.side(4, self.rules);
                let size = if a.flag(5) {
                    pdf.use_template_as_page(&template, x, y, w, h)?
                } else {
                    pdf.use_template(&template, x, y, w, h)?
                };
                return Ok(self.size(size));
            }
            "AddLink" => {
                let mut links = self.links.lock().unwrap();
                links.push(pdf.add_link());
                return Ok(json!(links.len()));
            }
            "SetLink" => {
                let link = self.links.lock().unwrap()[a.get(0).as_u64().unwrap() as usize - 1];
                let y = Some(a.number(1)).filter(|y| *y != -1.0);
                let page = a.get(2).as_u64().map(|page| page as usize);
                pdf.set_link(link, y, page)?;
            }
            "Link" => {
                let [x, y, w, h] = [0, 1, 2, 3].map(|index| a.number(index));
                let link = a.link(4, &self.links.lock().unwrap()).unwrap();
                pdf.link(x, y, w, h, link)?;
            }
            "AcceptPageBreak" => return Ok(json!(pdf.auto_page_break())),
            "Error" => return Err(a.text(0).into()),
            name if name.starts_with("Get") || name == "PageNo" => return query(pdf, name, &a),
            name => play_state(pdf, name, &a).unwrap_or_else(|| {
                // A clone, because a hook inside this call locks the links too.
                let links = self.links.lock().unwrap().clone();
                play_drawing(pdf, name, &a, &links)
            })?,
        }
        Ok(Value::Null)
    }

    fn add_font(pdf: &mut Document, a: &Arguments) -> Outcome<()> {
        if a.flag(3) {
            pdf.add_font(a.text(0), style(a.text(1)), &FONTS[a.text(2)]);
        } else if let Some((_, font_file)) = DEFINITIONS.iter().find(|(file, _)| *file == a.text(2))
        {
            let definition = read(&format!("files/definitions/{}", a.text(2)));
            let font_file = font_file.map(|file| read(&format!("files/definitions/{file}")));
            let font = FontDefinition::from_bytes(&definition, font_file.as_deref())?;
            pdf.add_font_definition(a.text(0), style(a.text(1)), &font);
        } else {
            pdf.add_standard_font(a.text(0), style(a.text(1)))?;
        }
        Ok(())
    }

    fn template(&self, number: &Value) -> Option<Template> {
        let number = usize::try_from(number.as_u64()?).ok()?;
        let first = usize::from(self.rules == Rules::Tfpdf124);
        self.templates.get(&(number - first)).copied()
    }

    fn number(&self, template: Template) -> Value {
        json!(template.index() + usize::from(self.rules == Rules::Tfpdf124))
    }

    fn size(&self, (width, height): (f64, f64)) -> Value {
        if self.rules == Rules::Tfpdf124 {
            return json!({ "w": width, "h": height });
        }
        let orientation = if width > height { "L" } else { "P" };
        json!({ "width": width, "height": height, "orientation": orientation })
    }

    fn image(&mut self, pdf: &mut Document, a: &Arguments) -> Outcome<()> {
        let file = a.text(0);
        if !self.images.contains_key(file) {
            let bytes = std::fs::read(path(file))?;
            let image = Image::from_bytes(&bytes)?;
            self.images.insert(file.to_owned(), image);
        }
        let (x, y) = (a.get(1).as_f64(), a.get(2).as_f64());
        let (w, h) = (a.number(3), a.number(4));
        let link = a.link(6, &self.links.lock().unwrap().clone());
        Ok(pdf.image(&self.images[file], x, y, w, h, link)?)
    }

    fn set_source(&mut self, file: &str) -> Outcome<Value> {
        if !self.sources.contains_key(file) {
            let source = SourcePdf::from_bytes(&std::fs::read(path(file))?)?;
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
        "GetPageWidth" => json!(pdf.page_width()),
        "GetPageHeight" => json!(pdf.page_height()),
        "GetStringWidth" => json!(pdf.string_width(a.bytes(0))?),
        other => panic!("call {other}"),
    })
}

/// Calls that set a value. `None` when the call is not one of them.
fn play_state(pdf: &mut Document, name: &str, a: &Arguments) -> Option<Outcome<()>> {
    match name {
        "SetFont" => {
            pdf.set_underline(a.text(1).to_uppercase().contains('U'));
            let result = pdf.set_font(a.text(0), style(a.text(1)), a.number(2));
            return Some(result.map_err(Into::into));
        }
        "SetFontSize" => return Some(pdf.set_font_size(a.number(0)).map_err(Into::into)),
        "SetTextColor" | "SetFillColor" | "SetDrawColor" => {
            return Some(set_color(pdf, name, a));
        }
        "SetLineWidth" => return Some(pdf.set_line_width(a.number(0)).map_err(Into::into)),
        "SetLeftMargin" => pdf.set_left_margin(a.number(0)),
        "SetTopMargin" => pdf.set_top_margin(a.number(0)),
        "SetRightMargin" => pdf.set_right_margin(a.number(0)),
        "SetAutoPageBreak" => pdf.set_auto_page_break(a.flag(0), a.number(1)),
        "SetMargins" => {
            let right = a.get(2).as_f64().unwrap_or(a.number(0));
            pdf.set_margins(a.number(0), a.number(1), right);
        }
        "SetCompression" => pdf.set_compression(a.flag(0)),
        "AliasNbPages" => {
            pdf.set_page_count_alias(a.get(0).as_str().unwrap_or("{nb}"));
        }
        "SetDisplayMode" => return Some(display_mode(pdf, a)),
        "SetX" => pdf.set_x(a.number(0)),
        "SetY" if a.get(1) == false => pdf.set_y_only(a.number(0)),
        "SetY" => pdf.set_y(a.number(0)),
        "SetXY" => pdf.set_xy(a.number(0), a.number(1)),
        "Ln" => pdf.ln(a.get(0).as_f64()),
        "SetTitle" => pdf.set_title(a.information(&a.bytes(0))),
        "SetAuthor" => pdf.set_author(a.information(&a.bytes(0))),
        "SetSubject" => pdf.set_subject(a.information(&a.bytes(0))),
        "SetKeywords" => pdf.set_keywords(a.information(&a.bytes(0))),
        "SetCreator" => pdf.set_creator(a.information(&a.bytes(0))),
        "SetProtection" => return Some(protect(pdf, a)),
        _ => return None,
    }
    Some(Ok(()))
}

fn set_color(pdf: &mut Document, name: &str, a: &Arguments) -> Outcome<()> {
    let color = a.color()?;
    match name {
        "SetTextColor" => pdf.set_text_color(color),
        "SetFillColor" => pdf.set_fill_color(color)?,
        _ => pdf.set_draw_color(color)?,
    }
    Ok(())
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

fn display_mode(pdf: &mut Document, a: &Arguments) -> Outcome<()> {
    let zoom = match a.get(0) {
        Value::Number(percent) => Zoom::Percent(percent.as_f64().unwrap()),
        _ => match a.text(0) {
            "default" => Zoom::Default,
            "fullpage" => Zoom::FullPage,
            "fullwidth" => Zoom::FullWidth,
            "real" => Zoom::Real,
            other => return Err(format!("no zoom {other}").into()),
        },
    };
    let layout = match a.text(1) {
        "" | "default" => Layout::Default,
        "single" => Layout::Single,
        "continuous" => Layout::Continuous,
        "two" => Layout::Two,
        other => return Err(format!("no layout {other}").into()),
    };
    Ok(pdf.set_display_mode(zoom, layout)?)
}

fn play_drawing(pdf: &mut Document, name: &str, a: &Arguments, links: &[LinkId]) -> Outcome<()> {
    let [n0, n1, n2, n3] = [0, 1, 2, 3].map(|index| a.number(index));
    match name {
        "AddPage" => {
            let (orientation, size) = (orientation(a.get(0))?, size(a.get(1))?);
            let degrees = i32::try_from(a.get(2).as_i64().unwrap_or(0))?;
            pdf.add_rotated_page(orientation, size, degrees)?;
        }
        "setPageFormat" => {
            let orientation = match a.text(1) {
                "P" => Orientation::Portrait,
                "L" => Orientation::Landscape,
                other => return Err(format!("no orientation {other}").into()),
            };
            pdf.set_page_format(size(a.get(0))?.unwrap(), orientation)?;
        }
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
                link: a.link(7, links),
            };
            pdf.cell(n0, n1, a.bytes(2), cell)?;
        }
        "MultiCell" => {
            let align = a.align(4, Align::Justify);
            pdf.multi_cell(n0, n1, a.bytes(2), a.border(3), align, a.flag(5))?;
        }
        "Write" => pdf.write_text(n0, a.bytes(1), a.link(2, links))?,
        other => panic!("call {other}"),
    }
    Ok(())
}
