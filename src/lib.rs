#![doc = include_str!("../README.md")]

mod copy;
mod core_font;
mod core_widths;
mod deflate;
mod document;
mod embed;
mod error;
mod flow;
mod font;
mod guard;
mod hooks;
mod image;
mod number;
mod output;
mod picture;
mod protection;
mod source;
mod text;
mod types;

pub use document::Document;
pub use error::{Error, Result};
pub use font::Font;
pub use image::Image;
pub use picture::Template;
pub use source::SourcePdf;
pub use types::{
    Align, Border, Cell, Color, CreationDate, FontStyle, Next, Orientation, PageBreak, PageSize,
    Paint, Permission, Sides, Unit,
};
