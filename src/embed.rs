use crate::output::{compressed, integer};
use crate::text::FontKind;
use crate::{Error, Font, Result};
use lopdf::{Dictionary, Object, ObjectId, dictionary};
use std::collections::BTreeSet;
use std::fmt::Write;
use subsetter::GlyphRemapper;

const SPACE: u16 = 0x20;
const SYMBOLIC: i64 = 4;
const FIXED_PITCH: i64 = 1;
const ITALIC: i64 = 64;
const FORCE_BOLD: i64 = 1 << 18;

pub(crate) fn add_font(pdf: &mut lopdf::Document, font: &FontKind) -> Result<ObjectId> {
    match font {
        FontKind::Core(font) => {
            let (name, is_win_ansi) = font.base_font();
            let mut entries = dictionary! {
                "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name,
            };
            if is_win_ansi {
                entries.set("Encoding", "WinAnsiEncoding");
            }
            Ok(pdf.add_object(entries))
        }
        FontKind::Unicode(font, used) => add_unicode_font(pdf, font, used),
    }
}

/// The codes in the text are UTF-16 units. A separate stream maps them to the glyphs of the subset.
fn add_unicode_font(
    pdf: &mut lopdf::Document,
    font: &Font,
    used: &BTreeSet<u16>,
) -> Result<ObjectId> {
    let mut used = used.clone();
    used.insert(SPACE);
    let mut subset = GlyphRemapper::new();
    let mut code_to_glyph = vec![0; 2 * (usize::from(u16::MAX) + 1)];
    let mut widths = Vec::new();
    for code in used {
        let Some((glyph, width)) = font.glyph(code) else {
            continue;
        };
        let slot = code_to_glyph
            .as_chunks_mut::<2>()
            .0
            .get_mut(usize::from(code));
        if let Some(slot) = slot {
            slot.copy_from_slice(&subset.remap(glyph).to_be_bytes());
        }
        widths.push(i64::from(code).into());
        widths.push(vec![i64::from(width).into()].into());
    }
    let program = subsetter::subset(font.file(), 0, &subset)
        .map_err(|_| Error::InvalidFont("the used glyphs cannot be extracted"))?;

    let name = format!("MPDFAA+{}", font.metrics().name);
    let descriptor = add_descriptor(pdf, font, &name, &program)?;
    let map = pdf.add_object(compressed(Dictionary::new(), &code_to_glyph)?);
    let to_unicode = pdf.add_object(compressed(Dictionary::new(), identity_cmap().as_bytes())?);
    let descendant = pdf.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "CIDFontType2",
        "BaseFont" => name.as_str(),
        "CIDSystemInfo" => dictionary! {
            "Registry" => Object::string_literal("Adobe"),
            "Ordering" => Object::string_literal("Identity"),
            "Supplement" => 0,
        },
        "FontDescriptor" => descriptor,
        "DW" => i64::from(font.metrics().default_width),
        "W" => Object::Array(widths),
        "CIDToGIDMap" => map,
    });
    Ok(pdf.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => name,
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![descendant.into()],
        "ToUnicode" => to_unicode,
    }))
}

fn add_descriptor(
    pdf: &mut lopdf::Document,
    font: &Font,
    name: &str,
    program: &[u8],
) -> Result<ObjectId> {
    let metrics = font.metrics();
    let length = dictionary! { "Length1" => integer(program.len())? };
    let file = pdf.add_object(compressed(length, program)?);
    let mut flags = SYMBOLIC;
    if metrics.fixed_pitch {
        flags |= FIXED_PITCH;
    }
    if metrics.italic_angle != 0.0 {
        flags |= ITALIC;
    }
    if metrics.bold {
        flags |= FORCE_BOLD;
    }
    let bbox: Vec<Object> = metrics.bbox.map(Object::from).to_vec();
    Ok(pdf.add_object(dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => name,
        "Ascent" => metrics.ascent,
        "Descent" => metrics.descent,
        "CapHeight" => metrics.cap_height,
        "Flags" => flags,
        "FontBBox" => bbox,
        "ItalicAngle" => metrics.italic_angle,
        "StemV" => metrics.stem_v,
        "MissingWidth" => i64::from(metrics.default_width),
        "FontFile2" => file,
    }))
}

/// A range may change only the last byte of a code, and a block holds at most 100 ranges.
fn identity_cmap() -> String {
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let rows: Vec<u8> = (0..=u8::MAX).collect();
    for block in rows.chunks(100) {
        let ranges = block.iter().fold(String::new(), |mut ranges, row| {
            // Writing to a string cannot fail.
            let _ = writeln!(ranges, "<{row:02X}00> <{row:02X}FF> <{row:02X}00>");
            ranges
        });
        cmap.push_str(&format!(
            "{} beginbfrange\n{ranges}endbfrange\n",
            block.len()
        ));
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    cmap
}
