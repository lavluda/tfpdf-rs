use crate::SourcePdf;
use lopdf::{Object, ObjectId};
use std::collections::HashMap;

/// New numbers of the objects that were copied, for each source file.
#[derive(Default)]
pub(crate) struct Copies(Vec<(SourcePdf, HashMap<ObjectId, ObjectId>)>);

impl Copies {
    /// Copies an object and everything that it refers to. Each source object is copied once.
    pub(crate) fn copy(
        &mut self,
        pdf: &mut lopdf::Document,
        source: &SourcePdf,
        object: &Object,
    ) -> Object {
        let known = self.0.iter().position(|(known, _)| known.is_same(source));
        let mut copier = Copier {
            pdf,
            source,
            numbers: known.map_or_else(HashMap::new, |index| self.0.swap_remove(index).1),
            waiting: Vec::new(),
        };
        let mut copy = object.clone();
        copier.renumber(&mut copy);
        copier.copy_waiting();
        self.0.push((source.clone(), copier.numbers));
        copy
    }
}

struct Copier<'a> {
    pdf: &'a mut lopdf::Document,
    source: &'a SourcePdf,
    numbers: HashMap<ObjectId, ObjectId>,
    /// Old and new numbers of objects that have a number but no content yet.
    waiting: Vec<(ObjectId, ObjectId)>,
}

impl Copier<'_> {
    fn copy_waiting(&mut self) {
        while let Some((old, new)) = self.waiting.pop() {
            let Some(mut object) = self.source.pdf().objects.get(&old).cloned() else {
                continue;
            };
            if let Object::Stream(stream) = &mut object {
                // The length can be a reference to an object that nothing else needs.
                let content = std::mem::take(&mut stream.content);
                stream.set_content(content);
            }
            self.renumber(&mut object);
            self.pdf.set_object(new, object);
        }
    }

    /// Replaces all references in the object. The reader limits how deep objects are nested.
    fn renumber(&mut self, object: &mut Object) {
        match object {
            Object::Reference(old) => *object = self.new_reference(*old),
            Object::Array(items) => items.iter_mut().for_each(|item| self.renumber(item)),
            Object::Dictionary(entries) => {
                entries
                    .iter_mut()
                    .for_each(|(_, value)| self.renumber(value));
            }
            Object::Stream(stream) => {
                let entries = stream.dict.iter_mut();
                entries.for_each(|(_, value)| self.renumber(value));
            }
            _ => {}
        }
    }

    fn new_reference(&mut self, old: ObjectId) -> Object {
        if !self.source.pdf().has_object(old) {
            return Object::Null;
        }
        let new = self.numbers.entry(old).or_insert_with(|| {
            let new = self.pdf.new_object_id();
            self.waiting.push((old, new));
            new
        });
        Object::Reference(*new)
    }
}
