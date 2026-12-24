//! Password-protected Word documents. A Word file saved with a password is a "compound file"
//! holding two streams: EncryptionInfo (how it was locked) and EncryptedPackage (the real .docx,
//! locked with AES). This follows Microsoft's published format (MS-OFFCRYPTO, "agile encryption",
//! Word 2010 and later), both ways. The password is used only in memory and is never saved.

use std::collections::{HashMap, HashSet};

use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::NoPadding};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha512};

#[derive(Debug, PartialEq)]
pub enum OfficeError {
    WrongPassword,
    PasswordNeeded,
    Unsupported(String),
    Damaged,
}

impl std::fmt::Display for OfficeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongPassword => f.write_str("The password didn't open this document."),
            Self::PasswordNeeded => f.write_str("This document has a password."),
            Self::Unsupported(s) => f.write_str(s),
            Self::Damaged => f.write_str("The document is damaged."),
        }
    }
}

const MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const END_OF_CHAIN: u32 = 0xFFFF_FFFE;
const FREE: u32 = 0xFFFF_FFFF;

fn u16_at(d: &[u8], at: usize) -> Result<u16, OfficeError> {
    d.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or(OfficeError::Damaged)
}
fn u32_at(d: &[u8], at: usize) -> Result<u32, OfficeError> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or(OfficeError::Damaged)
}
fn u64_at(d: &[u8], at: usize) -> Result<u64, OfficeError> {
    d.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().expect("8 bytes"))).ok_or(OfficeError::Damaged)
}

pub fn is_compound(d: &[u8]) -> bool {
    d.len() >= 512 && d[..8] == MAGIC
}

/// Reads streams out of a compound file (the old Office container), enough for locked documents.
pub struct CompoundFile<'a> {
    d: &'a [u8],
    sector: usize,
    mini: usize,
    cutoff: u64,
    fat: Vec<u32>,
    mini_fat: Vec<u32>,
    streams: HashMap<String, (u32, u64)>,
    mini_stream: Vec<u8>,
}

impl<'a> CompoundFile<'a> {
    pub fn new(d: &'a [u8]) -> Result<Self, OfficeError> {
        if !is_compound(d) {
            return Err(OfficeError::Damaged);
        }
        let sector = 1usize << u16_at(d, 0x1E)?.min(16);
        let mini = 1usize << u16_at(d, 0x20)?.min(16);
        let mut cf = Self { d, sector, mini, cutoff: u64::from(u32_at(d, 0x38)?), fat: Vec::new(), mini_fat: Vec::new(), streams: HashMap::new(), mini_stream: Vec::new() };
        let (first_dir, first_mini_fat) = (u32_at(d, 0x30)?, u32_at(d, 0x3C)?);
        let (mut ds, num_difat) = (u32_at(d, 0x44)?, u32_at(d, 0x48)?);
        let mut difat = Vec::new();
        for i in 0..109 {
            difat.push(u32_at(d, 0x4C + i * 4)?);
        }
        let mut n = 0;
        while n < num_difat && ds < END_OF_CHAIN {
            let off = cf.offset(ds)?;
            let per = sector / 4 - 1;
            for i in 0..per {
                difat.push(u32_at(d, off + i * 4)?);
            }
            ds = u32_at(d, off + per * 4)?;
            n += 1;
        }
        for s in difat {
            if s >= END_OF_CHAIN {
                continue;
            }
            let off = cf.offset(s)?;
            for i in 0..sector / 4 {
                cf.fat.push(u32_at(d, off + i * 4)?);
            }
        }
        let mf = cf.chain(first_mini_fat)?;
        cf.mini_fat = mf.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let dir = cf.chain(first_dir)?;
        let (mut root_start, mut root_size) = (0u32, 0u64);
        for e in dir.chunks_exact(128) {
            let name_len = usize::from(u16_at(e, 64)?);
            let kind = e[66];
            if kind == 0 || name_len < 2 {
                continue;
            }
            let units: Vec<u16> = e[..name_len.min(64) - 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let name = String::from_utf16_lossy(&units);
            let start = u32_at(e, 116)?;
            let size = if sector == 512 { u64::from(u32_at(e, 120)?) } else { u64_at(e, 120)? };
            if kind == 5 {
                (root_start, root_size) = (start, size);
            } else if kind == 2 {
                cf.streams.insert(name.to_lowercase(), (start, size));
            }
        }
        cf.mini_stream = if root_size > 0 { cf.chain(root_start)? } else { Vec::new() };
        Ok(cf)
    }

    fn offset(&self, sector: u32) -> Result<usize, OfficeError> {
        let off = (sector as usize + 1) * self.sector;
        if off + self.sector > self.d.len() { Err(OfficeError::Damaged) } else { Ok(off) }
    }

    fn chain(&self, start: u32) -> Result<Vec<u8>, OfficeError> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut s = start;
        while s < END_OF_CHAIN && s != FREE {
            if !seen.insert(s) {
                return Err(OfficeError::Damaged);
            }
            let off = self.offset(s)?;
            out.extend_from_slice(&self.d[off..off + self.sector]);
            s = self.fat.get(s as usize).copied().unwrap_or(END_OF_CHAIN);
        }
        Ok(out)
    }

