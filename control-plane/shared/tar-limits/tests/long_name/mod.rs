use flate2::{write::GzEncoder, Compression};
use std::io::{self, Read, Write};

const NAME_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PEAK_BYTES: u64 = 16 * 1024 * 1024;

fn compressed_archive() -> Vec<u8> {
    let mut long_name = tar::Header::new_gnu();
    long_name.set_entry_type(tar::EntryType::GNULongName);
    long_name.set_size(NAME_BYTES);
    long_name.set_cksum();
    let mut file = tar::Header::new_gnu();
    file.set_path("file").unwrap();
    file.set_size(0);
    file.set_mode(0o644);
    file.set_cksum();

    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(long_name.as_bytes()).unwrap();
    io::copy(&mut io::repeat(b'a').take(NAME_BYTES), &mut encoder).unwrap();
    encoder.write_all(file.as_bytes()).unwrap();
    encoder.write_all(&[0; 1024]).unwrap();
    encoder.finish().unwrap()
}

fn peak_memory_bytes() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let peak = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .unwrap();
    let kibibytes: u64 = peak.trim().trim_end_matches(" kB").parse().unwrap();
    kibibytes * 1024
}

pub fn assert_refused_with_bounded_memory<T>(unpack: impl FnOnce(&[u8]) -> Result<T, String>) {
    let archive = compressed_archive();
    let before = peak_memory_bytes();
    let error = unpack(&archive).err().unwrap();
    let growth = peak_memory_bytes() - before;
    assert!(error.contains("metadata limit"), "{error}");
    assert!(growth < MAX_PEAK_BYTES, "growth={growth}");
}
