//! Opens a protected file as the PDF specification says. lopdf 0.42 does not decrypt strings inside
//! the dictionary of a stream, and derives a wrong key from a password that is not ASCII.

use lopdf::{Document, Object};
use md5::{Digest, Md5};

const PADDING: &[u8; 32] = b"\x28\xBF\x4E\x5E\x4E\x75\x8A\x41\x64\x00\x4E\x56\xFF\xFA\x01\x08\
    \x2E\x2E\x00\xB6\xD0\x68\x3E\x80\x2F\x0C\xA9\xFE\x64\x53\x69\x7A";

pub fn open(file: &[u8], password: &str) -> Document {
    // Under another name the entry means nothing, so lopdf reads the objects as they are.
    let mut file = file.to_vec();
    let at = file
        .windows(8)
        .rposition(|part| part == b"/Encrypt")
        .unwrap();
    file[at + 7] = b'x';
    let mut pdf = Document::load_mem(&file).unwrap();

    let id = pdf
        .trailer
        .remove(b"Encrypx")
        .unwrap()
        .as_reference()
        .unwrap();
    let entries = pdf.objects.remove(&id).unwrap();
    let entries = entries.as_dict().unwrap();
    let mut hash = Md5::new();
    let padded = [password.as_bytes(), PADDING].concat();
    hash.update(&padded[..32]);
    hash.update(entries.get(b"O").unwrap().as_str().unwrap());
    let rights = i32::try_from(entries.get(b"P").unwrap().as_i64().unwrap()).unwrap();
    hash.update(rights.to_le_bytes());
    let key = hash.finalize();

    for (id, object) in &mut pdf.objects {
        let mut hash = Md5::new();
        hash.update(&key[..5]);
        hash.update(&id.0.to_le_bytes()[..3]);
        hash.update(id.1.to_le_bytes());
        decrypt(object, &hash.finalize()[..10]);
    }
    pdf
}

fn decrypt(object: &mut Object, key: &[u8]) {
    match object {
        Object::String(text, _) => rc4(text, key),
        Object::Array(items) => items.iter_mut().for_each(|item| decrypt(item, key)),
        Object::Dictionary(entries) => entries.iter_mut().for_each(|(_, item)| decrypt(item, key)),
        Object::Stream(stream) => {
            stream
                .dict
                .iter_mut()
                .for_each(|(_, item)| decrypt(item, key));
            rc4(&mut stream.content, key);
        }
        _ => {}
    }
}

fn rc4(data: &mut [u8], key: &[u8]) {
    let mut state: Vec<usize> = (0..256).collect();
    let mut j = 0;
    for i in 0..256 {
        j = (j + state[i] + usize::from(key[i % key.len()])) % 256;
        state.swap(i, j);
    }
    let (mut i, mut j) = (0, 0);
    for byte in data {
        i = (i + 1) % 256;
        j = (j + state[i]) % 256;
        state.swap(i, j);
        *byte ^= u8::try_from(state[(state[i] + state[j]) % 256]).unwrap();
    }
}
