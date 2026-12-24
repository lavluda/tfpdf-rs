//! Behaviour that the recorded cases do not cover.

use lopdf::Object;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use tfpdf::{
    Align, Border, Cell, Color, CreationDate, Document, Error, Font, FontStyle, Image, PageBreak,
    Permission, SourcePdf,
};

const TEXT: &str = "The quick brown fox jumps over the lazy dog, then it rests near the river. ";

fn read(file: &str) -> Vec<u8> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/files/");
    std::fs::read(format!("{folder}{file}")).unwrap()
}

static DEJAVU: LazyLock<Font> = LazyLock::new(|| Font::from_bytes(read("DejaVuSans.ttf")).unwrap());

fn document() -> Document {
    Document::new(CreationDate::new(2024, 1, 1, 0, 0, 0).unwrap())
}

fn with_font(family: &str) -> Document {
    let mut pdf = document();
    pdf.add_font("DejaVu", FontStyle::Regular, &DEJAVU);
    pdf.set_font(family, FontStyle::Regular, 11.0).unwrap();
    pdf.add_page(None, None).unwrap();
    pdf
}

fn contents(file: &[u8]) -> Vec<String> {
    let pdf = lopdf::Document::load_mem(file).unwrap();
    let pages = pdf.page_iter();
    pages
        .map(|page| {
            let content = pdf.get_page_content(page).unwrap();
            content.into_iter().map(char::from).collect()
        })
        .collect()
}

/// The PHP library loses the spacing here and prints a warning.
#[test]
fn justified_text_continues_on_a_page_from_the_hook() {
    for family in ["Times", "DejaVu"] {
        let mut pdf = with_font(family);
        let design = SourcePdf::from_bytes(&read("template-1.4.pdf")).unwrap();
        pdf.on_page_break(move |pdf| {
            let x = pdf.x();
            pdf.add_page(None, None)?;
            let template = pdf.import_page(&design, 1)?;
            pdf.use_template(&template, 0.0, 0.0, 0.0, 0.0)?;
            pdf.set_xy(x, 40.0);
            Ok(PageBreak::Stay)
        });
        pdf.set_xy(30.0, 268.0);
        let text = TEXT.repeat(4);
        pdf.multi_cell(80.0, 6.0, text, Border::None, Align::Justify, false)
            .unwrap();
        let pages = contents(&pdf.finish().unwrap());

        assert_eq!(pages.len(), 2);
        assert!(pages[0].trim_end().ends_with(" Tw\n0 Tw"), "{family}");
        let after = pages[1].split("/TPL1 Do Q\nQ\n").nth(1).unwrap();
        let spacing = after.lines().next().unwrap().strip_suffix(" Tw").unwrap();
        assert!(spacing.parse::<f64>().unwrap() > 0.0, "{family}");
    }
}

#[test]
fn the_caller_can_ask_for_a_page_break() {
    let mut pdf = with_font("Times");
    pdf.set_xy(50.0, 100.0);
    pdf.break_page().unwrap();
    assert_eq!((pdf.page_number(), pdf.x()), (2, 50.0));

    pdf.set_auto_page_break(false, 0.0);
    pdf.break_page().unwrap();
    assert_eq!(pdf.page_number(), 2);
}

#[test]
fn a_footer_runs_once_for_each_page_and_cannot_start_one() {
    let runs = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&runs);
    let mut pdf = with_font("Times");
    pdf.on_footer(move |pdf| {
        counter.fetch_add(1, Ordering::Relaxed);
        pdf.set_xy(10.0, 290.0);
        // Too low for the page, but a footer never breaks it.
        pdf.cell(10.0, 50.0, "x", Cell::default())?;
        assert!(matches!(pdf.add_page(None, None), Err(Error::PageInFooter)));
        Ok(())
    });
    pdf.add_page(None, None).unwrap();
    assert_eq!(contents(&pdf.finish().unwrap()).len(), 2);
    assert_eq!(runs.load(Ordering::Relaxed), 2);
}

#[test]
fn an_error_in_a_hook_reaches_the_caller() {
    let mut pdf = with_font("Times");
    pdf.on_footer(|pdf| pdf.set_font("missing", FontStyle::Bold, 8.0));
    let result = pdf.add_page(None, None);
    assert!(matches!(result, Err(Error::UnknownFont { .. })));
    assert!(pdf.finish().is_err());
}

#[test]
fn a_document_can_move_to_another_thread() {
    let mut pdf = with_font("DejaVu");
    pdf.on_footer(|_| Ok(()));
    let file = std::thread::spawn(move || pdf.finish()).join().unwrap();
    assert!(file.unwrap().starts_with(b"%PDF-1.3"));
}

#[test]
fn a_random_owner_password_differs_each_time() {
    let owner = || {
        let mut pdf = document();
        pdf.set_protection(&[Permission::Print], "", None).unwrap();
        let file = lopdf::Document::load_mem(&pdf.finish().unwrap()).unwrap();
        file.encryption_state.unwrap().owner_value().to_vec()
    };
    assert_ne!(owner(), owner());
}

