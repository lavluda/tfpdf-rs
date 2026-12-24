use crate::number::fixed;
use crate::text::FontKind;
use crate::{Align, Border, Cell, Document, Link, Next, Result, Rules, Sides};

/// Where a line ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    /// At a line feed.
    Feed,
    /// At a space, because the next word does not fit.
    Space,
    /// Inside a word that is longer than the line.
    Word,
    /// The text ends.
    Text,
    /// Nothing is written: the word moves to the start of the next line.
    Move,
}

struct Line {
    /// Length in characters, without the space or line feed at the end.
    length: usize,
    end: End,
    width: f64,
}

/// Widths of characters in the unit of the document. The sum of these rounded numbers decides the
/// last digits of a position, so it must not be replaced by one multiplication.
struct Ruler<'a> {
    font: &'a FontKind,
    font_height: f64,
    rules: Rules,
}

impl Ruler<'_> {
    fn width(&self, character: char) -> f64 {
        self.font.width(character, self.rules) * self.font_height / 1000.0
    }
}

/// Finds the end of the line that starts `text`. `measured` characters are already known to be too
/// long for a shorter line, and their widths still count (see `write_text`).
fn next_line(ruler: &Ruler<'_>, text: &[char], limit: f64, started: Started) -> Line {
    let mut width = started.width;
    let mut space = None;
    for (index, character) in text.iter().copied().enumerate().skip(started.measured) {
        if character == '\n' {
            return Line {
                length: index,
                end: End::Feed,
                width,
            };
        }
        if character == ' ' {
            space = Some((index, width));
        }
        width += ruler.width(character);
        if width > limit {
            return match space {
                Some((length, width)) => Line {
                    length,
                    end: End::Space,
                    width,
                },
                None if started.can_move => Line {
                    length: index + 1,
                    end: End::Move,
                    width,
                },
                None => Line {
                    length: index.max(1),
                    end: End::Word,
                    width,
                },
            };
        }
    }
    Line {
        length: text.len(),
        end: End::Text,
        width,
    }
}

#[derive(Clone, Copy, Default)]
struct Started {
    measured: usize,
    width: f64,
    can_move: bool,
}

impl Document {
    /// Flows a text into lines of the given width, each a cell of the given height below the last.
    /// Width 0 reaches the right margin. At the end x is at the left margin.
    pub fn multi_cell(
        &mut self,
        width: f64,
        height: f64,
        text: impl AsRef<[u8]>,
        border: Border,
        align: Align,
        fill: bool,
    ) -> Result<()> {
        let width = if width == 0.0 {
            self.width - self.margins.right - self.x
        } else {
            width
        };
        let mut characters = self.flow_characters(text.as_ref())?;
        let feeds = characters.iter().rev().take_while(|c| **c == '\n').count();
        let dropped = if self.font()?.is_unicode() {
            feeds
        } else {
            feeds.min(1)
        };
        characters.truncate(characters.len() - dropped);

        let sides = match border {
            Border::None => None,
            Border::Frame => Some(Sides::ALL),
            Border::Sides(sides) => Some(sides),
        };
        let limit = self.line_limit(width);
        let mut rest = characters.as_slice();
        let mut first = true;
        loop {
            let line = next_line(&self.ruler()?, rest, limit, Started::default());
            let last = line.end == End::Text;
            let (content, after) = rest.split_at_checked(line.length).unwrap_or((rest, &[]));
            if align == Align::Justify && line.end == End::Space {
                let free = limit - line.width;
                let gaps: f64 = content.iter().filter(|c| **c == ' ').map(|_| 1.0).sum();
                self.set_word_spacing(if gaps > 0.0 { free / gaps } else { 0.0 })?;
            } else {
                self.end_word_spacing()?;
            }
            let border = sides.map_or(Border::None, |mut sides| {
                if !first {
                    sides = sides.without(Sides::TOP);
                }
                if !last {
                    sides = sides.without(Sides::BOTTOM);
                }
                Border::Sides(sides)
            });
            let cell = Cell {
                border,
                next: Next::Below,
                align,
                fill,
                link: None,
            };
            self.draw_cell(width, height, content, cell)?;
            if last {
                break;
            }
            rest = skip_break(after, line.end);
            first = false;
        }
        self.x = self.margins.left;
        Ok(())
    }

    /// Writes a text from the current position on. Later lines start at the left margin, and the
    /// next call continues after the last character.
    pub fn write_text(
        &mut self,
        height: f64,
        text: impl AsRef<[u8]>,
        link: Option<Link<'_>>,
    ) -> Result<()> {
        let characters = self.flow_characters(text.as_ref())?;
        if characters == [' '] && self.font()?.is_unicode() {
            self.x += self.measure(&characters)?;
            return Ok(());
        }
        let cell = Cell {
            next: Next::Below,
            link,
            ..Cell::default()
        };
        let mut width = self.width - self.margins.right - self.x;
        let mut rest = characters.as_slice();
        let mut started = Started::default();
        let mut first = true;
        while !rest.is_empty() {
            started.can_move = self.x > self.margins.left && first;
            let limit = self.line_limit(width);
            let line = next_line(&self.ruler()?, rest, limit, started);
            if line.end == End::Move {
                // The recorded library does not measure these characters again.
                started = Started {
                    measured: line.length,
                    width: line.width,
                    can_move: false,
                };
                self.y += height;
            } else {
                let (content, after) = rest.split_at_checked(line.length).unwrap_or((rest, &[]));
                if line.end == End::Text {
                    let next = Next::Right;
                    return self.draw_cell(line.width, height, content, Cell { next, ..cell });
                }
                self.draw_cell(width, height, content, cell)?;
                rest = skip_break(after, line.end);
                started = Started::default();
            }
            if first {
                self.x = self.margins.left;
                width = self.width - self.margins.right - self.x;
                first = false;
            }
        }
        Ok(())
    }

    fn flow_characters(&self, text: &[u8]) -> Result<Vec<char>> {
        self.need_page()?;
        let mut characters = self.font()?.characters(text)?;
        characters.retain(|character| *character != '\r');
        Ok(characters)
    }

    fn ruler(&self) -> Result<Ruler<'_>> {
        Ok(Ruler {
            font: self.font()?,
            font_height: self.font_height(),
            rules: self.rules,
        })
    }

    /// Usable width of a cell.
    fn line_limit(&self, width: f64) -> f64 {
        width - 2.0 * self.margins.cell
    }

    pub(crate) fn set_word_spacing(&mut self, spacing: f64) -> Result<()> {
        self.word_spacing = spacing;
        self.write(format!("{} Tw", fixed(spacing * self.scale, 3)))
    }

    pub(crate) fn end_word_spacing(&mut self) -> Result<()> {
        if self.word_spacing > 0.0 {
            self.word_spacing = 0.0;
            self.write("0 Tw")?;
        }
        Ok(())
    }
}

/// Drops the space or line feed at which a line ended.
fn skip_break(rest: &[char], end: End) -> &[char] {
    match (end, rest) {
        (End::Feed | End::Space, [_, rest @ ..]) => rest,
        _ => rest,
    }
}
