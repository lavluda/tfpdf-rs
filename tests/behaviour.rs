//! Behaviour that the recorded cases do not cover.

use lopdf::Object;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use tfpdf::{
    Align, Border, Cell, Color, CreationDate, Document, Error, Font, FontStyle, Image, Import,
    InfoText, Layout, Link, Orientation, PageBreak, PageSize, Permission, SourcePdf, Zoom,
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
            pdf.use_template(&template, 0.0, 0.0, None, None)?;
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
        let after = pages[1].split("/TPL0 Do Q\n").nth(1).unwrap();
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
        assert!(matches!(pdf.add_page(None, None), Err(Error::PageInHook)));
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

#[test]
fn links_need_a_place_in_the_same_document() {
    let mut other = document();
    other.add_link();
    let foreign = other.add_link();

    let mut pdf = with_font("DejaVu");
    let link = pdf.add_link();
    let area = |pdf: &mut Document, link| pdf.link(1.0, 1.0, 5.0, 5.0, Link::Internal(link));
    assert!(matches!(area(&mut pdf, foreign), Err(Error::UnknownLink)));
    let set = pdf.set_link(foreign, 0.0, 1);
    assert!(matches!(set, Err(Error::UnknownLink)));
    assert!(pdf.set_link(link, f64::NAN, 1).is_err());
    assert!(
        pdf.link(f64::INFINITY, 1.0, 1.0, 1.0, "https://example.org")
            .is_err()
    );
    area(&mut pdf, link).unwrap();
    assert!(matches!(pdf.finish(), Err(Error::LinkWithoutTarget)));

    for page in [0, 3, usize::MAX] {
        let mut pdf = with_font("DejaVu");
        let link = pdf.add_link();
        area(&mut pdf, link).unwrap();
        pdf.set_link(link, None, page).unwrap();
        assert!(matches!(pdf.finish(), Err(Error::LinkWithoutTarget)));
    }
}

#[test]
fn a_template_restores_the_document_and_the_font() {
    let mut pdf = with_font("DejaVu");
    pdf.set_xy(40.0, 50.0);
    pdf.begin_template(80.0, 30.0, false).unwrap();
    assert_eq!((pdf.page_width(), pdf.page_height()), (80.0, 30.0));
    assert!(matches!(pdf.add_page(None, None), Err(Error::InTemplate)));
    assert!(matches!(
        pdf.set_page_format(PageSize::A5, Orientation::Portrait),
        Err(Error::InTemplate)
    ));
    pdf.set_font("Times", FontStyle::Bold, 20.0).unwrap();
    pdf.cell(0.0, 200.0, "inside", Cell::default()).unwrap();
    let template = pdf.end_template().unwrap();
    assert!(matches!(pdf.end_template(), Err(Error::TemplatePair)));

    assert_eq!((pdf.x(), pdf.y(), pdf.page_number()), (40.0, 50.0, 1));
    assert_eq!((pdf.font_family(), pdf.font_size()), (Some("dejavu"), 11.0));
    let size = pdf.use_template(&template, 0.0, 0.0, 40.0, None).unwrap();
    assert_eq!(size, (40.0, 15.0));
    assert!(pdf.use_template(&template, 0.0, 0.0, 0.0, None).is_err());
    pdf.cell(20.0, 5.0, "after", Cell::default()).unwrap();
    let pages = contents(&pdf.finish().unwrap());
    assert!(pages[0].contains("\0a\0f\0t\0e\0r"));

    let mut pdf = document();
    pdf.begin_template(None, None, false).unwrap();
    assert!(matches!(pdf.finish(), Err(Error::TemplatePair)));
}

#[test]
fn a_header_cannot_start_a_page() {
    let mut pdf = document();
    pdf.on_header(|pdf| {
        assert!(matches!(pdf.add_page(None, None), Err(Error::PageInHook)));
        pdf.set_y(30.0);
        Ok(())
    });
    pdf.add_page(None, None).unwrap();
    assert_eq!(pdf.y(), 30.0);
}

#[test]
fn wrong_page_and_view_settings_are_refused() {
    let mut pdf = document();
    assert!(matches!(
        pdf.add_rotated_page(None, None, 45),
        Err(Error::InvalidRotation(45))
    ));
    assert!(
        pdf.set_display_mode(Zoom::Percent(f64::NAN), Layout::Default)
            .is_err()
    );
    assert!(
        pdf.set_page_format(PageSize::A4, Orientation::Portrait)
            .is_err()
    );
}

#[test]
fn the_date_and_the_information_are_in_the_file() {
    let created = CreationDate::new(2024, 5, 31, 12, 0, 0).unwrap();
    assert!(created.with_offset(24 * 60).is_err());
    for (minutes, zone) in [
        (0, "+00'00'"),
        (360, "+06'00'"),
        (-300, "-05'00'"),
        (-210, "-03'30'"),
    ] {
        let mut pdf = Document::new(created.with_offset(minutes).unwrap());
        pdf.set_title("Report");
        pdf.set_author(InfoText::Latin1(b"Ren\xE9"));
        let file = lopdf::Document::load_mem(&pdf.finish().unwrap()).unwrap();
        let information = file.trailer.get(b"Info").unwrap().as_reference().unwrap();
        let information = file.get_dictionary(information).unwrap();
        let text = |key: &[u8]| information.get(key).unwrap().as_str().unwrap().to_vec();
        assert_eq!(
            text(b"CreationDate"),
            format!("D:20240531120000{zone}").into_bytes()
        );
        assert_eq!(text(b"Title"), b"Report");
        assert_eq!(text(b"Author"), b"\xFE\xFF\0R\0e\0n\0\xE9");
    }
}

#[test]
fn compression_is_on_by_default() {
    let size = |on: Option<bool>| {
        let mut pdf = with_font("DejaVu");
        if let Some(on) = on {
            pdf.set_compression(on);
        }
        pdf.multi_cell(0.0, 6.0, TEXT.repeat(20), Border::None, Align::Left, false)
            .unwrap();
        pdf.finish().unwrap().len()
    };
    assert_eq!(size(None), size(Some(true)));
    assert!(size(None) < size(Some(false)));
}

#[test]
fn a_source_page_with_other_options_is_another_template() {
    let source = SourcePdf::from_bytes(&read("source-links.pdf")).unwrap();
    let mut pdf = document();
    let plain = pdf.import_page(&source, 1).unwrap();
    let with_links = Import {
        links: true,
        ..Import::default()
    };
    let linked = pdf.import_page_with(&source, 1, with_links).unwrap();
    assert_ne!(plain, linked);
    assert_eq!(
        pdf.import_page_with(&source, 1, with_links).unwrap(),
        linked
    );
}

/// Escaping such a text took time with the square of its length.
#[test]
fn a_long_title_with_backslashes_is_fast() {
    let title = "\\".repeat(200_000);
    let mut pdf = document();
    pdf.set_title(title.as_str());
    let start = std::time::Instant::now();
    let file = pdf.finish().unwrap();
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    let file = lopdf::Document::load_mem(&file).unwrap();
    let id = file.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let found = file.get_dictionary(id).unwrap().get(b"Title").unwrap();
    assert!(found.as_str().unwrap() == title.as_bytes());
}
