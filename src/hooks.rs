use crate::{Document, PageBreak, Result};

type PageHook = Box<dyn FnMut(&mut Document) -> Result<()> + Send>;
type BreakHook = Box<dyn FnMut(&mut Document) -> Result<PageBreak> + Send>;

#[derive(Default)]
pub(crate) struct Hooks {
    header: Slot<PageHook>,
    footer: Slot<PageHook>,
    page_break: Slot<BreakHook>,
}

/// A hook leaves the document while it runs, because it gets the document as an argument.
#[derive(Default)]
enum Slot<T> {
    #[default]
    Empty,
    Set(T),
    Running,
}

impl<T> Slot<T> {
    fn start(&mut self) -> Option<T> {
        match std::mem::replace(self, Self::Running) {
            Self::Set(hook) => Some(hook),
            other => {
                *self = other;
                None
            }
        }
    }

    /// Puts the hook back, unless it set another one.
    fn finish(&mut self, hook: T) {
        if matches!(self, Self::Running) {
            *self = Self::Set(hook);
        }
    }
}

impl Hooks {
    /// If a header or footer is being drawn.
    pub(crate) fn in_page_hook(&self) -> bool {
        matches!(self.header, Slot::Running) || matches!(self.footer, Slot::Running)
    }
}

impl Document {
    /// Sets the function that draws at the start of each page. The page goes on where it leaves x
    /// and y. Font, colors and line width come back after it. No page break happens while it runs.
    pub fn on_header(&mut self, header: impl FnMut(&mut Self) -> Result<()> + Send + 'static) {
        self.hooks.header = Slot::Set(Box::new(header));
    }

    /// Sets the function that draws at the end of each page. Font, colors and line width come back
    /// on the next page. No page break happens while it runs.
    pub fn on_footer(&mut self, footer: impl FnMut(&mut Self) -> Result<()> + Send + 'static) {
        self.hooks.footer = Slot::Set(Box::new(footer));
    }

    /// Sets the function that decides when a cell does not fit above the page break limit. It may
    /// move the position, for example to the next column, or add a page itself.
    ///
    /// Without it, the setting of `set_auto_page_break` decides. The function runs also when that
    /// setting is off. It is not called again for cells that it draws itself.
    pub fn on_page_break(
        &mut self,
        hook: impl FnMut(&mut Self) -> Result<PageBreak> + Send + 'static,
    ) {
        self.hooks.page_break = Slot::Set(Box::new(hook));
    }

    /// Asks for a page break now, like a cell that does not fit.
    pub fn break_page(&mut self) -> Result<()> {
        let decision = match self.hooks.page_break.start() {
            Some(mut hook) => {
                let decision = hook(self);
                self.hooks.page_break.finish(hook);
                decision?
            }
            None if self.auto_page_break() => PageBreak::NewPage,
            None => PageBreak::Stay,
        };
        if decision == PageBreak::NewPage {
            let x = self.x;
            self.start_page(self.orientation(), self.page_size(), self.rotation)?;
            self.x = x;
        }
        Ok(())
    }

    /// Breaks the page when something of this height does not fit.
    pub(crate) fn make_room(&mut self, height: f64) -> Result<()> {
        let fits = self.y + height <= self.page_break_limit();
        if fits || self.hooks.in_page_hook() || self.in_template() {
            return Ok(());
        }
        let (page, spacing) = (self.page_number(), self.word_spacing);
        self.break_page()?;
        if self.page_number() != page && spacing > 0.0 {
            self.set_word_spacing(spacing)?;
        }
        Ok(())
    }

    pub(crate) fn run_header(&mut self) -> Result<()> {
        let Some(mut header) = self.hooks.header.start() else {
            return Ok(());
        };
        let style = self.style.clone();
        let result = header(self);
        self.hooks.header.finish(header);
        result?;
        self.end_word_spacing()?;
        self.restore_style(style)
    }

    pub(crate) fn run_footer(&mut self) -> Result<()> {
        if self.pages.is_empty() {
            return Ok(());
        }
        let Some(mut footer) = self.hooks.footer.start() else {
            return Ok(());
        };
        let result = footer(self);
        self.hooks.footer.finish(footer);
        result
    }
}
