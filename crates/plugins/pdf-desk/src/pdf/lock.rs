//! Opens PDFs that are locked with an empty password. Anybody can read those: their author only wanted to forbid changes, or
//! printing. Their texts and streams are locked all the same, those of each object with a key of its own.

use super::filters::filters_of;
use super::md5::{Rc4, md5};
use super::objects::Standing;
use super::source::PART;
use super::stream::{Body, Stream};
use super::value::{Dict, Value, dict_in, is_named, name_in, number_in, text_in, value_in};
use crate::bytes::part;
use aes::{Aes128, Aes256};
use cbc::cipher::block_padding::NoPadding;
use cbc::cipher::{BlockDecryptMut as _, BlockEncryptMut as _, KeyIvInit as _};
use glint_num::{saturating_usize, usize_from_u64};
use glint_plugin::fault::Done;
use glint_plugin::js;
use sha2::{Digest as _, Sha256, Sha384, Sha512};
use std::sync::{Arc, OnceLock};

/// What something is locked with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Rc4,
    Aes,
}

const METHODS: [(&str, Method); 3] = [("V2", Method::Rc4), ("AESV2", Method::Aes), ("AESV3", Method::Aes)];

/// What fills up a password that has less than 32 bytes.
const FILLER: [u8; 32] = [
    0x28, 0xbf, 0x4e, 0x5e, 0x4e, 0x75, 0x8a, 0x41, 0x64, 0x00, 0x4e, 0x56, 0xff, 0xfa, 0x01, 0x08, 0x2e, 0x2e, 0x00,
    0xb6, 0xd0, 0x68, 0x3e, 0x80, 0x2f, 0x0c, 0xa9, 0xfe, 0x64, 0x53, 0x69, 0x7a,
];

/// How many bytes AES locks at once.
const BLOCK: usize = 16;

/// What opens a file.
pub struct Lock {
    key: Vec<u8>,
    /// What the trailer says of it.
    encrypt: Dict,
    version: f64,
    /// What texts and streams are locked with. That can be nothing.
    for_texts: Option<Method>,
    for_streams: Option<Method>,
    /// Whether what the file says of itself is open.
    is_about_open: bool,
}

/// What opens a PDF with `encrypt` in its trailer, and `id` as its own number. There is nothing if it needs a password, or if it is
/// locked in a way that is newer than those of PDF 2.0.
pub fn lock_of(encrypt: &Dict, id: &[u8]) -> Done<Option<Lock>> {
    let version = number_in(Some(encrypt), "V")?.unwrap_or(0.0);
    if version > 5.0 {
        return Ok(None);
    }
    let key = if version >= 5.0 {
        new_key(encrypt)?
    } else {
        old_key(encrypt, version, id)?
    };
    let Some(key) = key else { return Ok(None) };
    let mut lock = Lock {
        key,
        encrypt: encrypt.clone(),
        version,
        for_texts: None,
        for_streams: None,
        is_about_open: matches!(value_in(Some(encrypt), "EncryptMetadata")?, Value::Bool(false)),
    };
    lock.for_texts = lock.method_by(Some(encrypt), "StrF")?;
    lock.for_streams = lock.method_by(Some(encrypt), "StmF")?;
    Ok(Some(lock))
}

impl Lock {
    /// The method whose name stands in `dict` by this `key`.
    fn method_by(&self, dict: Option<&Dict>, key: &str) -> Done<Option<Method>> {
        if self.version < 4.0 {
            return Ok(Some(Method::Rc4));
        }
        let name = name_in(dict, key)?.unwrap_or_else(|| b"Identity"[..].into());
        let filters = dict_in(Some(&self.encrypt), "CF")?;
        let filter = filters.as_ref().and_then(|filters| filters.get_by(&name));
        let filter = match filter.map_or(Ok(Value::Null), Value::resolved)? {
            Value::Dict(filter) => Some(filter),
            _ => None,
        };
        let method = name_in(filter.as_ref(), "CFM")?;
        let known = METHODS
            .iter()
            .find(|(own, _)| method.as_ref().is_some_and(|method| **method == *own.as_bytes()));
        Ok(known.map(|(_, method)| *method))
    }

    fn method_for(&self, dict: &Dict) -> Done<Option<Method>> {
        let filters = filters_of(dict)?;
        if let Some(first) = filters.first().filter(|first| first.is("Crypt")) {
            return self.method_by(first.options.as_ref(), "Name");
        }
        let is_open = self.is_about_open && is_named(Some(dict), "Type", "Metadata")?;
        Ok(if is_open { None } else { self.for_streams })
    }
}

