//! Runs every file in `tests/fixtures/cases` and compares the PDF with the recorded values.

mod decrypt;
mod read;
mod run;

use serde_json::Value;
use std::path::Path;

/// Cases that cannot match, with the reason. A case here must still differ, so the list cannot
/// go stale.
const KNOWN_DIFFERENCES: [(&str, &str); 0] = [];

fn cases() -> Vec<Value> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cases");
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    let read = |path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    files.into_iter().map(read).collect()
}

/// Compares all recorded values. Returns the first differences.
fn check(case: &Value) -> Vec<String> {
    let expected = &case["expected"];
    let outcome = run::run(case);
    if let Some(call) = expected.get("fails_at_call") {
        let found = outcome.as_ref().err().map(|failure| failure.call);
        return if found == call.as_u64() {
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
    let mut found = read::document(&output.file, password, expected);
    found["after_each_call"] = Value::Array(output.after_each_call);

    let mut differences = Vec::new();
    compare(expected, &found, "", &mut differences);
    differences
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

#[test]
fn all_cases_match_php() {
    let cases = cases();
    assert_eq!(cases.len(), 141);
    let mut wrong = Vec::new();
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let differences = check(case);
        let known = KNOWN_DIFFERENCES.iter().any(|(known, _)| *known == name);
        if known == differences.is_empty() {
            let shown: Vec<_> = differences.iter().take(4).map(String::as_str).collect();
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
