// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Checks an exported session, which needs neither the daemon nor anything that is
//! on the disk. The file can come from anybody.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, BufReader, Read, Seek as _, SeekFrom},
    path::Path,
};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tar::{Archive, EntryType};

use crate::session::{self, Line, METADATA, Metadata, TRANSACTIONS, WRITES, hex};

/// The largest file that says what the others must be.
const MAX_METADATA: u64 = 1024 * 1024;
/// Limits against a package made to fill the memory or never end.
const MAX_SIZE: u64 = 64 * 1024 * 1024 * 1024;
const MAX_FILES: usize = 1000;
/// Memory to decompress, as a power of 2: 8 MiB.
const MAX_WINDOW: u32 = 23;

/// What is wrong in a package that can be read.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Checked {
    pub session: String,
    /// SHA-256 of the whole package, in hexadecimal.
    pub hash: String,
    /// The ones that are as they were exported.
    pub files: BTreeSet<String>,
    /// Files that changed, are missing or were added. Empty if all is well.
    pub problems: Vec<String>,
}

/// Compares every file of a package with its hash, without extracting anything.
///
/// # Errors
///
/// Fails if it cannot be read or is not a package of a session.
pub fn verify(path: &Path) -> io::Result<Checked> {
    verify_file(&File::open(path)?)
}

fn verify_file(file: &File) -> io::Result<Checked> {
    let mut file = HashedFile::new(file);
    let mut checked = check(&mut file)?;
    // Anything after the end also counts for the hash.
    io::copy(&mut file, &mut io::sink())?;
    checked.hash = hex(&file.hash.finalize());
    Ok(checked)
}

/// What a correct package has, apart from its records.
#[derive(Debug)]
pub struct Contents {
    /// SHA-256 of the whole package, in hexadecimal.
    pub hash: String,
    pub metadata: Metadata,
    /// Frames of each CAN log.
    pub frames: BTreeMap<String, u64>,
}

/// Checks a package and then gives each record to `each`.
///
/// # Errors
///
/// Fails if it cannot be read, was altered or comes from a later version.
pub fn read(path: &Path, mut each: impl FnMut(Line)) -> io::Result<Contents> {
    let mut file = File::open(path)?;
    let checked = verify_file(&file)?;
    if !checked.problems.is_empty() {
        let problems = checked.problems.join("; ");
        return Err(invalid(format!("the package was altered: {problems}")));
    }
    file.seek(SeekFrom::Start(0))?;
    let mut content = zstd::stream::read::Decoder::new(file)?;
    content.window_log_max(MAX_WINDOW)?;
    let mut metadata = None;
    let mut frames = BTreeMap::new();
    for entry in Archive::new(content).entries()?.raw(true) {
        let mut entry = entry?;
        let path = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let name = path.split_once('/').map_or(&*path, |(_, name)| name);
        if name == METADATA {
            let mut text = String::new();
            entry.read_to_string(&mut text)?;
            metadata = Some(session::parse_metadata(&text, METADATA)?);
        } else if name == TRANSACTIONS {
            session::read_lines(BufReader::new(entry), TRANSACTIONS, |line| {
                each(line);
                true
            })?;
        } else if name != WRITES && name.ends_with(".log") {
            let mut count = 0;
            for byte in BufReader::new(entry).bytes() {
                count += u64::from(byte? == b'\n');
            }
            frames.insert(name.to_owned(), count);
        }
    }
    let metadata = metadata.ok_or_else(|| invalid(format!("it has no {METADATA}")))?;
    Ok(Contents {
        hash: checked.hash,
        metadata,
        frames,
    })
}

struct HashedFile<'a> {
    file: &'a File,
    hash: Sha256,
}

impl<'a> HashedFile<'a> {
    fn new(file: &'a File) -> Self {
        Self {
            file,
            hash: Sha256::new(),
        }
    }
}

impl Read for HashedFile<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.file.read(buffer)?;
        self.hash.update(&buffer[..read]);
        Ok(read)
    }
}

