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

## 12. Differences from public versions

From general knowledge of those versions, not measured.

FPDF 1.8x:

- It has no Unicode fonts. Its Cell escapes control characters in the same way as Text.
- It has no fault for the text `0`.
- It writes the producer name and, in later versions, a time zone in the date.
- AddPage there has a rotation argument.

FPDI 2.x:

- It writes the drawing of a template as one combined line. The recorded library uses separate lines and a second `q ... Q` pair.
- Template names start at 0 there and at 1 here. Page ids are strings there and numbers here.
- `getTemplateSize` returns `width`, `height` and `orientation` there, and `w` and `h` here.
- The free parser has the same limit for cross-reference streams.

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
