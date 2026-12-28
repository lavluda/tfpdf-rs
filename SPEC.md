# Behaviour to reproduce

This text describes what the recorded PHP library does, seen from the outside. It holds no
source code. The files in `tests/fixtures/` win over this text when the two disagree.

The PHP library combines three known parts: a Unicode variant of FPDF, page import (FPDI) and
RC4 protection. Main goal: the uncompressed page content is identical byte for byte. Object
numbers, compression and the file structure are free.

## 1. Fixtures

`tests/fixtures/cases/<name>.json` holds one case:

| Key | Meaning |
| --- | --- |
| `document` | Constructor arguments: orientation, unit, page size. Absent: `P`, `mm`, `A4`. |
| `calls` | List of `[method, arguments...]`, in order. After the last call the document is output. |
| `footer` | Calls that run at the end of each page. `{page}` stands for the page number. |
| `page_break` | What the `AcceptPageBreak` hook does, see section 7. |
| `user_password` | Password that opens the file. |
| `optional` | `true`: the known callers do not need this. |
| `recorded_with` | The PHP parser cannot read the first file. The expected values come from the second. |
| `note` | Remark. |
| `expected` | The result. |

- `{"bytes_hex": "..."}` as an argument is a raw byte string. Other strings are UTF-8.
- Arguments that start with `files/` are paths below `tests/fixtures/`.
- `UseImportedPage` is a helper of the fixtures, not a library call. It takes the size of the
  last imported page, adds a page of that size (`L` when wider than high, else `P`) and draws
  the template at 0, 0 in full size.

`expected` holds:

- `after_each_call`: the return value, `x`, `y` and page number after each call. `x` and `y`
  are absent before the first page.
- `pages`: `media_box`, `links` and `content`. Each character of `content` is one byte (U+0000 to
  U+00FF). `metadata` and link addresses use the same encoding.
- `fonts`, `images`, `templates`, `metadata`, `encryption`, `pdf_version`.
- Or only `fails_at_call`: the zero-based index of the call that must fail.

Other files:

- `core-font-widths.json`: widths of the standard fonts for byte 0 to 255, in 1/1000 of the size.
- `number-format.json`: numbers with 2, 3, 4 and 5 decimals.
- `protected/*.pdf`: encrypted output of the PHP library. Only the creation date differs between runs.
- `files/`: images, templates and DejaVuSans (its licence is next to it).

Regenerate with `TFPDF_PHP_DIR=<folder> php tests/php/generate.php` (PHP 8.4, gd, mbstring, zlib).

Sections 2 to 11 describe these recordings of the old classes. `tests/fixtures/tfpdf-1.33/` holds
recordings of the official tFPDF 1.33 with FPDI 2.6.8. Sections 12, 14 and 15 describe them.
All 224 cases were also recorded with tFPDF 1.34 and FPDI 2.6.12. Only the producer differs. The new character
map of 1.34, which corrects copied text, is not in the recordings. This library already wrote such a map.
FPDI 2.6.9 to 2.6.12 change limits and errors, not the output for valid files.

## 2. Units and numbers

- Default unit is the millimetre. One unit is `72 / 25.4` points. The origin is top left, and
  the output uses bottom left.
- Use 64-bit floats. Convert to points last: a horizontal value is `(sum in mm) * scale`, a vertical
  one is `(page height - y in mm) * scale`. Another order gives other last digits.
- Coordinates and font sizes have 2 decimals, colors and word spacing 3, the matrix that draws a
  template 4, the matrix inside a template 5. The point is always `.`.
- Rounding uses the exact binary value, and a tie goes to the even digit. A negative number that rounds to
  zero is `-0.00`. Negative zero itself is `0.00`.
- Every operation ends with a line feed.

## 3. Calls

