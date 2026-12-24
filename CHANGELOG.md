# Changelog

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
