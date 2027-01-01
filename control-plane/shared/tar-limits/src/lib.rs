use std::cell::Cell;
use std::io::{self, Read};
use std::rc::Rc;
use tar::{Archive, Entries, Entry};

pub const MAX_METADATA_BYTES: u64 = 1024 * 1024;

struct Limits {
    total: Cell<u64>,
    metadata: Cell<u64>,
}

pub struct LimitedReader<R> {
    inner: R,
    limits: Rc<Limits>,
}

impl<R: Read> Read for LimitedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buf)?;
        let limits = &self.limits;
        charge(&limits.total, read, "Unpacked archive size limit exceeded")?;
        charge(&limits.metadata, read, "Archive metadata limit exceeded")?;
        Ok(read)
    }
}

fn charge(remaining: &Cell<u64>, read: usize, message: &'static str) -> io::Result<()> {
    let left = remaining
        .get()
        .checked_sub(read as u64)
        .ok_or_else(|| io::Error::other(message))?;
    remaining.set(left);
    Ok(())
}

pub fn visit_entries<R: Read, E: From<io::Error>>(
    reader: R,
    budget: u64,
    mut visit: impl FnMut(&mut Entry<'_, LimitedReader<R>>) -> Result<(), E>,
) -> Result<u64, E> {
    let limits = Rc::new(Limits {
        total: Cell::new(budget),
        metadata: Cell::new(u64::MAX),
    });
    let mut archive = Archive::new(LimitedReader {
        inner: reader,
        limits: Rc::clone(&limits),
    });
    let mut entries = archive.entries()?;
    while let Some(mut entry) = next_entry(&mut entries, &limits)? {
        visit(&mut entry)?;
        discard_unread(&mut entry)?;
    }
    Ok(budget - limits.total.get())
}

fn next_entry<'a, R: Read>(
    entries: &mut Entries<'a, R>,
    limits: &Limits,
) -> io::Result<Option<Entry<'a, R>>> {
    limits.metadata.set(MAX_METADATA_BYTES);
    let entry = entries.next().transpose();
    limits.metadata.set(u64::MAX);
    entry
}

fn discard_unread(entry: &mut Entry<'_, impl Read>) -> io::Result<()> {
    if entry.header().entry_type().is_gnu_sparse() {
        return match entry.read(&mut [0])? {
            0 => Ok(()),
            _ => Err(io::Error::other("Sparse archive entry cannot be skipped")),
        };
    }
    io::copy(entry, &mut io::sink()).map(drop)
}

#[cfg(test)]
mod tests;
