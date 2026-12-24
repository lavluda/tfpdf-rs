use crate::hooks::Hooks;
use crate::number::dec2;
use crate::output::Metadata;
use crate::picture::ImportedPage;
use crate::protection::Protection;
use crate::text::DocumentFont;
use crate::{
    Color, CreationDate, Error, Image, Orientation, PageSize, Paint, Permission, Result, Unit,
};

/// A PDF file that is being written, one page after the other.
///
/// Positions start at the top left corner of the page. They and all sizes are in the unit of the
/// document, only font sizes are in points.
pub struct Document {
    pub(crate) created: CreationDate,
    /// Points in one unit.
    pub(crate) scale: f64,
    default_orientation: Orientation,
    default_size: PageSize,
    orientation: Orientation,
    size: PageSize,
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) margins: Margins,
    auto_page_break: bool,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) last_height: f64,
    pub(crate) style: Style,
    /// Extra width of each space in justified text.
    pub(crate) word_spacing: f64,
    pub(crate) pages: Vec<Page>,
    pub(crate) fonts: Vec<DocumentFont>,
    pub(crate) images: Vec<Image>,
    pub(crate) templates: Vec<ImportedPage>,
    pub(crate) metadata: Metadata,
    pub(crate) protection: Option<Protection>,
    pub(crate) hooks: Hooks,
}

pub(crate) struct Margins {
    pub(crate) left: f64,
    pub(crate) top: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
    /// Space between the side of a cell and its text.
    pub(crate) cell: f64,
}

/// What continues on the next page.
#[derive(Clone)]
pub(crate) struct Style {
    pub(crate) font: Option<ActiveFont>,
    /// In points.
    pub(crate) font_size: f64,
    pub(crate) underline: bool,
    pub(crate) text: Option<Color>,
    pub(crate) fill: Option<Color>,
    stroke: Option<Color>,
    line_width: f64,
}

#[derive(Clone)]
pub(crate) struct ActiveFont {
    /// Index in the fonts of the document.
    pub(crate) index: usize,
    pub(crate) family: String,
    pub(crate) style: crate::FontStyle,
}

pub(crate) struct Page {
    /// Width and height in points.
    pub(crate) size: (f64, f64),
    pub(crate) content: Vec<u8>,
    pub(crate) links: Vec<Link>,
}

pub(crate) struct Link {
    pub(crate) rectangle: [f64; 4],
    pub(crate) address: String,
}

impl Document {
    /// A document in millimetres with A4 pages in portrait.
    pub fn new(created: CreationDate) -> Self {
        let (scale, size) = (Unit::Millimetre.points(), PageSize::A4);
        Self::build(created, scale, size, (595.28 / scale, 841.89 / scale))
    }

    /// A document with another unit or default page.
    pub fn with_page(
        created: CreationDate,
        orientation: Orientation,
        unit: Unit,
        size: PageSize,
    ) -> Result<Self> {
        let scale = unit.points();
        let sides = size.sides(orientation, scale)?;
        let mut document = Self::build(created, scale, size, sides);
        document.default_orientation = orientation;
        document.orientation = orientation;
        Ok(document)
    }

    fn build(created: CreationDate, scale: f64, size: PageSize, sides: (f64, f64)) -> Self {
        let margin = 28.35 / scale;
        Self {
            created,
            scale,
            default_orientation: Orientation::Portrait,
            default_size: size,
            orientation: Orientation::Portrait,
            size,
            width: sides.0,
            height: sides.1,
            margins: Margins {
                left: margin,
                top: margin,
                right: margin,
                bottom: 2.0 * margin,
                cell: margin / 10.0,
            },
            auto_page_break: true,
            x: margin,
            y: margin,
            last_height: 0.0,
            style: Style {
                font: None,
                font_size: 12.0,
                underline: false,
                text: None,
                fill: None,
                stroke: None,
                line_width: 0.567 / scale,
            },
            word_spacing: 0.0,
            pages: Vec::new(),
            fonts: Vec::new(),
            images: Vec::new(),
            templates: Vec::new(),
            metadata: Metadata::default(),
            protection: None,
            hooks: Hooks::default(),
        }
    }

