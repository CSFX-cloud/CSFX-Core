#![no_main]

use arbitrary::Arbitrary;
use csfx_agent::firecracker::rootfs::layers::extract_layer_blocking;
use csfx_agent::firecracker::rootfs::ownership::Ownership;
use flate2::{write::GzEncoder, Compression};
use libfuzzer_sys::fuzz_target;
use std::io::Write;
use std::path::Path;

const BLOCK: usize = 512;
const NAME_CAPACITY: usize = 99;
const BUDGET: u64 = 1 << 20;
const NAMES: [&str; 5] = ["a", "b", "outside", "dest", "keep"];

#[derive(Arbitrary, Debug)]
enum Segment {
    Name(u8),
    Parent,
    Current,
    Whiteout(u8),
    Opaque,
}

#[derive(Arbitrary, Debug)]
struct EntryPath {
    absolute: bool,
    segments: Vec<Segment>,
}

#[derive(Arbitrary, Debug)]
enum Kind {
    File(Vec<u8>),
    Directory,
    Symlink(EntryPath),
    Hardlink(EntryPath),
}

#[derive(Arbitrary, Debug)]
struct Entry {
    path: EntryPath,
    kind: Kind,
}

impl EntryPath {
    fn render(&self) -> Vec<u8> {
        let parts: Vec<String> = self
            .segments
            .iter()
            .map(|segment| match segment {
                Segment::Name(index) => NAMES[*index as usize % NAMES.len()].to_string(),
                Segment::Parent => "..".to_string(),
                Segment::Current => ".".to_string(),
                Segment::Whiteout(index) => format!(".wh.{}", NAMES[*index as usize % NAMES.len()]),
                Segment::Opaque => ".wh..wh..opq".to_string(),
            })
            .collect();
        let joined = parts.join("/");
        let rendered = if self.absolute {
            format!("/{joined}")
        } else {
            joined
        };
        let mut bytes = rendered.into_bytes();
        bytes.truncate(NAME_CAPACITY);
        bytes
    }
}

fn append_entry(archive: &mut Vec<u8>, entry: &Entry) {
    let mut header = tar::Header::new_gnu();
    let (entry_type, data, link) = match &entry.kind {
        Kind::File(data) => (tar::EntryType::Regular, data.as_slice(), Vec::new()),
        Kind::Directory => (tar::EntryType::Directory, &[][..], Vec::new()),
        Kind::Symlink(target) => (tar::EntryType::Symlink, &[][..], target.render()),
        Kind::Hardlink(target) => (tar::EntryType::Link, &[][..], target.render()),
    };
    let name = entry.path.render();
    header.as_old_mut().name[..name.len()].copy_from_slice(&name);
    header.as_old_mut().linkname[..link.len()].copy_from_slice(&link);
    header.set_entry_type(entry_type);
    header.set_mode(0o755);
    header.set_size(data.len() as u64);
    header.set_cksum();
    archive.extend_from_slice(header.as_bytes());
    archive.extend_from_slice(data);
    archive.resize(archive.len().next_multiple_of(BLOCK), 0);
}

fn compressed_archive(entries: &[Entry]) -> Vec<u8> {
    let mut archive = Vec::new();
    for entry in entries {
        append_entry(&mut archive, entry);
    }
    archive.resize(archive.len() + 2 * BLOCK, 0);
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&archive).expect("compress archive");
    encoder.finish().expect("finish compression")
}

fn directory_names(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(path)
        .expect("read directory")
        .map(|entry| {
            entry
                .expect("read entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fuzz_target!(|entries: Vec<Entry>| {
    let root = tempfile::tempdir().expect("create root");
    let dest = root.path().join("dest");
    std::fs::create_dir(&dest).expect("create dest");
    std::fs::create_dir(root.path().join("outside")).expect("create outside");
    std::fs::write(root.path().join("outside").join("keep"), b"keep").expect("write sentinel");

    let archive = compressed_archive(&entries);
    let _ = extract_layer_blocking(&archive[..], &dest, BUDGET, &mut Ownership::default());

    assert!(NAMES.iter().all(|name| !Path::new("/").join(name).exists()));
    assert_eq!(directory_names(root.path()), ["dest", "outside"]);
    assert_eq!(directory_names(&root.path().join("outside")), ["keep"]);
    assert_eq!(
        std::fs::read(root.path().join("outside").join("keep")).expect("read sentinel"),
        b"keep"
    );
});
