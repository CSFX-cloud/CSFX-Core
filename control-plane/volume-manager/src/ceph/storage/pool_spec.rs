pub const NAMESPACE: &str = "csfx";

const MAX_POOL_NAME_LEN: usize = 64;

fn valid_pool_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_POOL_NAME_LEN
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn split(spec: &str) -> (&str, Option<&str>) {
    match spec.split_once('/') {
        Some((pool, namespace)) => (pool, Some(namespace)),
        None => (spec, None),
    }
}

pub fn namespaced(spec: &str) -> Result<String, String> {
    let (pool, namespace) = split(spec);
    if !valid_pool_name(pool) || namespace.is_some_and(|namespace| namespace != NAMESPACE) {
        return Err(format!("invalid pool name: {spec}"));
    }
    Ok(format!("{pool}/{NAMESPACE}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pools_gain_the_csfx_namespace_once() {
        assert_eq!(namespaced("csfx-volumes").unwrap(), "csfx-volumes/csfx");
        assert_eq!(namespaced("fast.ssd/csfx").unwrap(), "fast.ssd/csfx");
    }

    #[test]
    fn names_that_could_extend_capabilities_are_refused() {
        for spec in [
            "",
            "a, allow *",
            "a b",
            "a/other",
            "a/csfx/x",
            "profile=rbd",
        ] {
            assert!(namespaced(spec).is_err(), "{spec}");
        }
    }
}
