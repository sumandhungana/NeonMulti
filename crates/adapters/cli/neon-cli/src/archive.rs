//! Reads zip archives, which `.jar` files are.
//!
//! Only what those need: files that are stored or compressed with "deflate" (RFC 1951), without
//! encryption, and archives below 4 GB. The archives come from the internet, so nothing in them
//! is trusted.

use std::collections::BTreeMap;

/// The largest file that is read, against archives that expand to much more than they seem to.
const MAXIMUM_SIZE: usize = 64 << 20;

/// An archive, and where its files are in it.
#[derive(Debug)]
pub(crate) struct Archive {
    bytes: Vec<u8>,
    /// The files by their names, with `/` between folders.
    entries: BTreeMap<String, Entry>,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    method: u16,
    checksum: u32,
    compressed_size: usize,
    size: usize,
    /// Where the header in front of the contents is.
    offset: usize,
}

/// Why an archive or a file in it cannot be read.
type Problem = &'static str;

const DAMAGED: Problem = "the archive is damaged";

fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    let bytes = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    let bytes = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn size_at(bytes: &[u8], offset: usize) -> Option<usize> {
    usize::try_from(u32_at(bytes, offset)?).ok()
}

impl Archive {
    /// Finds the files in an archive.
    pub(crate) fn new(bytes: Vec<u8>) -> Result<Self, Problem> {
        let entries = list(&bytes).ok_or(DAMAGED)?;
        Ok(Self { bytes, entries })
    }

    /// Whether there is a file whose name ends like this.
    pub(crate) fn has_file_with(&self, end: &str) -> bool {
        self.entries.keys().any(|path| path.ends_with(end))
    }

    /// Lists the names of the files and folders in a folder, which is empty for the outermost.
    pub(crate) fn list(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for path in self.entries.keys() {
            let rest = if folder.is_empty() {
                Some(&**path)
            } else {
                path.strip_prefix(folder)
                    .and_then(|rest| rest.strip_prefix('/'))
            };
            let name = rest.and_then(|rest| rest.split('/').next());
            // The paths are in order, so those of a folder are next to each other, except for
            // files whose names continue with a character before `/`.
            if let Some(name) = name.filter(|name| !name.is_empty())
                && !names.iter().rev().take(2).any(|known| known == name)
            {
                names.push(name.to_owned());
            }
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Reads a file.
    pub(crate) fn read(&self, path: &str) -> Result<Vec<u8>, Problem> {
        let entry = self
            .entries
            .get(path)
            .ok_or("there is no such file in the archive")?;
        if entry.size > MAXIMUM_SIZE {
            return Err("the file is too large");
        }
        let contents = self.compressed(entry).ok_or(DAMAGED)?;
        let contents = match entry.method {
            0 => contents.to_vec(),
            8 => inflate(contents, entry.size).ok_or(DAMAGED)?,
            _ => return Err("the file is compressed in a way that is not supported"),
        };
        if contents.len() != entry.size || checksum(&contents) != entry.checksum {
            return Err(DAMAGED);
        }
        Ok(contents)
    }

    fn compressed(&self, entry: &Entry) -> Option<&[u8]> {
        let bytes = self.bytes.get(entry.offset..)?;
        if !bytes.starts_with(b"PK\x03\x04") {
            return None;
        }
        let name = usize::from(u16_at(bytes, 26)?);
        let extra = usize::from(u16_at(bytes, 28)?);
        bytes.get(30 + name + extra..)?.get(..entry.compressed_size)
    }
}

/// Reads the list of files at the end of an archive.
fn list(bytes: &[u8]) -> Option<BTreeMap<String, Entry>> {
    const END_SIZE: usize = 22;
    // Only a comment of up to 64 KB can follow.
    let last = bytes.len().checked_sub(END_SIZE)?;
    let first = last.saturating_sub(usize::from(u16::MAX));
    let end = (first..=last)
        .rev()
        .find(|&offset| bytes[offset..].starts_with(b"PK\x05\x06"))?;
    let count = u16_at(bytes, end + 10)?;
    let mut offset = size_at(bytes, end + 16)?;
    let mut entries = BTreeMap::new();
    for _ in 0..count {
        let header = bytes.get(offset..)?;
        if !header.starts_with(b"PK\x01\x02") {
            return None;
        }
        let name_size = usize::from(u16_at(header, 28)?);
        let extra = usize::from(u16_at(header, 30)?);
        let comment = usize::from(u16_at(header, 32)?);
        let name = header.get(46..46 + name_size)?;
        let entry = Entry {
            method: u16_at(header, 10)?,
            checksum: u32_at(header, 16)?,
            compressed_size: size_at(header, 20)?,
            size: size_at(header, 24)?,
            offset: size_at(header, 42)?,
        };
        // Folders end with a slash. Files with other names cannot contain classes.
        if let Ok(name) = std::str::from_utf8(name)
            && !name.ends_with('/')
        {
            entries.insert(name.to_owned(), entry);
        }
        offset = offset.checked_add(46 + name_size + extra + comment)?;
    }
    Some(entries)
}

/// The CRC-32 of some bytes.
fn checksum(bytes: &[u8]) -> u32 {
    let mut value = u32::MAX;
    for &byte in bytes {
        value ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (value & 1).wrapping_neg();
            value = value >> 1 ^ 0xedb8_8320 & mask;
        }
    }
    !value
}

/// Reads bits, starting with the lowest of each byte.
struct Bits<'a> {
    bytes: &'a [u8],
    /// The bits that were taken from `bytes` but not used yet.
    buffer: u32,
    count: u32,
}

