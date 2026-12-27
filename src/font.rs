use crate::{Error, Result, Rules};
use std::collections::HashSet;
use std::fmt;
use std::num::NonZeroU16;
use std::sync::Arc;
use ttf_parser::{Face, GlyphId, Tag, cmap, loca};

// Values of `fsType` in the OS/2 table.
const RESTRICTED: u16 = 2;
const NO_SUBSET: u16 = 0x100;
const BITMAP_ONLY: u16 = 0x200;

/// Codes of one UTF-16 unit.
const CODES: u32 = 0x1_0000;

/// Steps to look up one code. Real fonts have a few subtables, which take 16 steps each.
const MAX_STEPS: usize = 16 * 1024;

/// A TrueType font for Unicode text. A clone is cheap, so read a font once and share it.
#[derive(Clone)]
pub struct Font(Arc<FontData>);

struct FontData {
    file: Vec<u8>,
    /// Glyph and width for each code. Glyph 0 means that the font lacks the character.
    glyphs: Vec<(u16, u16)>,
    metrics: Metrics,
}

/// Font values for the PDF, in 1/1000 of the size.
#[derive(Clone, Debug)]
pub(crate) struct Metrics {
    pub(crate) name: String,
    pub(crate) default_width: u16,
    pub(crate) ascent: i32,
    pub(crate) descent: i32,
    pub(crate) cap_height: i32,
    pub(crate) bbox: [i32; 4],
    pub(crate) stem_v: i32,
    pub(crate) italic_angle: f32,
    pub(crate) fixed_pitch: bool,
    pub(crate) bold: bool,
    pub(crate) underline_position: i32,
    pub(crate) underline_thickness: i32,
}

impl fmt::Debug for Font {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Font").field(&self.0.metrics.name).finish()
    }
}

impl Font {
    /// Reads a TrueType file. Fonts with PostScript outlines, collections and fonts whose licence
    /// bits forbid embedding or subsetting are refused.
    pub fn from_bytes(file: impl Into<Vec<u8>>) -> Result<Self> {
        let file = file.into();
        if file.starts_with(b"ttcf") {
            return Err(Error::InvalidFont("font collections are not supported"));
        }
        let face =
            Face::parse(&file, 0).map_err(|_| Error::InvalidFont("not a valid TrueType file"))?;
        check_face(&face)?;
        let metrics = Metrics::read(&face);
        let glyphs = (0..CODES).map(|code| glyph(&face, code)).collect();
        Ok(Self(Arc::new(FontData {
            file,
            glyphs,
            metrics,
        })))
    }

    pub(crate) fn file(&self) -> &[u8] {
        &self.0.file
    }

    pub(crate) fn metrics(&self) -> &Metrics {
        &self.0.metrics
    }

    /// Glyph and width of a code, when the font has the character.
    pub(crate) fn glyph(&self, code: u16) -> Option<(u16, u16)> {
        let found = self.0.glyphs.get(usize::from(code)).copied();
        found.filter(|(glyph, _)| *glyph != 0)
    }

    pub(crate) fn width(&self, character: char, rules: Rules) -> u16 {
        match u32::from(character) {
            code if code < CODES => u16::try_from(code)
                .ok()
                .and_then(|code| self.glyph(code))
                .map_or(0, |(_, width)| width),
            code if code < 2 * CODES => rules.supplementary_width(self.0.metrics.default_width),
            _ => self.0.metrics.default_width,
        }
    }
}

fn check_face(face: &Face<'_>) -> Result<()> {
    // With two tables of one name, the checks below could see another one than the subsetter.
    let mut tags = HashSet::new();
    let mut records = face.raw_face().table_records.into_iter();
    if !records.all(|record| tags.insert(record.tag)) {
        return Err(Error::InvalidFont("two tables have the same name"));
    }
    if face.tables().glyf.is_none() {
        return Err(Error::InvalidFont("no TrueType outlines"));
    }
    // Not `Face::permissions`: it takes a reserved bit of an old font for a restriction.
    let licence = table(face, b"OS/2")
        .get(8..10)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, u16::from_be_bytes);
    if licence == RESTRICTED || licence & (NO_SUBSET | BITMAP_ONLY) != 0 {
        return Err(Error::InvalidFont("the licence bits forbid embedding"));
    }
    if lookup_steps(face) > MAX_STEPS {
        return Err(Error::InvalidFont("the character map is too large"));
    }
    if has_shared_outlines(face) {
        return Err(Error::InvalidFont("the glyphs overlap"));
    }
    if !has_valid_names(face) {
        return Err(Error::InvalidFont("the names are damaged"));
    }
    Ok(())
}

/// Searches from the start, because a damaged directory can be out of order.
fn table<'a>(face: &Face<'a>, name: &[u8; 4]) -> &'a [u8] {
    let raw = face.raw_face();
    let mut records = raw.table_records.into_iter();
    let record = records.find(|record| record.tag == Tag::from_bytes(name));
    let range = record.and_then(|record| {
        let start = usize::try_from(record.offset).ok()?;
        let length = usize::try_from(record.length).ok()?;
        Some(start..start.checked_add(length)?)
    });
    range
        .and_then(|range| raw.data.get(range))
        .unwrap_or_default()
}

