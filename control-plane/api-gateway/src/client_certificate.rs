use axum::Extension;
use axum_server::{
    accept::{Accept, DefaultAcceptor},
    tls_rustls::{RustlsAcceptor, RustlsConfig},
};
use rustls::pki_types::CertificateDer;
use std::{future::Future, io, pin::Pin, sync::Arc};
use tokio::io::{AsyncRead, AsyncWrite};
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

type Accepted<I, S> = (
    <RustlsAcceptor<DefaultAcceptor> as Accept<I, S>>::Stream,
    axum::middleware::AddExtension<S, ClientCertificate>,
);

impl<I, S> Accept<I, S> for ClientCertificateAcceptor
where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    S: Send + 'static,
{
    type Stream = <RustlsAcceptor<DefaultAcceptor> as Accept<I, S>>::Stream;
    type Service = axum::middleware::AddExtension<S, ClientCertificate>;
    type Future = Pin<Box<dyn Future<Output = io::Result<Accepted<I, S>>> + Send>>;

    fn accept(&self, stream: I, service: S) -> Self::Future {
        let accepting = self.inner.accept(stream, service);
        Box::pin(async move {
            let (stream, service) = accepting.await?;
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
