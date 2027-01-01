use crate::images::bucket_image_reference;
use public_address::is_public_host;
use reqwest::Url;

const MAX_URL_LENGTH: usize = 2048;
const MAX_REF_LENGTH: usize = 255;
const MAX_NAME_LENGTH: usize = 63;
const MAX_ENV_NAME_LENGTH: usize = 128;
const MAX_COMMAND_LENGTH: usize = 1024;
const RESERVED_ENV_PREFIX: &str = "CSFX_";
pub const REPOSITORY_NOT_ALLOWED: &str = "repository url is not allowed";

pub fn repo_url(value: &str) -> Result<(), &'static str> {
    if !value.starts_with("https://") {
        return Err("repository url must start with https://");
    }
    repo_url_syntax(value)?;
    let url = Url::parse(value).map_err(|_| "repository url is invalid")?;
    if has_credentials(&url) {
        return Err("repository url must not contain credentials");
    }
    url.host_str()
        .is_some_and(is_public_host)
        .then_some(())
        .ok_or(REPOSITORY_NOT_ALLOWED)
}

fn has_credentials(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}

pub fn vm_image(value: &str) -> Result<(), &'static str> {
    let is_public_download = |url: Url| {
        url.scheme() == "https"
            && !has_credentials(&url)
            && url.host_str().is_some_and(is_public_host)
    };
    (bucket_image_reference(value).is_some() || Url::parse(value).is_ok_and(is_public_download))
        .then_some(())
        .ok_or("vm image must be a bucket object or a public https url without credentials")
}

pub fn repo_url_syntax(value: &str) -> Result<(), &'static str> {
    let remainder = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .ok_or("repository url must start with https://")?;
    if value.len() > MAX_URL_LENGTH || remainder.is_empty() || remainder.starts_with('/') {
        return Err("repository url is invalid");
    }
    if value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("repository url must not contain whitespace");
    }
    Ok(())
}

pub fn branch(value: &str) -> Result<(), &'static str> {
    let first = value.chars().next().ok_or("branch must not be empty")?;
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-');
    if value.len() > MAX_REF_LENGTH || !first.is_ascii_alphanumeric() {
        return Err("branch is invalid");
    }
    if !value.chars().all(allowed) || value.contains("..") {
        return Err("branch is invalid");
    }
    Ok(())
}

pub fn root_dir(value: &str) -> Result<(), &'static str> {
    if value.is_empty() {
        return Ok(());
    }
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-');
    if value.len() > MAX_REF_LENGTH || value.starts_with('/') || !value.chars().all(allowed) {
        return Err("root directory is invalid");
    }
    if value.split('/').any(|part| part == "..") {
        return Err("root directory must stay inside the repository");
    }
    Ok(())
}

pub fn is_dns_label(value: &str, allow_uppercase: bool) -> bool {
    !value.is_empty()
        && value.len() <= MAX_NAME_LENGTH
        && !value.starts_with('-')
        && !value.ends_with('-')
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'-'
                || (allow_uppercase && byte.is_ascii_uppercase())
        })
}

pub fn site_name(value: &str) -> Result<(), &'static str> {
    is_dns_label(value, false)
        .then_some(())
        .ok_or("name must be a lowercase dns label")
}

pub fn env_name(value: &str) -> Result<(), &'static str> {
    let mut chars = value.chars();
    let first = chars.next().ok_or("variable name must not be empty")?;
    let valid = (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && value.len() <= MAX_ENV_NAME_LENGTH;
    if !valid {
        return Err("variable name is invalid");
    }
    if value.starts_with(RESERVED_ENV_PREFIX) {
        return Err("variable name uses a reserved prefix");
    }
    Ok(())
}

pub fn command(value: &str) -> Result<(), &'static str> {
    if value.len() > MAX_COMMAND_LENGTH || value.contains('\0') {
        return Err("command is invalid");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_labels_follow_case_policy() {
        assert!(is_dns_label("web-1", false));
        assert!(!is_dns_label("Web", false));
        assert!(is_dns_label("Web", true));
        for invalid in ["", "-a", "a-", "a.b", "a b", &"a".repeat(64)] {
            assert!(!is_dns_label(invalid, true), "{invalid:?}");
        }
    }

    #[test]
    fn repo_urls_must_be_public_https_without_credentials() {
        assert!(repo_url("https://github.com/org/repo.git").is_ok());
        assert!(repo_url("https://8.8.8.8/org/repo.git").is_ok());
        for bad in [
            "http://github.com/org/repo",
            "http://127.0.0.1:2379/x",
            "https://127.0.0.1/x",
            "https://localhost/x",
            "https://api.localhost/x",
            "https://10.0.0.5/x",
            "https://172.16.0.1/x",
            "https://192.168.1.1/x",
            "https://169.254.169.254/latest",
            "https://100.64.0.1/x",
            "https://0.0.0.0/x",
            "https://[::1]/x",
            "https://[fd00::1]/x",
            "https://[fe80::1]/x",
            "https://[::ffff:10.0.0.1]/x",
            "https://user:pass@github.com/org/repo",
            "https://token@github.com/org/repo",
        ] {
            assert!(repo_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn vm_images_are_bucket_objects_or_public_https_urls() {
        let bucket = format!("bucket://{}/disk.iso", uuid::Uuid::nil());
        for good in [bucket.as_str(), "https://releases.example.com/os.iso"] {
            assert!(vm_image(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "os.iso",
            "bucket://nope/disk.iso",
            "http://releases.example.com/os.iso",
            "file:///etc/passwd",
            "https://user:pass@example.com/os.iso",
            "https://localhost/os.iso",
            "https://169.254.169.254/latest",
            "https://0x7f.1/os.iso",
            "https://[::ffff:10.0.0.1]/os.iso",
        ] {
            assert!(vm_image(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn repo_urls_must_not_contain_whitespace_or_odd_schemes() {
        assert!(repo_url_syntax("http://127.0.0.1:1/x.git").is_ok());
        for bad in [
            "",
            "git@github.com:a/b",
            "file:///etc",
            "https://",
            "https:///x",
            "https://a b",
            "ext::sh -c id",
        ] {
            assert!(repo_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn branches_cannot_inject_options_or_traverse() {
        assert!(branch("feature/new-checkout").is_ok());
        for bad in ["", "-x", "--upload-pack=sh", "a..b", "a b", "a;b"] {
            assert!(branch(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn root_dirs_stay_inside_the_repository() {
        assert!(root_dir("").is_ok());
        assert!(root_dir("apps/web").is_ok());
        for bad in ["/etc", "../x", "a/../../b", "a b"] {
            assert!(root_dir(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn names_and_variables_follow_their_grammar() {
        assert!(site_name("shop-web").is_ok());
        for bad in ["", "-a", "a-", "Shop", "a_b"] {
            assert!(site_name(bad).is_err(), "{bad}");
        }
        assert!(env_name("PUBLIC_API_URL").is_ok());
        for bad in ["", "1A", "A-B", "CSFX_TOKEN"] {
            assert!(env_name(bad).is_err(), "{bad}");
        }
    }
}