    /// Ends the current page with its footer and starts the next one. `None` takes the orientation
    /// or the size that the document was created with.
    pub fn add_page(
        &mut self,
        orientation: impl Into<Option<Orientation>>,
        size: impl Into<Option<PageSize>>,
    ) -> Result<()> {
        let orientation = orientation.into().unwrap_or(self.default_orientation);
        self.start_page(orientation, size.into().unwrap_or(self.default_size))
    }

    pub(crate) fn start_page(&mut self, orientation: Orientation, size: PageSize) -> Result<()> {
        if self.hooks.in_footer() {
            return Err(Error::PageInFooter);
        }
        let (width, height) = size.sides(orientation, self.scale)?;
        // Word spacing must not reach the footer or a template.
        self.end_word_spacing()?;
        let style = self.style.clone();
        self.run_footer()?;

        (self.orientation, self.size) = (orientation, size);
        (self.width, self.height) = (width, height);
        self.pages.push(Page {
            size: (width * self.scale, height * self.scale),
            content: Vec::new(),
            links: Vec::new(),
        });
        self.x = self.margins.left;
        self.y = self.margins.top;
        self.style = style;
        self.begin_content()
    }

    fn begin_content(&mut self) -> Result<()> {
        self.write("2 J")?;
        self.write(self.line_width_operator())?;
        if self.style.font.is_some() {
            self.write_font()?;
        }
        if let Some(color) = self.style.stroke {
            self.write(color.stroke())?;
        }
        if let Some(color) = self.style.fill {
            self.write(color.fill())?;
        }
        Ok(())
    }

    /// Writes a line to the current page.
    pub(crate) fn write(&mut self, line: impl AsRef<[u8]>) -> Result<()> {
        let page = self.pages.last_mut().ok_or(Error::NoPage)?;
        page.content.extend_from_slice(line.as_ref());
        page.content.push(b'\n');
        Ok(())
    }

    /// Horizontal position or length in points.
    pub(crate) fn across(&self, value: f64) -> String {
        dec2(value * self.scale)
    }

    /// Vertical position in points, from the bottom.
    pub(crate) fn up(&self, y: f64) -> String {
        dec2((self.height - y) * self.scale)
    }

    fn write_when_open(&mut self, line: &str) -> Result<()> {
        if self.pages.is_empty() {
            return Ok(());
        }
        self.write(line)
    }

    pub(crate) fn add_link(&mut self, x: f64, y: f64, width: f64, height: f64, address: &str) {
        let (left, top) = (x * self.scale, (self.height - y) * self.scale);
        let link = Link {
            rectangle: [
                left,
                top,
                left + width * self.scale,
                top - height * self.scale,
            ],
            address: address.to_owned(),
        };
        if let Some(page) = self.pages.last_mut() {
            page.links.push(link);
        }
    }

    /// Color of text.
    pub fn set_text_color(&mut self, color: Color) {
        self.style.text = Some(color);
    }

    /// Color inside rectangles and cells.
    pub fn set_fill_color(&mut self, color: Color) -> Result<()> {
        self.style.fill = Some(color);
        self.write_when_open(&color.fill())
    }

    /// Color of lines and borders.
    pub fn set_draw_color(&mut self, color: Color) -> Result<()> {
        self.style.stroke = Some(color);
        self.write_when_open(&color.stroke())
    }

    pub fn set_line_width(&mut self, width: f64) -> Result<()> {
        finite([width])?;
        self.style.line_width = width;
        self.write_when_open(&self.line_width_operator())
    }

    fn line_width_operator(&self) -> String {
        format!("{} w", self.across(self.style.line_width))
    }

