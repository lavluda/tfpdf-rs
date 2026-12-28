use crate::core_font::CoreFont;
use crate::document::{ActiveFont, finite};
use crate::number::{dec2, fixed};
use crate::rules::Place;
use crate::{
    Align, Border, Cell, Document, Error, Font, FontDefinition, FontStyle, Next, Paint, Result,
    Rules, Sides,
};
use std::collections::BTreeSet;

/// A font of the document. Its position gives the name: `F1`, `F2` and so on.
pub(crate) struct DocumentFont {
    family: String,
    style: FontStyle,
    pub(crate) kind: FontKind,
}

pub(crate) enum FontKind {
    Core(CoreFont),
    Defined(FontDefinition),
    /// The font and the codes that the text uses.
    Unicode(Font, BTreeSet<u16>),
}

impl FontKind {
    /// Characters of a text. Only a Unicode font takes more than one byte for a character.
    pub(crate) fn characters(&self, text: &[u8]) -> Result<Vec<char>> {
        Ok(match self {
            Self::Core(_) | Self::Defined(_) => text.iter().copied().map(char::from).collect(),
            Self::Unicode(..) => std::str::from_utf8(text)?.chars().collect(),
        })
    }

    /// Width in 1/1000 of the size.
    pub(crate) fn width(&self, character: char, rules: Rules) -> f64 {
        let byte = u8::try_from(character);
        match self {
            Self::Core(font) => byte.map_or(0.0, |byte| f64::from(font.width(byte))),
            Self::Defined(font) => byte.map_or(0.0, |byte| font.width(byte)),
            Self::Unicode(font, _) => f64::from(font.width(character, rules)),
        }
    }

    /// Embeds the characters from space to 9, which replace the alias for the number of pages.
    pub(crate) fn use_digits(&mut self) {
        if let Self::Unicode(_, used) = self {
            used.extend(0x20..=0x39);
        }
    }

    pub(crate) fn is_unicode(&self) -> bool {
        matches!(self, Self::Unicode(..))
    }

    fn measure(&self, text: &[char], rules: Rules) -> f64 {
        if !self.is_unicode() && rules.measures_nothing(text) {
            return 0.0;
        }
        text.iter()
            .map(|character| self.width(*character, rules))
            .fold(0.0, |sum, width| sum + width)
    }

    /// Contents of a PDF string.
    fn encode(&mut self, text: &[char], rules: Rules, place: Place) -> Vec<u8> {
        let mut encoded = Vec::with_capacity(text.len() * 2);
        for character in text {
            match self {
                Self::Core(_) | Self::Defined(_) => {
                    let byte = u8::try_from(*character).unwrap_or(b'?');
                    escape(byte, rules, place, &mut encoded);
                }
                Self::Unicode(_, used) => {
                    for unit in character.encode_utf16(&mut [0; 2]) {
                        used.insert(*unit);
                        for byte in unit.to_be_bytes() {
                            escape(byte, rules, Place::Other, &mut encoded);
                        }
                    }
                }
            }
        }
        encoded
    }
}

fn escape(byte: u8, rules: Rules, place: Place, encoded: &mut Vec<u8>) {
    match rules.escape(byte, place) {
        Some(letter) => encoded.extend([b'\\', letter]),
        None => encoded.push(byte),
    }
}

impl Document {
    /// Adds a Unicode font. The name ignores case. A second call for the same family and style
    /// does nothing.
    pub fn add_font(&mut self, family: &str, style: FontStyle, font: &Font) {
        let kind = FontKind::Unicode(font.clone(), BTreeSet::new());
        self.add_font_kind(family, style, kind);
    }

    /// Adds a font from a font definition file of FPDF. Its text is bytes in the encoding of the
    /// font, not UTF-8. Names work as in [`add_font`](Self::add_font).
    pub fn add_font_definition(&mut self, family: &str, style: FontStyle, font: &FontDefinition) {
        self.add_font_kind(family, style, FontKind::Defined(font.clone()));
    }

