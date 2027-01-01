use anyhow::{bail, Context, Result};
use futures_util::StreamExt;
use public_address::{is_public_address, is_public_host};
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{redirect, Client, Url};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tracing::info;

use super::iso_cache_path;
use crate::spec::VmSpec;

const MAX_REDIRECTS: usize = 10;

struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            if !addresses
                .iter()
                .all(|address| is_public_address(address.ip()))
            {
                return Err(format!("{} resolves to a non-public address", name.as_str()).into());
            }
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}

fn ensure_public_https(url: &Url) -> Result<()> {
    if url.scheme() != "https" {
        bail!("iso url must use https");
    }
    if !url.host_str().is_some_and(is_public_host) {
        bail!("iso url must point to a public host");
    }
    Ok(())
}

fn public_client() -> Result<Client> {
    let redirects = redirect::Policy::custom(|attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error("too many redirects");
        }
        match ensure_public_https(attempt.url()) {
            Ok(()) => attempt.follow(),
            Err(error) => attempt.error(error.to_string()),
        }
    });
    Client::builder()
        .https_only(true)
        .no_proxy()
        .dns_resolver(Arc::new(PublicResolver))
        .redirect(redirects)
        .build()
        .context("Failed to build iso download client")
}

fn bucket_client() -> Result<Client> {
    let ca_pem = crate::pki::AgentPki::load_ca_pem().context("Failed to load cluster CA")?;
    let ca = reqwest::Certificate::from_pem(ca_pem.as_bytes()).context("Invalid cluster CA")?;
    Client::builder()
        .tls_certs_merge([ca])
        .build()
        .context("Failed to build iso download client")
}

pub(super) async fn ensure_iso_cached(
    workload_id: &str,
    iso_url: &str,
    vm_spec: &VmSpec,
) -> Result<PathBuf> {
    let path = iso_cache_path(workload_id);
    if tokio::fs::metadata(&path).await.is_ok() {
        return Ok(path);
    }

    info!(workload_id = %workload_id, "Downloading vm iso image");

    let url = Url::parse(iso_url).context("Invalid iso url")?;
    let client = if vm_spec.iso_from_bucket {
        bucket_client()?
    } else {
        ensure_public_https(&url)?;
        public_client()?
    };
    download(&client, url, vm_spec.config.iso_sha256.as_deref(), &path).await?;

    info!(workload_id = %workload_id, path = ?path, "Vm iso image cached");

    Ok(path)
}

async fn download(
    client: &Client,
    url: Url,
    expected_sha256: Option<&str>,
    path: &Path,
) -> Result<()> {
    let tmp_path = path.with_extension("iso.tmp");
    let result = async {
        let actual = write_body(client, url, &tmp_path).await?;
        if expected_sha256.is_some_and(|expected| !expected.eq_ignore_ascii_case(&actual)) {
            bail!("iso checksum mismatch actual={actual}");
        }
        tokio::fs::rename(&tmp_path, path)
            .await
            .context("Failed to finalize iso image")
    }
    .await;
    if result.is_err() {
        tokio::fs::remove_file(&tmp_path).await.ok();
    }
    result
}

async fn write_body(client: &Client, url: Url, path: &Path) -> Result<String> {
    let response = client
        .get(url)
        .send()
        .await
        .context("Failed to request iso image")?
        .error_for_status()
        .context("Iso download request failed")?;
    let mut file = tokio::fs::File::create(path)
        .await
        .context("Failed to create iso temp file")?;
    let mut hasher = Sha256::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("Failed to read iso download chunk")?;
        hasher.update(&chunk);
        file.write_all(&chunk)
            .await
            .context("Failed to write iso chunk to disk")?;
    }
    file.flush().await.context("Failed to flush iso image")?;
    Ok(crate::join::hex(&hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "abc";
    const BODY_SHA256: &str = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";

    async fn serve_iso() -> Url {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/os.iso", listener.local_addr().unwrap());
        let app = axum::Router::new().route("/os.iso", axum::routing::get(|| async { BODY }));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        url.parse().unwrap()
    }

    #[test]
    fn user_urls_must_be_public_https() {
        let check = |url: &str| ensure_public_https(&url.parse().unwrap());
        assert!(check("https://releases.example.com/os.iso").is_ok());
        for bad in [
            "http://releases.example.com/os.iso",
            "https://127.0.0.1/os.iso",
            "https://169.254.169.254/latest",
            "https://[fd00::1]/os.iso",
            "https://localhost:8000/os.iso",
        ] {
            assert!(check(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn names_resolving_to_internal_addresses_are_refused() {
        let name: Name = "localhost".parse().unwrap();
        let error = PublicResolver.resolve(name).await.err().unwrap();
        assert!(error.to_string().contains("non-public"));
    }

    #[tokio::test]
    async fn only_matching_checksums_reach_the_cache() {
        crate::client::install_test_crypto_provider();
        let url = serve_iso().await;
        let client = Client::new();
        let path = std::env::temp_dir().join(format!("csfx-iso-{}.iso", uuid::Uuid::new_v4()));

        let wrong = "0".repeat(64);
        let error = download(&client, url.clone(), Some(&wrong), &path)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("checksum mismatch"));
        assert!(!path.exists());
        assert!(!path.with_extension("iso.tmp").exists());

        for checksum in [Some(BODY_SHA256), None] {
            download(&client, url.clone(), checksum, &path)
                .await
                .unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), BODY);
        }
        std::fs::remove_file(path).ok();
    }
}