    pub fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) -> Result<()> {
        finite([x1, y1, x2, y2])?;
        self.write(self.line_operators(x1, y1, x2, y2))
    }

    pub(crate) fn line_operators(&self, x1: f64, y1: f64, x2: f64, y2: f64) -> String {
        let (x1, y1) = (self.across(x1), self.up(y1));
        format!("{x1} {y1} m {} {} l S", self.across(x2), self.up(y2))
    }

    pub fn rect(&mut self, x: f64, y: f64, width: f64, height: f64, paint: Paint) -> Result<()> {
        finite([x, y, width, height])?;
        self.write(self.rect_operators(x, y, width, height, paint))
    }

    pub(crate) fn rect_operators(&self, x: f64, y: f64, w: f64, h: f64, paint: Paint) -> String {
        let (left, top) = (self.across(x), self.up(y));
        let (w, h) = (self.across(w), self.across(-h));
        format!("{left} {top} {w} {h} re {}", paint.operator())
    }

    /// Moves the start of lines. On an open page, x moves too when it is further left.
    pub fn set_left_margin(&mut self, margin: f64) {
        self.margins.left = margin;
        if !self.pages.is_empty() && self.x < margin {
            self.x = margin;
        }
    }

    /// Counts from the next page on.
    pub fn set_top_margin(&mut self, margin: f64) {
        self.margins.top = margin;
    }

    pub fn set_right_margin(&mut self, margin: f64) {
        self.margins.right = margin;
    }

    /// `margin` is the space below the limit at which a cell starts a new page.
    pub fn set_auto_page_break(&mut self, on: bool, margin: f64) {
        self.auto_page_break = on;
        self.margins.bottom = margin;
    }

    pub fn auto_page_break(&self) -> bool {
        self.auto_page_break
    }

    /// The lowest position that a cell can reach without a page break.
    pub fn page_break_limit(&self) -> f64 {
        self.height - self.margins.bottom
    }

    pub fn x(&self) -> f64 {
        self.x
    }

    pub fn y(&self) -> f64 {
        self.y
    }

    /// A negative value counts from the right edge.
    pub fn set_x(&mut self, x: f64) {
        self.x = if x >= 0.0 { x } else { self.width + x };
    }

    /// Moves to the left margin at `y`. A negative value counts from the bottom edge.
    pub fn set_y(&mut self, y: f64) {
        self.x = self.margins.left;
        self.set_y_only(y);
    }

    /// Like `set_y`, but x stays.
    pub fn set_y_only(&mut self, y: f64) {
        self.y = if y >= 0.0 { y } else { self.height + y };
    }

    pub fn set_xy(&mut self, x: f64, y: f64) {
        self.set_y_only(y);
        self.set_x(x);
    }

    /// Moves to the left margin and down, by the height of the last cell when `height` is `None`.
    pub fn ln(&mut self, height: impl Into<Option<f64>>) {
        self.x = self.margins.left;
        self.y += height.into().unwrap_or(self.last_height);
    }

    /// Number of the current page, 0 before the first.
    pub fn page_number(&self) -> usize {
        self.pages.len()
    }

    pub fn page_width(&self) -> f64 {
        self.width
    }

    pub fn page_height(&self) -> f64 {
        self.height
    }

    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    pub fn page_size(&self) -> PageSize {
        self.size
    }

    /// Encrypts the file with 40-bit RC4 and allows only `allowed`. An empty `user` password opens
    /// the file without a question. `None` as `owner` takes a random password.
    ///
    /// Old viewers need this kind of protection, but it is easy to break. Do not rely on it.
    pub fn set_protection(
        &mut self,
        allowed: &[Permission],
        user: &str,
        owner: Option<&str>,
    ) -> Result<()> {
        self.protection = Some(Protection::new(allowed, user, owner)?);
        Ok(())
    }
}

pub(crate) fn finite<const N: usize>(values: [f64; N]) -> Result<()> {
    if values.iter().all(|value| value.is_finite()) {
        Ok(())
    } else {
        Err(Error::InvalidNumber)
    }
}
