use crate::https_redirect;
use axum::Extension;
use axum_server::{
    accept::{Accept, DefaultAcceptor},
    tls_rustls::{RustlsAcceptor, RustlsConfig},
};
use rustls::pki_types::CertificateDer;
use std::{future::Future, io, pin::Pin, sync::Arc};
use tokio::net::TcpStream;
use tower::Layer;

#[derive(Clone, Debug, Default)]
pub struct ClientCertificate(pub Option<Arc<CertificateDer<'static>>>);

#[derive(Clone)]
pub struct ClientCertificateAcceptor {
    inner: RustlsAcceptor<DefaultAcceptor>,
}

impl ClientCertificateAcceptor {
    pub fn new(config: RustlsConfig) -> Self {
        Self {
            inner: RustlsAcceptor::new(config),
        }
    }
}

type TlsStream<S> = <RustlsAcceptor<DefaultAcceptor> as Accept<TcpStream, S>>::Stream;

type Accepted<S> = (
    TlsStream<S>,
    axum::middleware::AddExtension<S, ClientCertificate>,
);

impl<S> Accept<TcpStream, S> for ClientCertificateAcceptor
where
    S: Send + 'static,
{
    type Stream = TlsStream<S>;
    type Service = axum::middleware::AddExtension<S, ClientCertificate>;
    type Future = Pin<Box<dyn Future<Output = io::Result<Accepted<S>>> + Send>>;

    fn accept(&self, stream: TcpStream, service: S) -> Self::Future {
        let inner = self.inner.clone();
        Box::pin(async move {
            if !https_redirect::is_tls(&stream).await? {
                https_redirect::serve(stream)
                    .await
                    .map_err(io::Error::other)?;
                return Err(io::Error::other("plain http redirected to https"));
            }
            let (stream, service) = inner.accept(stream, service).await?;
            let leaf = stream
                .get_ref()
                .1
                .peer_certificates()
                .and_then(<[_]>::first)
                .map(|certificate| Arc::new(certificate.clone().into_owned()));
            Ok((stream, Extension(ClientCertificate(leaf)).layer(service)))
        })
    }
}
