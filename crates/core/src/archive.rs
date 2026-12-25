//! Opens gzip and zip files. Nothing is written to disk.

use flate2::Crc;
use flate2::bufread::{DeflateDecoder, MultiGzDecoder};
use std::io::Read;

/// All in bytes actually read: the sizes a file declares are never trusted.
struct Limits {
    entry: u64,
    total: u64,
    entries: usize,
}

const LIMITS: Limits = Limits { entry: 512 << 20, total: 1 << 30, entries: 2000 };

/// How much of an entry is read before deciding whether it is text.
const HEAD: u64 = 8 << 10;

type Visit<'a> = dyn FnMut(Option<&str>, Result<Vec<u8>, String>) + 'a;

/// Calls `visit` once per entry, with `None` as the name for a plain or gzip file.
/// Directories and binary entries are left out.
#[allow(clippy::type_complexity)] // the visitor signature is the contract
pub fn unpack(bytes: Vec<u8>, visit: &mut dyn FnMut(Option<&str>, Result<Vec<u8>, String>)) -> Result<(), String> {
    unpack_with(bytes, &LIMITS, visit)
}

fn unpack_with(bytes: Vec<u8>, limits: &Limits, visit: &mut Visit) -> Result<(), String> {
    let mut left = limits.total;
    match bytes.as_slice() {
        [0x1F, 0x8B, ..] => {
            match read_entry(MultiGzDecoder::new(bytes.as_slice()), limits, &mut left) {
                Ok(Some(data)) => visit(None, Ok(data)),
                Ok(None) => {}
                Err(e) => visit(None, Err(e)),
            }
            Ok(())
        }
        [b'P', b'K', 3, 4, ..] | [b'P', b'K', 5, 6, ..] => unzip(&bytes, limits, &mut left, visit),
        _ => {
            visit(None, Ok(bytes));
            Ok(())
        }
    }
}

/// None for a binary entry such as a heap dump.
fn read_entry(mut from: impl Read, limits: &Limits, left: &mut u64) -> Result<Option<Vec<u8>>, String> {
    let cap = limits.entry.min(*left);
    let mut data = Vec::new();
    let mut read = (&mut from).take(HEAD.min(cap + 1)).read_to_end(&mut data);
    if read.is_ok() {
        // Before the NUL test, which would drop archives without a word.
        let nested = data.starts_with(&[0x1F, 0x8B]) || data.starts_with(b"PK\x03\x04") || data.get(257..262) == Some(b"ustar");
        let utf16 = data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]);
        if nested || (!utf16 && data.contains(&0)) {
            *left = left.saturating_sub(data.len() as u64);
            return if nested { Err("An archive inside an archive is not supported. Extract it first.".into()) } else { Ok(None) };
        }
        read = from.take((cap + 1).saturating_sub(data.len() as u64)).read_to_end(&mut data);
    }
    let size = data.len() as u64;
    *left = left.saturating_sub(size);
    read.map_err(|e| format!("The compressed data is damaged: {e}"))?;
    if size > cap {
        return Err("Too large to open once decompressed.".into());
    }
    Ok(Some(data))
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

const DAMAGED: &str = "The zip file is damaged or truncated.";
const ZIP64: &str = "Zip64 files are not supported. Extract the file first.";

/// Entry count and offset of the central directory.
fn directory(zip: &[u8]) -> Result<(usize, usize), String> {
    // The end record is last, followed only by a comment of at most 65535 bytes.
    let end = (zip.len().saturating_sub(22 + 0xFFFF)..=zip.len().saturating_sub(22))
        .rev()
        .find(|&i| u32_at(zip, i) == Some(0x0605_4B50) && u16_at(zip, i + 20).is_some_and(|n| i + 22 + usize::from(n) == zip.len()))
        .ok_or(DAMAGED)?;
    let field = |at| u16_at(zip, end + at).ok_or(DAMAGED);
    let (disk, start_disk, here, total) = (field(4)?, field(6)?, field(8)?, field(10)?);
    let offset = u32_at(zip, end + 16).ok_or(DAMAGED)?;
    let locator = end.checked_sub(20).and_then(|i| u32_at(zip, i)) == Some(0x0706_4B50);
    if locator || total == u16::MAX || offset == u32::MAX {
        return Err(ZIP64.into());
    }
    if disk != 0 || start_disk != 0 || here != total {
        return Err("Zip files split over several disks are not supported.".into());
    }
    Ok((total.into(), offset as usize))
}

