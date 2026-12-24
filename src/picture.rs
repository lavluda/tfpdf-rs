use crate::document::finite;
use crate::{Document, Image, Link, Result};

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
        link: Option<Link<'_>>,
    ) -> Result<()> {
        let (x, y) = (x.into(), y.into());
        self.need_page()?;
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
        if let Some(link) = link {
            self.link(x, y, width, height, link)?;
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
}
