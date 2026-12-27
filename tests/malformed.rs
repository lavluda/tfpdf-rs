//! Damaged input must give an error or a document, never a panic or an endless loop.

use std::time::{Duration, Instant};
use tfpdf::{Cell, CreationDate, Document, Font, FontStyle, Image, Import, PageBox, SourcePdf};

const WITH_LINKS: Import = Import {
    page_box: PageBox::Art,
    group: false,
    links: true,
};

fn read(file: &str) -> Vec<u8> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/files/");
    std::fs::read(format!("{folder}{file}")).unwrap()
}

fn document() -> Document {
    let mut pdf = Document::new(CreationDate::new(2024, 1, 1, 0, 0, 0).unwrap());
    pdf.add_page(None, None).unwrap();
    pdf
}

/// Damages a file in many ways that are the same in each run.
fn damaged(file: &[u8], count: usize) -> impl Iterator<Item = Vec<u8>> {
    let mut state = 0x2545_F491_4F6C_DD1D_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state >> 1).unwrap() % limit
    };
    (0..count).map(move |round| {
        let mut file = file.to_vec();
        if round % 4 == 0 {
            file.truncate(random(file.len()));
            return file;
        }
        for _ in 0..=random(4) {
            let at = random(file.len());
            file[at] = match round % 4 {
                1 => 0xFF,
                2 => b'0' + u8::try_from(random(10)).unwrap(),
                _ => u8::try_from(random(256)).unwrap(),
            };
        }
        file
    })
}