fn unzip(zip: &[u8], limits: &Limits, left: &mut u64, visit: &mut Visit) -> Result<(), String> {
    let (count, mut at) = directory(zip)?;
    if count > limits.entries {
        return Err(format!("The zip file has {count} entries; at most {} can be opened.", limits.entries));
    }
    // Entries that share their bytes would have them decompressed once each, for nothing.
    let mut compressed = 0;
    for _ in 0..count {
        if u32_at(zip, at) != Some(0x0201_4B50) {
            return Err(DAMAGED.into());
        }
        let short = |i| u16_at(zip, at + i).ok_or(DAMAGED);
        let long = |i| u32_at(zip, at + i).ok_or(DAMAGED);
        let (flags, method, crc) = (short(8)?, short(10)?, long(16)?);
        let (packed, size, local) = (long(20)?, long(24)?, long(42)?);
        let (name_len, extra_len, comment_len) = (usize::from(short(28)?), usize::from(short(30)?), usize::from(short(32)?));
        let name = zip.get(at + 46..at + 46 + name_len).ok_or(DAMAGED)?;
        let name = String::from_utf8_lossy(name);
        at += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') || name.starts_with("__MACOSX/") {
            continue;
        }
        let data = if flags & 1 != 0 {
            Err("The entry is encrypted.".into())
        } else if [packed, size, local].contains(&u32::MAX) {
            Err(ZIP64.into())
        } else {
            let stored = stored_bytes(zip, local as usize, packed as usize);
            compressed += stored.map_or(0, <[u8]>::len);
            if compressed > zip.len() {
                return Err("The zip file is damaged: its entries overlap.".into());
            }
            match (method, stored) {
                (_, None) => Err(DAMAGED.into()),
                (0, Some(raw)) => read_entry(raw, limits, left),
                (8, Some(raw)) => read_entry(DeflateDecoder::new(raw), limits, left),
                _ => Err(format!("Compression method {method} is not supported.")),
            }
        };
        match data {
            Ok(Some(data)) => {
                let mut sum = Crc::new();
                sum.update(&data);
                // A cut deflate stream can end without an error, so both are checked.
                let whole = data.len() == size as usize && sum.sum() == crc;
                visit(Some(&name), if whole { Ok(data) } else { Err("The entry is damaged: its size or checksum does not match.".into()) });
            }
            Ok(None) => {}
            Err(e) => visit(Some(&name), Err(e)),
        }
        if *left == 0 {
            return Err("The archive is too large to open once decompressed.".into());
        }
    }
    Ok(())
}

