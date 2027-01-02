use axum_server::{
    accept::{Accept, DefaultAcceptor},
    tls_rustls::{RustlsAcceptor, RustlsConfig},
};
use std::{io, time::Duration};
use tokio::{
    io::copy_bidirectional,
    net::{TcpListener, TcpStream},
};

pub const UPSTREAM_VARIABLE: &str = "CSFX_SITE_REGISTRY_UPSTREAM";
pub const PORT: u16 = 5060;
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

async fn tunnel(
    acceptor: RustlsAcceptor<DefaultAcceptor>,
    client: TcpStream,
    upstream: &str,
) -> io::Result<()> {
    let (mut client, ()) = acceptor.accept(client, ()).await?;
    let mut registry = TcpStream::connect(upstream).await?;
    copy_bidirectional(&mut client, &mut registry).await?;
    Ok(())
}

pub async fn serve(listener: TcpListener, config: RustlsConfig, upstream: String) {
    let acceptor = RustlsAcceptor::new(config);
    loop {
        let (client, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tracing::warn!(error = %error, "registry connection could not be accepted");
                tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
                continue;
            }
        };
        let acceptor = acceptor.clone();
        let upstream = upstream.clone();
        tokio::spawn(async move {
            if let Err(error) = tunnel(acceptor, client, &upstream).await {
                tracing::debug!(peer = %peer, error = %error, "registry connection ended early");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Router};

    async fn local_listener() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        (listener, address)
    }

    #[tokio::test]
    async fn only_tls_connections_reach_the_registry() {
        rustls::crypto::ring::default_provider()
            .install_default()
            .ok();
        let issued = rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_string()]).unwrap();
        let config = RustlsConfig::from_pem(
            issued.cert.pem().into_bytes(),
            issued.signing_key.serialize_pem().into_bytes(),
        )
        .await
        .unwrap();
        let (registry, upstream) = local_listener().await;
        let router = Router::new().route("/v2/", get(|| async { "registry" }));
        tokio::spawn(async move { axum::serve(registry, router).await });
        let (listener, address) = local_listener().await;
        tokio::spawn(serve(listener, config, upstream));

        let ca = reqwest::Certificate::from_pem(issued.cert.pem().as_bytes()).unwrap();
        let client = reqwest::Client::builder()
            .tls_certs_only([ca])
            .build()
            .unwrap();
        let reply = client
            .get(format!("https://{address}/v2/"))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.text().await.unwrap(), "registry");
        assert!(client
            .get(format!("http://{address}/v2/"))
            .send()
            .await
            .is_err());
    }
}
