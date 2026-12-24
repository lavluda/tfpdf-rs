use crate::FontStyle;
use crate::core_widths as widths;

/// One of the standard fonts that every viewer has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoreFont {
    Courier(FontStyle),
    Helvetica(FontStyle),
    Times(FontStyle),
    Symbol,
    ZapfDingbats,
}

impl CoreFont {
    /// `family` is in lower case.
    pub(crate) fn find(family: &str, style: FontStyle) -> Option<Self> {
        match family {
            "courier" => Some(Self::Courier(style)),
            "helvetica" | "arial" => Some(Self::Helvetica(style)),
            "times" => Some(Self::Times(style)),
            "symbol" => Some(Self::Symbol),
            "zapfdingbats" => Some(Self::ZapfDingbats),
            _ => None,
        }
    }

    pub(crate) fn width(self, byte: u8) -> u16 {
        use FontStyle::{Bold, BoldItalic, Italic, Regular};
        let table = match self {
            Self::Courier(_) => return 600,
            Self::Helvetica(Regular | Italic) => &widths::HELVETICA,
            Self::Helvetica(Bold | BoldItalic) => &widths::HELVETICA_BOLD,
            Self::Times(Regular) => &widths::TIMES,
            Self::Times(Bold) => &widths::TIMES_BOLD,
            Self::Times(Italic) => &widths::TIMES_ITALIC,
            Self::Times(BoldItalic) => &widths::TIMES_BOLD_ITALIC,
            Self::Symbol => &widths::SYMBOL,
            Self::ZapfDingbats => &widths::ZAPF_DINGBATS,
        };
        table.get(usize::from(byte)).copied().unwrap_or(0)
    }

    /// Name in the PDF, and if the text is in WinAnsi encoding.
    pub(crate) fn base_font(self) -> (&'static str, bool) {
        use FontStyle::{Bold, BoldItalic, Italic, Regular};
        let name = match self {
            Self::Courier(Regular) => "Courier",
            Self::Courier(Bold) => "Courier-Bold",
            Self::Courier(Italic) => "Courier-Oblique",
            Self::Courier(BoldItalic) => "Courier-BoldOblique",
            Self::Helvetica(Regular) => "Helvetica",
            Self::Helvetica(Bold) => "Helvetica-Bold",
            Self::Helvetica(Italic) => "Helvetica-Oblique",
            Self::Helvetica(BoldItalic) => "Helvetica-BoldOblique",
            Self::Times(Regular) => "Times-Roman",
            Self::Times(Bold) => "Times-Bold",
            Self::Times(Italic) => "Times-Italic",
            Self::Times(BoldItalic) => "Times-BoldItalic",
            Self::Symbol => return ("Symbol", false),
            Self::ZapfDingbats => return ("ZapfDingbats", false),
        };
        (name, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_match_php() {
        let fonts: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(include_str!("../tests/fixtures/core-font-widths.json")).unwrap();
        assert_eq!(fonts.len(), 11);
        for (name, widths) in fonts {
            let family = name.trim_end_matches(['B', 'I']);
            let style = match &name[family.len()..] {
                "B" => FontStyle::Bold,
                "I" => FontStyle::Italic,
                "BI" => FontStyle::BoldItalic,
                _ => FontStyle::Regular,
            };
            let font = CoreFont::find(family, style).unwrap();
            for (byte, width) in widths.as_array().unwrap().iter().enumerate() {
                let byte = u8::try_from(byte).unwrap();
                assert_eq!(u64::from(font.width(byte)), width.as_u64().unwrap());
            }
        }
    }
}