fn in_time(check: impl FnOnce()) {
    let start = Instant::now();
    check();
    assert!(
        start.elapsed() < Duration::from_secs(120),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn damaged_images() {
    in_time(|| {
        for name in [
            "rgb.png",
            "rgba.png",
            "gray-alpha.png",
            "palette-transparent.png",
            "rgb.jpg",
            "cmyk.jpg",
            "plain.gif",
            "interlaced.gif",
            "transparent.gif",
        ] {
            for file in damaged(&read(name), 5000) {
                if let Ok(image) = Image::from_bytes(&file) {
                    let mut pdf = document();
                    pdf.image(&image, 10.0, 10.0, 20.0, 20.0, None).unwrap();
                    pdf.finish().unwrap();
                }
            }
        }
    });
}

#[test]
fn damaged_sources() {
    in_time(|| {
        for name in [
            "template-1.4.pdf",
            "template-1.5-object-streams.pdf",
            "template-1.6.pdf",
            "source-links.pdf",
            "source-filters.pdf",
            "source-page-tree.pdf",
        ] {
            for file in damaged(&read(name), 5000) {
                let Ok(source) = SourcePdf::from_bytes(&file) else {
                    continue;
                };
                let mut pdf = document();
                for number in 1..=u32::try_from(source.page_count()).unwrap() {
                    if let Ok(template) = pdf.import_page_with(&source, number, WITH_LINKS) {
                        let _ = pdf.use_template(&template, 0.0, 0.0, None, None);
                    }
                }
                let _ = pdf.finish();
            }
        }
    });
}

#[test]
fn damaged_fonts() {
    let mut file = read("DejaVuSans.ttf");
    let tables = file[..400].to_vec();
    in_time(|| {
        // The table directory first, because random damage seldom hits it.
        for start in damaged(&tables, 40).filter(|start| start.len() == tables.len()) {
            file[..400].copy_from_slice(&start);
            use_font(&file);
        }
        file[..400].copy_from_slice(&tables);
        for file in damaged(&file, 10) {
            use_font(&file);
        }
    });
}

fn use_font(file: &[u8]) {
    let Ok(font) = Font::from_bytes(file) else {
        return;
    };
    let mut pdf = document();
    pdf.add_font("damaged", FontStyle::Regular, &font);
    pdf.set_font("damaged", FontStyle::Regular, 12.0).unwrap();
    pdf.cell(0.0, 10.0, "Żółć é \u{fb01}", Cell::default())
        .unwrap();
    let _ = pdf.finish();
}

/// The font with other contents in some of its tables.
fn font_with(changed: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let file = read("DejaVuSans.ttf");
    let number = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
    let count = usize::from(u16::from_be_bytes([file[4], file[5]]));
    let mut directory = file[..12].to_vec();
    let mut contents = Vec::new();
    for entry in (0..count).map(|index| 12 + 16 * index) {
        let name = &file[entry..entry + 4];
        let start = usize::try_from(number(entry + 8)).unwrap();
        let length = usize::try_from(number(entry + 12)).unwrap();
        let change = changed.iter().find(|(known, _)| *known == name);
        let table = change.map_or(&file[start..start + length], |(_, table)| table);
        let start = 12 + 16 * count + contents.len();
        directory.extend(&file[entry..entry + 8]);
        directory.extend(u32::try_from(start).unwrap().to_be_bytes());
        directory.extend(u32::try_from(table.len()).unwrap().to_be_bytes());
        contents.extend(table);
        contents.resize(contents.len().next_multiple_of(4), 0);
    }
    [directory, contents].concat()
}

#[test]
fn hostile_fonts() {
    // Many entries for one subtable.
    let map = |count: u16, subtable: &[u8]| {
        let entry = [&[0, 0, 0, 3], &(4 + 8 * u32::from(count)).to_be_bytes()[..]].concat();
        let start = [&[0, 0], &count.to_be_bytes()[..]].concat();
        [start, entry.repeat(count.into()), subtable.to_vec()].concat()
    };
    // Format 4 with no characters, and format 13 with groups that are above U+FFFF.
    let empty = [
        0, 4, 0, 24, 0, 0, 0, 2, 0, 2, 0, 0, 0, 0, 255, 255, 0, 0, 255, 255, 0, 1, 0, 0,
    ];
    let mut groups = vec![0, 13, 0, 0];
    for value in [16 + 12 * 40_000_u32, 0, 40_000] {
        groups.extend(value.to_be_bytes());
    }
    groups.extend([0, 16, 0, 0, 0, 16, 0, 1, 0, 0, 0, 1].repeat(40_000));
    // Every second glyph is as long as the whole table.
    let shared = |outlines: u32| [[0; 4], outlines.to_be_bytes()].concat().repeat(500);

    let refused = |changed: &[(&[u8; 4], Vec<u8>)]| {
        let error = Font::from_bytes(font_with(changed)).unwrap_err();
        assert!(matches!(error, tfpdf::Error::InvalidFont(_)), "{error}");
        error.to_string()
    };
    assert!(Font::from_bytes(font_with(&[])).is_ok());
    assert!(Font::from_bytes(font_with(&[(b"cmap", map(10, &empty))])).is_ok());
    assert!(refused(&[(b"cmap", map(4000, &empty))]).contains("character map"));
    assert!(refused(&[(b"cmap", map(1, &groups))]).contains("character map"));
    let glyphs = [(b"loca", shared(1000)), (b"glyf", vec![0; 1000])];
    assert!(refused(&glyphs).contains("overlap"));
    // Names that end after 64 KB, together or each, and too many of them.
    let names = |records: &[[u16; 2]]| {
        let count = u16::try_from(records.len()).unwrap();
        let mut table = [0, count, 6_u16.wrapping_add(count.wrapping_mul(12))].to_vec();
        for [length, start] in records {
            table.extend([3, 1, 0x409, 6, *length, *start]);
        }
        let mut table: Vec<u8> = table.into_iter().flat_map(u16::to_be_bytes).collect();
        table.resize(table.len() + 0x1_0000, 0);
        table
    };
    use_font(&font_with(&[(b"name", names(&[[40_000, 0]]))]));
    assert!(Font::from_bytes(font_with(&[(b"name", names(&[[40_000, 0]; 9]))])).is_ok());
    for records in [
        vec![[40_000, 30_000]],
        vec![[40_000, 0], [40_000, 2]],
        vec![[2, 0]; 6000],
    ] {
        assert!(refused(&[(b"name", names(&records))]).contains("names"));
    }
    // The directory names a table twice, or is out of order.
    let mut file = font_with(&[]);
    file.copy_within(12..16, 28);
    assert!(Font::from_bytes(file).is_err());
    let mut file = font_with(&[(b"name", names(&[[40_000, 30_000]]))]);
    let count = usize::from(u16::from_be_bytes([file[4], file[5]]));
    file[12..12 + 16 * count].rotate_left(16 * (count - 2));
    assert!(Font::from_bytes(file).is_err());
}

/// A file with one page, whose entries and other objects the test chooses.
fn hostile(page: &str, objects: &[&str]) -> Vec<u8> {
    let page = format!("<</Type/Page/Parent 2 0 R {page}>>");
    let mut all = vec![
        "<</Type/Catalog/Pages 2 0 R>>",
        "<</Type/Pages/Kids[3 0 R]/Count 1>>",
    ];
    all.push(&page);
    all.extend(objects);
    let mut file = "%PDF-1.4\n".to_owned();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", all.len() + 1);
    for (index, object) in all.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", file.len());
        file += &format!("{} 0 obj\n{object}\nendobj\n", index + 1);
    }
    let start = file.len();
    let size = all.len() + 1;
    file += &table;
    file += &format!("trailer\n<</Size {size}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF");
    file.into_bytes()
}

fn import(file: &[u8]) -> tfpdf::Result<Vec<u8>> {
    let source = SourcePdf::from_bytes(file)?;
    let mut pdf = document();
    let template = pdf.import_page(&source, 1)?;
    pdf.use_template(&template, 0.0, 0.0, None, None)?;
    pdf.finish()
}

#[test]
fn hostile_sources() {
    let size = "/MediaBox[0 0 100 100]";
    in_time(|| {
        assert!(import(&hostile(size, &[])).is_ok());
        // A parent that is its own child.
        assert!(import(&hostile("/Parent 3 0 R", &[])).is_err());
        // No size, no area, and numbers that are too large.
        assert!(import(&hostile("", &[])).is_err());
        assert!(import(&hostile("/MediaBox[0 0 0 100]", &[])).is_err());
        let huge = format!("/MediaBox[0 0 {} 100]", "9".repeat(60));
        assert!(import(&hostile(&huge, &[])).is_err());
        // Resources that refer to themselves, and to an object that is not there.
        let page = format!("{size}/Resources 4 0 R");
        assert!(import(&hostile(&page, &["<</Font 4 0 R/XObject<</X 9 0 R>>>>"])).is_ok());
        // Deep nesting.
        let page = format!(
            "{size}/Resources<</A {}{}>>",
            "[".repeat(50_000),
            "]".repeat(50_000)
        );
        let _ = import(&hostile(&page, &[]));
        // Content that does not unpack, and content that is no stream.
        let page = format!("{size}/Contents 4 0 R");
        let stream = "<</Length 4/Filter/FlateDecode>>stream\nabcd\nendstream";
        assert!(import(&hostile(&page, &[stream])).is_err());
        assert!(import(&hostile(&page, &["(text)"])).is_err());
        // A row length that does not fit in memory.
        let columns =
            "/Filter/LZWDecode/DecodeParms<</Predictor 12/Colors 9999999999/Columns 9999999999>>";
        let stream = format!("<</Length 4{columns}>>stream\nabcd\nendstream");
        let _ = import(&hostile(&page, &[&stream]));
    });
}

#[test]
fn hostile_cross_reference_streams() {
    in_time(|| {
        for entries in [
            "/W[0 0 0]/Index[0 999999999999]",
            "/W [ 1 99999999999999 1 ]",
            "/W[1 2 1]/Index[0 999999999999]",
            "/W[1 2 1]/Filter/FlateDecode/DecodeParms<</Predictor 12/Columns 9999999999999999>>",
            "/W 5 0 R",
        ] {
            let file = format!(
                "%PDF-1.5\n1 0 obj\n<</Type/XRef/Size 9/Length 4{entries}/Root 2 0 R>>stream\n\
                 abcd\nendstream\nendobj\nstartxref\n9\n%%EOF"
            );
            assert!(SourcePdf::from_bytes(file.as_bytes()).is_err(), "{entries}");
        }
    });
}

#[test]
fn hostile_links() {
    let import = |annotations: &str, objects: &[&str]| {
        let page = format!("/MediaBox[0 0 100 100]/Annots {annotations}");
        let source = SourcePdf::from_bytes(&hostile(&page, objects)).unwrap();
        let mut pdf = document();
        let template = pdf.import_page_with(&source, 1, WITH_LINKS).unwrap();
        pdf.use_template(&template, 0.0, 0.0, None, None).unwrap();
        let file = lopdf::Document::load_mem(&pdf.finish().unwrap()).unwrap();
        let page = file.page_iter().next().unwrap();
        let links = file.get_dictionary(page).unwrap().get(b"Annots");
        links.map_or(0, |links| links.as_array().unwrap().len())
    };
    let link = |entries: &str| {
        let action = "/A<</S/URI/URI(https://example.org)>>";
        format!("[<</Subtype/Link{action}{entries}>>]")
    };
    let rectangle = "/Rect[10 10 20 20]";
    assert_eq!(import(&link(rectangle), &[]), 1);
    for entries in [
        "",
        "/Rect 7",
        "/Rect[10 10 20]",
        "/Rect[10 10 (a) 20]",
        "/Rect[10 10 10 20]",
        "/Rect 9 0 R",
        "/Rect[10 10 20 20]/QuadPoints[1 2 3]",
        "/Rect[10 10 20 20]/QuadPoints(text)",
        "/Rect[10 10 20 20]/Border 4 0 R",
    ] {
        // Object 4 refers to itself.
        assert_eq!(import(&link(entries), &["[4 0 R]"]), 0, "{entries}");
    }
    for annotations in ["7", "[7 null 9 0 R]", "4 0 R", "9 0 R"] {
        assert_eq!(import(annotations, &["[4 0 R]"]), 0, "{annotations}");
    }
}
