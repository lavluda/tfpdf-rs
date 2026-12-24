use crate::{Error, Result};
use lopdf::Object;

/// Work for each byte of the total limit.
const WORK: usize = 4;
/// An allocator gives no less than this for a short text.
const TEXT: usize = 16;
const VALUE: usize = size_of::<Object>();
/// Hash, name and value.
const ENTRY: usize = 32 + VALUE;

/// How much memory and time a source PDF may need. A small file can unpack to many gigabytes, so a
/// file that needs more gives [`Error::LimitExceeded`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    stream: usize,
    total: usize,
}

impl Default for Limits {
    /// 32 MiB for a stream, as in FPDI, and 512 MiB in total.
    fn default() -> Self {
        Self {
            stream: 32 * 1024 * 1024,
            total: 512 * 1024 * 1024,
        }
    }
}

impl Limits {
    /// Bytes of one unpacked stream.
    #[must_use]
    pub fn with_stream(self, bytes: usize) -> Self {
        Self {
            stream: bytes,
            ..self
        }
    }

    /// Bytes of memory for all objects of the file, without the packed streams, which are never
    /// more than the file. The pages that one document imports from the file have the same limit
    /// again.
    ///
    /// Each time the library may also read and unpack four times as many bytes.
    #[must_use]
    pub fn with_total(self, bytes: usize) -> Self {
        Self {
            total: bytes,
            ..self
        }
    }
}

/// What is left of the limits. All bytes that are read, unpacked or copied count as work, also when
/// the result is an error. Only what stays in memory counts as memory.
pub(crate) struct Budget {
    memory: usize,
    work: usize,
    stream: usize,
}

impl Budget {
    pub(crate) fn new(limits: Limits) -> Self {
        Self {
            memory: limits.total,
            work: limits.total.saturating_mul(WORK),
            stream: limits.stream,
        }
    }

    pub(crate) fn work(&mut self, bytes: usize) -> Result<()> {
        take(&mut self.work, bytes)
    }

    pub(crate) fn keep(&mut self, bytes: usize) -> Result<()> {
        take(&mut self.memory, bytes)
    }

    pub(crate) fn give_back(&mut self, bytes: usize) {
        self.memory = self.memory.saturating_add(bytes);
    }

    pub(crate) fn memory(&self) -> usize {
        self.memory
    }

    /// Takes the memory that is left to an earlier value, less what is kept.
    pub(crate) fn reset_memory(&mut self, earlier: usize, kept: usize) {
        self.memory = earlier.saturating_sub(kept);
    }

    /// The longest stream that may be unpacked now.
    pub(crate) fn stream(&self) -> usize {
        self.stream.min(self.memory).min(self.work)
    }
}

/// Nothing is left after a failure, so a caller cannot go on with less.
fn take(left: &mut usize, bytes: usize) -> Result<()> {
    let rest = left.checked_sub(bytes);
    *left = rest.unwrap_or(0);
    rest.map(drop).ok_or(Error::LimitExceeded)
}

/// Memory of a text or name. In the output a byte can take three.
pub(crate) fn text_memory(length: usize) -> usize {
    length.saturating_mul(3).max(TEXT)
}

pub(crate) fn array_memory(length: usize) -> usize {
    length.saturating_mul(VALUE)
}

/// Memory of a dictionary without its names and values. The map reserves room in steps.
pub(crate) fn dictionary_memory(length: usize) -> usize {
    let slots = match length {
        0 => return 0,
        1..=3 => 4,
        _ => length.saturating_mul(8).div_ceil(7).next_power_of_two(),
    };
    slots.saturating_mul(12) + (slots - slots.div_ceil(8)).saturating_mul(ENTRY)
}

/// Memory that a value needs, without its own place in an array or dictionary.
pub(crate) fn memory(object: &Object) -> usize {
    match object {
        Object::Name(bytes) | Object::String(bytes, _) => text_memory(bytes.len()),
        Object::Array(items) => array_memory(items.len()) + items.iter().map(memory).sum::<usize>(),
        Object::Dictionary(entries) => {
            let values = entries.iter();
            dictionary_memory(entries.len())
                + values
                    .map(|(key, value)| text_memory(key.len()) + memory(value))
                    .sum::<usize>()
        }
        Object::Stream(stream) => stream.content.len(),
        _ => 0,
    }
}
