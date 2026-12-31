//! X509Plain (ADR-022) over loopback TCP, with a client written from the RFB
//! protocol description and rustls.

mod support;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, RootCertStore, SupportedProtocolVersion};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use utsushi::net::{FrameHub, Security, ServerConfig, X509Plain};

use support::client::{Client, SERVER_FORMAT, TIMEOUT, read_exact, u32_at};
use support::source::Controller;
use support::{Input, RecordingSink, start};

const USERNAME: &[u8] = b"operator";
/// More than the 8 bytes that VNC Authentication counts.
const PASSWORD: &[u8] = b"a long password";
const HOST: &str = "utsushi.test";

struct Server {
    addr: SocketAddr,
    /// The certificate, which the client trusts.
    roots: RootCertStore,
    ctl: Controller,
    sink: Arc<RecordingSink>,
}

async fn server() -> Server {
    let made = rcgen::generate_simple_self_signed([HOST.to_owned()]).unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(made.cert.der().clone()).unwrap();
    let security = X509Plain::new(
        USERNAME.to_vec(),
        PASSWORD.to_vec(),
        made.cert.pem().as_bytes(),
        made.signing_key.serialize_pem().as_bytes(),
    )
    .unwrap();
    let config = ServerConfig::new(Security::X509Plain(security));
    let (ctl, source) = Controller::new(64, 48, 0x509);
    let (addr, sink) = start(config, FrameHub::spawn(source).unwrap()).await;
    Server {
        addr,
        roots,
        ctl,
        sink,
    }
}

/// Up to the server's last byte before TLS.
async fn open(addr: SocketAddr) -> TcpStream {
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.set_nodelay(true).unwrap();
    assert_eq!(read_exact(&mut s, 12).await.unwrap(), b"RFB 003.008\n");
    s.write_all(b"RFB 003.008\n").await.unwrap();
    assert_eq!(read_exact(&mut s, 2).await.unwrap(), [1, 19]);
    s.write_all(&[19]).await.unwrap();
    assert_eq!(read_exact(&mut s, 2).await.unwrap(), [0, 2]);
    s.write_all(&[0, 2]).await.unwrap();
    assert_eq!(
        read_exact(&mut s, 6).await.unwrap(),
        [0, 1, 0, 0, 1, 6],
        "only X509Plain"
    );
    s.write_all(&262u32.to_be_bytes()).await.unwrap();
    assert_eq!(read_exact(&mut s, 1).await.unwrap(), [1]);
    s
}

async fn tls(
    addr: SocketAddr,
    roots: RootCertStore,
    versions: &[&'static SupportedProtocolVersion],
) -> std::io::Result<TlsStream<TcpStream>> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(versions)
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
        .connect(ServerName::try_from(HOST).unwrap(), open(addr).await)
        .await
}

async fn trusted(server: &Server) -> TlsStream<TcpStream> {
    tls(server.addr, server.roots.clone(), rustls::ALL_VERSIONS)
        .await
        .unwrap()
}

fn credentials(username: &[u8], password: &[u8]) -> Vec<u8> {
    let mut m = (username.len() as u32).to_be_bytes().to_vec();
    m.extend((password.len() as u32).to_be_bytes());
    m.extend(username);
    m.extend(password);
    m
}

