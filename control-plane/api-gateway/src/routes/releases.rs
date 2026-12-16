use axum::{
    extract::{Path, Query},
    http::{header, StatusCode},
    response::{IntoResponse, Json},
    routing::get,
    Router,
};
use csfx_release_notes::ReleaseNotes;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use std::time::Duration;

use crate::auth::rbac::CanManageSystem;
use crate::routes::update::is_valid_version;
use crate::AppState;

const RELEASES_API: &str = "https://api.github.com/repos/CSFX-cloud/CSFX-Core/releases";
const DEFAULT_RELEASE_BASE_URL: &str = "https://github.com/CSFX-cloud/CSFX-Infra/releases";
const SBOM_RELEASE_BASE_URL: &str = "https://github.com/CSFX-cloud/CSFX-Core/releases";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);

fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| shared::http::client(FETCH_TIMEOUT))
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    prerelease: bool,
    html_url: String,
    name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ReleaseEntry {
    pub version: String,
    pub tag: String,
    pub prerelease: bool,
    pub html_url: String,
    pub name: Option<String>,
    pub is_current: bool,
    pub is_newer: bool,
}

#[derive(Debug, Serialize)]
pub struct ReleasesResponse {
    pub current_version: String,
    pub update_available: bool,
    pub latest_update: Option<String>,
    pub releases: Vec<ReleaseEntry>,
}

#[derive(Debug, Deserialize)]
pub struct ReleasesQuery {
    #[serde(default)]
    pub include_pre: bool,
}

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/system/releases", get(list_releases))
        .route("/system/releases/{version}/notes", get(release_notes))
        .route("/system/releases/{version}/sbom", get(release_sbom))
}

async fn release_sbom(
    _auth: CanManageSystem,
    Path(version): Path<String>,
) -> Result<impl IntoResponse, StatusCode> {
    if !is_valid_version(&version) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let base = release_download_base(SBOM_RELEASE_BASE_URL, &version);
    let sbom = fetch_sbom(&format!("{base}/csfx-sbom.spdx.json")).await?;
    Ok(([(header::CONTENT_TYPE, "application/spdx+json")], sbom))
}

async fn fetch_sbom(url: &str) -> Result<Vec<u8>, StatusCode> {
    let body = fetch_asset(url).await?.bytes().await.map_err(|e| {
        tracing::error!(error = %e, url, "failed to read sbom");
        StatusCode::BAD_GATEWAY
    })?;
    Ok(body.into())
}

async fn release_notes(
    _auth: CanManageSystem,
    Path(version): Path<String>,
) -> Result<Json<ReleaseNotes>, StatusCode> {
    if !is_valid_version(&version) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let base = release_download_base(&release_base_url(), &version);
    let notes = fetch_release_notes(&format!("{base}/release-notes.json")).await?;
    Ok(Json(notes.with_asset_base(&base)))
}

fn release_base_url() -> String {
    std::env::var("RELEASE_BASE_URL").unwrap_or_else(|_| DEFAULT_RELEASE_BASE_URL.to_string())
}

fn release_download_base(base_url: &str, version: &str) -> String {
    format!(
        "{}/download/v{}",
        base_url.trim_end_matches('/'),
        version.trim_start_matches('v')
    )
}

async fn fetch_release_notes(url: &str) -> Result<ReleaseNotes, StatusCode> {
    fetch_asset(url)
        .await?
        .json::<ReleaseNotes>()
        .await
        .map_err(|e| {
            tracing::error!(error = %e, url, "failed to deserialize release notes");
            StatusCode::BAD_GATEWAY
        })
}

async fn fetch_asset(url: &str) -> Result<reqwest::Response, StatusCode> {
    let resp = client()
        .get(url)
        .header("User-Agent", "csfx-api-gateway")
        .send()
        .await
        .map_err(|e| {
            tracing::error!(error = %e, url, "release asset fetch failed");
            StatusCode::BAD_GATEWAY
        })?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(StatusCode::NOT_FOUND);
    }
    if !resp.status().is_success() {
        tracing::error!(status = %resp.status(), url, "release asset upstream error");
        return Err(StatusCode::BAD_GATEWAY);
    }
    Ok(resp)
}

