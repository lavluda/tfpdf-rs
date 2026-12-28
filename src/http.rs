use std::fmt::Write;

/// What a browser does with the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// Show it, as `Output('I')` of tFPDF.
    Inline,
    /// Save it as a file, as `Output('D')` of tFPDF.
    Attachment,
}

/// The HTTP headers that tFPDF sends with a document. An empty name becomes `doc.pdf`.
///
/// Names with other characters than ASCII work in all browsers. A quote, a backslash or a line
/// break in the name cannot change the header.
pub fn http_headers(file_name: &str, disposition: Disposition) -> [(&'static str, String); 4] {
    let mut value = String::from(match disposition {
        Disposition::Inline => "inline; ",
        Disposition::Attachment => "attachment; ",
    });
    let name = if file_name.is_empty() {
        "doc.pdf"
    } else {
        file_name
    };
    let is_plain = |byte: u8| matches!(byte, b' '..=b'~') && !b"\"\\".contains(&byte);
    if name.bytes().all(is_plain) {
        value.push_str(&format!("filename=\"{name}\""));
    } else {
        value.push_str("filename*=UTF-8''");
        for byte in name.bytes() {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                value.push(char::from(byte));
            } else {
                // Writing to a string cannot fail.
                let _ = write!(value, "%{byte:02X}");
            }
        }
    }
    [
        ("Content-Type", "application/pdf".to_owned()),
        ("Content-Disposition", value),
        (
            "Cache-Control",
            "private, max-age=0, must-revalidate".to_owned(),
        ),
        ("Pragma", "public".to_owned()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn headers_match_php() {
        let facts = include_str!("../tests/fixtures/tfpdf-1.33-facts.json");
        let facts: Value = serde_json::from_str(facts).unwrap();
        let mut count = 0;
        for output in facts["output"].as_array().unwrap() {
            if output["sends_pdf"] != true {
                continue;
            }
            let arguments = output["arguments"].as_array().unwrap();
            let disposition = match arguments.first().and_then(Value::as_str) {
                Some("D") => Disposition::Attachment,
                _ => Disposition::Inline,
            };
            let name = match arguments.get(1) {
                // The name in ISO 8859-1.
                Some(Value::Object(_)) => "café.pdf",
                name => name.and_then(Value::as_str).unwrap_or_default(),
            };
            let headers = http_headers(name, disposition);
            let expected = output["headers"].as_object().unwrap();
            assert_eq!(expected.len(), headers.len());
            for (key, value) in headers {
                assert_eq!(expected[key], value, "{name}");
            }
            count += 1;
        }
        assert_eq!(count, 6);
    }

    #[test]
    fn a_name_cannot_change_the_header() {
        let [_, (_, value), ..] = http_headers("a\"\\\r\nX: y.pdf", Disposition::Inline);
        assert_eq!(value, "inline; filename*=UTF-8''a%22%5C%0D%0AX%3A%20y.pdf");
    }
}
