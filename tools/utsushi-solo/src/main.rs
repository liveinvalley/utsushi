//! `utsushi-solo` (P1 instruction 5.4): one process, run as the signed-in
//! user, that captures its own session and serves it to VNC clients. Throw-away
//! code: P2 splits it into the service and the helper. Runs only on Windows;
//! elsewhere it is a stub, so that the workspace still builds and the
//! platform-free parts are tested on Linux.

#![forbid(unsafe_code)]

#[cfg_attr(not(windows), allow(dead_code))]
mod args;
#[cfg_attr(not(windows), allow(dead_code))]
mod keyboard;
#[cfg(windows)]
mod run;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    run::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("utsushi-solo runs only on Windows");
    std::process::exit(1);
}
