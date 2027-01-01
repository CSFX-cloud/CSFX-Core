use super::*;
use tar::{Builder, EntryType, Header};

fn append(builder: &mut Builder<Vec<u8>>, entry_type: EntryType, data: &[u8]) {
    let mut header = Header::new_gnu();
    header.set_path("entry").unwrap();
    header.set_entry_type(entry_type);
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    builder.append(&header, data).unwrap();
}

fn archive_of(entries: &[(EntryType, &[u8])]) -> Vec<u8> {
    let mut builder = Builder::new(Vec::new());
    for (entry_type, data) in entries {
        append(&mut builder, *entry_type, data);
    }
    builder.into_inner().unwrap()
}

fn sparse_archive(real_size: u64) -> Vec<u8> {
    let mut header = Header::new_gnu();
    header.set_path("sparse").unwrap();
    header.set_entry_type(EntryType::GNUSparse);
    header.set_size(0);
    header.set_mode(0o644);
    let gnu = header.as_gnu_mut().unwrap();
    gnu.realsize[..11].copy_from_slice(format!("{real_size:011o}").as_bytes());
    gnu.sparse[0].offset[..11].copy_from_slice(format!("{real_size:011o}").as_bytes());
    gnu.sparse[0].numbytes[..11].copy_from_slice(b"00000000000");
    header.set_cksum();
    let mut builder = Builder::new(Vec::new());
    builder.append(&header, io::empty()).unwrap();
    builder.into_inner().unwrap()
}

fn visited_paths(archive: &[u8], budget: u64) -> io::Result<Vec<usize>> {
    let mut lengths = Vec::new();
    visit_entries(archive, budget, |entry| {
        lengths.push(entry.path_bytes().len());
        io::Result::Ok(())
    })?;
    Ok(lengths)
}

#[test]
fn oversized_metadata_entries_are_refused() {
    let oversized = vec![b'a'; MAX_METADATA_BYTES as usize + 1];
    for entry_type in [
        EntryType::GNULongName,
        EntryType::GNULongLink,
        EntryType::XHeader,
    ] {
        let archive = archive_of(&[(entry_type, &oversized), (EntryType::Regular, b"x")]);
        let error = visited_paths(&archive, u64::MAX).unwrap_err();
        assert!(error.to_string().contains("metadata limit"), "{error}");
    }
}

#[test]
fn long_names_below_the_limit_are_kept() {
    let name = vec![b'a'; 4096];
    let archive = archive_of(&[(EntryType::GNULongName, &name), (EntryType::Regular, b"x")]);
    assert_eq!(visited_paths(&archive, u64::MAX).unwrap(), [4096]);
}

#[test]
fn skipped_contents_do_not_count_as_metadata() {
    let contents = vec![0; 2 * MAX_METADATA_BYTES as usize];
    let archive = archive_of(&[(EntryType::Regular, &contents), (EntryType::Regular, b"x")]);
    assert_eq!(visited_paths(&archive, u64::MAX).unwrap().len(), 2);
}

#[test]
fn a_size_override_cannot_hide_a_metadata_entry() {
    let oversized = vec![b'a'; MAX_METADATA_BYTES as usize + 1];
    let hidden = archive_of(&[
        (EntryType::GNULongName, &oversized),
        (EntryType::Regular, b"x"),
    ]);
    let archive = [
        archive_of(&[(EntryType::XHeader, b"10 size=0\n")])[..1024].to_vec(),
        archive_of(&[(EntryType::Regular, &hidden)])[..512].to_vec(),
        hidden,
    ]
    .concat();
    let error = visited_paths(&archive, u64::MAX).unwrap_err();
    assert!(error.to_string().contains("metadata limit"), "{error}");
}

#[test]
fn skipped_contents_count_towards_the_budget() {
    let archive = archive_of(&[(EntryType::Regular, &[0; 64 * 1024])]);
    let error = visited_paths(&archive, 1024).unwrap_err();
    assert!(error.to_string().contains("size limit"), "{error}");
}

#[test]
fn skipped_sparse_entries_are_refused_without_reading_their_holes() {
    let error = visited_paths(&sparse_archive(1 << 32), u64::MAX).unwrap_err();
    assert!(error.to_string().contains("Sparse"), "{error}");
}