/// What is needed to check it, whatever the version of the format.
#[derive(Deserialize)]
struct Hashes {
    id: String,
    #[serde(default)]
    files: BTreeMap<String, String>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// The folder and the name of an entry, which cannot leave the package.
fn split(path: &str) -> Option<(&str, &str)> {
    let (folder, name) = path.split_once('/')?;
    let simple = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.contains(['/', '\\'])
            && !part.contains(char::is_control)
    };
    (simple(folder) && simple(name)).then_some((folder, name))
}

/// Compares every file with its hash, without writing anything.
fn check(package: impl Read) -> io::Result<Checked> {
    let mut content = zstd::stream::read::Decoder::new(package)?;
    content.window_log_max(MAX_WINDOW)?;
    let mut archive = Archive::new(content);
    let mut metadata: Option<Hashes> = None;
    let mut hashes = BTreeMap::new();
    let mut total = 0_u64;
    // Without the extensions of the format, which could have names of any size.
    for entry in archive.entries()?.raw(true) {
        let mut entry = entry?;
        let path = entry.path_bytes().into_owned();
        let path = String::from_utf8(path).map_err(|_| invalid("a name is not text"))?;
        if entry.header().entry_type() != EntryType::Regular {
            let message = format!("{} is not a normal file", path.escape_debug());
            return Err(invalid(message));
        }
        let Some((folder, name)) = split(&path) else {
            let message = format!("the path {} is not allowed", path.escape_debug());
            return Err(invalid(message));
        };
        total = total.saturating_add(entry.header().size()?);
        if total > MAX_SIZE || hashes.len() >= MAX_FILES {
            return Err(invalid("it is too large for a session"));
        }
        let mut bytes = Vec::new();
        let mut hash = Sha256::new();
        if name == METADATA {
            if entry.header().size()? > MAX_METADATA {
                return Err(invalid(format!("{METADATA} is too large")));
            }
            entry.read_to_end(&mut bytes)?;
            let text = str::from_utf8(&bytes).map_err(|_| invalid("sesion.toml is not text"))?;
            let read: Hashes = toml::from_str(text)
                .map_err(|error| invalid(format!("{METADATA}: {}", error.message())))?;
            if metadata.replace(read).is_some() {
                return Err(invalid(format!("{METADATA} appears twice")));
            }
        } else {
            io::copy(&mut entry, &mut HashWriter(&mut hash))?;
        }
        if name != METADATA
            && hashes
                .insert(name.to_owned(), hex(&hash.finalize()))
                .is_some()
        {
            return Err(invalid(format!("{name} appears twice")));
        }
        if metadata.as_ref().is_some_and(|read| read.id != folder) {
            return Err(invalid("it has files of several sessions"));
        }
    }
    let metadata = metadata.ok_or_else(|| invalid(format!("it has no {METADATA}")))?;
    let mut checked = Checked {
        session: metadata.id,
        ..Checked::default()
    };
    for (name, expected) in &metadata.files {
        match hashes.remove(name) {
            None => checked
                .problems
                .push(format!("{} is missing", name.escape_debug())),
            Some(hash) if hash != *expected => {
                checked
                    .problems
                    .push(format!("{} changed", name.escape_debug()));
            }
            Some(_) => {
                checked.files.insert(name.clone());
            }
        }
    }
    let extra = hashes.keys();
    checked
        .problems
        .extend(extra.map(|name| format!("{name} was added")));
    if metadata.files.is_empty() && checked.problems.is_empty() {
        return Err(invalid(format!("{METADATA} does not have any hash")));
    }
    Ok(checked)
}

struct HashWriter<'a>(&'a mut Sha256);

