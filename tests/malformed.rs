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
