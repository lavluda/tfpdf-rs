use crate::document::{Margins, Style, finite};
use crate::link::{Area, Opens};
use crate::source::{SourceLink, SourcePage};
use crate::{Document, Error, Import, Orientation, PageSize, Result, SourcePdf};

/// A drawing that the document can repeat: a page of another PDF, or one that the program drew.
/// It belongs to the document that made it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Template {
    index: usize,
    width: f64,
    height: f64,
}

pub(crate) enum StoredTemplate {
    Imported(Box<ImportedPage>),
    /// Reserves the number until `end_template`.
    Open,
    Drawn(Drawing),
}

pub(crate) struct ImportedPage {
    pub(crate) source: SourcePdf,
    number: u32,
    pub(crate) options: Import,
    pub(crate) page: SourcePage,
}

pub(crate) struct Drawing {
    /// In points.
    pub(crate) size: (f64, f64),
    pub(crate) group: bool,
    pub(crate) content: Vec<u8>,
}

pub(crate) struct OpenTemplate {
    index: usize,
    group: bool,
    pub(crate) content: Vec<u8>,
    outside: Outside,
}

/// What comes back after a template.
struct Outside {
    position: (f64, f64),
    size: (f64, f64),
    margins: Margins,
    auto_page_break: bool,
    word_spacing: f64,
    style: Style,
}

impl Template {
    /// Position in the document, from 0. Imported pages and own drawings share the numbers.
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    /// Landscape only when it is wider than high.
    pub fn orientation(&self) -> Orientation {
        orientation(self.width, self.height)
    }

    /// Size after scaling. One side alone keeps the ratio. A side of zero or less is an error.
    pub fn scaled(
        &self,
        width: impl Into<Option<f64>>,
        height: impl Into<Option<f64>>,
    ) -> Result<(f64, f64)> {
        let (width, height) = match (width.into(), height.into()) {
            (None, None) => (self.width, self.height),
            (None, Some(height)) => (height * self.width / self.height, height),
            (Some(width), None) => (width, width * self.height / self.width),
            (Some(width), Some(height)) => (width, height),
        };
        finite([width, height])?;
        if width <= 0.0 || height <= 0.0 {
            return Err(Error::InvalidNumber);
        }
        Ok((width, height))
    }
}

fn orientation(width: f64, height: f64) -> Orientation {
    if width > height {
        Orientation::Landscape
    } else {
        Orientation::Portrait
    }
}

impl Document {
    /// Imports the crop box of a page as a transparency group. `number` starts at 1.
    pub fn import_page(&mut self, source: &SourcePdf, number: u32) -> Result<Template> {
        self.import_page_with(source, number, Import::default())
    }

    /// Imports a page. The same page with the same options gives the same template.
    pub fn import_page_with(
        &mut self,
        source: &SourcePdf,
        number: u32,
        options: Import,
    ) -> Result<Template> {
        let known = self.templates.iter().position(|known| match known {
            StoredTemplate::Imported(known) => {
                known.number == number && known.options == options && known.source.is_same(source)
            }
            _ => false,
        });
        let index = match known {
            Some(index) => index,
            None => {
                let mut known = self.budgets.iter();
                let known = known.position(|(known, _)| known.is_same(source));
                let mut budget = known.map_or_else(
                    || source.budget(),
                    |index| self.budgets.swap_remove(index).1,
                );
                let page = source.page(number, options, self.rules, &mut budget);
                self.budgets.push((source.clone(), budget));
                let page = page?;
                let imported = Box::new(ImportedPage {
                    source: source.clone(),
                    number,
                    options,
                    page,
                });
                self.templates.push(StoredTemplate::Imported(imported));
                self.templates.len() - 1
            }
        };
        let Some(StoredTemplate::Imported(imported)) = self.templates.get(index) else {
            return Err(Error::UnknownTemplate);
        };
        let (width, height) = imported.page.size();
        Ok(Template {
            index,
            width: width / self.scale,
            height: height / self.scale,
        })
    }

    /// Draws a template with its top left corner at `x`, `y`. The sizes follow
    /// [`Template::scaled`]. Returns the size on the page.
    pub fn use_template(
        &mut self,
        template: &Template,
        x: f64,
        y: f64,
        width: impl Into<Option<f64>>,
        height: impl Into<Option<f64>>,
    ) -> Result<(f64, f64)> {
        let stored = self.templates.get(template.index);
        if !matches!(
            stored,
            Some(StoredTemplate::Imported(_) | StoredTemplate::Drawn(_))
        ) {
            return Err(Error::UnknownTemplate);
        }
        let (width, height) = template.scaled(width, height)?;
        finite([x, y])?;
        let matrix = [
            width / template.width,
            height / template.height,
            x * self.scale,
            (self.height - (y + height)) * self.scale,
        ];
        self.write(self.rules.draw_template(template.index, matrix))?;
        for area in self.copied_links(template.index, matrix) {
            self.add_area(area)?;
        }
        Ok((width, height))
    }

