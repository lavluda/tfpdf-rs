use crate::document::finite;
use crate::{Document, Error, Result};

/// A place in the document that link areas can open. It belongs to the document that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkId(pub(crate) usize);

/// What a click opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link<'a> {
    /// A web address.
    Address(&'a str),
    /// A place that [`Document::set_link`] sets.
    Internal(LinkId),
}

impl<'a> From<&'a str> for Link<'a> {
    fn from(address: &'a str) -> Self {
        Self::Address(address)
    }
}

impl From<LinkId> for Link<'_> {
    fn from(link: LinkId) -> Self {
        Self::Internal(link)
    }
}

/// A clickable part of a page.
pub(crate) struct Area {
    /// Left, top, right, bottom in points.
    pub(crate) rectangle: [f64; 4],
    pub(crate) opens: Opens,
}

pub(crate) enum Opens {
    Address(String),
    Internal(LinkId),
    /// A link of an imported page.
    Copied {
        address: Vec<u8>,
        /// Corners of the marked text.
        quads: Vec<f64>,
        /// Border, color and other looks.
        entries: lopdf::Dictionary,
    },
}

#[derive(Clone, Copy)]
pub(crate) struct Destination {
    /// Counts from 1.
    pub(crate) page: usize,
    pub(crate) y: f64,
}

impl Document {
    /// Makes a place for internal links. Set it with [`Document::set_link`] before the end.
    pub fn add_link(&mut self) -> LinkId {
        self.destinations.push(None);
        LinkId(self.destinations.len() - 1)
    }

    /// Sets the place that a link opens. `None` takes the current y or page. The page may come
    /// later, but [`Document::finish`] fails when it is missing. The last call wins.
    pub fn set_link(
        &mut self,
        link: LinkId,
        y: impl Into<Option<f64>>,
        page: impl Into<Option<usize>>,
    ) -> Result<()> {
        self.refuse_in_template()?;
        let destination = Destination {
            page: page.into().unwrap_or(self.page_number()),
            y: y.into().unwrap_or(self.y),
        };
        finite([destination.y])?;
        let slot = self.destinations.get_mut(link.0);
        *slot.ok_or(Error::UnknownLink)? = Some(destination);
        Ok(())
    }

    /// Makes a rectangle of the page clickable.
    pub fn link<'a>(
        &mut self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        opens: impl Into<Link<'a>>,
    ) -> Result<()> {
        finite([x, y, width, height])?;
        let opens = match opens.into() {
            Link::Address(address) => Opens::Address(address.to_owned()),
            Link::Internal(link) if link.0 < self.destinations.len() => Opens::Internal(link),
            Link::Internal(_) => return Err(Error::UnknownLink),
        };
        let (left, top) = (x * self.scale, (self.height - y) * self.scale);
        let rectangle = [
            left,
            top,
            left + width * self.scale,
            top - height * self.scale,
        ];
        self.add_area(Area { rectangle, opens })
    }

    pub(crate) fn add_area(&mut self, area: Area) -> Result<()> {
        self.refuse_in_template()?;
        let page = self.pages.last_mut().ok_or(Error::NoPage)?;
        page.areas.push(area);
        Ok(())
    }
}
