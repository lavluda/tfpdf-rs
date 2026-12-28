//! All places where the behaviour depends on the version that a document follows.

use crate::InfoText;
use crate::number::{dec2, fixed};

/// The version of tFPDF that the output follows.
///
/// The versions differ in escapes, a few text widths, the way templates are written and the
/// document information. See section 12 of `SPEC.md`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rules {
    /// tFPDF 1.33 with FPDI 2.6. Version 1.34 gives the same document, except for its name as the producer.
    #[default]
    Tfpdf133,
    /// tFPDF 1.24 with FPDI 1.
    Tfpdf124,
}

/// Where a string stands in the content.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// A standard font in a cell.
    CoreCell,
    /// Text outside a cell, and every string in a Unicode font.
    Other,
}

impl Rules {
    /// The letter after the backslash, when the byte needs one.
    pub(crate) fn escape(self, byte: u8, place: Place) -> Option<u8> {
        match (self, byte) {
            (_, b'(' | b')' | b'\\') => Some(byte),
            (Self::Tfpdf124, _) if place == Place::CoreCell => None,
            (_, b'\r') => Some(b'r'),
            (Self::Tfpdf124, b'\n') => Some(b'n'),
            (Self::Tfpdf124, b'\t') => Some(b't'),
            _ => None,
        }
    }

    /// The old version takes the text `0` in a standard font for empty.
    pub(crate) fn measures_nothing(self, text: &[char]) -> bool {
        self == Self::Tfpdf124 && text == ['0']
    }

    /// Width of a character from U+10000 to U+1FFFF, for which a font code has no glyph.
    pub(crate) fn supplementary_width(self, default: u16) -> u16 {
        match self {
            Self::Tfpdf133 => default,
            Self::Tfpdf124 => 0,
        }
    }

    pub(crate) fn template_name(self, index: usize) -> String {
        match self {
            Self::Tfpdf133 => format!("TPL{index}"),
            Self::Tfpdf124 => format!("TPL{}", index + 1),
        }
    }

    /// Operators that draw a template. `matrix` holds the scale and the position.
    pub(crate) fn draw_template(self, index: usize, [sx, sy, left, bottom]: [f64; 4]) -> String {
        let [sx, sy, left, bottom] = [sx, sy, left, bottom].map(|value| fixed(value, 4));
        let matrix = format!("{sx} 0 0 {sy} {left} {bottom} cm");
        let name = self.template_name(index);
        match self {
            Self::Tfpdf133 => format!("q 0 J 1 w 0 j 0 G 0 g {matrix} /{name} Do Q"),
            Self::Tfpdf124 => format!("q 0 J 1 w 0 j 0 G 0 g\nq {matrix}\n/{name} Do Q\nQ"),
        }
    }

    /// A number in the box of an imported page.
    pub(crate) fn box_number(self, value: f64) -> String {
        match self {
            Self::Tfpdf133 => {
                let number = fixed(value, 5);
                number
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            }
            Self::Tfpdf124 => dec2(value),
        }
    }

    /// If a page with one content stream keeps it as it is, with its filter.
    pub(crate) fn copies_single_stream(self) -> bool {
        self == Self::Tfpdf133
    }

    /// Joins the unpacked content streams of an imported page.
    pub(crate) fn join(self, parts: &[Vec<u8>]) -> Vec<u8> {
        match self {
            Self::Tfpdf133 => parts.join(&b'\n'),
            Self::Tfpdf124 => {
                let ended = parts.iter().flat_map(|part| [part.as_slice(), b" "]);
                ended.collect::<Vec<_>>().concat()
            }
        }
    }

    pub(crate) fn producer(self) -> &'static str {
        match self {
            Self::Tfpdf133 => "tFPDF 1.33",
            Self::Tfpdf124 => "1.7",
        }
    }

    /// Bytes of a value in the document information. `None` leaves the value out.
    pub(crate) fn information(self, text: InfoText<'_>) -> Option<Vec<u8>> {
        match (self, text) {
            (Self::Tfpdf124, InfoText::Unicode("") | InfoText::Latin1([])) => None,
            (Self::Tfpdf124, InfoText::Latin1(bytes)) => Some(bytes.to_vec()),
            (Self::Tfpdf124, InfoText::Unicode(text)) => Some(utf16(text)),
            (Self::Tfpdf133, InfoText::Unicode(text)) => Some(plain_or_utf16(text)),
            (Self::Tfpdf133, InfoText::Latin1(bytes)) => {
                let text: String = bytes.iter().copied().map(char::from).collect();
                Some(plain_or_utf16(&text))
            }
        }
    }
}

/// UTF-16 with a byte order mark, when ASCII is not enough.
pub(crate) fn plain_or_utf16(text: &str) -> Vec<u8> {
    if text.is_ascii() {
        text.into()
    } else {
        utf16(text)
    }
}

fn utf16(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().flat_map(u16::to_be_bytes);
    [0xFE, 0xFF].into_iter().chain(units).collect()
}