impl Bits<'_> {
    /// Reads a number of up to 16 bits.
    fn take(&mut self, count: u32) -> Option<u32> {
        while self.count < count {
            let (&byte, rest) = self.bytes.split_first()?;
            self.bytes = rest;
            self.buffer |= u32::from(byte) << self.count;
            self.count += 8;
        }
        let value = self.buffer & ((1 << count) - 1);
        self.buffer >>= count;
        self.count -= count;
        Some(value)
    }

    fn take_size(&mut self, count: u32) -> Option<usize> {
        self.take(count).map(|value| value as usize)
    }
}

/// A Huffman code.
struct Code {
    /// How many symbols have a code of each length.
    counts: [u16; 16],
    /// The symbols in the order of their codes.
    symbols: Vec<u16>,
}

impl Code {
    /// Creates a code from the length for each symbol, where 0 means that it is not used.
    fn new(lengths: &[u8]) -> Self {
        let mut counts = [0; 16];
        let mut symbols = Vec::new();
        for length in 1..16 {
            let of_length = (0..).zip(lengths).filter(|&(_, &other)| other == length);
            let start = symbols.len();
            symbols.extend(of_length.map(|(symbol, _): (u16, _)| symbol));
            counts[usize::from(length)] = u16::try_from(symbols.len() - start).unwrap_or(0);
        }
        Self { counts, symbols }
    }

    /// Reads a symbol.
    fn read(&self, bits: &mut Bits<'_>) -> Option<u16> {
        let (mut code, mut first, mut index) = (0_u32, 0_u32, 0_u32);
        for &count in &self.counts[1..] {
            let count = u32::from(count);
            code |= bits.take(1)?;
            if code < first + count {
                return self.symbols.get((index + code - first) as usize).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
            if code < first {
                // There are more codes than possible.
                return None;
            }
        }
        None
    }
}

/// Decompresses data that must have a certain size.
fn inflate(bytes: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut bits = Bits {
        bytes,
        buffer: 0,
        count: 0,
    };
    let mut output = Vec::with_capacity(size);
    loop {
        let is_last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => {
                // The rest of the current byte is not used, and no whole byte is waiting.
                bits.buffer = 0;
                bits.count = 0;
                let length = u16_at(bits.bytes, 0)?;
                if u16_at(bits.bytes, 2)? != !length {
                    return None;
                }
                let end = 4 + usize::from(length);
                output.extend_from_slice(bits.bytes.get(4..end)?);
                bits.bytes = &bits.bytes[end..];
            }
            1 => {
                let mut lengths = [8; 288];
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                block(
                    &mut bits,
                    &Code::new(&lengths),
                    &Code::new(&[5; 30]),
                    &mut output,
                    size,
                )?;
            }
            2 => {
                let (literals, distances) = codes(&mut bits)?;
                block(&mut bits, &literals, &distances, &mut output, size)?;
            }
            _ => return None,
        }
        if output.len() > size {
            return None;
        }
        if is_last {
            return Some(output);
        }
    }
}

/// Reads the codes for a block that brings its own.
fn codes(bits: &mut Bits<'_>) -> Option<(Code, Code)> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let literal_count = 257 + bits.take_size(5)?;
    let distance_count = 1 + bits.take_size(5)?;
    let mut lengths = [0; 19];
    for &position in &ORDER[..4 + bits.take_size(4)?] {
        lengths[position] = u8::try_from(bits.take(3)?).ok()?;
    }
    let code = Code::new(&lengths);
    let mut lengths: Vec<u8> = Vec::new();
    while lengths.len() < literal_count + distance_count {
        let (length, count) = match code.read(bits)? {
            16 => (*lengths.last()?, 3 + bits.take_size(2)?),
            17 => (0, 3 + bits.take_size(3)?),
            18 => (0, 11 + bits.take_size(7)?),
            length => (u8::try_from(length).ok()?, 1),
        };
        lengths.resize(lengths.len() + count, length);
    }
    let distances = lengths.get(literal_count..literal_count + distance_count)?;
    Some((Code::new(&lengths[..literal_count]), Code::new(distances)))
}