async fn list_releases(
    _auth: CanManageSystem,
    Query(query): Query<ReleasesQuery>,
) -> Result<Json<ReleasesResponse>, StatusCode> {
    let github_releases = fetch_github_releases().await?;
    let include_pre = query.include_pre || is_prerelease_version(CURRENT_VERSION);

    let candidates: Vec<ReleaseEntry> = github_releases
        .iter()
        .filter(|r| include_pre || !r.prerelease)
        .map(|r| {
            let version = r.tag_name.trim_start_matches('v').to_string();
            let is_current = version == CURRENT_VERSION;
            let is_newer = semver_is_newer(&version, CURRENT_VERSION);
            ReleaseEntry {
                version,
                tag: r.tag_name.clone(),
                prerelease: r.prerelease,
                html_url: r.html_url.clone(),
                name: r.name.clone(),
                is_current,
                is_newer,
            }
        })
        .collect();
    let releases = with_notes(candidates).await;

    let latest_update = releases
        .iter()
        .find(|r| r.is_newer)
        .map(|r| r.version.clone());

    let update_available = latest_update.is_some();

    Ok(Json(ReleasesResponse {
        current_version: CURRENT_VERSION.to_string(),
        update_available,
        latest_update,
        releases,
    }))
}

async fn with_notes(candidates: Vec<ReleaseEntry>) -> Vec<ReleaseEntry> {
    let base_url = release_base_url();
    let checks = candidates.iter().map(|entry| {
        let url = format!(
            "{}/release-notes.json",
            release_download_base(&base_url, &entry.version)
        );
        notes_exist(url)
    });
    let available = futures_util::future::join_all(checks).await;
    candidates
        .into_iter()
        .zip(available)
        .filter_map(|(entry, exists)| exists.then_some(entry))
        .take(10)
        .collect()
}

async fn notes_exist(url: String) -> bool {
    match client()
        .head(&url)
        .header("User-Agent", "csfx-api-gateway")
        .send()
        .await
    {
        Ok(resp) => resp.status().is_success(),
        Err(e) => {
            tracing::warn!(error = %e, url, "release notes probe failed");
            false
        }
    }
}

async fn fetch_github_releases() -> Result<Vec<GithubRelease>, StatusCode> {
    let resp = client()
        .get(RELEASES_API)
        .header("User-Agent", "csfx-api-gateway")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "github releases fetch failed");
            StatusCode::BAD_GATEWAY
        })?;

    if !resp.status().is_success() {
        tracing::error!(status = %resp.status(), "github api returned error");
        return Err(StatusCode::BAD_GATEWAY);
    }

    resp.json::<Vec<GithubRelease>>().await.map_err(|e| {
        tracing::error!(error = %e, "failed to deserialize github releases");
        StatusCode::INTERNAL_SERVER_ERROR
    })
}

fn is_prerelease_version(version: &str) -> bool {
    version.contains('-')
}

fn semver_is_newer(candidate: &str, current: &str) -> bool {
    parse_semver(candidate)
        .zip(parse_semver(current))
        .map(|(c, cur)| c > cur)
        .unwrap_or(false)
}

fn parse_semver(v: &str) -> Option<(u32, u32, u32, u32)> {
    let v = v.trim_start_matches('v');
    let mut segments = v.splitn(2, '-');
    let base = segments.next().unwrap_or(v);
    let pre_release = segments.next();

    let parts: Vec<&str> = base.split('.').collect();
    if parts.len() != 3 {
        return None;
    }

    let pre_release_number = pre_release
        .and_then(|p| p.rsplit('.').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(u32::MAX);

    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
        pre_release_number,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_base_normalizes_slashes_and_version_prefix() {
        assert_eq!(
            release_download_base("https://mirror.test/releases/", "v0.3.0"),
            "https://mirror.test/releases/download/v0.3.0"
        );
    }

    async fn serve_notes() -> String {
        let app = Router::new()
            .route(
                "/download/v1.0.0/release-notes.json",
                get(|| async { "{}" }),
            )
            .route(
                "/download/v1.0.0/csfx-sbom.spdx.json",
                get(|| async { "sbom" }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn sbom_is_passed_through_and_missing_sbom_is_not_found() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let base = serve_notes().await;
        let found = fetch_sbom(&format!("{base}/download/v1.0.0/csfx-sbom.spdx.json")).await;
        assert_eq!(found.unwrap(), b"sbom");
        let missing = fetch_sbom(&format!("{base}/download/v9.9.9/csfx-sbom.spdx.json")).await;
        assert_eq!(missing.unwrap_err(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn missing_release_notes_are_not_listed() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let base = serve_notes().await;
        assert!(notes_exist(format!("{base}/download/v1.0.0/release-notes.json")).await);
        assert!(!notes_exist(format!("{base}/download/v9.9.9/release-notes.json")).await);
    }
}
