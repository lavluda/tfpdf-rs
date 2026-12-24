//! Runs the recorded cases of both versions and compares the PDF with the recorded values.

mod decrypt;
mod read;
mod run;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};
use std::path::Path;
use tfpdf::Rules;

struct Known {
    case: &'static str,
    /// Every difference must start with one of these.
    places: &'static [&'static str],
    #[expect(dead_code, reason = "it is here for the reader")]
    reason: &'static str,
}

/// Cases that cannot match. Each must still differ, so the list cannot go stale.
const KNOWN_DIFFERENCES: [Known; 16] = [
    Known {
        case: "alias-after-font",
        places: &["/fonts/F1/widths_of_embedded_characters/"],
        reason: "the digits are always embedded, or the number of pages is not visible",
    },
    Known {
        case: "colors",
        places: &["call 12: no color level 300"],
        reason: "a color level is a u8, so 300 and -5 do not exist",
    },
    Known {
        case: "error-image-gif-as-png",
        places: &["fails at None"],
        reason: "the contents of a file decide its type, not a name",
    },
    Known {
        case: "error-image-type",
        places: &["fails at None"],
        reason: "the contents of a file decide its type, not a name",
    },
    Known {
        case: "error-image-wrong-name",
        places: &["fails at None"],
        reason: "the contents of a file decide its type, not a name",
    },
    Known {
        case: "error-source-object-streams",
        places: &["fails at None"],
        reason: "the free parser of FPDI cannot read this file, this library can",
    },
    Known {
        case: "image-types",
        places: &["/images/I4", "/pages/0/content"],
        reason: "the same image is stored once, also when it comes from two files",
    },
    Known {
        case: "import-version",
        places: &["/pdf_version"],
        reason: "a source that no page comes from does not raise the PDF version",
    },
    Known {
        case: "link-without-target",
        places: &["call 6: an internal link"],
        reason: "a link without a target is refused",
    },
    Known {
        case: "orientation-unknown",
        places: &["call 0: no orientation"],
        reason: "an orientation is an enum, so no other letter exists",
    },
    Known {
        case: "own-template",
        places: &["/fonts/F2"],
        reason: "PHP loses a font that a template selects",
    },
    Known {
        case: "own-template-before-page",
        places: &["/fonts/F2"],
        reason: "PHP loses a font that a template selects",
    },
    Known {
        case: "own-template-font-change",
        places: &["/fonts/F2", "/pages/0/content"],
        reason: "PHP loses a font that a template selects",
    },
    Known {
        case: "own-template-font-kind",
        places: &["/fonts/F1/", "/fonts/F2", "/pages/0/content"],
        reason: "PHP writes text after the template in the wrong encoding",
    },
    Known {
        case: "text-invalid-utf8",
        places: &["call 3: text in a Unicode font"],
        reason: "text that is not UTF-8 is refused",
    },
    Known {
        case: "text-zero-width",
        places: &["/after_each_call/", "/pages/0/content"],
        reason: "PHP takes a width of zero for 65535 units",
    },
];

fn cases(folder: &str) -> Vec<Value> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(folder);
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    let read = |path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    files.into_iter().map(read).collect()
}

/// Compares all recorded values. Returns the first differences.
fn check(case: &Value, rules: Rules) -> Vec<String> {
    let expected = &case["expected"];
    let outcome = run::run(case, rules);
    if let Some(call) = expected.get("fails_at_call") {
        let found = outcome.as_ref().err().map(|failure| failure.call);
        return if found == call.as_i64() {
            Vec::new()
        } else {
            vec![format!("fails at {found:?}, not at {call}")]
        };
    }
    let output = match outcome {
        Ok(output) => output,
        Err(failure) => return vec![format!("call {}: {}", failure.call, failure.reason)],
    };
    let password = case["user_password"].as_str().unwrap_or_default();
    let mut found = read::document(&output.file, password, expected, rules == Rules::Tfpdf133);
    found["after_each_call"] = Value::Array(output.after_each_call);

    let mut expected = expected.clone();
    for name in gif_names(case) {
        for images in [&mut expected, &mut found] {
            let image = &mut images["images"][&name];
            *image = pixels(image);
        }
    }
    let mut differences = Vec::new();
    compare(&expected, &found, "", &mut differences);
    differences
}

/// Names of the images from GIF files. An image gets its number when the calls first use its file.
fn gif_names(case: &Value) -> Vec<String> {
    let mut files: Vec<&str> = Vec::new();
    for call in case["calls"].as_array().unwrap() {
        if call[0] == "Image" && !files.contains(&call[1].as_str().unwrap()) {
            files.push(call[1].as_str().unwrap());
        }
    }
    let gifs = files.iter().zip(1..);
    gifs.filter(|(file, _)| file.ends_with(".gif"))
        .map(|(_, number)| format!("I{number}"))
        .collect()
}