    fn add_font_kind(&mut self, family: &str, style: FontStyle, kind: FontKind) {
        let family = family.to_lowercase();
        if self.find_font(&family, style).is_none() {
            self.fonts.push(DocumentFont {
                family,
                style,
                kind,
            });
        }
    }

    /// Adds a standard font before its first use, which only decides its number in the file.
    pub fn add_standard_font(&mut self, family: &str, style: FontStyle) -> Result<()> {
        self.activate(family.to_lowercase(), style).map(drop)
    }

    fn find_font(&self, family: &str, style: FontStyle) -> Option<usize> {
        self.fonts
            .iter()
            .position(|font| font.family == family && font.style == style)
    }

    /// Takes an added font, or one of the standard fonts Courier, Helvetica, Arial, Times, Symbol
    /// and ZapfDingbats. An empty family keeps the family, and size 0 keeps the size.
    pub fn set_font(&mut self, family: &str, style: FontStyle, size: f64) -> Result<()> {
        if !size.is_finite() || size < 0.0 {
            return Err(Error::InvalidNumber);
        }
        let family = match (&self.style.font, family) {
            (Some(font), "") => font.family.clone(),
            _ => family.to_lowercase(),
        };
        let style = match family.as_str() {
            "symbol" | "zapfdingbats" => FontStyle::Regular,
            _ => style,
        };
        #[expect(clippy::float_cmp, reason = "only the same size keeps the font active")]
        let same_size = size == 0.0 || size == self.style.font_size;
        // Arial becomes Helvetica below, so it never counts as active.
        let active = self.style.font.as_ref();
        if same_size && active.is_some_and(|font| font.family == family && font.style == style) {
            return Ok(());
        }
        self.style.font = Some(self.activate(family, style)?);
        if size != 0.0 {
            self.style.font_size = size;
        }
        if !self.is_open() {
            return Ok(());
        }
        self.write_font()
    }

    fn activate(&mut self, family: String, style: FontStyle) -> Result<ActiveFont> {
        if let Some(index) = self.find_font(&family, style) {
            return Ok(ActiveFont {
                index,
                family,
                style,
            });
        }
        let Some(core) = CoreFont::find(&family, style) else {
            return Err(Error::UnknownFont { family, style });
        };
        let family = match core {
            CoreFont::Helvetica(_) => "helvetica".to_owned(),
            _ => family,
        };
        let index = self.find_font(&family, style).unwrap_or_else(|| {
            self.fonts.push(DocumentFont {
                family: family.clone(),
                style,
                kind: FontKind::Core(core),
            });
            self.fonts.len() - 1
        });
        Ok(ActiveFont {
            index,
            family,
            style,
        })
    }

    /// Changes only the size, in points.
    pub fn set_font_size(&mut self, size: f64) -> Result<()> {
        if !size.is_finite() || size <= 0.0 {
            return Err(Error::InvalidNumber);
        }
        #[expect(clippy::float_cmp, reason = "only the same size keeps the font active")]
        if size == self.style.font_size {
            return Ok(());
        }
        self.style.font_size = size;
        if !self.is_open() || self.style.font.is_none() {
            return Ok(());
        }
        self.write_font()
    }

    /// Draws a line under all text that follows.
    pub fn set_underline(&mut self, on: bool) {
        self.style.underline = on;
    }

    /// Family of the active font in lower case. Arial is `helvetica`.
    pub fn font_family(&self) -> Option<&str> {
        self.style.font.as_ref().map(|font| font.family.as_str())
    }

    pub fn font_style(&self) -> Option<FontStyle> {
        self.style.font.as_ref().map(|font| font.style)
    }

    /// Font size in points.
    pub fn font_size(&self) -> f64 {
        self.style.font_size
    }

    pub(crate) fn write_font(&mut self) -> Result<()> {
        let index = self.style.font.as_ref().ok_or(Error::NoFont)?.index;
        let size = dec2(self.style.font_size);
        self.write(format!("BT /F{} {size} Tf ET", index + 1))
    }

