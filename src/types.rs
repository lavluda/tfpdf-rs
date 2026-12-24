use crate::number::fixed;
use crate::{Error, Link, Result, Rules};
use std::ops::BitOr;

/// Direction of a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    #[default]
    Portrait,
    Landscape,
}

/// Unit of all positions and sizes except font sizes, which are in points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unit {
    #[default]
    Millimetre,
    Centimetre,
    Inch,
    Point,
}

impl Unit {
    pub(crate) fn points(self) -> f64 {
        match self {
            Self::Millimetre => 72.0 / 25.4,
            Self::Centimetre => 72.0 / 2.54,
            Self::Inch => 72.0,
            Self::Point => 1.0,
        }
    }
}

/// Size of a page. The orientation decides which side is the width.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PageSize {
    A3,
    #[default]
    A4,
    A5,
    Letter,
    Legal,
    /// Two sides in the unit of the document, in any order.
    Custom(f64, f64),
}

impl PageSize {
    /// Width and height in the unit of the document.
    pub(crate) fn sides(self, orientation: Orientation, scale: f64) -> Result<(f64, f64)> {
        let points = |short: f64, long: f64| (short / scale, long / scale);
        let (short, long) = match self {
            Self::A3 => points(841.89, 1190.55),
            Self::A4 => points(595.28, 841.89),
            Self::A5 => points(420.94, 595.28),
            Self::Letter => points(612.0, 792.0),
            Self::Legal => points(612.0, 1008.0),
            Self::Custom(a, b) => (a.min(b), a.max(b)),
        };
        if !(short.is_finite() && long.is_finite() && short > 0.0) {
            return Err(Error::InvalidNumber);
        }
        Ok(match orientation {
            Orientation::Portrait => (short, long),
            Orientation::Landscape => (long, short),
        })
    }
}

/// Style of a font family.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FontStyle {
    #[default]
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

/// A gray or RGB color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(Channels);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channels {
    Gray(u8),
    Rgb(u8, u8, u8),
}

impl Color {
    pub const fn gray(level: u8) -> Self {
        Self(Channels::Gray(level))
    }

    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        match (red, green, blue) {
            (0, 0, 0) => Self::gray(0),
            _ => Self(Channels::Rgb(red, green, blue)),
        }
    }

    fn operands(self) -> (String, bool) {
        let part = |level: u8| fixed(f64::from(level) / 255.0, 3);
        match self.0 {
            Channels::Gray(level) => (part(level), false),
            Channels::Rgb(r, g, b) => (format!("{} {} {}", part(r), part(g), part(b)), true),
        }
    }

    pub(crate) fn fill(self) -> String {
        let (operands, rgb) = self.operands();
        format!("{operands} {}", if rgb { "rg" } else { "g" })
    }

    pub(crate) fn stroke(self) -> String {
        let (operands, rgb) = self.operands();
        format!("{operands} {}", if rgb { "RG" } else { "G" })
    }
}

/// How `rect` draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Paint {
    #[default]
    Stroke,
    Fill,
    FillAndStroke,
}

impl Paint {
    pub(crate) fn operator(self) -> &'static str {
        match self {
            Self::Stroke => "S",
            Self::Fill => "f",
            Self::FillAndStroke => "B",
        }
    }
}

/// A set of sides of a cell: `Sides::LEFT | Sides::TOP`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sides(u8);

impl Sides {
    pub const LEFT: Self = Self(1);
    pub const TOP: Self = Self(2);
    pub const RIGHT: Self = Self(4);
    pub const BOTTOM: Self = Self(8);
    pub const ALL: Self = Self(15);

    pub(crate) fn has(self, side: Self) -> bool {
        self.0 & side.0 != 0
    }

    pub(crate) fn without(self, side: Self) -> Self {
        Self(self.0 & !side.0)
    }
}

impl BitOr for Sides {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Border of a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Border {
    #[default]
    None,
    /// One rectangle. `multi_cell` draws it as four sides around all lines.
    Frame,
    Sides(Sides),
}

/// Position of text in a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    /// Only `multi_cell` justifies. A single cell is left aligned.
    Justify,
}

/// Position after a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Next {
    /// Right of the cell.
    #[default]
    Right,
    /// At the left margin, below the cell.
    Line,
    /// Below the cell, with the same x.
    Below,
}

/// Look of a cell. The default is a left aligned text without border, fill and link.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cell<'a> {
    pub border: Border,
    pub next: Next,
    pub align: Align,
    pub fill: bool,
    /// What a click on the text opens.
    pub link: Option<Link<'a>>,
}

/// Answer of the page break hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageBreak {
    /// Start a page of the same size. x stays, y becomes the top margin.
    NewPage,
    /// Go on at the position that the hook left.
    Stay,
}

/// A right that a protected file still gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Print,
    Modify,
    Copy,
    AnnotForms,
}

impl Permission {
    pub(crate) fn bit(self) -> i32 {
        match self {
            Self::Print => 4,
            Self::Modify => 8,
            Self::Copy => 16,
            Self::AnnotForms => 32,
        }
    }
}

/// What a new document starts with.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Setup {
    pub orientation: Orientation,
    pub unit: Unit,
    pub size: PageSize,
    pub rules: Rules,
}

/// A value in the document information.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoText<'a> {
    Unicode(&'a str),
    /// Bytes in ISO 8859-1. The rules of tFPDF 1.24 write them unchanged.
    Latin1(&'a [u8]),
}

impl<'a> From<&'a str> for InfoText<'a> {
    fn from(text: &'a str) -> Self {
        Self::Unicode(text)
    }
}

/// The creation date of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreationDate {
    year: u16,
    fields: [u8; 5],
    /// Minutes east of UTC.
    offset: Option<i16>,
}

impl CreationDate {
    pub fn new(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Result<Self> {
        let leap =
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
        let days = match month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => 0,
        };
        let valid = year <= 9999 && (1..=days).contains(&day);
        if !valid || hour > 23 || minute > 59 || second > 59 {
            return Err(Error::InvalidDate);
        }
        Ok(Self {
            year,
            fields: [month, day, hour, minute, second],
            offset: None,
        })
    }

    /// Adds the time zone, in minutes east of UTC.
    pub fn with_offset(self, minutes: i16) -> Result<Self> {
        if minutes.unsigned_abs() >= 24 * 60 {
            return Err(Error::InvalidDate);
        }
        Ok(Self {
            offset: Some(minutes),
            ..self
        })
    }

    pub(crate) fn pdf(self) -> String {
        let fields: String = self
            .fields
            .iter()
            .map(|part| format!("{part:02}"))
            .collect();
        let zone = self.offset.map_or_else(String::new, |minutes| {
            let sign = if minutes < 0 { '-' } else { '+' };
            let minutes = minutes.unsigned_abs();
            format!("{sign}{:02}'{:02}'", minutes / 60, minutes % 60)
        });
        format!("D:{:04}{fields}{zone}", self.year)
    }
}