#[test]
fn equal_images_and_shared_source_objects_are_stored_once() {
    let mut pdf = document();
    pdf.add_page(None, None).unwrap();
    for _ in 0..2 {
        let image = Image::from_bytes(&read("rgb.png")).unwrap();
        pdf.image(&image, 10.0, 10.0, 20.0, 20.0, None).unwrap();
    }
    let source = SourcePdf::from_bytes(&read("template-1.6.pdf")).unwrap();
    let first = pdf.import_page(&source, 1).unwrap();
    assert_eq!(pdf.import_page(&source, 1).unwrap(), first);
    for number in 2..=5 {
        pdf.import_page(&source, number).unwrap();
    }
    let file = lopdf::Document::load_mem(&pdf.finish().unwrap()).unwrap();
    let count = |key: &[u8], name: &[u8]| {
        let objects = file.objects.values();
        let dictionaries = objects.filter_map(|object| match object {
            Object::Dictionary(entries) => Some(entries),
            Object::Stream(stream) => Some(&stream.dict),
            _ => None,
        });
        dictionaries
            .filter(|entries| {
                entries
                    .get(key)
                    .is_ok_and(|v| v.as_name().is_ok_and(|v| v == name))
            })
            .count()
    };
    assert_eq!(count(b"Subtype", b"Image"), 1);
    assert_eq!(count(b"Subtype", b"Form"), 5);
    assert_eq!(count(b"BaseFont", b"Helvetica"), 1);
}

#[test]
fn wrong_use_gives_an_error() {
    let mut pdf = document();
    assert!(matches!(pdf.line(1.0, 1.0, 2.0, 2.0), Err(Error::NoPage)));
    pdf.add_page(None, None).unwrap();
    assert!(matches!(pdf.text(1.0, 1.0, "x"), Err(Error::NoFont)));
    assert!(matches!(
        pdf.set_font("Times", FontStyle::Bold, f64::NAN),
        Err(Error::InvalidNumber)
    ));
    pdf.add_font("DejaVu", FontStyle::Regular, &DEJAVU);
    pdf.set_font("DejaVu", FontStyle::Regular, 11.0).unwrap();
    assert!(matches!(
        pdf.text(1.0, 1.0, b"\xFF"),
        Err(Error::InvalidUtf8(_))
    ));
    let wide = pdf.cell(f64::INFINITY, 5.0, "x", Cell::default());
    assert!(matches!(wide, Err(Error::InvalidNumber)));
    pdf.set_fill_color(Color::gray(3)).unwrap();
    assert!(CreationDate::new(2023, 2, 29, 0, 0, 0).is_err());
}

/// DejaVu with another weight and other licence bits.
fn changed_font(weight: u16, licence: u16) -> Result<Font, Error> {
    let mut file = read("DejaVuSans.ttf");
    let entry = file.windows(4).position(|tag| tag == b"OS/2").unwrap();
    let offset = u32::from_be_bytes(file[entry + 8..entry + 12].try_into().unwrap());
    let table = usize::try_from(offset).unwrap();
    file[table + 4..table + 6].copy_from_slice(&weight.to_be_bytes());
    file[table + 8..table + 10].copy_from_slice(&licence.to_be_bytes());
    Font::from_bytes(file)
}

#[test]
fn only_real_restrictions_refuse_a_font() {
    for licence in [0, 1, 3, 4, 6, 8] {
        assert!(changed_font(400, licence).is_ok(), "{licence:#x}");
    }
    for licence in [2, 0x100, 0x200, 0x300] {
        assert!(changed_font(400, licence).is_err(), "{licence:#x}");
    }
}

#[test]
fn a_heavy_font_has_the_bold_flag() {
    for (weight, want) in [(400, 4), (599, 4), (600, 262_148), (700, 262_148)] {
        let mut pdf = document();
        let font = changed_font(weight, 0).unwrap();
        pdf.add_font("Local", FontStyle::Regular, &font);
        pdf.set_font("Local", FontStyle::Regular, 11.0).unwrap();
        pdf.add_page(None, None).unwrap();
        pdf.text(20.0, 20.0, "a").unwrap();
        let file = lopdf::Document::load_mem(&pdf.finish().unwrap()).unwrap();
        let flags = file.objects.values().find_map(|object| {
            let descriptor = object.as_dict().ok()?;
            descriptor.get(b"Flags").ok()?.as_i64().ok()
        });
        assert_eq!(flags, Some(want), "{weight}");
    }
}

#[test]
fn a_justified_gap_below_one_unit_has_no_sign() {
    let mut pdf = with_font("DejaVu");
    let margins = 2.0 * 28.35 / (72.0 / 25.4) / 10.0;
    let width = pdf.string_width("aa bb").unwrap() + margins + 0.0005;
    pdf.multi_cell(width, 6.0, "aa bb cc", Border::None, Align::Justify, false)
        .unwrap();
    let page = contents(&pdf.finish().unwrap()).remove(0);
    assert!(page.contains(") 0("), "{page}");
    assert!(!page.contains("-0("), "{page}");
}
