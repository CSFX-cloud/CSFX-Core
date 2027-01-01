#[path = "../../control-plane/shared/tar-limits/tests/long_name/mod.rs"]
mod long_name;

use csfx_agent::firecracker::rootfs::layers::extract_layer_blocking;
use csfx_agent::firecracker::rootfs::ownership::Ownership;

#[test]
fn a_huge_entry_name_is_refused_with_bounded_memory() {
    let dest = std::env::temp_dir().join(format!("csfx-layer-memory-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dest).unwrap();
    long_name::assert_refused_with_bounded_memory(|archive| {
        extract_layer_blocking(archive, &dest, u64::MAX, &mut Ownership::default())
            .map_err(|error| format!("{error:#}"))
    });
    std::fs::remove_dir_all(&dest).unwrap();
}
