#![doc = include_str!("../README.md")]

mod annotation;
mod copy;
mod core_font;
mod core_widths;
mod definition;
mod deflate;
mod document;
mod embed;
mod error;
mod flow;
mod font;
mod hooks;
mod http;
mod image;
mod limits;
mod link;
mod number;
mod output;
mod picture;
mod protection;
mod reader;
mod rules;
mod source;
mod template;
mod text;
mod types;
mod view;
mod xobject;

pub use definition::FontDefinition;
pub use document::Document;
pub use error::{Error, Result};
pub use font::Font;
pub use http::{Disposition, http_headers};
pub use image::Image;
pub use limits::Limits;
pub use link::{Link, LinkId};
pub use rules::Rules;
pub use source::{Import, PageBox, SourcePdf};
pub use template::Template;
pub use types::{
    Align, Border, Cell, Color, CreationDate, FontStyle, InfoText, Next, Orientation, PageBreak,
    PageSize, Paint, Permission, Setup, Sides, Unit,
};
pub use view::{Layout, Zoom};