    fn mini_chain(&self, start: u32) -> Result<Vec<u8>, OfficeError> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut s = start;
        while s < END_OF_CHAIN && s != FREE {
            if !seen.insert(s) {
                return Err(OfficeError::Damaged);
            }
            let off = s as usize * self.mini;
            let piece = self.mini_stream.get(off..off + self.mini).ok_or(OfficeError::Damaged)?;
            out.extend_from_slice(piece);
            s = self.mini_fat.get(s as usize).copied().unwrap_or(END_OF_CHAIN);
        }
        Ok(out)
    }

    pub fn has(&self, name: &str) -> bool {
        self.streams.contains_key(&name.to_lowercase())
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>, OfficeError> {
        let &(start, size) = self.streams.get(&name.to_lowercase()).ok_or(OfficeError::Damaged)?;
        let mut all = if size < self.cutoff { self.mini_chain(start)? } else { self.chain(start)? };
        if (all.len() as u64) < size {
            return Err(OfficeError::Damaged);
        }
        all.truncate(size as usize);
        Ok(all)
    }
}

/// Is this a Word (or other Office) file locked with a password?
pub fn is_locked(d: &[u8]) -> bool {
    is_compound(d) && CompoundFile::new(d).is_ok_and(|cf| cf.has("EncryptionInfo") && cf.has("EncryptedPackage"))
}

const VERIFIER_INPUT: [u8; 8] = [0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79];
const VERIFIER_VALUE: [u8; 8] = [0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e];
const KEY_VALUE: [u8; 8] = [0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6];
const HMAC_KEY: [u8; 8] = [0x5f, 0xb2, 0xad, 0x01, 0x0c, 0xb9, 0xe1, 0xf6];
const HMAC_VALUE: [u8; 8] = [0xa0, 0x67, 0x7f, 0x02, 0xb2, 0x2c, 0x84, 0x33];

#[derive(Clone, Copy)]
enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    fn from(name: &str) -> Result<Self, OfficeError> {
        match name.to_uppercase().as_str() {
            "SHA1" => Ok(Self::Sha1),
            "SHA256" => Ok(Self::Sha256),
            "SHA384" => Ok(Self::Sha384),
            "SHA512" => Ok(Self::Sha512),
            other => Err(OfficeError::Unsupported(format!("Unknown hash in the document: {other}"))),
        }
    }

    fn of(self, parts: &[&[u8]]) -> Vec<u8> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut h = D::new();
            for p in parts {
                h.update(p);
            }
            h.finalize().to_vec()
        }
        match self {
            Self::Sha1 => run::<sha1::Sha1>(parts),
            Self::Sha256 => run::<sha2::Sha256>(parts),
            Self::Sha384 => run::<sha2::Sha384>(parts),
            Self::Sha512 => run::<Sha512>(parts),
        }
    }
}

fn fit(b: &[u8], len: usize, pad: u8) -> Vec<u8> {
    (0..len).map(|i| b.get(i).copied().unwrap_or(pad)).collect()
}