/// Decompresses the contents of a block.
fn block(
    bits: &mut Bits<'_>,
    literals: &Code,
    distances: &Code,
    output: &mut Vec<u8>,
    size: usize,
) -> Option<()> {
    loop {
        let symbol = literals.read(bits)?;
        if let Ok(byte) = u8::try_from(symbol) {
            output.push(byte);
        } else if symbol == 256 {
            return Some(());
        } else {
            // Longer lengths and distances are given with more bits after the symbol.
            let symbol = u32::from(symbol) - 257;
            let length = match symbol {
                0..8 => 3 + symbol as usize,
                8..28 => {
                    let extra = symbol / 4 - 1;
                    3 + ((4 + symbol as usize % 4) << extra) + bits.take_size(extra)?
                }
                28 => 258,
                _ => return None,
            };
            let symbol = u32::from(distances.read(bits)?);
            let distance = match symbol {
                0..4 => 1 + symbol as usize,
                4..30 => {
                    let extra = symbol / 2 - 1;
                    1 + ((2 + symbol as usize % 2) << extra) + bits.take_size(extra)?
                }
                _ => return None,
            };
            let start = output.len().checked_sub(distance)?;
            // The copy can overlap with its source, which repeats it.
            for index in start..start + length {
                output.push(output[index]);
            }
        }
        if output.len() > size {
            return None;
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Creates an archive from names, compression methods, contents as they are stored, and the
    /// original contents.
    pub(crate) fn archive(files: &[(&str, u16, &[u8], &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut list = Vec::new();
        for (name, method, stored, contents) in files {
            let offset = u32::try_from(bytes.len()).unwrap();
            let mut common = vec![20, 0, 0, 0];
            common.extend(method.to_le_bytes());
            common.extend([0; 4]);
            common.extend(checksum(contents).to_le_bytes());
            common.extend(u32::try_from(stored.len()).unwrap().to_le_bytes());
            common.extend(u32::try_from(contents.len()).unwrap().to_le_bytes());
            common.extend(u16::try_from(name.len()).unwrap().to_le_bytes());
            bytes.extend(b"PK\x03\x04");
            bytes.extend(&common);
            bytes.extend([0; 2]);
            bytes.extend(name.as_bytes());
            bytes.extend(*stored);
            list.extend(b"PK\x01\x02\x14\0");
            list.extend(&common);
            list.extend([0; 12]);
            list.extend(offset.to_le_bytes());
            list.extend(name.as_bytes());
        }
        let count = u16::try_from(files.len()).unwrap().to_le_bytes();
        let offset = u32::try_from(bytes.len()).unwrap();
        let size = u32::try_from(list.len()).unwrap();
        bytes.extend(list);
        bytes.extend(b"PK\x05\x06\0\0\0\0");
        bytes.extend(count);
        bytes.extend(count);
        bytes.extend(size.to_le_bytes());
        bytes.extend(offset.to_le_bytes());
        bytes.extend([0; 2]);
        bytes
    }

    #[test]
    fn checksums_are_those_of_the_format() {
        assert_eq!(checksum(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn files_are_found_and_read() {
        let bytes = archive(&[
            ("a/B.java", 0, b"class B", b"class B"),
            ("a/b/C.java", 0, b"", b""),
            ("a/b.txt", 0, b"x", b"x"),
            ("a/b/", 0, b"", b""),
            // "hello hello hello" with the fixed codes, which refers back to the first word.
            (
                "H",
                8,
                b"\xcb\x48\xcd\xc9\xc9\x57\xc8\x40\x90\x00",
                b"hello hello hello",
            ),
        ]);
        let archive = Archive::new(bytes).unwrap();
        assert_eq!(archive.list(""), ["H", "a"]);
        assert_eq!(archive.list("a"), ["B.java", "b", "b.txt"]);
        assert_eq!(archive.list("a/b"), ["C.java"]);
        assert_eq!(archive.list("c"), Vec::<String>::new());
        assert_eq!(archive.read("a/B.java").unwrap(), b"class B");
        assert_eq!(archive.read("H").unwrap(), b"hello hello hello");
        assert!(archive.read("a").is_err());
    }

    #[test]
    fn damaged_archives_are_errors() {
        let compressed = b"\xcb\x48\xcd\xc9\xc9\x57\xc8\x40\x90\x00";
        let bytes = archive(&[("H", 8, compressed, b"hello hello hello")]);
        for end in 0..bytes.len() {
            assert!(Archive::new(bytes[..end].to_vec()).is_err(), "{end}");
        }
        for index in 0..bytes.len() {
            for bit in 0..8 {
                let mut bytes = bytes.clone();
                bytes[index] ^= 1 << bit;
                if let Ok(archive) = Archive::new(bytes)
                    && let Ok(contents) = archive.read("H")
                {
                    assert_eq!(contents, b"hello hello hello", "{index}");
                }
            }
        }
        let wrong = archive(&[
            ("H", 8, compressed, b"hello hello hellx"),
            ("L", 12, b"", b""),
        ]);
        let archive = Archive::new(wrong).unwrap();
        assert_eq!(archive.read("H"), Err(DAMAGED));
        assert!(archive.read("L").unwrap_err().contains("not supported"));
    }
}
