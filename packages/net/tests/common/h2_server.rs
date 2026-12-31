use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use bytes::Bytes;
use h2::RecvStream;
use h2::server::SendResponse;
use http::{Request, Response};
use openssl::ssl::{Ssl, SslAcceptor};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, sink};
use tokio::net::TcpListener;
use tokio_openssl::SslStream;

pub type Work = Pin<Box<dyn Future<Output = ()> + Send>>;
pub type Handler = Arc<dyn Fn(Request<RecvStream>, SendResponse<Bytes>) -> Work + Send + Sync>;

pub struct H2Server {
    pub address: SocketAddr,
    connections: Arc<AtomicUsize>,
}

impl H2Server {
    pub fn start(acceptor: Option<SslAcceptor>, handler: Handler) -> Self {
        Self::build(acceptor, None, handler)
    }

    pub fn with_one_stream_at_a_time(handler: Handler) -> Self {
        Self::build(None, Some(1), handler)
    }

    fn build(acceptor: Option<SslAcceptor>, most_streams: Option<u32>, handler: Handler) -> Self {
        let (tell, address) = mpsc::channel();
        let connections = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&connections);
        thread::spawn(move || {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap()
                .block_on(async move {
                    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                    tell.send(listener.local_addr().unwrap()).unwrap();
                    while let Ok((stream, _)) = listener.accept().await {
                        counted.fetch_add(1, Ordering::SeqCst);
                        let handler = Arc::clone(&handler);
                        match &acceptor {
                            None => {
                                tokio::spawn(serve(stream, most_streams, handler));
                            }
                            Some(acceptor) => {
                                let ssl = Ssl::new(acceptor.context()).unwrap();
                                tokio::spawn(async move {
                                    let mut stream = SslStream::new(ssl, stream).unwrap();
                                    if Pin::new(&mut stream).accept().await.is_ok() {
                                        serve(stream, most_streams, handler).await;
                                    } else {
                                        let refused = stream.get_mut();
                                        let _ = refused.shutdown().await;
                                        let _ = tokio::io::copy(refused, &mut sink()).await;
                                    }
                                });
                            }
                        }
                    }
                });
        });
        Self {
            address: address.recv().unwrap(),
            connections,
        }
    }

    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    pub fn tls_url(&self, path: &str) -> String {
        format!("https://localhost:{}{path}", self.address.port())
    }
}

async fn serve(
    stream: impl AsyncRead + AsyncWrite + Unpin,
    most_streams: Option<u32>,
    handler: Handler,
) {
    let mut builder = h2::server::Builder::new();
    if let Some(most_streams) = most_streams {
        builder.max_concurrent_streams(most_streams);
    }
    let Ok(mut connection) = builder.handshake(stream).await else {
        return;
    };
    while let Some(Ok((request, respond))) = connection.accept().await {
        tokio::spawn(handler(request, respond));
    }
}

pub async fn read_all(body: &mut RecvStream) -> Option<Vec<u8>> {
    let mut all = Vec::new();
    while let Some(bytes) = body.data().await {
        let bytes = bytes.ok()?;
        let _ = body.flow_control().release_capacity(bytes.len());
        all.extend_from_slice(&bytes);
    }
    Some(all)
}

pub fn echo() -> Handler {
    Arc::new(|request, mut respond| {
        Box::pin(async move {
            let (parts, mut body) = request.into_parts();
            let Some(sent) = read_all(&mut body).await else {
                return;
            };
            let mut text = format!("{} {}\n", parts.method, parts.uri);
            for (name, value) in &parts.headers {
                text.push_str(&format!("{name}: {}\n", value.to_str().unwrap()));
            }
            text.push('\n');
            text.push_str(&String::from_utf8_lossy(&sent));
            let answer = Response::builder()
                .header("Set-Cookie", "a=1")
                .header("Set-Cookie", "b=2")
                .body(())
                .unwrap();
            let mut stream = respond.send_response(answer, false).unwrap();
            stream.send_data(Bytes::from(text), true).unwrap();
        })
    })
}