    pub(crate) fn font(&self) -> Result<&FontKind> {
        let active = self.style.font.as_ref().ok_or(Error::NoFont)?;
        let font = self.fonts.get(active.index).ok_or(Error::NoFont)?;
        Ok(&font.kind)
    }

    fn encode(&mut self, text: &[char], place: Place) -> Result<Vec<u8>> {
        let active = self.style.font.as_ref().ok_or(Error::NoFont)?;
        let font = self.fonts.get_mut(active.index).ok_or(Error::NoFont)?;
        Ok(font.kind.encode(text, self.rules, place))
    }

    /// Font size in the unit of the document.
    pub(crate) fn font_height(&self) -> f64 {
        self.style.font_size / self.scale
    }

    /// Width of a text in the active font.
    ///
    /// With the rules of tFPDF 1.24, the text `0` alone measures 0 in a standard font.
    pub fn string_width(&self, text: impl AsRef<[u8]>) -> Result<f64> {
        let characters = self.font()?.characters(text.as_ref())?;
        self.measure(&characters)
    }

    pub(crate) fn measure(&self, text: &[char]) -> Result<f64> {
        Ok(self.font()?.measure(text, self.rules) * self.font_height() / 1000.0)
    }

    /// Writes a text with its baseline at `y`. The position stays, and no page break happens.
    ///
    /// A standard font takes the bytes as WinAnsi, and a font definition in its own encoding. A Unicode
    /// font needs UTF-8.
    pub fn text(&mut self, x: f64, y: f64, text: impl AsRef<[u8]>) -> Result<()> {
        finite([x, y])?;
        let characters = self.font()?.characters(text.as_ref())?;
        let mut line = self.show_string(x, y, &characters, Place::Other)?;
        self.finish_text(x, y, &characters, &mut line)?;
        self.write(self.in_text_color(line))
    }

    fn show_string(&mut self, x: f64, y: f64, text: &[char], place: Place) -> Result<Vec<u8>> {
        let mut line = format!("BT {} {} Td (", self.across(x), self.up(y)).into_bytes();
        line.append(&mut self.encode(text, place)?);
        line.extend(b") Tj ET");
        Ok(line)
    }

    /// Word spacing has no effect on two-byte codes, so the gaps are part of the text.
    fn show_justified(&mut self, x: f64, y: f64, text: &[char]) -> Result<Vec<u8>> {
        let gap = self.word_spacing * self.scale * 1000.0 / self.style.font_size;
        // `0.0 - 0.0` is 0, and `-0.0` would print a sign.
        let shift = fixed(0.0 - gap.trunc(), 0);
        let mut line = format!("BT 0 Tw {} {} Td [", self.across(x), self.up(y)).into_bytes();
        for (index, word) in text.split(|character| *character == ' ').enumerate() {
            if index > 0 {
                line.extend(format!("{shift}(").into_bytes());
                line.append(&mut self.encode(&[' '], Place::Other)?);
                line.extend(b") ");
            }
            line.push(b'(');
            line.append(&mut self.encode(word, Place::Other)?);
            line.extend(b") ");
        }
        line.extend(b"] TJ ET");
        Ok(line)
    }

    /// Adds the underline.
    fn finish_text(&self, x: f64, y: f64, text: &[char], line: &mut Vec<u8>) -> Result<()> {
        if !self.style.underline || text.is_empty() {
            return Ok(());
        }
        let (position, thickness) = match self.font()? {
            FontKind::Core(_) => (-100.0, 50.0),
            FontKind::Defined(font) => {
                let font = font.data();
                (font.underline_position, font.underline_thickness)
            }
            FontKind::Unicode(font, _) => {
                let metrics = font.metrics();
                (
                    f64::from(metrics.underline_position),
                    f64::from(metrics.underline_thickness),
                )
            }
        };
        let spaces = text.iter().filter(|character| **character == ' ');
        let width = spaces.fold(self.measure(text)?, |width, _| width + self.word_spacing);
        let y = y - position / 1000.0 * self.font_height();
        let height = dec2(-thickness / 1000.0 * self.style.font_size);
        let (x, y, width) = (self.across(x), self.up(y), self.across(width));
        line.extend(format!(" {x} {y} {width} {height} re f").into_bytes());
        Ok(())
    }