/// What opens the object with this number and of this generation.
pub struct Opener {
    /// The lock of the whole file.
    pub lock: Arc<Lock>,
    /// The number of the object.
    pub number: u64,
    /// Its generation.
    pub generation: u64,
}

impl Opener {
    fn key_for(&self, method: Method) -> Vec<u8> {
        let key = &self.lock.key;
        if self.lock.version >= 5.0 {
            return key.clone();
        }
        let (number, generation) = (self.number.to_le_bytes(), self.generation.to_le_bytes());
        let salt: &[u8] = if method == Method::Aes { b"sAlT" } else { b"" };
        let hash = md5(&[&**key, part(&number, 0, 3), part(&generation, 0, 2), salt].concat());
        part(&hash, 0, (key.len() + 5).min(16)).to_vec()
    }

    /// A text of the object.
    #[must_use]
    pub fn text(&self, locked: &[u8]) -> Vec<u8> {
        match self.lock.for_texts {
            Some(Method::Aes) => aes_text(&self.key_for(Method::Aes), locked),
            Some(Method::Rc4) => Rc4::new(&self.key_for(Method::Rc4)).goes_over(locked),
            None => locked.to_vec(),
        }
    }

    /// The bytes that it has behind this `dict`.
    pub fn stream(&self, dict: Dict, locked: Standing) -> Done<Stream> {
        Ok(match self.lock.method_for(&dict)? {
            Some(Method::Aes) => {
                let key = self.key_for(Method::Aes);
                let size = OnceLock::new();
                Stream::with(dict, AesBody { locked, key, size })
            }
            Some(Method::Rc4) => {
                let key = self.key_for(Method::Rc4);
                Stream::with(dict, Rc4Body { locked, key })
            }
            None => Stream::with(dict, locked),
        })
    }
}

/// The key of the file, for those from before 2008.
fn old_key(encrypt: &Dict, version: f64, id: &[u8]) -> Done<Option<Vec<u8>>> {
    let encrypt = Some(encrypt);
    let text = |key: &str| text_in(encrypt, key).map(Option::unwrap_or_default);
    let (owner, user) = (text("O")?, text("U")?);
    let revision = number_in(encrypt, "R")?.unwrap_or(2.0);
    let bits = match version {
        1.0 => 40.0,
        4.0 => 128.0,
        _ => number_in(encrypt, "Length")?.unwrap_or(40.0),
    };
    let length = saturating_usize((bits / 8.0).floor()).clamp(5, 16);
    let may = js::to_uint32(number_in(encrypt, "P")?.unwrap_or(0.0)).to_le_bytes();
    let is_about_open = revision >= 4.0 && matches!(value_in(encrypt, "EncryptMetadata")?, Value::Bool(false));
    let more: &[u8] = if is_about_open { &[255; 4] } else { &[] };
    let mut hash = md5(&[&FILLER, part(&owner, 0, 32), &may, id, more].concat());
    if revision >= 3.0 {
        for _ in 0..50 {
            hash = md5(part(&hash, 0, length));
        }
    }
    let key = part(&hash, 0, length);
    let proof = if revision < 3.0 {
        Rc4::new(key).goes_over(&FILLER)
    } else {
        locked_often(key, md5(&[&FILLER, id].concat()).to_vec())
    };
    Ok((part(&proof, 0, 16) == part(&user, 0, 16)).then(|| key.to_vec()))
}

/// Locks `bytes` twenty times, each time with a slightly other key.
fn locked_often(key: &[u8], bytes: Vec<u8>) -> Vec<u8> {
    (0..20).fold(bytes, |bytes, round| {
        let key: Vec<u8> = key.iter().map(|byte| byte ^ round).collect();
        Rc4::new(&key).goes_over(&bytes)
    })
}

/// The key of the file, for newer ones. It is locked itself, with a hash of the password.
fn new_key(encrypt: &Dict) -> Done<Option<Vec<u8>>> {
    let encrypt = Some(encrypt);
    let text = |key: &str| text_in(encrypt, key).map(Option::unwrap_or_default);
    let (user, locked) = (text("U")?, text("UE")?);
    let is_first = number_in(encrypt, "R")?.is_some_and(|revision| (revision - 5.0).abs() < 0.5);
    let hash = |salt: &[u8]| {
        if is_first {
            Sha256::digest(salt).to_vec()
        } else {
            long_hash(salt)
        }
    };
    // Behind the hash that proves the password stand 8 bytes that went into it, and 8 for the hash that opens the key.
    let is_open = *hash(part(&user, 32, 40)) == *part(&user, 0, 32);
    if !is_open || locked.len() < 32 {
        return Ok(None);
    }
    let own = hash(part(&user, 40, 48));
    Ok(Some(decrypted(&own, &[0; BLOCK], part(&locked, 0, 32).to_vec())))
}

