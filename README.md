# tfpdf-rs

Create PDF reports in Rust: text with automatic line and page breaks, tables of cells, images,
Unicode fonts, and pages of existing PDF files as the background.

You place everything yourself, in millimetres. There is no HTML and no layout engine, so the same
input always gives the same page.

```toml
[dependencies]
tfpdf-rs = { git = "https://github.com/lavluda/tfpdf-rs", tag = "v0.1.0" }
```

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
    pdf.use_template(&template, 0.0, 0.0, 0.0, 0.0)?;

    pdf.set_text_color(Color::rgb(90, 0, 0));
    pdf.cell(0.0, 10.0, "Zażółć gęślą jaźń", Cell { next: Next::Line, ..Cell::default() })?;
    pdf.multi_cell(90.0, 6.0, "A long text. ".repeat(200), Border::None, Align::Justify, false)?;

    let file: Vec<u8> = pdf.finish()?;
    std::fs::write("report.pdf", file)?;
    Ok(())
}
```

`on_footer` takes a function that draws at the end of each page. `on_page_break` takes a function
that runs when a cell does not fit: it moves the position or adds a page, and says if the usual new
page follows.

`Font`, `Image` and `SourcePdf` are cheap to clone. Read a file once and share it between documents.

## Supported

- Pages of any size in millimetres or points, margins, automatic page breaks
- `Text`, `Cell`, `MultiCell` with justified lines, `Write`, `Ln`, lines, rectangles, colors
- Unicode text with embedded parts of TrueType fonts, and the 14 standard fonts
- PNG with transparency (at most 8 bits, not interlaced) and JPEG
- Pages of other PDF files as templates, also from files with cross-reference streams
- Web links, document information, RC4 protection with 40 bits

The names follow Rust. `write_text` is `Write`, and `finish` is `Output`. `set_y` moves x to the
left margin, and `set_y_only` does not.

RC4 with 40 bits is easy to break. It is here for compatibility, not to keep a secret.

## Not supported

- Headers, internal links, an alias for the number of pages, GIF images, Type1 font files
- Fonts with PostScript outlines, font collections, and fonts whose licence bits forbid embedding
- Encrypted PDF files as a source
- Characters above U+FFFF, such as emoji: they take a place in the text but show no glyph
- Right-to-left text, ligatures and other text shaping
- Form fields, comments and links of a source page

## Compatible with tFPDF

The pages are the same, byte for byte, as those of the PHP library tFPDF with FPDI. A program that
moves from PHP to Rust keeps its reports unchanged.

`tests/fixtures/cases` holds 141 recorded cases, with random ones, and `SPEC.md` describes the
behaviour. All 141 give the same page content byte for byte, the same positions after each call, and
the same page sizes, fonts, images, templates, links and document information. Object numbers, the
glyph order inside a font and the compression differ.

Faults of the PHP library that change the page content are kept: for example, the text `0` alone
measures 0 in a standard font.

This is an independent implementation of the recorded behaviour, not a translation. It is not an
official tFPDF, FPDF or FPDI project.
The rules for cells and line breaks come from [FPDF](http://www.fpdf.org) by Olivier Plathey.

## Licence

MIT. The font `tests/fixtures/files/DejaVuSans.ttf` is only for the tests and has its own free
licence, see `tests/fixtures/files/DejaVuSans.LICENSE.txt`.