| Call | Defaults | Effect |
| --- | --- | --- |
| constructor(orientation, unit, size) | `P`, `mm`, `A4` | |
| AddPage(orientation, size) | document defaults | Runs the footer of the old page, starts a page |
| PageNo() | | Current page, 0 before the first |
| SetLeftMargin, SetTopMargin, SetRightMargin(mm) | 28.35 pt | The left one also moves x when x is further left on an open page |
| SetAutoPageBreak(on, margin) | on, 56.7 pt; margin 0 when omitted | |
| AddFont(family, style, file, unicode) | | A second call for the same family and style does nothing |
| SetFont(family, style, size) | style `''`, size 0 | Empty family: keep it. Size 0: keep it |
| SetTextColor, SetFillColor, SetDrawColor(r, g, b) | one value is gray | 0 to 255 |
| SetLineWidth(mm) | 0.567 pt | |
| GetX, GetY, SetX, SetY, SetXY | | A negative value counts from the right or bottom edge. SetY and SetXY put x at the left margin first |
| GetStringWidth(text) | | Width in mm |
| Text(x, y, text) | | Baseline at y. Does not move the position or break the page |
| Cell(w, h, text, border, next, align, fill, link) | h 0, text `''`, border 0, next 0, align left, no fill, no link | Section 5 |
| MultiCell(w, h, text, border, align, fill) | border 0, align `J`, no fill | Section 6 |
| Write(h, text, link) | no link | Section 6 |
| Ln(h) | height of the last cell | x to the left margin, y down |
| Line(x1, y1, x2, y2) | | |
| Rect(x, y, w, h, style) | outline | `F` fill, `DF` or `FD` both |
| Image(file, x, y, w, h, type, link) | type from the extension | Section 8 |
| setSourceFile(file) | | Returns the number of pages |
| importPage(number) | | From 1. Returns the template number, from 1. The same page twice gives the same number |
| getTemplateSize(template, w, h) | w 0, h 0 | Size in mm. Both 0: original size. One 0: keeps the ratio |
| useTemplate(template, x, y, w, h) | 0, 0, original size | Same size rules. Returns the size |
| SetTitle, SetAuthor, SetSubject, SetKeywords, SetCreator(text, utf8) | utf8 false | Section 10 |
| SetProtection(rights, user password, owner password) | none, empty, random | Section 10 |
| Output | | Adds a page if there is none, runs the last footer, returns the bytes |

Drawing needs a page. Colors, line width and font may be set before the first page.

Failures: unknown font or style, a page number outside the source file, a template used without a
page, an image that is not readable, a PNG that is interlaced or has 16 bits, an unknown right.

## 4. State, pages, fonts and colors

**Start of a page.** The lines come in this order: `2 J`, the line width (`0.57 w`), the font if one is
active (`BT /F1 12.00 Tf ET`), the stroke color and the fill color, each only when it was ever set.
Font, size, colors and line width continue on the next page. They also come back after a footer changed them.
A font that only the footer selected does not come back. The position starts at the left and top margin.

**Page size.** A list of two sizes is unordered: portrait takes the smaller one as the width,
landscape the larger one. Named sizes in points: A3 841.89 x 1190.55, A4 595.28 x 841.89, A5 420.94 x 595.28,
Letter 612 x 792, Legal 612 x 1008. The media box has 2 decimals.

**Fonts.** The names are `F1`, `F2` and so on, in the order the fonts were added. A standard font counts at its
first use. Family names ignore case. Arial is Helvetica. Symbol and ZapfDingbats have no styles. `IB` is `BI`.
SetFont writes a line on an open page, but not when family, style and size are already active. Arial never
counts as active, so it is written each time. SetFont before a page writes nothing.

**Colors.** `r g b rg` for fill and `r g b RG` for stroke, each value divided by 255. One value, or black as
0, 0, 0, gives `0.000 g` or `0.000 G`. Fill and stroke colors are written when they are set on an open page. The text color is
written with the text: when it differs from the fill color, the text is wrapped in `q <text color> ... Q`.
The initial color counts as different from a black that was set explicitly (case `text-colors`).