/// A code can need every subtable, and format 13 is searched from its first group of 12 bytes.
fn lookup_steps(face: &Face<'_>) -> usize {
    let groups = table(face, b"cmap").len() / 12;
    let maps = face.tables().cmap.into_iter();
    maps.flat_map(|map| map.subtables)
        .map(|subtable| match subtable.format {
            cmap::Format::ManyToOneRangeMappings(_) => groups,
            _ => 16,
        })
        .fold(0, usize::saturating_add)
}

/// If the glyphs are much longer than the table that holds them. Each used glyph is copied, so a
/// small file could need many gigabytes.
fn has_shared_outlines(face: &Face<'_>) -> bool {
    let outlines = table(face, b"glyf").len();
    let format = face.tables().head.index_to_location_format;
    // The subsetter takes every entry, also when the font claims to have fewer glyphs.
    let Some(places) = loca::Table::parse(NonZeroU16::MAX, format, table(face, b"loca")) else {
        return false;
    };
    let total = (0..places.len())
        .filter_map(|glyph| places.glyph_range(GlyphId(glyph)))
        .filter(|range| range.end <= outlines)
        .fold(0, |total: usize, range| total.saturating_add(range.len()));
    total > outlines.saturating_mul(4)
}

/// The subsetter counts in 16 bits and does not check, so the names that it copies must fit.
fn has_valid_names(face: &Face<'_>) -> bool {
    let table = table(face, b"name");
    let count = table.get(2..4).and_then(|bytes| bytes.try_into().ok());
    let count = usize::from(count.map_or(0, u16::from_be_bytes));
    let records = table.get(6..).unwrap_or_default().as_chunks::<12>().0;
    let copied = records
        .iter()
        .take(count)
        .filter_map(|record| match *record {
            [0, 0 | 3, _, _, _, _, 0, 0..=9 | 11..=14, l1, l2, o1, o2] => {
                Some((u16::from_be_bytes([l1, l2]), u16::from_be_bytes([o1, o2])))
            }
            _ => None,
        });
    let copied: Vec<(u16, u16)> = copied.collect();
    let texts: HashSet<&(u16, u16)> = copied.iter().collect();
    let length: usize = texts.iter().map(|(length, _)| usize::from(*length)).sum();
    6 + 12 * copied.len() <= usize::from(u16::MAX)
        && length <= usize::from(u16::MAX)
        && texts
            .iter()
            .all(|(length, start)| start.checked_add(*length).is_some())
}

fn glyph(face: &Face<'_>, code: u32) -> (u16, u16) {
    let found = char::from_u32(code).and_then(|character| face.glyph_index(character));
    found.map_or((0, 0), |glyph| (glyph.0, advance(face, glyph)))
}

fn advance(face: &Face<'_>, glyph: GlyphId) -> u16 {
    let units = f64::from(face.glyph_hor_advance(glyph).unwrap_or(0));
    whole(units * 1000.0 / f64::from(face.units_per_em()))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the cast saturates, and a width above 65 times the size has no meaning"
)]
fn whole(value: f64) -> u16 {
    value.round() as u16
}

impl Metrics {
    fn read(face: &Face<'_>) -> Self {
        let per_em = f64::from(face.units_per_em());
        #[expect(
            clippy::cast_possible_truncation,
            reason = "at most 32768 * 1000 / 16, see the range of units_per_em"
        )]
        let scaled = |units: i16| (f64::from(units) * 1000.0 / per_em).round() as i32;
        let header = &face.tables().hhea;
        let ascent = scaled(header.ascender);
        let bbox = face.global_bounding_box();
        // Whole part of (weight / 65)^2, without floats.
        let weight = i32::from(face.weight().to_number());
        let underline = face.underline_metrics();
        Self {
            name: postscript_name(face),
            default_width: advance(face, GlyphId(0)),
            ascent,
            descent: scaled(header.descender),
            cap_height: face.capital_height().map_or(ascent, scaled),
            bbox: [bbox.x_min, bbox.y_min, bbox.x_max, bbox.y_max].map(scaled),
            stem_v: 50_i32.saturating_add(weight.saturating_mul(weight) / (65 * 65)),
            italic_angle: face.italic_angle(),
            fixed_pitch: face.is_monospaced(),
            bold: weight >= 600,
            underline_position: underline.map_or(-100, |line| scaled(line.position)),
            underline_thickness: underline.map_or(50, |line| scaled(line.thickness)),
        }
    }
}

fn postscript_name(face: &Face<'_>) -> String {
    let name = face
        .names()
        .into_iter()
        .filter(|name| name.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
        .find_map(|name| name.to_string());
    let name: String = name
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_graphic)
        .collect();
    if name.is_empty() {
        "Unnamed".to_owned()
    } else {
        name
    }
}