impl io::Write for HashWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tar::{Builder, Header};

    use super::*;

    /// Packs files as they are, without the checks of the library.
    fn pack(files: &[(&str, EntryType, &[u8])]) -> Vec<u8> {
        let mut builder = Builder::new(Vec::new());
        for (path, kind, content) in files {
            let mut header = Header::new_gnu();
            header.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
            header.set_entry_type(*kind);
            header.set_mode(0o644);
            header.set_size(content.len() as u64);
            header.set_cksum();
            builder.append(&header, *content).expect("it is written");
        }
        let archive = builder.into_inner().expect("it is complete");
        zstd::stream::encode_all(&archive[..], 1).expect("it is compressed")
    }

    const FILE: EntryType = EntryType::Regular;

    fn metadata() -> Vec<u8> {
        let hash = hex(&Sha256::digest(b"content"));
        format!("id = \"s\"\n[files]\n\"can0.log\" = \"{hash}\"\n").into_bytes()
    }

    #[test]
    fn changed_missing_and_extra_files_are_named() {
        let toml = metadata();
        let toml = ("s/sesion.toml", FILE, &toml[..]);
        let log = ("s/can0.log", FILE, &b"content"[..]);
        let problems = |files: &[_]| check(&pack(files)[..]).expect("readable").problems;
        assert_eq!(problems(&[toml, log]), [""; 0]);
        assert_eq!(problems(&[log, toml]), [""; 0]);
        let changed = ("s/can0.log", FILE, &b"Content"[..]);
        assert_eq!(problems(&[toml, changed]), ["can0.log changed"]);
        assert_eq!(problems(&[toml]), ["can0.log is missing"]);
        let extra = ("s/other.log", FILE, &b""[..]);
        assert_eq!(problems(&[toml, log, extra]), ["other.log was added"]);
    }

    #[test]
    fn malicious_packages_are_rejected() {
        let toml = metadata();
        let toml = ("s/sesion.toml", FILE, &toml[..]);
        let error = |files: &[_]| check(&pack(files)[..]).expect_err("rejected").to_string();
        for path in [
            "../outside",
            "/etc/passwd",
            "s/../x",
            "s/a/b",
            "s/",
            "x",
            "s/.x",
            "./x",
        ] {
            let message = error(&[toml, (path, FILE, b"")]);
            assert!(message.contains("not allowed"), "{path}: {message}");
        }
        for kind in [
            EntryType::Symlink,
            EntryType::Link,
            EntryType::Directory,
            EntryType::Fifo,
            EntryType::GNULongName,
            EntryType::XHeader,
        ] {
            let message = error(&[toml, ("s/can0.log", kind, b"")]);
            assert!(message.contains("not a normal file"), "{kind:?}: {message}");
        }
        let log = ("s/can0.log", FILE, &b"content"[..]);
        assert!(error(&[toml, log, log]).contains("twice"));
        assert!(error(&[toml, toml]).contains("twice"));
        assert!(error(&[log]).contains("no sesion.toml"));
        assert!(error(&[toml, ("other/can0.log", FILE, b"")]).contains("several sessions"));
        assert!(error(&[("s/sesion.toml", FILE, b"id = \"s\"")]).contains("any hash"));
        let large = vec![b' '; MAX_METADATA as usize + 1];
        assert!(error(&[("s/sesion.toml", FILE, &large)]).contains("too large"));
        let many: Vec<_> = (0..=MAX_FILES).map(|n| format!("s/{n}.log")).collect();
        let many: Vec<_> = many
            .iter()
            .map(|name| (&name[..], FILE, &b""[..]))
            .collect();
        assert!(error(&many).contains("too large"));
    }

    #[test]
    fn a_file_that_says_it_is_huge_is_rejected_before_reading_it() {
        let mut header = Header::new_gnu();
        header.set_path("s/can0.log").expect("it is valid");
        header.set_size(MAX_SIZE + 1);
        header.set_cksum();
        let package = zstd::stream::encode_all(&header.as_bytes()[..], 1).expect("compressed");
        let error = check(&package[..]).expect_err("rejected");
        assert!(error.to_string().contains("too large"), "{error}");
    }

    #[test]
    fn cut_and_foreign_files_are_errors() {
        let toml = metadata();
        let package = pack(&[
            ("s/sesion.toml", FILE, &toml),
            ("s/can0.log", FILE, b"content"),
        ]);
        for length in [0, 3, 20, package.len() - 5] {
            assert!(check(&package[..length]).is_err(), "{length}");
        }
        assert!(check(&b"not a package"[..]).is_err());
    }
}