/// The hash of an empty password in revision 6. It takes long on purpose.
fn long_hash(salt: &[u8]) -> Vec<u8> {
    let mut hash = Sha256::digest(salt).to_vec();
    let (mut round, mut last) = (0, 0);
    while round < 64 || i32::from(last) > round - 32 {
        let text = encrypted(part(&hash, 0, 16), part(&hash, 16, 32), hash.repeat(64));
        let rest = part(&text, 0, BLOCK).iter().map(|byte| u32::from(*byte)).sum::<u32>() % 3;
        hash = match rest {
            0 => Sha256::digest(&text).to_vec(),
            1 => Sha384::digest(&text).to_vec(),
            _ => Sha512::digest(&text).to_vec(),
        };
        last = text.last().copied().unwrap_or(0);
        round += 1;
    }
    hash.truncate(32);
    hash
}

/// Bytes that are locked with RC4.
struct Rc4Body {
    locked: Standing,
    key: Vec<u8>,
}

impl Body for Rc4Body {
    fn size(&self) -> Done<u64> {
        self.locked.size()
    }

    fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
        let mut opens = Rc4::new(&self.key);
        self.locked.parts(&mut |part| each(&opens.goes_over(part)))
    }
}

/// Bytes that are locked with AES. Before the blocks stand 16 bytes that the first of them is mixed with.
struct AesBody {
    locked: Standing,
    key: Vec<u8>,
    size: OnceLock<u64>,
}

impl AesBody {
    /// `length` bytes from `at` on, which count from the first block.
    fn open(&self, at: u64, length: u64) -> Done<Vec<u8>> {
        let (source, from) = (&self.locked.source, self.locked.start + at);
        let before = source.read(from, BLOCK as u64)?;
        Ok(decrypted(&self.key, &before, source.read(from + BLOCK as u64, length)?))
    }
}

impl Body for AesBody {
    fn size(&self) -> Done<u64> {
        if let Some(size) = self.size.get() {
            return Ok(*size);
        }
        let length = (self.locked.size()? / BLOCK as u64 * BLOCK as u64).saturating_sub(BLOCK as u64);
        let filling = match length.checked_sub(BLOCK as u64) {
            Some(last) => filling_of(&self.open(last, BLOCK as u64)?),
            None => 0,
        };
        Ok(*self.size.get_or_init(|| length - filling as u64))
    }

    fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
        let (size, mut at) = (self.size()?, 0);
        while at < size {
            let left = size - at;
            let plain = self.open(at, left.min(PART).next_multiple_of(BLOCK as u64))?;
            each(part(&plain, 0, usize_from_u64(left)))?;
            at += PART;
        }
        Ok(())
    }
}

fn aes_text(key: &[u8], bytes: &[u8]) -> Vec<u8> {
    let end = bytes.len() / BLOCK * BLOCK;
    if end < 2 * BLOCK {
        return Vec::new();
    }
    let mut plain = decrypted(key, part(bytes, 0, BLOCK), part(bytes, BLOCK, end).to_vec());
    plain.truncate(plain.len() - filling_of(&plain));
    plain
}

/// How many bytes at the end only fill up the last block. Each of them says it.
fn filling_of(plain: &[u8]) -> usize {
    let last = plain.last().map_or(0, |last| usize::from(*last));
    if last <= BLOCK { last.min(plain.len()) } else { 0 }
}

/// Opens whole blocks of 16 bytes. Each is mixed with the one before it, and the first with `before`.
fn decrypted(key: &[u8], before: &[u8], mut blocks: Vec<u8>) -> Vec<u8> {
    blocks.truncate(blocks.len() / BLOCK * BLOCK);
    let is_done = if key.len() == 16 {
        cbc::Decryptor::<Aes128>::new_from_slices(key, before)
            .is_ok_and(|opens| opens.decrypt_padded_mut::<NoPadding>(&mut blocks).is_ok())
    } else {
        cbc::Decryptor::<Aes256>::new_from_slices(key, before)
            .is_ok_and(|opens| opens.decrypt_padded_mut::<NoPadding>(&mut blocks).is_ok())
    };
    if is_done { blocks } else { Vec::new() }
}

/// Locks whole blocks with a key of 16 bytes.
fn encrypted(key: &[u8], before: &[u8], mut blocks: Vec<u8>) -> Vec<u8> {
    let length = blocks.len();
    if let Ok(locks) = cbc::Encryptor::<Aes128>::new_from_slices(key, before) {
        let _ = locks.encrypt_padded_mut::<NoPadding>(&mut blocks, length);
    }
    blocks
}