fn aes_decrypt(key: &[u8], iv: &[u8], data: &[u8]) -> Result<Vec<u8>, OfficeError> {
    let n = data.len() - data.len() % 16;
    let mut buf = data[..n].to_vec();
    let iv = fit(iv, 16, 0);
    let out = match key.len() {
        16 => cbc::Decryptor::<aes::Aes128>::new_from_slices(key, &iv).map_err(|_| OfficeError::Damaged)?.decrypt_padded_mut::<NoPadding>(&mut buf).map(<[u8]>::to_vec),
        24 => cbc::Decryptor::<aes::Aes192>::new_from_slices(key, &iv).map_err(|_| OfficeError::Damaged)?.decrypt_padded_mut::<NoPadding>(&mut buf).map(<[u8]>::to_vec),
        32 => cbc::Decryptor::<aes::Aes256>::new_from_slices(key, &iv).map_err(|_| OfficeError::Damaged)?.decrypt_padded_mut::<NoPadding>(&mut buf).map(<[u8]>::to_vec),
        _ => return Err(OfficeError::Unsupported("This document uses a kind of lock Fido doesn't know.".into())),
    };
    out.map_err(|_| OfficeError::Damaged)
}

fn aes256_encrypt(key: &[u8], iv: &[u8], data: &[u8]) -> Vec<u8> {
    let mut buf = fit(data, data.len().div_ceil(16) * 16, 0);
    let n = buf.len();
    cbc::Encryptor::<aes::Aes256>::new_from_slices(key, &fit(iv, 16, 0)).expect("sizes").encrypt_padded_mut::<NoPadding>(&mut buf, n).expect("whole blocks");
    buf
}

/// One `name="value"` attribute of the first element called `element` (namespace prefix ignored).
fn attribute(xml: &str, element: &str, name: &str) -> Option<String> {
    let mut at = 0;
    while let Some(i) = xml[at..].find('<') {
        let start = at + i + 1;
        let end = xml[start..].find('>').map(|e| start + e)?;
        let tag = &xml[start..end];
        let tag_name = tag.split_whitespace().next().unwrap_or("");
        let local = tag_name.rsplit(':').next().unwrap_or("");
        if local == element {
            let key = format!(" {name}=\"");
            let k = tag.find(&key)?;
            let v = &tag[k + key.len()..];
            return v.find('"').map(|q| v[..q].to_owned());
        }
        at = end;
    }
    None
}

struct Params {
    salt: Vec<u8>,
    block: usize,
    key_bits: usize,
    hash_size: usize,
    spin: u32,
    hash: Hash,
}