**Text strings.** Standard fonts get the bytes of the argument without conversion, as WinAnsi. Unicode fonts get
UTF-16 big endian. In a string these bytes have a backslash in front: `(`, `)`, `\`. Carriage
return, line feed and tab become `\r`, `\n` and `\t`. The escape works on bytes, so half of a UTF-16 unit can be escaped too.
Exception: Cell with a standard font leaves the three control characters as they are.

**Widths.** Sum of the character widths in 1/1000, times the size in mm, divided by 1000.
MultiCell and Write convert each character to mm first and add the results. The other order gives other last digits of x
(cases `random-04`, `random-22`).

- Unicode font widths come from the horizontal metrics, scaled to 1000 units and rounded to whole numbers.
- A character without a glyph measures 0, up to U+1FFFF. Above that it measures the default width
  of the font (glyph 0). The recorded library also emits a runtime warning for U+10000 to U+1FFFF.
- Standard fonts: the text `0` alone measures 0, so a centred or right-aligned `0` is
  misplaced. `00` is normal. Unicode fonts do not have this fault. MultiCell and Write break lines with
  the real width, but align through the faulty one.

## 5. Cell

1. If y plus the height is beyond the page height minus the bottom margin, the page break decision runs first (section 7). Equal is not beyond. A footer never breaks.
2. Width 0 means: up to the right margin.
3. Everything of one cell is on one line, in this order: background or frame, side lines, text, end of the color group.

- Frame `1`: one `re` with `S`. Fill only: `re f`. Fill and frame: `re B`. The height of the rectangle is negative.
- Side letters: always left, top, right, bottom, each `x y m x y l S`.
- Each of these parts ends with a space, also when nothing follows. A cell with no parts writes no line.
- The text starts at x plus the cell padding (2.835 pt) for left. Right uses the same padding on the other side. Center
  ignores the padding. Unknown align values and `J` are left.
- The baseline is at `y + 0.5 * height + 0.3 * font size`, all in mm.
- Text that is too wide is not cut.
- Next position: 0 right of the cell, 1 start of the next line at the left margin, 2 below the cell at the same x.
- Link area: the measured width of the text, as high as the font size, centred on the cell height. Empty text gives no link.

## 6. MultiCell and Write

**MultiCell**

- Width 0 reaches the right margin. The usable width is the width minus two paddings.
- Carriage returns are removed. Unicode fonts drop all line feeds at the end of the text, standard fonts drop one.
- A line breaks at the last space up to the character that passes the usable width. That character itself can be the space. The space at the break disappears. A line that fits exactly does not break.
- A word that is longer than the line breaks between two characters. Every line holds at least one character.
- Each line is a Cell with the given height, then the position goes below it. At the end x is at the left margin, not at the start x.
- Borders: frame `1` is drawn as four sides. The top is only on the first line, the bottom only on the last.
  The left and right sides are on all lines.
- A line that ends with a line feed, and the last line, are never justified.

**Justified lines.** The free space is shared by the gaps, as `<points> Tw` on its own line before the cell. A line with one
word gets `0.000 Tw`. `0 Tw` comes before the next line that is not justified, only if the spacing was above zero.

- Standard font: the cell text is a normal string, and `Tw` does the work.
- Unicode font: `Tw` has no effect on two-byte text. The cell then holds
  `BT 0 Tw x y Td [(word) -n( ) (word) ] TJ ET`, with n = spacing in points * 1000 / font size, cut to a whole number.
  The gap characters are in their own strings. An empty word gives `()`.
- An automatic page break inside a justified line writes `0 Tw` on the old page and repeats the spacing with 3 decimals on the new page.

**Write**

- Starts at the current x. Later lines start at the left margin. At the end x is directly after the last character.
- Line breaks follow the MultiCell rules, without justification.
- When the text does not fit in the rest of a started line and has no space so far, it moves to the next line, without a page break test at that moment.
- Text with a line feed at the end leaves the position at the start of a new line.
- One single space with a Unicode font only moves x. A standard font writes it.
- The last piece is a cell with the exact width of its text, but the text starts after the padding. Consecutive calls therefore join without a gap.

## 7. Hooks

**Footer.** Runs when a page ends, also for the last page and for automatic page breaks. It may use all drawing calls.
The automatic page break is off while it runs.

**AcceptPageBreak.** Runs each time a cell would pass the bottom limit. By default it returns the setting of SetAutoPageBreak.

- `true`: a new page of the same size and orientation. x stays, y is the top margin.
- `false`: no new page. The cell is drawn at the position after the hook. So the hook may move x and y to
  the next column, or add a page itself (this runs the footer) and draw a template on it.
- After the hook a MultiCell keeps its width and text flow. x continues where the hook put it.

Rules in the fixtures: `columns` + `top` moves to the next column and returns true only when it goes back to the first
one. `accept: false` always refuses. `template` + `top` adds a page with the size of the template, draws it, keeps x, sets y and refuses.

Limit of the recordings: when the hook itself adds a page in a justified text in a standard font, the new page has no `Tw`. No case covers this.

## 8. Images

- Line: `q <w> 0 0 <h> <x> <y> cm /I1 Do Q`, 2 decimals, y at the lower edge. The numbers follow the first use, and a file is stored once.
- PNG: gray, RGB, palette, gray with alpha, RGB with alpha, at most 8 bits. The compressed pixel data goes
  to the file with PNG prediction (predictor 15). Alpha becomes a soft mask and needs PDF 1.4. Color and alpha keep the filter bytes of the rows.
- A `tRNS` chunk becomes a color key mask. For a palette, only the first fully transparent entry is used. Partly transparent entries stay opaque.
- JPEG data is copied. One channel is gray, three RGB, four CMYK with an inverted `Decode` list.
- Optional: no size means 96 dots per inch. One size keeps the ratio. A negative size is a resolution. Without y the image goes to the current
  position, moves y down and can break the page. This break uses AcceptPageBreak too.

## 9. Templates

Drawing a template writes four lines:

```text
q 0 J 1 w 0 j 0 G 0 g
q <sx> 0 0 <sy> <x> <y> cm
/TPL1 Do Q
Q
```

(The third line closes the inner group.) `sx` and `sy` are the new size divided by the original size. x and y are the lower left corner in points.

- The size comes from the crop box, else the media box. Both can be inherited from the page tree. Rotation by 90 or 270 swaps width and height.
- The form object has the box of the page as `BBox`, 2 decimals. Its matrix moves the corner to zero and applies the rotation (case `template-1.6-boxes`). It is absent when nothing changes.
- Content: all content streams of the page in order, uncompressed, each followed by one space.
- Resources can be inherited. All objects they refer to are copied. The form is a transparency group.
- Annotations and links of the source page are not copied.
- The PDF version is the highest of 1.3, the source files, and 1.4 when a page is imported or an image has alpha. The PHP parser reads
  only classic cross-reference tables and no encrypted files. A port must also read cross-reference streams and object streams.

## 10. Metadata and protection

- Empty metadata is left out. Without the UTF-8 flag the bytes stay as they are. With it, UTF-16 big endian with a byte order mark.
  `Producer` is `1.7`. `CreationDate` is `D:YYYYMMDDHHMMSS` without a time zone.
- Links are annotations without a border. The address is a string with the escapes of section 4.
- Protection is the standard handler, version 1, revision 2: RC4 with 40 bits, and an empty file identifier (`/ID [()()]`).
  All strings and streams are encrypted, also the copied ones.
- Rights: `print` 4, `modify` 8, `copy` 16, `annot-forms` 32. The value `P` is their sum minus 256.
- Passwords are cut or padded to 32 bytes as in the PDF specification, and used as UTF-8 bytes. A password with accents therefore
  does not open the file in a viewer that uses PDFDocEncoding (checked with the macOS viewer library).
- With an empty user password the file opens without a question, and only the rights apply.

## 11. Embedded Unicode font

- A Type0 font with `Identity-H`: the code is the UTF-16 unit. Only used glyphs and the glyphs they are composed of are embedded, plus the
  space. The mapping from code to glyph is a separate stream, and `ToUnicode` maps each code to itself.
- The font name has the prefix `MPDFAA+`. The ascent and descent come from the horizontal header, the cap height from OS/2 version 2 or later, else the ascent.
  `StemV` is `50 + whole part of (weight / 65)^2`. Flags always include 4 (symbolic) and never 32, and include 262144 (force bold) for a weight of 600 or more. The default width is that of glyph 0.
- Glyph numbers in the subset are free. The fixtures record the widths by character.
- Fonts with outlines in PostScript format, collections, and fonts whose licence bits forbid embedding (`fsType` 2) or subsetting (0x100, 0x200) are refused. Reserved bits, such as 1, forbid nothing.

## 12. Differences between the old classes and tFPDF 1.33 with FPDI 2.6

Measured: the 141 inputs of `cases/` ran through both. `generate-1.33.php --compare` repeats the
comparison and hides the known kinds. No rule here says which behaviour wins.

Everything else is equal: positions, line and page breaks, borders, colors, widths of normal text, fonts and
images. Changed page content exists only in rows 1, 2, 3 and 5.

| # | Kind | Old classes | 1.33 | Cases |
| --- | --- | --- | --- | --- |
| 1 | Line feed and tab in text | `\n` and `\t` with a backslash, in Text and in Unicode fonts. Half a UTF-16 unit counts too | The byte itself | `text-core-escapes`, `text-unicode-escapes`, random cases such as `random-04` |
| 2 | Carriage return in Cell with a standard font | The byte itself | `\r` with a backslash | `text-core-escapes` |
| 3 | The text `0` alone in a standard font | Measures 0 | Measures its real width | `text-core-zero-string`, random cases such as `random-26` |
| 4 | Character with an advance width of zero, such as U+0301 or U+200B | Measures 0 | Measures 65535 units. Lines break in wrong places | `text-unicode-zero-width` |
| 5 | Drawing a template | Four lines, name from `/TPL1` | One line, `q 0 J 1 w 0 j 0 G 0 g <matrix> cm /TPL0 Do Q`, name from `/TPL0` | all with templates |
| 6 | Character from U+10000 to U+1FFFF without a glyph | Measures 0 | Measures the default width | `text-unicode-missing` |
| 7 | Box of an imported page | 2 decimals | Up to 5 decimals, zeros at the end removed | `template-1.4` |
| 8 | Content of an imported page | Always decoded, each stream followed by a space | One stream: copied with its filter. Several: joined with a line feed | `template-1.4`, `template-1.6-boxes` |
| 9 | Page id of importPage | Number from 1 | A text. Do not read it | all with templates |
| 10 | Template size as a result | `w`, `h` | `width`, `height`, `orientation` (`L` only when wider than high) | `template-scaled` |
| 11 | No size given | 0 | null. The value 0 is an error | `template-scaled` |
| 12 | Metadata without the UTF-8 flag | Bytes as they are | Read as ISO 8859-1, written as UTF-16 when not ASCII | `metadata-raw-utf8` |
| 13 | Empty metadata | Left out | Stays, as an empty text | `metadata-empty` |
| 14 | Producer | `1.7` | `tFPDF 1.33` | all |
| 15 | Creation date | No time zone | With one: `D:YYYYMMDDHHMMSS+06'00'` | `tfpdf-1.33-facts.json` |
| 16 | Protection | RC4 | Does not exist | the 8 `protection-*` cases and `error-permission` |

The protection cases ran without SetProtection. Their pages are equal. The comparison does not cover the error
texts, the border of links and the page group, because the old recordings do not hold them.

## 13. What the known callers need

The callers are report generators. A typical report imports each page of a designed PDF, draws images and short texts at fixed positions, and flows long texts in columns.

**Calls:** AddFont (Unicode only), SetFont (style always empty), SetTextColor, SetFillColor, SetDrawColor, SetLineWidth, SetXY, GetX, GetY,
GetStringWidth, Text, Cell, MultiCell (align L, R and the default J), Write (short texts, also with height 0), Image (always PNG with all four sizes), Rect (filled), Line,
AddPage with an explicit size, SetAutoPageBreak, SetTopMargin, SetRightMargin, PageNo, the five metadata calls (mostly empty), setSourceFile, importPage, getTemplateSize, useTemplate, SetProtection (print, modify), Output as bytes.

**State to read:** page width and height, x, y, page number, the bottom limit for the page break, the active font family and style, the current orientation and page size.

**State to change:** x and y separately. The callers move y without a change of x.

**Behaviour that the callers build on top:**

- A page from a template: automatic break off, import the page, add a page of its size, right margin 0, draw the template at 0, 0.
- An automatic page break that first goes to the next column. After the last column it adds a page, with or without a template, and starts at the first column.
  A column has an x and a width, and all columns share a top. Text inside a MultiCell must continue in the new column.
  The callers can also ask for this break directly.
- A footer with a page number (own counter, two digits, centred on a point, own font), and a second footer that a report supplies as a function.
- Text centred on, ending at or starting at a point. This uses GetStringWidth and a Cell with height 0.
- An image centred on a point, with a scale factor.
- Protection on every file: without a user password and only printing, or with a user password, printing and changes.
- A cache of PNG data between documents, because large images are slow to read.

**Not used:** headers, underline, SetFontSize, internal links, link areas on their own, alias for the total number of pages, display mode, GIF, own Type1 fonts,
templates drawn by the program, switching compression off, the units other than mm. The automatic image size and the flowing image position are not used either.

Known fault above the library: when a caller-made page break falls inside a justified text, the spacing on the new page becomes
zero and PHP raises a warning. Do not copy it.

## 14. tFPDF 1.33: what the old recordings do not cover

`tests/fixtures/tfpdf-1.33/<name>.json` has the format of section 1, with these additions:

- `header`: calls that run at the start of each page, like `footer`.
- `{"result_of": 2}` as an argument is the return value of call 2, counted from zero.
- `{"page_id_of_call": 2}` as a return value: the same page id that call 2 returned first.
- `{"pdf": true}` as a return value: the finished file.
- `fails_at_call` is -1 for the constructor and the number of calls for the final output. `error` is the message.
- `php_warning`: PHP gave a warning. Take the result with care.
- A link has `uri`, or `page` (from 1, null when there is no such page) and `destination`. `entries` holds
  the other keys of the annotation.
- Pages can have `rotate`, `group` and `compressed`. Documents can have `open_action` and `page_layout`.
- A template with a `filter` other than `/FlateDecode` has its raw data as `content`. `resources: "shared"` means the resources of the pages.

The recorder calls SetCompression(false) after the constructor. The library default is on (Flate).
`tfpdf-1.33-facts.json` holds the date format and the Output variants.
Regenerate with `TFPDF_DIR=<setasign/tfpdf> FPDI_DIR=<setasign/fpdi> php tests/php/generate-1.33.php`.

The `definition-*` cases use the font definition files in `files/definitions/`. `CevicheOne-Regular` comes from the FPDF
tutorial. `cmtt8` was made with `makefont` of FPDF 1.8.6 and the encoding ISO 8859-2, and names the `.pfb` file.
`not-embedded` is `CevicheOne-Regular` without a font file, an encoding and a Unicode map.

**Out of scope:** the parser parameters for the commercial FPDI parser. No case covers them.

### Page start, header and footer

- Order of a new page: footer of the old page, `2 J`, line width, font, stroke color, fill color, header, then
  whatever the header changed: line width, font, stroke color, fill color. An unchanged value writes nothing.
  The colors at the start are written only when they differ from the initial `0 G` and `0 g`.
- The page continues where the header leaves x and y. An automatic page break restores x, but not y.
- Margins that a header changes stay changed. A new top margin counts from the next page.
- When no font was active, the font of the header stays active.
- In a header or footer, neither Cell nor Image breaks the page.
- A cell higher than the page breaks once and is then drawn.

### Pages

- Units: `pt` 1, `mm` 72/25.4, `cm` 72/2.54, `in` 72 points. The default margins and line width are fixed in points (28.35 and 0.567).
- Orientation in the constructor: `P`, `L`, `portrait`, `landscape` in any case. AddPage reads only the first letter,
  and takes any letter other than P as landscape.
- A named size is A3, A4, A5, Letter or Legal, in any case. Other names fail.
- AddPage has a third argument, the rotation. It must be a multiple of 90, also negative or above 360, and goes to the file unchanged. 0 writes nothing.
  It does not change the coordinates.
- An automatic page keeps orientation, size and rotation. AddPage without arguments goes back to the document defaults and rotation 0.
- SetMargins(left, top, right): without `right`, it is equal to `left`. It never moves x. SetLeftMargin does, see section 3.
- Rect draws an outline for every style other than `F`, `DF` and `FD`, also for `f`.
- SetY(y, resetX): with false, x stays. GetPageWidth and GetPageHeight give the current page in units.
- setPageFormat(size, orientation) comes from FPDI. It changes the open page and the bottom limit. Content on the page stays at
  its place from the lower left corner. Only `P` and `L` are allowed.

### Fonts and underline

- SetFont with size 0, or without a size, keeps the size. A document starts with 12. The style letters B, I and U work in any order and case.
- `U` is not part of the font. A Unicode font needs its own file for B, I and BI, or SetFont fails.
- SetFont with the same font but another `U` writes nothing. SetFontSize writes the font again, unless the size is equal.
- The underline is a filled rectangle on the same line as the text: ` x y w -h re f`. It works in Text, Cell, MultiCell and Write.
  x is the start of the text. y is the baseline plus the underline position. w is the text width, plus the word spacing for
  each space of a justified line. The height is the underline thickness, downwards.
  Standard fonts use position -100 and thickness 50. Unicode fonts use the `post` table, scaled to 1000 and rounded.
- The underline is inside the `q ... Q` of the text color. Text with an empty string draws none.

### Links

- AddLink returns 1, 2 and so on. SetLink(link, y, page): y 0 is the top, -1 the current y. Page -1 is the current page. The last
  call wins, also for areas that exist already.
- A number as the link argument is an internal link. A text is an address. Cell, Write, Image and Link take both.
- Internal link: `/Dest [page /XYZ 0 y null]`, with y from the height of the target page. A target page that does not exist gives an
  invalid object 0. A port should refuse it.
- The rectangle is written as left, top, right, bottom, with 2 decimals. The border is `0 0 0`.
- Write gives one area for each line. Cell uses the width of the text.
- An address with a character above ASCII is written as UTF-16 with a byte order mark. Viewers may not open it.

### Alias for the number of pages

- AliasNbPages(alias), default `{nb}`. Without this call nothing is replaced.
- The replacement happens in the finished page content, as UTF-16 and as plain bytes. So it works in both font kinds, and in justified text.
- The position and the underline use the width of the alias, not of the number.
- An alias with a bracket or a backslash is never found, because the content holds the escaped form.
- A Unicode font embeds the digits only when AliasNbPages comes before AddFont. Else digits that the text does not use have no glyph
  (`alias-after-font`). A port can always embed them.
- Templates, metadata and addresses are not replaced.

### Images

- Width or height below zero is a resolution in dots per inch. No size means 96. One size alone keeps the ratio, also when it is a resolution.
- Without y, the image goes to the current y, breaks the page when needed, and moves y down. x does not move. Ln does not know the image height.
- The type is the extension or the argument, in any case. `jpeg` and `jpg` are equal.
- JPEG: one, three or four channels, copied. Four channels get `/Decode [1 0 1 0 1 0 1 0]`.
- PNG: 1, 2, 4 and 8 bits. 16 bits and interlaced files fail. The files `adam7.png`, `gray-16-bit.png` and `rgba-16-bit.png` are valid
  images, so a port may go further.
- GIF: becomes a palette PNG. Only the first frame counts, at its own size, without its offset. Transparency becomes a color key.
  An image library makes this PNG, so the order of the palette and the row filters are its choice. Compare the decoded pixels, not `data_base64`.
- One image with alpha gives every page of the document a transparency group.

### Document

- SetDisplayMode(zoom, layout). `fullpage`: `/Fit`. `fullwidth`: `/FitH null`. `real`: `/XYZ null null 1`. A number is a percentage with
  2 decimals after the division by 100. `default` writes nothing. The action always opens page 1. A number as text fails.
- Layout: `single` SinglePage, `continuous` OneColumn, `two` TwoColumnLeft, `default` nothing. A second call replaces both values.
- SetCompression covers pages, templates and palettes. Images and font files are always compressed.
- Metadata: ASCII stays plain, everything else is UTF-16 with a byte order mark. The order is Producer, the values in the order of the calls, the date.
- Output(destination, name, utf8): `S` returns the bytes, `F` writes a file, `I` and `D` send HTTP headers and the bytes. No destination means `I`,
  no name `doc.pdf`. Lower case works. When only the name has one letter, the two are swapped. A name above ASCII is sent in the
  `filename*=UTF-8''` form. The name is ISO 8859-1 unless the flag is set.
- Close ends the document and adds a page if there is none. A second Close or Output changes nothing. Pages and drawing after it fail.
- Error(text) always throws. The text starts with `tFPDF error: `. The FPDI errors have no such prefix.
- A font that cannot be read ends the PHP process instead of an exception. No case covers this. A port should return an error.
- Bytes that are not UTF-8 in a Unicode font become `?` in the text. The measured width does not match that (`text-invalid-utf8`). A port may refuse them.

## 15. FPDI 2.6

### Imported pages

- importPage(number, box, group, external links): defaults `CropBox`, true, false. Boxes: MediaBox, CropBox, BleedBox, TrimBox, ArtBox, also with a slash in front.
- A missing bleed, trim or art box falls back to the crop box, and that to the media box. Only the media and crop box are inherited.
  Reversed corners are sorted. A crop box larger than the media box is not cut. `UserUnit` is ignored.
- The page rotation counts modulo 360, also when negative.
- The same page of the same file with the same options gives the same id. Another option gives a new template.
- With `group` true the form is a transparency group and the file is at least PDF 1.4.
- setSourceFile alone raises the PDF version. A `Version` in the catalog wins over the file header.
- No contents, or an empty list, gives an empty template. In a list, a stream with an unknown filter is left out. A single one is copied.
- With `external links` true, link annotations with a web address are copied each time the page is drawn. They are moved, scaled and rotated
  with the page. `QuadPoints` move too. Border, color, highlight, flags and border style stay. Links to pages, other annotations, and links without
  a width or height are not copied. Links outside the box are copied too.

### Size and drawing

- useTemplate and useImportedPage(id, x, y, width, height, adjust page) return the size. The first also takes own templates.
- getImportedPageSize and getTemplateSize(id, width, height): one size alone keeps the ratio. An unknown id returns false. A size of zero or
  less fails.
- `adjust page` gives the open page the size and orientation of the drawn template. x and y still count.
- x can also be a list with the names of the arguments (`import-sizes`).

### Templates that the program draws

- beginTemplate(width, height, group) returns 0, 1 and so on. The numbers are shared with imported pages. Default size: the page. endTemplate returns the
  number, or false without a begin.
- The content starts like a page: `2 J`, line width, font, and the colors that are not the initial ones. The box is `0 0 w h` with 2 decimals.
- Inside, the page is as large as the template, with the same margins, and never breaks. The position starts at the margins.
- After it, position, margins, size, page break setting, font, colors and underline come back. The line width does not.
- Templates can hold images, other templates and imported pages. They can be drawn before the first page.
- Pages, link areas, SetLink and setPageFormat fail inside a template.
- Fault: a template that selects another font destroys the entry of that font (`own-template-font-change`, `own-template` and
  `own-template-before-page`). A change between
  a Unicode and a standard font leaves the wrong text encoding (`own-template-font-kind`). A port should not copy this.

### Source files that fail

Encrypted files, files without a cross-reference table, and files with cross-reference streams (`error-source-*`). The last kind is a limit of the free parser.
