//! `utsushi-helper`: started by the service in the console session (P2
//! instruction §3.2). Not meant to be started by hand.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    utsushi_helper::process::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("utsushi-helper runs only on Windows");
    std::process::exit(1);
}