fn params(xml: &str, element: &str) -> Result<Params, OfficeError> {
    let get = |n: &str| attribute(xml, element, n);
    let num = |n: &str| get(n).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    Ok(Params {
        salt: B64.decode(get("saltValue").ok_or(OfficeError::Damaged)?).map_err(|_| OfficeError::Damaged)?,
        block: num("blockSize"),
        key_bits: num("keyBits"),
        hash_size: num("hashSize"),
        spin: num("spinCount") as u32,
        hash: Hash::from(&get("hashAlgorithm").unwrap_or_default())?,
    })
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Unlocks a password-protected Office file and returns the plain .docx inside it.
pub fn unlock(data: &[u8], password: Option<&str>) -> Result<Vec<u8>, OfficeError> {
    let password = password.ok_or(OfficeError::PasswordNeeded)?;
    let cf = CompoundFile::new(data)?;
    let info = cf.read("EncryptionInfo")?;
    let package = cf.read("EncryptedPackage")?;
    let (major, minor) = (u16_at(&info, 0)?, u16_at(&info, 2)?);
    if (major, minor) != (4, 4) {
        return Err(OfficeError::Unsupported(
            "This document uses an older kind of password protection that Fido can't open yet. Open it in Word, and save it again with the same password; then Fido can import it.".into(),
        ));
    }
    let xml = String::from_utf8_lossy(info.get(8..).ok_or(OfficeError::Damaged)?).trim_end_matches('\0').to_owned();
    let key_data = params(&xml, "keyData")?;
    if attribute(&xml, "encryptedKey", "saltValue").is_none() {
        return Err(OfficeError::Unsupported("This document is locked with a certificate, not a password.".into()));
    }
    let p = params(&xml, "encryptedKey")?;
    let h = p.hash;
    let mut hash = h.of(&[&p.salt, &utf16(password)]);
    for i in 0..p.spin {
        hash = h.of(&[&i.to_le_bytes(), &hash]);
    }
    let key_for = |block: &[u8]| fit(&h.of(&[&hash, block]), p.key_bits / 8, 0x36);
    let attr = |n: &str| -> Result<Vec<u8>, OfficeError> { B64.decode(attribute(&xml, "encryptedKey", n).ok_or(OfficeError::Damaged)?).map_err(|_| OfficeError::Damaged) };
    let input = aes_decrypt(&key_for(&VERIFIER_INPUT), &p.salt, &attr("encryptedVerifierHashInput")?)?;
    let expected = aes_decrypt(&key_for(&VERIFIER_VALUE), &p.salt, &attr("encryptedVerifierHashValue")?)?;
    let actual = h.of(&[&fit(&input, p.salt.len(), 0)]);
    let n = p.hash_size.min(actual.len()).min(expected.len());
    if actual[..n] != expected[..n] {
        return Err(OfficeError::WrongPassword);
    }
    let secret = fit(&aes_decrypt(&key_for(&KEY_VALUE), &p.salt, &attr("encryptedKeyValue")?)?, key_data.key_bits / 8, 0);
    let size = u64_at(&package, 0)? as usize;
    let mut out = Vec::with_capacity(package.len());
    for (seg, chunk) in package[8..].chunks(4096).enumerate() {
        let iv = fit(&key_data.hash.of(&[&key_data.salt, &(seg as u32).to_le_bytes()]), key_data.block, 0x36);
        out.extend(aes_decrypt(&secret, &iv, chunk)?);
    }
    if size > out.len() {
        return Err(OfficeError::Damaged);
    }
    out.truncate(size);
    Ok(out)
}

fn sha512(parts: &[&[u8]]) -> Vec<u8> {
    Hash::Sha512.of(parts)
}

fn hex(h: &str) -> Vec<u8> {
    (0..h.len() / 2).map(|i| u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).expect("hex")).collect()
}

/// Locks a .docx with a password the way Word does (agile encryption: AES-256 and SHA-512), so
/// Word asks for the password to open it.
pub fn lock(docx: &[u8], password: &str) -> Vec<u8> {
    lock_with(docx, password, 100_000)
}

