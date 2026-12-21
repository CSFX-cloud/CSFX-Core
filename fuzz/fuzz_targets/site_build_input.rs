#![no_main]

use libfuzzer_sys::fuzz_target;
use shared::validate;
use std::path::{Component, Path};

fuzz_target!(|data: &[u8]| {
    let Ok(value) = std::str::from_utf8(data) else {
        return;
    };
    if validate::root_dir(value).is_ok() {
        assert!(Path::new(value)
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)));
    }
    if validate::branch(value).is_ok() {
        assert!(!value.starts_with('-') && !value.contains(".."));
    }
    if validate::repo_url_syntax(value).is_ok() {
        assert!(!value.chars().any(|c| c.is_whitespace() || c.is_control()));
    }
    if validate::repo_url(value).is_ok() {
        assert!(value.starts_with("https://"));
    }
});
