//! Font definition files that are damaged, hostile or written in another way.

use tfpdf::{CreationDate, Document, Error, FontDefinition, FontStyle};

const HEAD: &str = "<?php $type='TrueType'; $name='A'; $desc=array('Ascent'=>800); ";

fn load(definition: &str) -> Result<FontDefinition, Error> {
    FontDefinition::from_bytes(definition.as_bytes(), None)
}

fn width(definition: &str, text: &str) -> f64 {
    let created = CreationDate::new(2024, 2, 29, 12, 30, 59).unwrap();
    let mut pdf = Document::new(created);
    pdf.add_font_definition("own", FontStyle::Regular, &load(definition).unwrap());
    pdf.add_page(None, None).unwrap();
    pdf.set_font("own", FontStyle::Regular, 1000.0).unwrap();
    pdf.string_width(text).unwrap() * 72.0 / 25.4
}

#[test]
fn other_ways_to_write_php() {
    let short =
        format!("{HEAD} // a comment\n $cw = ['a'=>500, \"b\"=>2.5e2, chr( 99 )=>-1,]; # end\n");
    assert!((width(&short, "aabc") - 1249.0).abs() < 1e-6);
    let comment =
        format!("{HEAD} /* $x */ $cw=ARRAY('\\''=>10,'\\\\'=>20,'0'=>30); $enc=NULL; ?> rest");
    assert!((width(&comment, "'\\0") - 60.0).abs() < 1e-6);
}

#[test]
fn damaged_definitions_are_errors() {
    let nested = format!("{HEAD} $cw={};", "array(".repeat(100_000));
    let bad = [
        "",
        "$type='TrueType';",
        "<?php",
        "<?php $type='Core'; $name='A'; $desc=array(); $cw=array();",
        "<?php $type='TrueType'; $name='A B'; $desc=array(); $cw=array();",
        "<?php $type='TrueType'; $name='A'; $desc=array('X'=>'(text)'); $cw=array();",
        &nested,
        HEAD,
        &format!("{HEAD} $cw=array('ab'=>1);"),
        &format!("{HEAD} $cw=array('a'=>1e99);"),
        &format!("{HEAD} $cw=array('a'=>'1');"),
        &format!("{HEAD} $cw=array(chr(256)=>1);"),
        &format!("{HEAD} $cw=array('a'=>1"),
        &format!("{HEAD} $cw=array('a"),
        &format!("{HEAD} $cw=array(); /* open"),
        &format!("{HEAD} $cw=array(); $diff='1.5 /a';"),
        &format!("{HEAD} $cw=array(); $uv=array(200=>array(65,100));"),
        &format!("{HEAD} $cw=array(); $uv=array(1=>array(65,-5));"),
        &format!("{HEAD} $cw=array(); $file='a.z';"),
        &format!("{HEAD} $cw=system('id');"),
    ];
    for definition in bad {
        let start: String = definition.chars().take(120).collect();
        let result = load(definition);
        assert!(matches!(result, Err(Error::InvalidFont(_))), "{start}");
    }
}

#[test]
fn font_files_must_fit_their_sizes() {
    let definition = |sizes: &str| {
        format!(
            "<?php $type='Type1'; $name='A'; $desc=array(); $cw=array(); $file='a.pfb'; {sizes}"
        )
    };
    let load = |sizes: &str, file: &[u8]| {
        FontDefinition::from_bytes(definition(sizes).as_bytes(), Some(file))
    };
    assert!(load("$size1=2; $size2=3;", &[0; 17]).is_ok());
    assert!(load("$size1=2; $size2=3;", &[0; 16]).is_err());
    assert!(load("$size1=-2; $size2=3;", &[0; 17]).is_err());
    assert!(load("$size1=2;", &[0; 17]).is_err());
}

#[test]
fn damaged_font_files_are_errors() {
    let load = |file: &str, size: i32, bytes: &[u8]| {
        let definition = format!("{HEAD} $cw=array(); $file='{file}'; $originalsize={size};");
        FontDefinition::from_bytes(definition.as_bytes(), Some(bytes))
    };
    let good = include_bytes!("fixtures/files/definitions/CevicheOne-Regular.z");
    assert!(load("a.z", 25916, good).is_ok());
    assert!(load("a.z", 25916, &good[..good.len() / 2]).is_err());
    assert!(load("a.z", 100, b"").is_err());
    assert!(load("a.z", 100, b"not zlib").is_err());
    assert!(load("a.ttf", 100, b"").is_err());
    assert!(load("a.ttf", -5, b"font").is_err());
}

#[test]
fn a_definition_cannot_replace_entries_of_the_document() {
    for key in ["Type", "FontName", "FontFile", "FontFile2"] {
        let definition =
            format!("<?php $type='Type1'; $name='A'; $desc=array('{key}'=>800); $cw=array();");
        assert!(load(&definition).is_err(), "{key}");
    }
}

#[test]
fn huge_definitions_are_refused() {
    assert!(
        load(&format!(
            "{HEAD} $cw=array(); $x=array({});",
            "0,".repeat(1 << 20)
        ))
        .is_err()
    );
}

#[test]
fn edited_definitions_work() {
    let definition = format!("\u{FEFF}{HEAD} $cw=array('a'=>500); $diff=null; $uv=NULL;");
    assert!((width(&definition, "a") - 500.0).abs() < 1e-6);
}

#[test]
fn one_font_under_two_names_is_embedded_once() {
    let font = FontDefinition::from_bytes(
        include_bytes!("fixtures/files/definitions/cmtt8.php"),
        Some(include_bytes!("fixtures/files/definitions/cmtt8.pfb")),
    )
    .unwrap();
    let size = |styles: &[FontStyle]| {
        let mut pdf = Document::new(CreationDate::new(2024, 2, 29, 12, 30, 59).unwrap());
        for style in styles {
            pdf.add_font_definition("own", *style, &font);
        }
        pdf.finish().unwrap().len()
    };
    let one = size(&[FontStyle::Regular]);
    assert!(size(&[FontStyle::Regular, FontStyle::Bold]) < one + 100);
}
