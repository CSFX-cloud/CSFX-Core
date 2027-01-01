#[path = "../../shared/tar-limits/tests/long_name/mod.rs"]
mod long_name;

#[test]
fn a_huge_entry_name_is_refused_with_bounded_memory() {
    long_name::assert_refused_with_bounded_memory(|archive| {
        site_builder::artifacts::unpack(archive).map_err(|error| error.to_string())
    });
}
