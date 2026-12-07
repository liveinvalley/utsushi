//! P0 probe. Runs only on Windows; elsewhere it is a stub, so that the
//! workspace still builds.

#[cfg(windows)]
mod probe;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    probe::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("utsushi-probe runs only on Windows");
    std::process::exit(1);
}