    /// The fill color also colors text, so another text color needs its own group.
    fn in_text_color(&self, line: Vec<u8>) -> Vec<u8> {
        if self.style.text == self.style.fill {
            return line;
        }
        let color = self
            .style
            .text
            .map_or_else(|| "0 g".to_owned(), crate::Color::fill);
        let mut group = format!("q {color} ").into_bytes();
        group.extend(line);
        group.extend(b" Q");
        group
    }

    /// Draws a cell with one line of text at the current position. It breaks the page first when
    /// it does not fit. Width 0 reaches the right margin. A text that is too wide is not cut.
    pub fn cell(
        &mut self,
        width: f64,
        height: f64,
        text: impl AsRef<[u8]>,
        cell: Cell<'_>,
    ) -> Result<()> {
        let characters = match text.as_ref() {
            [] => Vec::new(),
            text => self.font()?.characters(text)?,
        };
        self.draw_cell(width, height, &characters, cell)
    }

    pub(crate) fn draw_cell(
        &mut self,
        w: f64,
        h: f64,
        text: &[char],
        cell: Cell<'_>,
    ) -> Result<()> {
        self.need_page()?;
        self.make_room(h)?;
        let w = if w == 0.0 {
            self.width - self.margins.right - self.x
        } else {
            w
        };
        finite([w, h, self.x, self.y])?;
        let mut line = self.cell_box(w, h, cell).into_bytes();
        if !text.is_empty() {
            line.append(&mut self.cell_text(w, h, text, cell)?);
        }
        if !line.is_empty() {
            self.write(line)?;
        }
        self.last_height = h;
        match cell.next {
            Next::Right => self.x += w,
            Next::Line => {
                self.y += h;
                self.x = self.margins.left;
            }
            Next::Below => self.y += h,
        }
        Ok(())
    }

    fn cell_box(&self, w: f64, h: f64, cell: Cell<'_>) -> String {
        let (x, y) = (self.x, self.y);
        let paint = match (cell.fill, cell.border) {
            (true, Border::Frame) => Some(Paint::FillAndStroke),
            (true, _) => Some(Paint::Fill),
            (false, Border::Frame) => Some(Paint::Stroke),
            (false, _) => None,
        };
        let mut parts = String::new();
        if let Some(paint) = paint {
            parts.push_str(&self.rect_operators(x, y, w, h, paint));
            parts.push(' ');
        }
        if let Border::Sides(sides) = cell.border {
            for (side, [x1, y1, x2, y2]) in [
                (Sides::LEFT, [x, y, x, y + h]),
                (Sides::TOP, [x, y, x + w, y]),
                (Sides::RIGHT, [x + w, y, x + w, y + h]),
                (Sides::BOTTOM, [x, y + h, x + w, y + h]),
            ] {
                if sides.has(side) {
                    parts.push_str(&self.line_operators(x1, y1, x2, y2));
                    parts.push(' ');
                }
            }
        }
        parts
    }

    fn cell_text(&mut self, w: f64, h: f64, text: &[char], cell: Cell<'_>) -> Result<Vec<u8>> {
        let text_width = self.measure(text)?;
        let indent = match cell.align {
            Align::Right => w - self.margins.cell - text_width,
            Align::Center => (w - text_width) / 2.0,
            Align::Left | Align::Justify => self.margins.cell,
        };
        let (x, middle) = (self.x + indent, self.y + 0.5 * h);
        let baseline = middle + 0.3 * self.font_height();
        let mut line = if self.word_spacing > 0.0 && self.font()?.is_unicode() {
            self.show_justified(x, baseline, text)?
        } else {
            self.show_string(x, baseline, text, Place::CoreCell)?
        };
        self.finish_text(x, baseline, text, &mut line)?;
        if let Some(link) = cell.link {
            let size = self.font_height();
            self.link(x, middle - 0.5 * size, text_width, size, link)?;
        }
        Ok(self.in_text_color(line))
    }
}