fn lock_with(docx: &[u8], password: &str, spin: u32) -> Vec<u8> {
    let random = |n: usize| -> Vec<u8> { (0..n).map(|_| rand::random::<u8>()).collect() };
    let (key_salt, pass_salt, secret, verifier, hmac_key) = (random(16), random(16), random(32), random(16), random(64));
    let mut hash = sha512(&[&pass_salt, &utf16(password)]);
    for i in 0..spin {
        hash = sha512(&[&i.to_le_bytes(), &hash]);
    }
    let key_for = |block: &[u8]| fit(&sha512(&[&hash, block]), 32, 0x36);
    let mut package = (docx.len() as u64).to_le_bytes().to_vec();
    for (seg, piece) in docx.chunks(4096).enumerate() {
        package.extend(aes256_encrypt(&secret, &fit(&sha512(&[&key_salt, &(seg as u32).to_le_bytes()]), 16, 0x36), piece));
    }
    let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(&hmac_key).expect("any key size");
    mac.update(&package);
    let hmac = mac.finalize().into_bytes();
    let enc_hmac_key = aes256_encrypt(&secret, &fit(&sha512(&[&key_salt, &HMAC_KEY]), 16, 0x36), &hmac_key);
    let enc_hmac_value = aes256_encrypt(&secret, &fit(&sha512(&[&key_salt, &HMAC_VALUE]), 16, 0x36), &hmac);
    let b = |d: &[u8]| B64.encode(d);
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<encryption xmlns=\"http://schemas.microsoft.com/office/2006/encryption\" xmlns:p=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\" xmlns:c=\"http://schemas.microsoft.com/office/2006/keyEncryptor/certificate\"><keyData saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" saltValue=\"{}\"/><dataIntegrity encryptedHmacKey=\"{}\" encryptedHmacValue=\"{}\"/><keyEncryptors><keyEncryptor uri=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\"><p:encryptedKey spinCount=\"{spin}\" saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" saltValue=\"{}\" encryptedVerifierHashInput=\"{}\" encryptedVerifierHashValue=\"{}\" encryptedKeyValue=\"{}\"/></keyEncryptor></keyEncryptors></encryption>",
        b(&key_salt),
        b(&enc_hmac_key),
        b(&enc_hmac_value),
        b(&pass_salt),
        b(&aes256_encrypt(&key_for(&VERIFIER_INPUT), &pass_salt, &verifier)),
        b(&aes256_encrypt(&key_for(&VERIFIER_VALUE), &pass_salt, &sha512(&[&verifier]))),
        b(&aes256_encrypt(&key_for(&KEY_VALUE), &pass_salt, &secret)),
    );
    let mut info = vec![4, 0, 4, 0, 0x40, 0, 0, 0];
    info.extend_from_slice(xml.as_bytes());
    let mut cf = CompoundWriter::new();
    let ds = cf.storage(0, "\u{6}DataSpaces");
    cf.stream(ds, "Version", hex("3c0000004d006900630072006f0073006f00660074002e0043006f006e007400610069006e00650072002e004400610074006100530070006100630065007300010000000100000001000000"));
    cf.stream(ds, "DataSpaceMap", hex("08000000010000006800000001000000000000002000000045006e0063007200790070007400650064005000610063006b00610067006500320000005300740072006f006e00670045006e006300720079007000740069006f006e004400610074006100530070006100630065000000"));
    let info2 = cf.storage(ds, "DataSpaceInfo");
    cf.stream(info2, "StrongEncryptionDataSpace", hex("0800000001000000320000005300740072006f006e00670045006e006300720079007000740069006f006e005400720061006e00730066006f0072006d000000"));
    let ti = cf.storage(ds, "TransformInfo");
    let tr = cf.storage(ti, "StrongEncryptionTransform");
    cf.stream(tr, "\u{6}Primary", hex("58000000010000004c0000007b00460046003900410033004600300033002d0035003600450046002d0034003600310033002d0042004400440035002d003500410034003100430031004400300037003200340036007d004e0000004d006900630072006f0073006f00660074002e0043006f006e007400610069006e00650072002e0045006e006300720079007000740069006f006e005400720061006e00730066006f0072006d00000001000000010000000100000000000000000000000000000004000000"));
    cf.stream(0, "EncryptionInfo", info);
    cf.stream(0, "EncryptedPackage", package);
    cf.to_bytes()
}

struct Node {
    name: String,
    kind: u8,
    data: Vec<u8>,
    kids: Vec<usize>,
    start: u32,
    red: bool,
    left: Option<usize>,
    right: Option<usize>,
    child: Option<usize>,
}

/// Writes a small compound file (the container Word uses for a locked document), version 3, 512-byte sectors.
struct CompoundWriter {
    nodes: Vec<Node>,
}

const SECTOR: usize = 512;
const MINI: usize = 64;
const CUTOFF: usize = 4096;
const FAT_SECT: u32 = 0xFFFF_FFFD;
const NONE: u32 = 0xFFFF_FFFF;

impl CompoundWriter {
    fn new() -> Self {
        Self { nodes: vec![Node { name: "Root Entry".into(), kind: 5, data: Vec::new(), kids: Vec::new(), start: 0, red: false, left: None, right: None, child: None }] }
    }

    fn add(&mut self, parent: usize, name: &str, kind: u8, data: Vec<u8>) -> usize {
        let i = self.nodes.len();
        self.nodes.push(Node { name: name.into(), kind, data, kids: Vec::new(), start: 0, red: false, left: None, right: None, child: None });
        self.nodes[parent].kids.push(i);
        i
    }

    fn storage(&mut self, parent: usize, name: &str) -> usize {
        self.add(parent, name, 1, Vec::new())
    }

    fn stream(&mut self, parent: usize, name: &str, data: Vec<u8>) -> usize {
        self.add(parent, name, 2, data)
    }