/// The connection ends, with nothing more from the server.
async fn assert_closed(stream: &mut (impl tokio::io::AsyncRead + Unpin)) {
    let mut rest = [0u8; 1];
    let end = timeout(TIMEOUT, stream.read(&mut rest)).await.unwrap();
    assert!(matches!(end, Ok(0) | Err(_)), "{end:?}: {rest:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_sees_and_operates_with_both_tls_versions() {
    let mut server = server().await;
    for version in rustls::ALL_VERSIONS {
        let mut stream = tls(server.addr, server.roots.clone(), &[version])
            .await
            .unwrap();
        let ours = stream.get_ref().1.protocol_version();
        assert_eq!(ours, Some(version.version));
        stream
            .write_all(&credentials(USERNAME, PASSWORD))
            .await
            .unwrap();
        assert_eq!(read_exact(&mut stream, 4).await.unwrap(), [0; 4]);
        stream.write_all(&[1]).await.unwrap();
        let mut c = Client::init(stream).await.expect("ServerInit");
        c.set_pixel_format(SERVER_FORMAT).await;
        c.set_encodings(&[1, 0]).await;
        c.request(false).await;
        c.read_update().await.expect("first update");
        c.check(&server.ctl.model);
        for _ in 0..20 {
            server.ctl.random_step();
            c.update_and_check(&server.ctl.model).await;
        }
        c.pointer(3, 4, 1).await;
        let deadline = Instant::now() + TIMEOUT;
        let moved = |i: &Input| matches!(i, Input::Pointer(_, 3, 4, 1));
        while !server.sink.events().iter().any(moved) {
            assert!(Instant::now() < deadline, "no pointer event");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

/// Everything a client can send without an answer arrives at once.
#[tokio::test(flavor = "multi_thread")]
async fn messages_right_behind_the_credentials_count() {
    let server = server().await;
    let mut stream = trusted(&server).await;
    let mut all = credentials(USERNAME, PASSWORD);
    all.push(1);
    all.extend([5, 0, 0, 7, 0, 8]); // PointerEvent
    stream.write_all(&all).await.unwrap();
    assert_eq!(read_exact(&mut stream, 4).await.unwrap(), [0; 4]);
    Client::init(stream).await.expect("ServerInit");
    let events = server.sink.wait_for(1).await;
    assert!(matches!(events[0], Input::Pointer(_, 7, 8, 0)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_password_is_refused_and_delays_the_next_answer() {
    let server = server().await;
    for password in [&b"a long passworD"[..], b"a long p"] {
        let mut stream = trusted(&server).await;
        let m = credentials(USERNAME, password);
        stream.write_all(&m).await.unwrap();
        let answer = read_exact(&mut stream, 8).await.unwrap();
        assert_eq!(answer[..4], [0, 0, 0, 1]);
        let reason = read_exact(&mut stream, u32_at(&answer, 4) as usize).await;
        assert_eq!(reason.unwrap(), b"authentication failed");
        assert_closed(&mut stream).await;
    }
    // Two failures: 2 s (D-1), for the right password too.
    let mut stream = trusted(&server).await;
    let start = Instant::now();
    let m = credentials(USERNAME, PASSWORD);
    stream.write_all(&m).await.unwrap();
    assert_eq!(read_exact(&mut stream, 4).await.unwrap(), [0; 4]);
    let waited = start.elapsed();
    assert!(waited > Duration::from_millis(1500), "{waited:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_other_security_type() {
    let server = server().await;
    // VNC Authentication, and VeNCrypt with Plain, which has no TLS.
    for choice in [&[2u8][..], &[19, 0, 2, 0, 0, 1, 0]] {
        let mut s = TcpStream::connect(server.addr).await.unwrap();
        s.write_all(b"RFB 003.008\n").await.unwrap();
        read_exact(&mut s, 14).await.unwrap();
        s.write_all(choice).await.unwrap();
        let mut rest = Vec::new();
        let _ = timeout(TIMEOUT, s.read_to_end(&mut rest)).await.unwrap();
        assert!(rest.is_empty(), "{choice:?}: {rest:?}");
    }
}

/// Clear text sent ahead must not count as if it had come through TLS.
#[tokio::test(flavor = "multi_thread")]
async fn clear_text_ahead_of_tls_is_refused() {
    let server = server().await;
    let mut s = TcpStream::connect(server.addr).await.unwrap();
    let mut all = b"RFB 003.008\n".to_vec();
    all.extend([19, 0, 2, 0, 0, 1, 6]);
    all.extend(credentials(USERNAME, PASSWORD));
    s.write_all(&all).await.unwrap();
    let mut got = Vec::new();
    let _ = timeout(TIMEOUT, s.read_to_end(&mut got)).await.unwrap();
    // The connection is closed; if the bytes have reached TLS, with its alert.
    let rest = got.get(23..).unwrap_or_default();
    assert!(rest.is_empty() || rest[0] == 21, "{rest:?}");
}

/// A client that refuses the certificate goes away; the next one is served.
#[tokio::test(flavor = "multi_thread")]
async fn a_client_that_does_not_trust_the_certificate() {
    let server = server().await;
    let nothing = RootCertStore::empty();
    assert!(
        tls(server.addr, nothing, rustls::ALL_VERSIONS)
            .await
            .is_err()
    );
    let mut stream = trusted(&server).await;
    let mut m = credentials(USERNAME, PASSWORD);
    m.push(0);
    stream.write_all(&m).await.unwrap();
    let start = Instant::now();
    assert_eq!(read_exact(&mut stream, 4).await.unwrap(), [0; 4]);
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "not a failed login"
    );
    Client::init(stream).await.expect("ServerInit");
}
