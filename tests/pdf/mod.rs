//! Makes small PDF files.

use flate2::Compression;
use flate2::write::ZlibEncoder;
use std::io::Write;
use tfpdf::{CreationDate, Document, Image, Import, SourcePdf};

pub fn deflate(parts: impl IntoIterator<Item = Vec<u8>>) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    for part in parts {
        encoder.write_all(&part).unwrap();
    }
    encoder.finish().unwrap()
}

pub fn stream(entries: &str, content: &[u8]) -> Vec<u8> {
    let start = format!("<<{entries}/Length {}>>stream\n", content.len());
    [start.as_bytes(), content, b"\nendstream"].concat()
}

/// A file of one page. `page` are more entries of it, and `objects` get the numbers from 4 on.
pub struct Builder {
    pub file: Vec<u8>,
    pub offsets: Vec<usize>,
}

impl Builder {
    pub fn new(page: &str, objects: &[Vec<u8>]) -> Self {
        Self::with_pages(1, page, objects)
    }

    /// The same page many times. A page tree has at most as many pages as the file has objects.
    pub fn with_pages(count: usize, page: &str, objects: &[Vec<u8>]) -> Self {
        let mut builder = Self {
            file: b"%PDF-1.7\n".to_vec(),
            offsets: Vec::new(),
        };
        builder.add(b"<</Type/Catalog/Pages 2 0 R>>");
        let kids = "3 0 R ".repeat(count);
        let pages = format!("<</Type/Pages/Kids[{}]/Count {count}>>", kids.trim_end());
        builder.add(pages.as_bytes());
        let page = format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 100 100]{page}>>");
        builder.add(page.as_bytes());
        objects.iter().for_each(|object| builder.add(object));
        (1..count).for_each(|_| builder.add(b"null"));
        builder
    }

    pub fn add(&mut self, object: &[u8]) {
        self.offsets.push(self.file.len());
        let number = self.offsets.len();
        self.file.extend(format!("{number} 0 obj\n").bytes());
        self.file.extend(object);
        self.file.extend(b"\nendobj\n");
    }

    pub fn end(&mut self, start: usize) -> Vec<u8> {
        self.file
            .extend(format!("startxref\n{start}\n%%EOF").bytes());
        std::mem::take(&mut self.file)
    }

    pub fn table(mut self) -> Vec<u8> {
        let start = self.file.len();
        let size = self.offsets.len() + 1;
        self.file
            .extend(format!("xref\n0 {size}\n0000000000 65535 f \n").bytes());
        for offset in &self.offsets {
            self.file.extend(format!("{offset:010} 00000 n \n").bytes());
        }
        self.file
            .extend(format!("trailer\n<</Size {size}/Root 1 0 R>>\n").bytes());
        self.end(start)
    }

    /// `more` are rows of type, offset or container, and index, for the next numbers.
    pub fn cross_reference_stream(mut self, more: &[(u8, usize, u16)]) -> Vec<u8> {
        let start = self.file.len();
        let mut rows = vec![0; 7];
        let objects = self.offsets.iter().map(|offset| (1, *offset, 0));
        for (kind, place, index) in objects.chain([(1, start, 0)]).chain(more.iter().copied()) {
            rows.push(kind);
            rows.extend(u32::try_from(place).unwrap().to_be_bytes());
            rows.extend(index.to_be_bytes());
        }
        let size = rows.len() / 7;
        let entries = format!("/Type/XRef/Size {size}/W[1 4 2]/Root 1 0 R/Filter/FlateDecode");
        self.add(&stream(&entries, &deflate([rows])));
        self.end(start)
    }
}

pub fn draw(file: &[u8]) -> tfpdf::Result<Vec<u8>> {
    let mut pdf = Document::new(CreationDate::new(2024, 1, 1, 0, 0, 0)?);
    pdf.add_page(None, None)?;
    if !file.starts_with(b"%PDF") {
        pdf.image(&Image::from_bytes(file)?, 1.0, 1.0, 10.0, 10.0, None)?;
        return pdf.finish();
    }
    let source = SourcePdf::from_bytes(file)?;
    let options = Import {
        links: true,
        ..Import::default()
    };
    for number in 1..=u32::try_from(source.page_count()).unwrap() {
        let template = pdf.import_page_with(&source, number, options)?;
        pdf.use_template(&template, 0.0, 0.0, None, None)?;
    }
    pdf.finish()
}
