# tfpdf

[![CI](https://github.com/lavluda/tfpdf-rs/actions/workflows/test.yml/badge.svg?branch=main)](https://github.com/lavluda/tfpdf-rs/actions/workflows/test.yml)
[![Version](https://img.shields.io/github/v/tag/lavluda/tfpdf-rs?label=version&sort=semver)](https://github.com/lavluda/tfpdf-rs/tags)
[![Rust version](https://img.shields.io/badge/rust-1.88%2B-orange)](https://github.com/lavluda/tfpdf-rs/blob/main/Cargo.toml)
[![License](https://img.shields.io/github/license/lavluda/tfpdf-rs)](https://github.com/lavluda/tfpdf-rs/blob/main/LICENSE)
[![Dependencies](https://deps.rs/repo/github/lavluda/tfpdf-rs/status.svg)](https://deps.rs/repo/github/lavluda/tfpdf-rs)
[![Open issues](https://img.shields.io/github/issues/lavluda/tfpdf-rs)](https://github.com/lavluda/tfpdf-rs/issues)

**Create PDF reports in Rust.**

[Install](#install) · [Quick start](#quick-start) · [Supported](#supported) · [Not supported](#not-supported) · [Compatible with tFPDF](#compatible-with-tfpdf) · [License](#license)

Text with automatic line and page breaks, tables of cells, images,
Unicode fonts, and pages of existing PDF files as the background.

You place everything yourself, in millimetres. There is no HTML and no layout engine, so the same
input always gives the same page.

## Install

```toml
[dependencies]
tfpdf = "0.2"
```

Requires Rust 1.88 or later.

## Quick start

```rust,no_run
use tfpdf::{
    Align, Border, Cell, Color, CreationDate, Document, Font, FontStyle, Next, PageBreak, SourcePdf,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dejavu = Font::from_bytes(std::fs::read("DejaVuSans.ttf")?)?;
    let design = SourcePdf::from_bytes(&std::fs::read("template-1.4.pdf")?)?;

    let mut pdf = Document::new(CreationDate::new(2024, 5, 31, 12, 0, 0)?);
    pdf.add_font("DejaVu", FontStyle::Regular, &dejavu);
    pdf.set_font("DejaVu", FontStyle::Regular, 11.0)?;

    pdf.on_footer(|pdf| {
        pdf.set_xy(0.0, -15.0);
        let number = format!("{:02}", pdf.page_number());
        pdf.cell(0.0, 5.0, number, Cell { align: Align::Center, ..Cell::default() })
    });

    // Two columns: the first break goes to the second column, the next one to a new page.
    let mut column = 0;
    pdf.on_page_break(move |pdf| {
        column = 1 - column;
        pdf.set_xy(if column == 0 { 10.0 } else { 110.0 }, 40.0);
        Ok(if column == 0 { PageBreak::NewPage } else { PageBreak::Stay })
    });

    pdf.add_page(None, None)?;
    let template = pdf.import_page(&design, 1)?;
    pdf.use_template(&template, 0.0, 0.0, None, None)?;

    pdf.set_text_color(Color::rgb(90, 0, 0));
    pdf.cell(0.0, 10.0, "Zażółć gęślą jaźń", Cell { next: Next::Line, ..Cell::default() })?;
    pdf.multi_cell(90.0, 6.0, "A long text. ".repeat(200), Border::None, Align::Justify, false)?;

    let file: Vec<u8> = pdf.finish()?;
    std::fs::write("report.pdf", file)?;
    Ok(())
}
```

`on_header` and `on_footer` take a function that draws at the start or the end of each page. `on_page_break` takes a function
that runs when a cell does not fit: it moves the position or adds a page, and says if the usual new
page follows.

`Font`, `FontDefinition`, `Image` and `SourcePdf` are cheap to clone. Read a file once and share it between documents.

## Supported

- Pages of any size and rotation, in millimetres, centimetres, inches or points, with margins,
  headers, footers and automatic page breaks
- Text, cells, text blocks with justified lines, underline, lines, rectangles, colors
- The number of pages in the text, before it is known
- Unicode text with embedded parts of TrueType fonts, and the 14 standard fonts
- Type1 and TrueType fonts from the font definition files (`.php`) of FPDF, with their encodings
- PNG with transparency (at most 8 bits, not interlaced), JPEG, and the first frame of a GIF
- Pages of other PDF files as templates, with a choice of the box and with their web links, also
  from files with cross-reference streams
- Templates that the program draws once and repeats
- Web links and links inside the document
- The HTTP headers to show or download the document in a browser, with any file name
- Document information, the view at the start, RC4 protection with 40 bits

`set_y` moves x to the left margin, and `set_y_only` does not.

A small PDF can unpack to many gigabytes, so a source PDF has limits, and a file above them gives
`Error::LimitExceeded`:

- 32 MiB for one unpacked stream
- 512 MiB of memory for its objects, and the same again for the pages that one document imports
- 2 GiB of data that is read and unpacked, for the file and again for each document. A packed byte
  counts 16 times, because it can take much time and give no data.

The new document has its own copies, so a file within the limits can need more than twice this
memory. For other limits, use for example
`SourcePdf::with_limits(&file, Limits::default().with_total(128 * 1024 * 1024))`. The third limit is
always four times the second. A server that reads files of strangers should also limit how many it
reads together.

RC4 with 40 bits is easy to break. It is here for compatibility, not to keep a secret.

## Not supported

- Font definition files in JSON, which FPDF 1.9 writes. tFPDF does not read them either
- Fonts with PostScript outlines, font collections, and fonts whose licence bits forbid embedding
- Encrypted PDF files as a source
- Characters above U+FFFF, such as emoji: they take a place in the text but show no glyph
- Right-to-left text, ligatures and other text shaping
- Form fields, comments and links to pages of a source page

## Compatible with tFPDF

A program that moves from the PHP library tFPDF to Rust keeps its reports: the page content is the
same, byte for byte. `Rules` chooses the version:

- `Rules::Tfpdf133`, the default, follows tFPDF 1.33 and 1.34 with FPDI 2.6. The two versions give the same pages.
- `Rules::Tfpdf124` follows tFPDF 1.24 with FPDI 1.

`write_text` is `Write`, and `finish` is `Output`. `AddFont` is `add_font` for a Unicode font and
`add_font_definition` for a definition file. `finish` returns the bytes, and `http_headers` gives the headers
that `Output` sends with them. The other names are the PHP names in the form of
Rust.

`tests/fixtures` holds 370 recorded cases, 141 of the old version and 229 of the new one, and
`SPEC.md` describes the behaviour. A case compares the page content, the positions after each call,
the page sizes, fonts, images, templates, links and document information. Object numbers, the glyph
order inside a font and the compression differ. All 141 old cases are the same, and 213 of the new
ones.

The other 16 differ on purpose. `KNOWN_DIFFERENCES` in `tests/cases/main.rs` names each with its
reason. Most are faults that this library does not copy, such as a font that gets lost when a
template selects it, or input that it refuses, such as a link without a target.

This is an independent implementation of the recorded behaviour, not a translation. It is not an
official tFPDF, FPDF or FPDI project.
The rules for cells and line breaks come from [FPDF](http://www.fpdf.org) by Olivier Plathey.

## Contributing

Bug reports and pull requests are welcome. For a large change, please
[open an issue](https://github.com/lavluda/tfpdf-rs/issues) first. Run `cargo test` before you send a pull request.

## License

[MIT](https://github.com/lavluda/tfpdf-rs/blob/main/LICENSE). The fonts `DejaVuSans.ttf`, `DejaVuSansMono-Oblique.ttf` and `DejaVuSansMono-BoldOblique.ttf` in
`tests/fixtures/files` are only for the tests and have their own free licence, see
`tests/fixtures/files/DejaVuSans.LICENSE.txt`. The test fonts Ceviche One and CMTT8 in
`tests/fixtures/files/definitions` are under the SIL Open Font License 1.1.
