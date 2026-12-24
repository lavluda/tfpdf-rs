use crate::{Permission, Result};
use lopdf::{Dictionary, Object, ObjectId, StringFormat, dictionary};
use md5::{Digest, Md5};

/// Fill bytes for short passwords, PDF 1.7 section 7.6.3.3.
const PADDING: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// The standard security handler, version 1, revision 2: RC4 with 40 bits.
#[derive(Clone, Debug)]
pub(crate) struct Protection {
    permissions: i32,
    owner_entry: [u8; 32],
    user_entry: [u8; 32],
    key: [u8; 5],
}

impl Protection {
    /// Without an owner password, a random one is used that nobody knows.
    pub(crate) fn new(allowed: &[Permission], user: &str, owner: Option<&str>) -> Result<Self> {
        let mut random = [0; 32];
        let owner = match owner {
            Some(owner) => pad(owner.as_bytes()),
            None => {
                getrandom::fill(&mut random)?;
                random
            }
        };
        let user = pad(user.as_bytes());
        let permissions = allowed.iter().fold(-256, |all, right| all | right.bit());

        let mut owner_entry = user;
        rc4(&key(&[&owner]), &mut owner_entry);
        // The file identifier is empty, so it adds nothing to the hash.
        let key = key(&[&user, &owner_entry, &permissions.to_le_bytes()]);
        let mut user_entry = PADDING;
        rc4(&key, &mut user_entry);
        Ok(Self {
            permissions,
            owner_entry,
            user_entry,
            key,
        })
    }

    pub(crate) fn dictionary(&self) -> Dictionary {
        let binary = |bytes: [u8; 32]| Object::String(bytes.to_vec(), StringFormat::Hexadecimal);
        dictionary! {
            "Filter" => "Standard",
            "V" => 1,
            "R" => 2,
            "O" => binary(self.owner_entry),
            "U" => binary(self.user_entry),
            "P" => self.permissions,
        }
    }

    /// Encrypts all strings and streams of an indirect object.
    pub(crate) fn encrypt(&self, id: ObjectId, object: &mut Object) {
        let mut hash = Md5::new();
        hash.update(self.key);
        let [n1, n2, n3, _] = id.0.to_le_bytes();
        hash.update([n1, n2, n3]);
        hash.update(id.1.to_le_bytes());
        // A key has five bytes more than the file key, at most 16.
        let [key @ .., _, _, _, _, _, _] = <[u8; 16]>::from(hash.finalize());
        encrypt_with(&key, object);
    }
}

fn encrypt_with(key: &[u8; 10], object: &mut Object) {
    match object {
        Object::String(text, format) => {
            rc4(key, text);
            *format = StringFormat::Hexadecimal;
        }
        Object::Array(items) => items.iter_mut().for_each(|item| encrypt_with(key, item)),
        Object::Dictionary(entries) => encrypt_dictionary(key, entries),
        Object::Stream(stream) => {
            encrypt_dictionary(key, &mut stream.dict);
            rc4(key, &mut stream.content);
        }
        _ => {}
    }
}

fn encrypt_dictionary(key: &[u8; 10], entries: &mut Dictionary) {
    for (_, value) in entries.iter_mut() {
        encrypt_with(key, value);
    }
}

fn pad(password: &[u8]) -> [u8; 32] {
    let mut padded = PADDING;
    let bytes = password.iter().chain(&PADDING);
    for (slot, byte) in padded.iter_mut().zip(bytes) {
        *slot = *byte;
    }
    padded
}

fn key(parts: &[&[u8]]) -> [u8; 5] {
    let mut hash = Md5::new();
    parts.iter().for_each(|part| hash.update(part));
    let [a, b, c, d, e, ..] = <[u8; 16]>::from(hash.finalize());
    [a, b, c, d, e]
}

#[expect(
    clippy::indexing_slicing,
    reason = "a u8 is always inside a table of 256 entries"
)]
fn rc4(key: &[u8], data: &mut [u8]) {
    let mut state: [u8; 256] = std::array::from_fn(|index| index.to_le_bytes()[0]);
    let mut j = 0_u8;
    for (i, part) in (0..=u8::MAX).zip(key.iter().cycle()) {
        j = j.wrapping_add(state[usize::from(i)]).wrapping_add(*part);
        state.swap(usize::from(i), usize::from(j));
    }
    let (mut i, mut j) = (0_u8, 0_u8);
    for byte in data {
        i = i.wrapping_add(1);
        j = j.wrapping_add(state[usize::from(i)]);
        state.swap(usize::from(i), usize::from(j));
        let sum = state[usize::from(i)].wrapping_add(state[usize::from(j)]);
        *byte ^= state[usize::from(sum)];
    }
}

#[cfg(test)]
mod tests {
    use super::rc4;

    #[test]
    fn rc4_gives_a_published_result() {
        let mut data = *b"Plaintext";
        rc4(b"Key", &mut data);
        assert_eq!(data, [0xBB, 0xF3, 0x16, 0xE8, 0xD9, 0x40, 0xAF, 0x0A, 0xD3]);
    }
}
