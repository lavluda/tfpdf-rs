/// Formats like PHP: exact binary value, a tie to the even digit, no sign for negative zero itself.
pub(crate) fn fixed(value: f64, places: usize) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    format!("{value:.places$}")
}

/// Two decimals, for coordinates and font sizes.
pub(crate) fn dec2(value: f64) -> String {
    fixed(value, 2)
}

#[cfg(test)]
mod tests {
    use super::fixed;
    use serde_json::Value;

    #[test]
    fn numbers_match_php() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../tests/fixtures/number-format.json")).unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let value = case["value"].as_f64().unwrap();
            for (places, want) in case["places"].as_object().unwrap() {
                assert_eq!(&fixed(value, places.parse().unwrap()), want, "{value}");
            }
        }
    }
}
