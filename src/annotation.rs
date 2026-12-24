use crate::document::Page;
use crate::link::{Area, Destination, Opens};
use crate::number::dec2;
use crate::output::numbers;
use crate::rules::plain_or_utf16;
use crate::{Document, Error, Result};
use lopdf::{Dictionary, Object, ObjectId, dictionary};

impl Document {
    /// The annotations of a page. `ids` are the objects of all pages.
    pub(crate) fn annotations(&self, page: &Page, ids: &[ObjectId]) -> Result<Vec<Object>> {
        let areas = page.areas.iter();
        areas
            .map(|area| Ok(self.annotation(area, ids)?.into()))
            .collect()
    }

    fn annotation(&self, area: &Area, ids: &[ObjectId]) -> Result<Dictionary> {
        let mut annotation = dictionary! {
            "Type" => "Annot",
            "Subtype" => "Link",
            "Rect" => numbers(area.rectangle.map(dec2))?,
        };
        let border = || vec![Object::from(0); 3];
        match &area.opens {
            Opens::Address(address) => {
                annotation.set("Border", border());
                annotation.set("A", open_address(plain_or_utf16(address)));
            }
            Opens::Internal(link) => {
                let destination = self.destinations.get(link.0).copied().flatten();
                let destination = destination.ok_or(Error::LinkWithoutTarget)?;
                annotation.set("Border", border());
                annotation.set("Dest", self.destination(destination, ids)?);
            }
            Opens::Copied {
                address,
                quads,
                entries,
            } => {
                annotation.extend(entries);
                if !quads.is_empty() {
                    annotation.set("QuadPoints", numbers(quads.iter().copied().map(dec2))?);
                }
                annotation.set("A", open_address(address.clone()));
            }
        }
        Ok(annotation)
    }

    fn destination(&self, destination: Destination, ids: &[ObjectId]) -> Result<Object> {
        let index = destination.page.checked_sub(1);
        let found = index.and_then(|index| Some((self.pages.get(index)?, *ids.get(index)?)));
        let (page, id) = found.ok_or(Error::LinkWithoutTarget)?;
        let y = dec2(page.size.1 - destination.y * self.scale);
        let y = y.parse().map_err(|_| Error::InvalidNumber)?;
        Ok(vec![
            id.into(),
            "XYZ".into(),
            0.into(),
            Object::Real(y),
            Object::Null,
        ]
        .into())
    }
}

fn open_address(address: Vec<u8>) -> Dictionary {
    dictionary! { "S" => "URI", "URI" => Object::string_literal(address) }
}
