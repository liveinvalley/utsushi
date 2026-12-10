//! CI check of P1 instruction 5.5: start `utsushi-solo` on the machine, connect
//! with the stage 4 test client over loopback, check that a frame arrives and
//! that pointer events move the cursor. Needs an interactive desktop (the
//! GitHub Windows runners have one). The log is written to `utsushi-solo-ci/`
//! in Cargo's temporary directory for tests (`CARGO_TARGET_TMPDIR`), which CI
//! keeps.

#![cfg(windows)]

#[allow(unused_imports)]
#[path = "../../../crates/utsushi/tests/support/mod.rs"]
mod support;

use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use support::PASSWORD;
use support::client::Client;

/// Kills the server when the test ends, whatever the outcome.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

fn log_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("utsushi-solo-ci");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn wait_for_listener(addr: SocketAddr, server: &mut Server) {
    // Capture waits up to 10 s for its first picture before the port opens.
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = server.0.try_wait().unwrap() {
            panic!("utsushi-solo exited early: {status}");
        }
        if tokio::net::TcpStream::connect(addr).await.is_ok() {
            return;
        }
        assert!(Instant::now() < deadline, "utsushi-solo did not listen");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_frame_arrives_and_the_pointer_moves() {
    let dir = log_dir();
    let password_file = dir.join("password.txt");
    std::fs::write(&password_file, [PASSWORD, b"\r\n"].concat()).unwrap();
    let addr = free_port();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_utsushi-solo"))
            .arg("--bind")
            .arg(addr.to_string())
            .arg("--password-file")
            .arg(&password_file)
            .arg("--log")
            .arg(dir.join("utsushi-solo.log"))
            .env("UTSUSHI_LOG", "debug")
            .spawn()
            .expect("start utsushi-solo"),
    );
    wait_for_listener(addr, &mut server).await;

    let mut client = Client::connect(addr, PASSWORD).await.expect("handshake");
    assert!(client.width > 0 && client.height > 0, "frame size");
    assert_eq!(client.name, b"utsushi");
    client.set_encodings(&[1, 0]).await;
    client.request(false).await;
    let info = client.read_update().await.expect("first update");
    assert!(info.raw > 0, "the first update has pixels");
    assert!(
        client.frame.iter().any(|&b| b != 0),
        "the picture is not all black"
    );
    eprintln!(
        "frame {}x{}, {} raw rectangles",
        client.width, client.height, info.raw
    );

    // The primary output (the default) has its top left corner at the
    // origin of the virtual desktop, so frame and screen coordinates agree.
    let (w, h) = (client.width as u16, client.height as u16);
    for (x, y) in [(w / 4, h / 4), (w / 2, h / 3), (w / 3, h / 2)] {
        client.pointer(x, y, 0).await;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let at = utsushi_helper::input::cursor_position();
            if at == Some((i32::from(x), i32::from(y))) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "pointer at {at:?}, expected ({x}, {y})"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}