    /// The order the format sorts siblings in: shorter names first, then by upper-case letters.
    fn compare(a: &str, b: &str) -> std::cmp::Ordering {
        let (la, lb) = (a.encode_utf16().count(), b.encode_utf16().count());
        la.cmp(&lb).then_with(|| a.to_uppercase().encode_utf16().cmp(b.to_uppercase().encode_utf16()))
    }

    /// Siblings as a balanced tree; the nodes on an unfinished bottom row are red.
    fn tree(&mut self, sorted: &[usize], lo: isize, hi: isize, depth: i32, full: i32) -> Option<usize> {
        if lo > hi {
            return None;
        }
        let mid = ((lo + hi + 1) / 2) as usize;
        let n = sorted[mid];
        let left = self.tree(sorted, lo, mid as isize - 1, depth + 1, full);
        let right = self.tree(sorted, mid as isize + 1, hi, depth + 1, full);
        let node = &mut self.nodes[n];
        node.left = left;
        node.right = right;
        node.red = depth > full;
        Some(n)
    }

    fn add_chain(fat: &mut Vec<u32>, data: &mut Vec<u8>, bytes: &[u8]) -> u32 {
        let start = fat.len() as u32;
        let count = bytes.len().div_ceil(SECTOR).max(1);
        for i in 0..count {
            fat.push(if i == count - 1 { END_OF_CHAIN } else { fat.len() as u32 + 1 });
        }
        data.extend_from_slice(bytes);
        data.resize(data.len() + count * SECTOR - bytes.len(), 0);
        start
    }

    fn entry(n: Option<&Node>) -> [u8; 128] {
        let mut e = [0u8; 128];
        for at in [68, 72, 76] {
            e[at..at + 4].copy_from_slice(&NONE.to_le_bytes());
        }
        let Some(n) = n else { return e };
        let name: Vec<u8> = n.name.encode_utf16().flat_map(u16::to_le_bytes).take(62).collect();
        e[..name.len()].copy_from_slice(&name);
        e[64..66].copy_from_slice(&((name.len() + 2) as u16).to_le_bytes());
        e[66] = n.kind;
        e[67] = u8::from(!n.red);
        let put = |e: &mut [u8; 128], at: usize, v: Option<usize>| e[at..at + 4].copy_from_slice(&v.map_or(NONE, |x| x as u32).to_le_bytes());
        put(&mut e, 68, n.left);
        put(&mut e, 72, n.right);
        put(&mut e, 76, n.child);
        if n.kind == 2 || n.kind == 5 {
            e[116..120].copy_from_slice(&n.start.to_le_bytes());
            e[120..124].copy_from_slice(&(n.data.len() as u32).to_le_bytes());
        }
        e
    }

