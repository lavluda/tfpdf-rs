use crate::document::finite;
use crate::number::fixed;
use crate::source::SourcePage;
use crate::{Document, Error, Image, Result, SourcePdf};

/// A page of another PDF, ready to be drawn in the document that imported it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Template {
    index: usize,
    width: f64,
    height: f64,
}

pub(crate) struct ImportedPage {
    pub(crate) source: SourcePdf,
    number: u32,
    pub(crate) page: SourcePage,
}

impl Template {
    /// Number of the template in its document, from 1.
    pub fn number(&self) -> usize {
        self.index + 1
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    /// Size after scaling. One side of 0 keeps the ratio, two keep the original size.
    pub fn scaled(&self, width: f64, height: f64) -> (f64, f64) {
        match (width == 0.0, height == 0.0) {
            (true, true) => (self.width, self.height),
            (true, false) => (height * self.width / self.height, height),
            (false, true) => (width, width * self.height / self.width),
            (false, false) => (width, height),
        }
    }
}

impl Document {
    /// Draws an image. Without `x` or `y` it goes to the current position. Without `y` it also
    /// moves y below the image and can break the page.
    ///
    /// One size of 0 keeps the ratio, and two mean 96 dots per inch. A negative size is a number of
    /// dots per inch.
    pub fn image(
        &mut self,
        image: &Image,
        x: impl Into<Option<f64>>,
        y: impl Into<Option<f64>>,
        width: f64,
        height: f64,
        link: Option<&str>,
    ) -> Result<()> {
        let (x, y) = (x.into(), y.into());
        if self.pages.is_empty() {
            return Err(Error::NoPage);
        }
        let (width, height) = self.image_size(image, width, height);
        finite([width, height])?;
        let y = match y {
            Some(y) => y,
            None => {
                self.make_room(height)?;
                let y = self.y;
                self.y += height;
                y
            }
        };
        let x = x.unwrap_or(self.x);
        finite([x, y])?;
        let known = self.images.iter().position(|known| known == image);
        let index = known.unwrap_or_else(|| {
            self.images.push(image.clone());
            self.images.len() - 1
        });
        let size = format!("{} 0 0 {}", self.across(width), self.across(height));
        let corner = format!("{} {}", self.across(x), self.up(y + height));
        self.write(format!("q {size} {corner} cm /I{} Do Q", index + 1))?;
        if let Some(address) = link {
            self.add_link(x, y, width, height, address);
        }
        Ok(())
    }

    fn image_size(&self, image: &Image, width: f64, height: f64) -> (f64, f64) {
        let pixels = (f64::from(image.width()), f64::from(image.height()));
        let (mut width, mut height) = match (width == 0.0, height == 0.0) {
            (true, true) => (-96.0, -96.0),
            _ => (width, height),
        };
        if width < 0.0 {
            width = -pixels.0 * 72.0 / width / self.scale;
        }
        if height < 0.0 {
            height = -pixels.1 * 72.0 / height / self.scale;
        }
        if width == 0.0 {
            width = height * pixels.0 / pixels.1;
        }
        if height == 0.0 {
            height = width * pixels.1 / pixels.0;
        }
        (width, height)
    }

    /// Imports a page. `number` starts at 1. The same page twice gives the same template.
    pub fn import_page(&mut self, source: &SourcePdf, number: u32) -> Result<Template> {
        let known = self
            .templates
            .iter()
            .position(|known| known.number == number && known.source.is_same(source));
        let index = match known {
            Some(index) => index,
            None => {
                self.templates.push(ImportedPage {
                    source: source.clone(),
                    number,
                    page: source.page(number)?,
                });
                self.templates.len() - 1
            }
        };
        let imported = self.templates.get(index).ok_or(Error::UnknownTemplate)?;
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
        width: f64,
        height: f64,
    ) -> Result<(f64, f64)> {
        if template.index >= self.templates.len() {
            return Err(Error::UnknownTemplate);
        }
        let (width, height) = template.scaled(width, height);
        finite([x, y, width, height])?;
        let [sx, sy, left, bottom] = [
            width / template.width,
            height / template.height,
            x * self.scale,
            (self.height - (y + height)) * self.scale,
        ]
        .map(|value| fixed(value, 4));
        self.write("q 0 J 1 w 0 j 0 G 0 g")?;
        self.write(format!("q {sx} 0 0 {sy} {left} {bottom} cm"))?;
        self.write(format!("/TPL{} Do Q", template.number()))?;
        self.write("Q")?;
        Ok((width, height))
    }
}
