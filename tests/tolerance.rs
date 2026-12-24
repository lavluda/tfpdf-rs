//! Slightly damaged files give the same page as the file without the damage.

mod pdf;

use pdf::{Builder, deflate, draw, stream};

const DRAWING: &[u8] = b"0 0 m 9 9 l S";

fn assert_same(damaged: &[u8], good: &[u8], name: &str) {
    let damaged = draw(damaged).unwrap_or_else(|error| panic!("{name}: {error:?}"));
    assert!(damaged == draw(good).unwrap(), "{name}");
}

fn simple() -> Vec<u8> {
    Builder::new("/Contents 4 0 R", &[stream("", DRAWING)]).table()
}

fn replaced(file: &[u8], old: &str, new: &str) -> Vec<u8> {
    let text = std::str::from_utf8(file).unwrap();
    assert_eq!(text.matches(old).count(), 1, "{old}");
    text.replace(old, new).into_bytes()
}

/// Packed data with a wrong sum, without a sum, and without the zlib header.
fn wrong_sums(packed: &[u8]) -> [Vec<u8>; 3] {
    let (data, sum) = packed.split_at(packed.len() - 4);
    let wrong: Vec<u8> = sum.iter().map(|byte| !byte).collect();
    let raw = [&[0, 0], &data[2..]].concat();
    [[data, &wrong].concat(), data.to_vec(), raw]
}

#[test]
fn tables() {
    let good = simple();
    for (old, new) in [
        ("xref\n0 5", "xref\n0 4"),
        ("xref\n0 5", "xref\n0 6"),
        ("/Root", "/Prev null/Root"),
        ("/Root", "/Prev (a)/Root"),
        ("/Root", "/XRefStm 0/Root"),
        ("/Root", "/XRefStm null/Root"),
        ("/Length 13", "/Nothing 1"),
        ("/Length 13", "/Length 12"),
    ] {
        assert_same(&replaced(&good, old, new), &good, new);
    }
}

#[test]
fn object_streams() {
    let build = |packed: &[u8]| {
        let container = stream("/Type/ObjStm/N 1/First 4/Filter/FlateDecode", packed);
        Builder::new("/Resources 6 0 R", &[container]).cross_reference_stream(&[(2, 4, 0)])
    };
    let packed = deflate([b"6 0 <</X 123>>".to_vec()]);
    let good = build(&packed);
    let output = draw(&good).unwrap();
    assert!(output.windows(6).any(|part| part == b"/X 123"));
    for (index, damaged) in wrong_sums(&packed).iter().enumerate() {
        assert_same(&build(damaged), &good, &format!("sum {index}"));
    }
}

#[test]
fn cross_reference_streams() {
    let build = |entries: &str, change: &dyn Fn(Vec<u8>) -> Vec<u8>| {
        let mut builder = Builder::new("/Contents 4 0 R", &[stream("", DRAWING)]);
        let start = builder.file.len();
        let mut rows = vec![0; 4];
        for offset in &builder.offsets {
            let [.., high, low] = u32::try_from(*offset).unwrap().to_be_bytes();
            rows.extend([1, high, low, 0]);
        }
        let entries = format!("/Type/XRef/Size 5/Root 1 0 R/Filter/FlateDecode{entries}");
        builder.add(&stream(&entries, &change(deflate([rows]))));
        builder.end(start)
    };
    for index in 0..3 {
        let damaged = build("/W[1 2 1]", &|packed| wrong_sums(&packed)[index].clone());
        assert_same(&damaged, &simple(), &format!("sum {index}"));
    }
    let more_columns = build("/W[1 2 0 1]", &|packed| packed);
    assert_same(&more_columns, &simple(), "four columns");
}

/// Page contents are strict: a viewer would show only a part of the page.
#[test]
fn damaged_contents_are_refused() {
    let packed = deflate([DRAWING.to_vec()]);
    for damaged in wrong_sums(&packed) {
        let object = stream("/Filter/FlateDecode", &damaged);
        let file = Builder::new("/Contents 4 0 R", &[object]).table();
        assert!(draw(&file).is_err());
    }
}

#[test]
fn predictors() {
    let build = |page: &str, parameters: &str, rows: &[u8]| {
        let entries = format!("/Filter/FlateDecode/DecodeParms<<{parameters}>>");
        let object = stream(&entries, &deflate([rows.to_vec()]));
        draw(&Builder::new(page, &[object]).table())
    };
    // The TIFF differences of the drawing, in rows of five.
    let mut rows = DRAWING.to_vec();
    for row in rows.chunks_mut(5) {
        for column in (1..row.len()).rev() {
            row[column] = row[column].wrapping_sub(row[column - 1]);
        }
    }
    let png: Vec<u8> = DRAWING
        .chunks(5)
        .flat_map(|row| [&[0], row].concat())
        .collect();
    for (parameters, rows) in [
        ("/Predictor 2/Columns 5", rows),
        ("/Predictor 15/Columns 5", png),
    ] {
        // One stream keeps its predictor, and the viewer undoes it.
        let output = String::from_utf8_lossy(&build("/Contents 4 0 R", parameters, &rows).unwrap())
            .into_owned();
        assert!(output.contains("/DecodeParms"), "{parameters}");
        // Two streams are unpacked and joined.
        let twice = "/Contents[4 0 R 4 0 R]";
        let plain = Builder::new(twice, &[stream("", DRAWING)]).table();
        assert!(build(twice, parameters, &rows).unwrap() == draw(&plain).unwrap());
    }
}

#[test]
fn values_without_space() {
    let build = |end: &str, list: &str| {
        let mut builder = Builder::new("/Resources 4 0 R", &[]);
        let list = format!("<</A 5 0 R/B 6 0 R/C 7 0 R/D[{list}]>>");
        for value in [&list, "123", "null", "8 0 R", "-4.5"] {
            builder.add(value.as_bytes());
        }
        let file = String::from_utf8(builder.file).unwrap();
        let mut offsets = Vec::new();
        let mut packed = String::new();
        for object in file.replace("\nendobj", end).split_inclusive("endobj\n") {
            let header = if offsets.is_empty() { 9 } else { 0 };
            offsets.push(packed.len() + header);
            packed.push_str(object);
        }
        let file = packed.into_bytes();
        Builder { file, offsets }.table()
    };
    let good = build("\nendobj", "1 0 R 2 0 R 12 true null 1.5 /N");
    let output = draw(&good).unwrap();
    assert!(output.windows(4).any(|part| part == b"-4.5"));
    let tight = build("endobj", "1 0 R2 0 R12 true null1.5/N");
    assert_same(&tight, &good, "no space");
}

/// The table calls an object free, and the stream for newer readers has it.
#[test]
fn hybrid_file() {
    let build = |row: &str| {
        let container = stream("/Type/ObjStm/N 1/First 4", b"6 0 <</X 123>>");
        let mut builder = Builder::new("/Resources 6 0 R", &[container]);
        let start = builder.file.len();
        let entries = "/Type/XRef/Size 7/W[1 1 1]/Index[6 1]/Root 1 0 R";
        builder.add(&stream(entries, &[2, 4, 0]));
        let file = replaced(&builder.table(), "trailer\n", &format!("{row}trailer\n"));
        replaced(&file, "/Size 6/", &format!("/Size 7/XRefStm {start}/"))
    };
    let output = draw(&build("")).unwrap();
    assert!(output.windows(6).any(|part| part == b"/X 123"));
    assert_same(&build("0000000000 65535 f \n"), &build(""), "free");
}