/// The compressed bytes of an entry. The local header has its own name and extra lengths.
fn stored_bytes(zip: &[u8], local: usize, len: usize) -> Option<&[u8]> {
    if u32_at(zip, local)? != 0x0403_4B50 {
        return None;
    }
    let skip = 30 + usize::from(u16_at(zip, local.checked_add(26)?)?) + usize::from(u16_at(zip, local.checked_add(28)?)?);
    let start = local.checked_add(skip)?;
    zip.get(start..start.checked_add(len)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::{DeflateEncoder, GzEncoder};
    use std::io::Write;

    type Seen = Vec<(Option<String>, Result<Vec<u8>, String>)>;

    fn open_with(bytes: Vec<u8>, limits: &Limits) -> (Seen, Result<(), String>) {
        let mut seen = Vec::new();
        let result = unpack_with(bytes, limits, &mut |name, data| seen.push((name.map(str::to_string), data)));
        (seen, result)
    }

    fn open(bytes: Vec<u8>) -> (Seen, Result<(), String>) {
        open_with(bytes, &LIMITS)
    }

    fn gz(data: &[u8]) -> Vec<u8> {
        let mut out = GzEncoder::new(Vec::new(), Compression::default());
        out.write_all(data).unwrap();
        out.finish().unwrap()
    }

    /// Name, method, data.
    fn zip(entries: &[(&str, u16, &[u8])]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for &(name, method, data) in entries {
            let packed = if method == 8 {
                let mut deflate = DeflateEncoder::new(Vec::new(), Compression::default());
                deflate.write_all(data).unwrap();
                deflate.finish().unwrap()
            } else {
                data.to_vec()
            };
            let mut crc = Crc::new();
            crc.update(data);
            // Version needed up to extra length, shared by both headers.
            let mut fields = Vec::new();
            for n in [20, 0, method, 0, 0] {
                fields.extend(n.to_le_bytes());
            }
            for n in [crc.sum(), packed.len() as u32, data.len() as u32] {
                fields.extend(n.to_le_bytes());
            }
            fields.extend((name.len() as u16).to_le_bytes());
            fields.extend([0; 2]);
            central.extend(b"PK\x01\x02\x14\0");
            central.extend(&fields);
            central.extend([0; 10]);
            central.extend((out.len() as u32).to_le_bytes());
            central.extend(name.as_bytes());
            out.extend(b"PK\x03\x04");
            out.extend(&fields);
            out.extend(name.as_bytes());
            out.extend(packed);
        }
        let offset = out.len() as u32;
        out.extend(&central);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend((entries.len() as u16).to_le_bytes());
        out.extend((entries.len() as u16).to_le_bytes());
        out.extend((central.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        out.extend([0; 2]);
        out
    }

    /// Position of the first central header.
    fn central(zip: &[u8]) -> usize {
        zip.windows(4).position(|w| w == b"PK\x01\x02").unwrap()
    }

    fn error(seen: &Seen, part: &str) -> bool {
        matches!(&seen[..], [(_, Err(e))] if e.contains(part))
    }

    #[test]
    fn plain_and_gzip() {
        assert_eq!(open(b"text".to_vec()).0, [(None, Ok(b"text".to_vec()))]);
        assert_eq!(open(gz(b"text")).0, [(None, Ok(b"text".to_vec()))]);
        let two = [gz(b"one "), gz(b"two")].concat();
        assert_eq!(open(two).0, [(None, Ok(b"one two".to_vec()))]);
        let big = vec![b'a'; 100_000];
        assert_eq!(open(gz(&big)).0, [(None, Ok(big.clone()))]);
        let mut cut = gz(&big);
        cut.truncate(cut.len() - 12);
        assert!(error(&open(cut).0, "damaged"));
        assert!(error(&open(gz(&gz(b"x"))).0, "inside an archive"));
    }

    #[test]
    fn zip_entries() {
        let utf16 = [0xFF, 0xFE, b'a', 0];
        let (seen, result) = open(zip(&[
            ("dir/", 0, b""),
            ("dir/a.txt", 0, b"stored"),
            ("b.txt", 8, b"deflated"),
            ("__MACOSX/._b", 0, b"junk"),
            ("heap.hprof", 8, b"JAVA\0\0"),
            ("u.txt", 8, &utf16),
        ]));
        assert_eq!(result, Ok(()));
        let expected = [("dir/a.txt", b"stored".to_vec()), ("b.txt", b"deflated".to_vec()), ("u.txt", utf16.to_vec())];
        assert_eq!(seen, expected.map(|(n, d)| (Some(n.to_string()), Ok(d))));
        assert_eq!(open(zip(&[])), (vec![], Ok(())));
        assert!(error(&open(zip(&[("in.zip", 0, &zip(&[("a", 0, b"a")]))])).0, "inside an archive"));
        assert!(error(&open(zip(&[("in.gz", 0, &gz(b"x"))])).0, "inside an archive"));
    }

    #[test]
    fn limits() {
        let small = Limits { entry: 20_000, total: 30_000, entries: 3 };
        let big = vec![b'a'; 25_000];
        let (seen, result) = open_with(zip(&[("bomb", 8, &big), ("ok", 0, b"ok")]), &small);
        assert_eq!(result, Ok(()));
        assert!(matches!(&seen[..], [(_, Err(e)), (_, Ok(_))] if e.contains("Too large")));
        assert!(error(&open_with(gz(&big), &small).0, "Too large"));
        let fits = &big[..18_000];
        assert!(open_with(zip(&[("a", 8, fits), ("b", 8, fits), ("c", 8, fits)]), &small).1.unwrap_err().contains("archive is too large"));
        assert!(open_with(zip(&[("a", 0, b"".as_slice()); 4]), &small).1.unwrap_err().contains("4 entries"));
    }

    #[test]
    fn bad_entries() {
        let good = zip(&[("a", 8, b"some text some text")]);
        let at = central(&good);
        let patched = |offset: usize, value: &[u8]| {
            let mut z = good.clone();
            z[at + offset..at + offset + value.len()].copy_from_slice(value);
            open(z).0
        };
        assert!(error(&patched(8, &[1]), "encrypted"));
        assert!(error(&patched(10, &[12]), "method 12"));
        assert!(error(&patched(16, &[0; 4]), "checksum"));
        // Lying sizes: huge and small declared size, compressed size past the end and cut short.
        assert!(error(&patched(24, &0xFFFF_FFF0u32.to_le_bytes()), "size"));
        assert!(error(&patched(24, &1u32.to_le_bytes()), "size"));
        assert!(error(&patched(20, &0x00FF_FFFFu32.to_le_bytes()), "damaged"));
        assert!(error(&patched(20, &3u32.to_le_bytes()), "damaged"));
        assert!(error(&patched(24, &u32::MAX.to_le_bytes()), "Zip64"));
    }

    #[test]
    fn overlapping_entries_are_refused() {
        let mut z = zip(&[("a", 0, &[b'a'; 1000]), ("b", 0, b"")]);
        let first = central(&z);
        let second = first + 46 + 1;
        // Sizes, checksum and local header offset of the first entry.
        for field in [16..28, 42..46] {
            let copy = z[first + field.start..first + field.end].to_vec();
            z[second + field.start..second + field.end].copy_from_slice(&copy);
        }
        assert!(open(z).1.unwrap_err().contains("overlap"));
    }

    #[test]
    fn broken_directory_never_panics() {
        let good = zip(&[("a", 8, b"text"), ("b", 0, b"more")]);
        for len in 4..good.len() {
            assert!(open(good[..len].to_vec()).1.is_err(), "cut at {len}");
        }
        for i in 4..good.len() {
            let mut bad = good.clone();
            bad[i] = 0xFF;
            let _ = open(bad);
        }
        let mut disks = good.clone();
        let end = good.len() - 22;
        disks[end + 4] = 1;
        assert!(open(disks).1.unwrap_err().contains("disks"));
    }
}
