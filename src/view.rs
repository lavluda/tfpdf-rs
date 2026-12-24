use crate::number::dec2;
use crate::{Document, Error, Result};
use lopdf::{Object, ObjectId};

/// Size of the first page when a viewer opens the file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Zoom {
    /// The viewer decides.
    #[default]
    Default,
    FullPage,
    FullWidth,
    Real,
    Percent(f64),
}

/// Arrangement of the pages when a viewer opens the file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// The viewer decides.
    #[default]
    Default,
    /// One page at a time.
    Single,
    /// One column of pages.
    Continuous,
    /// Two columns, with odd pages on the left.
    Two,
}

impl Zoom {
    /// The action that opens the first page.
    pub(crate) fn action(self, page: ObjectId) -> Result<Option<Object>> {
        let null = || Object::Null;
        let mut action = vec![page.into()];
        match self {
            Self::Default => return Ok(None),
            Self::FullPage => action.push("Fit".into()),
            Self::FullWidth => action.extend(["FitH".into(), null()]),
            Self::Real => action.extend(["XYZ".into(), null(), null(), 1.into()]),
            Self::Percent(percent) => {
                let factor = dec2(percent / 100.0);
                let factor = factor.parse().map_err(|_| Error::InvalidNumber)?;
                action.extend(["XYZ".into(), null(), null(), Object::Real(factor)]);
            }
        }
        Ok(Some(action.into()))
    }
}

impl Layout {
    pub(crate) fn name(self) -> Option<&'static str> {
        match self {
            Self::Default => None,
            Self::Single => Some("SinglePage"),
            Self::Continuous => Some("OneColumn"),
            Self::Two => Some("TwoColumnLeft"),
        }
    }
}

impl Document {
    /// Sets how a viewer shows the file at the start.
    pub fn set_display_mode(&mut self, zoom: Zoom, layout: Layout) -> Result<()> {
        if let Zoom::Percent(percent) = zoom {
            if !percent.is_finite() || percent < 0.0 {
                return Err(Error::InvalidNumber);
            }
        }
        self.view = (zoom, layout);
        Ok(())
    }
}