/// An image library chooses the palette of a GIF, so only the pixels count: red, green, blue, and
/// if the color is transparent.
fn pixels(image: &Value) -> Value {
    let number = |value: &Value| usize::try_from(value.as_u64().unwrap()).unwrap();
    assert_eq!(image["color_space"], "/Indexed");
    let (width, bits) = (number(&image["width"]), number(&image["bits"]));
    let parameters =
        json!({ "Predictor": 15, "Colors": 1, "BitsPerComponent": bits, "Columns": width });
    let hex = image["palette_hex"].as_str().unwrap();
    let last = number(&image["palette_last_index"]);
    assert_eq!(hex.len(), (last + 1) * 6);
    let key = image["mask"].as_array().map(|mask| number(&mask[0]));
    let data = image["data_base64"].as_str().unwrap();
    let data = BASE64_STANDARD.decode(data).unwrap();
    let mut found = Vec::new();
    for row in data.chunks((width * bits).div_ceil(8) + 1) {
        assert_eq!(row[0], 0, "a row filter needs decoding here");
        for column in 0..width {
            let bit = column * bits;
            let byte = usize::from(row[1 + bit / 8]);
            let index = (byte >> (8 - bits - bit % 8)) & ((1 << bits) - 1);
            found.push(json!([&hex[index * 6..index * 6 + 6], key == Some(index)]));
        }
    }
    json!({
        "width": width,
        "height": image["height"],
        "filter": image["filter"],
        "decode_parms_fit": image["decode_parms"] == parameters,
        "pixels": found,
    })
}

fn compare(want: &Value, got: &Value, path: &str, differences: &mut Vec<String>) {
    match (want, got) {
        (Value::Object(want), Value::Object(got)) => {
            for key in want
                .keys()
                .chain(got.keys().filter(|key| !want.contains_key(*key)))
            {
                let side = |map: &serde_json::Map<String, Value>| {
                    map.get(key).cloned().unwrap_or_else(|| "(absent)".into())
                };
                compare(
                    &side(want),
                    &side(got),
                    &format!("{path}/{key}"),
                    differences,
                );
            }
        }
        (Value::Array(want), Value::Array(got)) if want.len() == got.len() => {
            for (index, (want, got)) in want.iter().zip(got).enumerate() {
                compare(want, got, &format!("{path}/{index}"), differences);
            }
        }
        // 10 and 10.0 are the same position.
        (Value::Number(want), Value::Number(got)) if want.as_f64() == got.as_f64() => {}
        _ if want == got => {}
        _ => differences.push(difference(want, got, path)),
    }
}

fn difference(want: &Value, got: &Value, path: &str) -> String {
    if let (Some(want), Some(got)) = (want.as_str(), got.as_str()) {
        let line = want
            .lines()
            .zip(got.lines())
            .find(|(want, got)| want != got);
        if let Some((want, got)) = line {
            return format!("{path}\n    want {want:?}\n    got  {got:?}");
        }
    }
    format!("{path}\n    want {want}\n    got  {got}")
}

/// Runs all cases of a folder. Those in `known` must differ, and no other.
fn check_all(folder: &str, rules: Rules, count: usize, known: &[Known]) {
    let cases = cases(folder);
    assert_eq!(cases.len(), count);
    let mut wrong = Vec::new();
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let differences = check(case, rules);
        let is_expected = match known.iter().find(|known| known.case == name) {
            Some(known) => {
                let starts = |difference: &String| {
                    let mut places = known.places.iter();
                    places.any(|place| difference.starts_with(place))
                };
                !differences.is_empty() && differences.iter().all(starts)
            }
            None => differences.is_empty(),
        };
        if !is_expected {
            let shown: Vec<_> = differences.iter().take(9).map(String::as_str).collect();
            wrong.push(format!("{name}: {}", shown.join("\n  ")));
        }
    }
    let count = wrong.len();
    assert!(
        wrong.is_empty(),
        "{count} cases are wrong\n{}",
        wrong.join("\n")
    );
}

#[test]
fn cases_of_the_old_version_match() {
    check_all("cases", Rules::Tfpdf124, 141, &[]);
}

#[test]
fn cases_of_version_1_33_match() {
    check_all("tfpdf-1.33", Rules::Tfpdf133, 224, &KNOWN_DIFFERENCES);
}