    fn to_bytes(mut self) -> Vec<u8> {
        // Directory order: parents before children, as walked.
        let mut order = Vec::new();
        fn walk(nodes: &[Node], i: usize, order: &mut Vec<usize>) {
            order.push(i);
            for &k in &nodes[i].kids {
                walk(nodes, k, order);
            }
        }
        walk(&self.nodes, 0, &mut order);
        let index: HashMap<usize, usize> = order.iter().enumerate().map(|(pos, &n)| (n, pos)).collect();
        for &n in &order.clone() {
            if self.nodes[n].kids.is_empty() {
                continue;
            }
            let mut sorted = self.nodes[n].kids.clone();
            sorted.sort_by(|&a, &b| Self::compare(&self.nodes[a].name, &self.nodes[b].name));
            let full = ((sorted.len() + 1) as f64).log2().floor() as i32 - 1;
            let child = self.tree(&sorted, 0, sorted.len() as isize - 1, 0, full);
            self.nodes[n].child = child;
        }
        let mut mini_stream = Vec::new();
        let mut mini_fat: Vec<u32> = Vec::new();
        let mut big = Vec::new();
        let mut fat: Vec<u32> = Vec::new();
        for &n in &order {
            if self.nodes[n].kind != 2 {
                continue;
            }
            let len = self.nodes[n].data.len();
            if len == 0 {
                self.nodes[n].start = END_OF_CHAIN;
            } else if len < CUTOFF {
                self.nodes[n].start = mini_fat.len() as u32;
                let count = len.div_ceil(MINI);
                for i in 0..count {
                    mini_fat.push(if i == count - 1 { END_OF_CHAIN } else { mini_fat.len() as u32 + 1 });
                }
                mini_stream.extend_from_slice(&self.nodes[n].data);
                mini_stream.resize(mini_stream.len() + count * MINI - len, 0);
            } else {
                let data = std::mem::take(&mut self.nodes[n].data);
                self.nodes[n].start = Self::add_chain(&mut fat, &mut big, &data);
                self.nodes[n].data = data;
            }
        }
        self.nodes[0].start = if mini_stream.is_empty() { END_OF_CHAIN } else { Self::add_chain(&mut fat, &mut big, &mini_stream) };
        self.nodes[0].data = mini_stream;
        let mut mf: Vec<u8> = mini_fat.iter().flat_map(|m| m.to_le_bytes()).collect();
        while mf.len() % SECTOR != 0 {
            mf.extend_from_slice(&FREE.to_le_bytes());
        }
        let first_mini_fat = if mini_fat.is_empty() { END_OF_CHAIN } else { Self::add_chain(&mut fat, &mut big, &mf) };
        let mini_fat_sectors = mf.len() / SECTOR;
        // The directory entries point at each other by their place in the directory.
        let remap = |v: Option<usize>| v.map(|x| index[&x]);
        let mut dir = Vec::new();
        for &n in &order {
            let node = &self.nodes[n];
            let shown = Node {
                name: node.name.clone(),
                kind: node.kind,
                data: Vec::new(),
                kids: Vec::new(),
                start: node.start,
                red: node.red,
                left: remap(node.left),
                right: remap(node.right),
                child: remap(node.child),
            };
            let mut e = Self::entry(Some(&shown));
            if node.kind == 2 || node.kind == 5 {
                e[120..124].copy_from_slice(&(node.data.len() as u32).to_le_bytes());
            }
            dir.extend_from_slice(&e);
        }
        while dir.len() % SECTOR != 0 {
            dir.extend_from_slice(&Self::entry(None));
        }
        let first_dir = Self::add_chain(&mut fat, &mut big, &dir);
        let mut fat_sectors = 1;
        while fat.len() + fat_sectors > fat_sectors * (SECTOR / 4) {
            fat_sectors += 1;
        }
        let first_fat = fat.len() as u32;
        for _ in 0..fat_sectors {
            fat.push(FAT_SECT);
        }
        while fat.len() % (SECTOR / 4) != 0 {
            fat.push(FREE);
        }
        let mut header = vec![0u8; SECTOR];
        header[..8].copy_from_slice(&MAGIC);
        let put16 = |h: &mut Vec<u8>, at: usize, v: u16| h[at..at + 2].copy_from_slice(&v.to_le_bytes());
        let put32 = |h: &mut Vec<u8>, at: usize, v: u32| h[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put16(&mut header, 0x18, 0x3E);
        put16(&mut header, 0x1A, 3);
        put16(&mut header, 0x1C, 0xFFFE);
        put16(&mut header, 0x1E, 9);
        put16(&mut header, 0x20, 6);
        put32(&mut header, 0x2C, fat_sectors as u32);
        put32(&mut header, 0x30, first_dir);
        put32(&mut header, 0x38, CUTOFF as u32);
        put32(&mut header, 0x3C, first_mini_fat);
        put32(&mut header, 0x40, mini_fat_sectors as u32);
        put32(&mut header, 0x44, END_OF_CHAIN);
        put32(&mut header, 0x48, 0);
        for i in 0..109 {
            put32(&mut header, 0x4C + i * 4, if i < fat_sectors { first_fat + i as u32 } else { FREE });
        }
        let mut out = header;
        out.extend(big);
        out.extend(fat.iter().flat_map(|f| f.to_le_bytes()));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_and_unlocks() {
        let doc: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let locked = lock_with(&doc, "Bark!", 1000);
        assert!(is_locked(&locked));
        assert_eq!(unlock(&locked, Some("Bark!")).unwrap(), doc);
        assert_eq!(unlock(&locked, Some("bark")), Err(OfficeError::WrongPassword));
        assert_eq!(unlock(&locked, None), Err(OfficeError::PasswordNeeded));
    }
}
