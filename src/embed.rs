use crate::definition::pdf_number;
use crate::output::{Output, compressed, integer};
use crate::text::FontKind;
use crate::{Error, Font, FontDefinition, Result};
use lopdf::{Dictionary, Object, ObjectId, Stream, dictionary};
use std::collections::BTreeSet;
use std::fmt::Write;
use subsetter::GlyphRemapper;

const SPACE: u16 = 0x20;
const SYMBOLIC: i64 = 4;
const FIXED_PITCH: i64 = 1;
const ITALIC: i64 = 64;
const FORCE_BOLD: i64 = 1 << 18;

pub(crate) fn add_font(output: &mut Output, font: &FontKind) -> Result<ObjectId> {
    match font {
        FontKind::Core(font) => {
            let (name, is_win_ansi) = font.base_font();
            let mut entries = dictionary! {
                "Type" => "Font", "Subtype" => "Type1", "BaseFont" => name,
            };
            if is_win_ansi {
                entries.set("Encoding", "WinAnsiEncoding");
            }
            Ok(output.pdf.add_object(entries))
        }
        FontKind::Defined(font) => add_defined_font(output, font),
        FontKind::Unicode(font, used) => add_unicode_font(&mut output.pdf, font, used),
    }
}

fn add_defined_font(output: &mut Output, font: &FontDefinition) -> Result<ObjectId> {
    let font = font.data();
    let name = font.name.as_str();
    let mut descriptor = dictionary! { "Type" => "FontDescriptor", "FontName" => name };
    for (key, value) in &font.descriptor {
        descriptor.set(key.as_str(), value.clone());
    }
    if let Some(program) = &font.program {
        let mut entries = dictionary! { "Length1" => program.length1 };
        if let Some(length2) = program.length2 {
            entries.set("Length2", length2);
            entries.set("Length3", 0);
        }
        if program.is_compressed {
            entries.set("Filter", "FlateDecode");
        }
        let file = Stream::new(entries, program.bytes.clone());
        let key = if font.is_type1 {
            "FontFile"
        } else {
            "FontFile2"
        };
        descriptor.set(key, output.pdf.add_object(file));
    }
    let widths = font.widths.iter().skip(usize::from(SPACE));
    let widths: Vec<Object> = widths.map(|width| pdf_number(*width)).collect();
    let mut entries = dictionary! {
        "Type" => "Font",
        "Subtype" => if font.is_type1 { "Type1" } else { "TrueType" },
        "BaseFont" => name,
        "FirstChar" => i64::from(SPACE),
        "LastChar" => 255,
        "Widths" => output.pdf.add_object(widths),
        "FontDescriptor" => output.pdf.add_object(descriptor),
    };
    if font.has_encoding {
        let encoding: Object = match &font.differences {
            Some(differences) => dictionary! {
                "Type" => "Encoding",
                "BaseEncoding" => "WinAnsiEncoding",
                "Differences" => differences.clone(),
            }
            .into(),
            None => "WinAnsiEncoding".into(),
        };
        entries.set("Encoding", encoding);
    }
    if let Some(unicode) = &font.unicode {
        let map = byte_cmap(unicode);
        entries.set(
            "ToUnicode",
            output.add_stream(Dictionary::new(), map.as_bytes())?,
        );
    }
    Ok(output.pdf.add_object(entries))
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

/// Maps the bytes of a text to Unicode.
fn byte_cmap(codes: &[(i64, Option<i64>, i64)]) -> String {
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n\
         12 dict begin\n\
         begincmap\n\
         /CIDSystemInfo\n\
         <</Registry (Adobe)\n\
         /Ordering (UCS)\n\
         /Supplement 0\n\
         >> def\n\
         /CMapName /Adobe-Identity-UCS def\n\
         /CMapType 2 def\n\
         1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
    );
    let ranges = codes.iter().filter_map(|(code, count, target)| {
        let last = code + (*count)? - 1;
        Some(format!("<{code:02X}> <{last:02X}> <{target:04X}>\n"))
    });
    let single = codes.iter().filter(|(_, count, _)| count.is_none());
    let single = single.map(|(code, _, target)| format!("<{code:02X}> <{target:04X}>\n"));
    for (kind, lines) in [
        ("bfrange", ranges.collect::<Vec<_>>()),
        ("bfchar", single.collect()),
    ] {
        for block in lines.chunks(100) {
            let count = block.len();
            let lines = block.concat();
            cmap.push_str(&format!("{count} begin{kind}\n{lines}end{kind}\n"));
        }
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend");
    cmap
}