    /// Like `use_template`, but first gives the open page the size of the drawn template.
    pub fn use_template_as_page(
        &mut self,
        template: &Template,
        x: f64,
        y: f64,
        width: impl Into<Option<f64>>,
        height: impl Into<Option<f64>>,
    ) -> Result<(f64, f64)> {
        let (width, height) = template.scaled(width, height)?;
        self.set_page_format(PageSize::Custom(width, height), orientation(width, height))?;
        self.use_template(template, x, y, width, height)
    }

    fn copied_links(&self, index: usize, matrix: [f64; 4]) -> Vec<Area> {
        match self.templates.get(index) {
            Some(StoredTemplate::Imported(imported)) => {
                let page = &imported.page;
                let links = page.links.iter();
                links.map(|link| moved(link, page, matrix)).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Starts a template that the following calls draw, up to [`Document::end_template`]. `None`
    /// takes the size of the page.
    ///
    /// Inside, positions count from the corner of the template, and no page break happens. Pages
    /// and links are refused. A template can hold other templates.
    pub fn begin_template(
        &mut self,
        width: impl Into<Option<f64>>,
        height: impl Into<Option<f64>>,
        group: bool,
    ) -> Result<()> {
        let width = width.into().unwrap_or(self.width);
        let height = height.into().unwrap_or(self.height);
        finite([width, height])?;
        if width <= 0.0 || height <= 0.0 {
            return Err(Error::InvalidNumber);
        }
        self.templates.push(StoredTemplate::Open);
        self.open_templates.push(OpenTemplate {
            index: self.templates.len() - 1,
            group,
            content: Vec::new(),
            outside: Outside {
                position: (self.x, self.y),
                size: (self.width, self.height),
                margins: self.margins,
                auto_page_break: self.auto_page_break(),
                word_spacing: self.word_spacing,
                style: self.style.clone(),
            },
        });
        (self.width, self.height) = (width, height);
        (self.x, self.y) = (self.margins.left, self.margins.top);
        self.word_spacing = 0.0;
        self.begin_content()
    }

    /// Ends the template. The position, margins, font and colors from before it come back, but the
    /// line width stays.
    pub fn end_template(&mut self) -> Result<Template> {
        self.end_word_spacing_in_template()?;
        let open = self.open_templates.pop().ok_or(Error::TemplatePair)?;
        let (width, height) = (self.width, self.height);
        let slot = self.templates.get_mut(open.index);
        *slot.ok_or(Error::UnknownTemplate)? = StoredTemplate::Drawn(Drawing {
            size: (width * self.scale, height * self.scale),
            group: open.group,
            content: open.content,
        });
        let outside = open.outside;
        (self.x, self.y) = outside.position;
        (self.width, self.height) = outside.size;
        self.margins = outside.margins;
        self.set_auto_page_break(outside.auto_page_break, outside.margins.bottom);
        self.word_spacing = outside.word_spacing;
        self.style = Style {
            line_width: self.style.line_width,
            ..outside.style
        };
        Ok(Template {
            index: open.index,
            width,
            height,
        })
    }

    fn end_word_spacing_in_template(&mut self) -> Result<()> {
        if self.in_template() {
            self.end_word_spacing()?;
        }
        Ok(())
    }

    pub(crate) fn in_template(&self) -> bool {
        !self.open_templates.is_empty()
    }

    pub(crate) fn refuse_in_template(&self) -> Result<()> {
        if self.in_template() {
            Err(Error::InTemplate)
        } else {
            Ok(())
        }
    }
}

/// Moves a link of an imported page like the page itself.
fn moved(link: &SourceLink, page: &SourcePage, [sx, sy, left, bottom]: [f64; 4]) -> Area {
    let [a, b, c, d, e, f] = page.matrix();
    let place = |x: f64, y: f64| {
        (
            (a * x + c * y + e) * sx + left,
            (b * x + d * y + f) * sy + bottom,
        )
    };
    let [x1, y1, x2, y2] = link.rectangle;
    let ((x1, y1), (x2, y2)) = (place(x1, y1), place(x2, y2));
    let (points, _) = link.quads.as_chunks::<2>();
    let quads = points
        .iter()
        .flat_map(|&[x, y]| <[f64; 2]>::from(place(x, y)));
    Area {
        rectangle: [x1.min(x2), y1.max(y2), x1.max(x2), y1.min(y2)],
        opens: Opens::Copied {
            address: link.address.clone(),
            quads: quads.collect(),
            entries: link.entries.clone(),
        },
    }
}
