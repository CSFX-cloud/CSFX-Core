use axum::{
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Redirect, Response},
    Router,
};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use std::{io, time::Duration};
use tokio::{net::TcpStream, time::timeout};

const TLS_HANDSHAKE_RECORD: u8 = 0x16;
const READ_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn is_tls(stream: &TcpStream) -> io::Result<bool> {
    let mut first = [0u8; 1];
    let read = timeout(READ_TIMEOUT, stream.peek(&mut first)).await??;
    Ok(read == 1 && first[0] == TLS_HANDSHAKE_RECORD)
}

pub async fn serve(stream: TcpStream) -> Result<(), hyper::Error> {
    let service = TowerToHyperService::new(Router::new().fallback(redirect));
    http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(READ_TIMEOUT)
        .keep_alive(false)
        .serve_connection(TokioIo::new(stream), service)
        .await
}

async fn redirect(headers: HeaderMap, uri: Uri) -> Response {
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let path = uri
        .path_and_query()
        .map(|value| value.as_str())
        .filter(|value| value.starts_with('/'))
        .unwrap_or("/");
    Redirect::permanent(&format!("https://{host}{path}")).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn plain_http_is_redirected_with_host_path_and_query() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            assert!(!is_tls(&stream).await.unwrap());
            serve(stream).await.unwrap();
        });
        let mut client = TcpStream::connect(address).await.unwrap();
        client
            .write_all(b"POST /a?x=1 HTTP/1.1\r\nHost: node:8000\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
        let mut reply = String::new();
        client.read_to_string(&mut reply).await.unwrap();
        assert!(reply.starts_with("HTTP/1.1 308"));
        assert!(reply.contains("location: https://node:8000/a?x=1\r\n"));
    }
}
