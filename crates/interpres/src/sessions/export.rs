// SPDX-FileCopyrightText: 2026 German Martinez
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Packages a closed session into one `tar.zst` file with its hashes.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

use rustix::fs::OFlags;
use sha2::{Digest, Sha256};
use tar::{Builder, Header};

use super::format::{self, METADATA, hex};

/// Fast, and enough for text.
const LEVEL: i32 = 3;

/// A package that was written.
#[derive(Debug, Eq, PartialEq)]
pub struct Package {
    /// SHA-256 of the whole file, in hexadecimal.
    pub hash: String,
    pub size: u64,
}

/// Calculates the hash of everything that passes through it.
struct Hashed<T> {
    inner: T,
    hash: Sha256,
    size: u64,
}

impl<T> Hashed<T> {
    fn new(inner: T) -> Self {
        Self {
            inner,
            hash: Sha256::new(),
            size: 0,
        }
    }

    fn add(&mut self, bytes: &[u8]) {
        self.hash.update(bytes);
        self.size += bytes.len() as u64;
    }

    fn finish(self) -> (String, u64) {
        (hex(&self.hash.finalize()), self.size)
    }
}

impl<T: Write> Write for Hashed<T> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(bytes)?;
        self.add(&bytes[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

impl<T: Read> Read for Hashed<T> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.add(&buffer[..read]);
        Ok(read)
    }
}

fn open(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(OFlags::NOFOLLOW.bits() as i32)
        .open(path)?;
    if file.metadata()?.is_file() {
        return Ok(file);
    }
    let message = format!("{} is not a file", path.display());
    Err(io::Error::new(io::ErrorKind::InvalidData, message))
}

fn header(size: u64, modified: i64) -> Header {
    let mut header = Header::new_gnu();
    header.set_size(size);
    header.set_mode(0o644);
    header.set_mtime(u64::try_from(modified).unwrap_or_default());
    header
}

/// Writes the package of the session in `directory`, which must not change
/// meanwhile, to `destination`.
///
/// # Errors
///
/// Fails if a file cannot be read or written. The destination is not complete.
pub fn export(directory: &Path, destination: &File) -> io::Result<Package> {
    let mut metadata = format::read_metadata(directory)?;
    let modified = open(&directory.join(METADATA))?.metadata()?.mtime();
    let mut names = Vec::new();
    for entry in fs::read_dir(directory)? {
        let name = entry?.file_name().into_string();
        names.push(name.map_err(|_| io::Error::other("a file has a name that is not text"))?);
    }
    names.retain(|name| name != METADATA);
    names.sort();
    metadata.files.clear();
    for name in &names {
        let mut file = Hashed::new(open(&directory.join(name))?);
        io::copy(&mut file, &mut io::sink())?;
        metadata.files.insert(name.clone(), file.finish().0);
    }
    let compressed = zstd::stream::write::Encoder::new(Hashed::new(destination), LEVEL)?;
    let mut package = Builder::new(compressed);
    let folder = Path::new(&metadata.id);
    let text = toml::to_string(&metadata).map_err(io::Error::other)?;
    let mut entry = header(text.len() as u64, modified);
    package.append_data(&mut entry, folder.join(METADATA), text.as_bytes())?;
    for name in &names {
        let file = open(&directory.join(name))?;
        let details = file.metadata()?;
        let mut entry = header(details.len(), details.mtime());
        let content = Hashed::new(file.take(details.len()));
        let mut content = content;
        package.append_data(&mut entry, folder.join(name), &mut content)?;
        if metadata.files.get(name) != Some(&content.finish().0) {
            return Err(io::Error::other(format!("{name} changed meanwhile")));
        }
    }
    let written = package.into_inner()?.finish()?;
    destination.sync_all()?;
    let (hash, size) = written.finish();
    Ok(Package { hash, size })
}
