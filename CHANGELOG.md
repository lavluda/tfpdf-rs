# Changelog

## 0.2.6

Version 0.2.5 was not published.

- `http_headers` gives the headers that `Output('I')` and `Output('D')` of tFPDF send, to show or download the
  document in a browser. A file name with a quote or a line break is encoded, which PHP does not do.
- `FontDefinition` reads the font definition files (`.php`) of FPDF, and `Document::add_font_definition` adds the
  font: Type1 and TrueType, embedded or not, with their own encodings. It was the last kind of font of
  tFPDF that was missing. Five new recorded cases compare it with PHP.

## 0.2.4

- Checked against tFPDF 1.34 and FPDI 2.6.12: all 224 recorded cases give the same result as 1.33, except for
  the version in the producer. The correction of copied text in 1.34 was already in this library.

## 0.2.3

The crate is now named `tfpdf`. It was `tfpdf-rs` on crates.io. The code did not change.

## 0.2.2

**Security.** For programs that read fonts, or take the title and other information, from people they do
not trust:

- A font of 1 MB with thousands of character maps could keep `Font::from_bytes` busy without an end, and
  one whose glyphs overlap could take gigabytes in `finish`. A damaged table of names could
  end a program that checks for integer overflow. All of these are now `Error::InvalidFont`.
- A long title, author, subject, keywords or creator with many backslashes or brackets is written in
  hexadecimal digits, like the texts of a source PDF since 0.2.1. It could take minutes before.

## 0.2.1

**Security.** All earlier versions are affected when a program reads PDF or PNG files from people it
does not trust. A PDF of 2 KB could take 1 GB of memory, others had no limit, and a PDF below 1 KB could
end the program with a stack overflow. FPDI fixed the same kind of fault in 2.6.11 (GHSA-63p4-h685-pcv4 and
GHSA-xpmm-53f7-7x9j).

- An unpacked stream of a source PDF has a limit of 32 MiB, as in FPDI. This covers page contents,
  object streams and cross-reference streams, with all filters, predictors and filters in a row.
- The objects of a source PDF have a limit of 512 MiB. The pages that a document imports from it have
  the same limit. The error is `Error::LimitExceeded`.
- All bytes that are read, unpacked or copied count, also when they are damaged. The limit is 2 GiB for a
  file, and 2 GiB for all pages that one document imports from it. A packed byte counts 16 times.
- A long text with many backslashes or brackets is written in hexadecimal digits. In a file of 1 KB it
  could take minutes before.
- `SourcePdf::with_limits` changes the limits: `Limits::default().with_stream(bytes).with_total(bytes)`.
- Arrays and dictionaries can be 100 levels deep, and a stream can have 8 filters.
- An object is read once, also when many table entries name its place. Loops of references end.
- The unpacked rows of a PNG have a limit of 256 MiB, and one row of 16 MiB. They are no longer in memory
  together. The limit for a GIF stays 50 MB. JPEG data is copied and never unpacked.

### Changes for programs that use 0.2.0

- The minimum Rust version is 1.88. It was 1.85.
- The TIFF predictor, the average filter of PNG predictors and values below 8 bits are read right. They
  gave wrong contents before, when a page had more than one stream.
- A stream with a missing or wrong length ends at the keyword `endstream`. It was empty or an error before.

The library now reads the structure of a source PDF itself, because lopdf has no limits.

## 0.2.0

New: headers, internal links and link areas, the alias for the number of pages, the view at the start,
page rotation, `set_page_format`, `set_margins`, centimetres and inches, GIF images, templates that the
program draws, all boxes and the web links of source pages, a time zone in the creation date, a switch
for the compression.

### Changes for programs that use 0.1

- **The default output follows tFPDF 1.33.** To keep the output of 0.1, create the document with
  `Setup { rules: Rules::Tfpdf124, ..Setup::default() }`.
- `Document::with_page(created, orientation, unit, size)` is now `Document::with_setup(created, Setup)`.
- Sizes of a template are optional. In `use_template` and `Template::scaled`, write `None` instead of
  `0.0`. Zero or less is an error, and `scaled` returns a `Result`.
- `Template::number()`, from 1, is now `Template::index()`, from 0.
- Links are a `Link`, not a `&str`: `link: Some("https://example.org".into())` in `Cell`, `image` and
  `write_text`.
- `set_title` and the other information calls have no `utf8` argument. A `&str` is always shown right.
  `InfoText::Latin1` takes bytes. With the old rules, `true` is now `set_title("text")`, and `false` is
  `set_title(InfoText::Latin1(b"text"))`.
- `Error::PageInFooter` is now `Error::PageInHook`.
- A `Version` in the catalog of a source file now wins over the file header.
- `Unit` has two more values.
