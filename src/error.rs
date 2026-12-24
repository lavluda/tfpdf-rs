/// The result of the calls in this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("drawing needs a page, call add_page first")]
    NoPage,
    #[error("text needs a font, call set_font first")]
    NoFont,
    #[error("a header or footer cannot start a page")]
    PageInHook,
    #[error("a template cannot hold pages, links or another page size")]
    InTemplate,
    #[error("begin_template and end_template must come in pairs")]
    TemplatePair,
    #[error("the link belongs to another document")]
    UnknownLink,
    #[error("an internal link has no place or opens a page that does not exist")]
    LinkWithoutTarget,
    #[error("the rotation of a page must be a multiple of 90, not {0}")]
    InvalidRotation(i32),
    #[error("the font {family:?} has no style {style:?}")]
    UnknownFont {
        family: String,
        style: crate::FontStyle,
    },
    #[error("text in a Unicode font must be UTF-8")]
    InvalidUtf8(#[from] std::str::Utf8Error),
    #[error("a position, a size or a margin is not a finite number, or a size is not positive")]
    InvalidNumber,
    #[error("the creation date does not exist")]
    InvalidDate,
    #[error("the font cannot be read: {0}")]
    InvalidFont(&'static str),
    #[error("the image cannot be read: {0}")]
    InvalidImage(&'static str),
    #[error("the PDF cannot be imported: {0}")]
    InvalidSource(&'static str),
    #[error("the source PDF needs more memory than its limit, see `Limits`")]
    LimitExceeded,
    #[error("the source PDF has no page {0}")]
    NoSuchPage(u32),
    #[error("the template belongs to another document")]
    UnknownTemplate,
    #[error("no random bytes for the owner password: {0}")]
    Random(#[from] getrandom::Error),
    #[error(transparent)]
    Pdf(#[from] lopdf::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
