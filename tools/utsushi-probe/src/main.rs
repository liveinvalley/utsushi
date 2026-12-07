//! P0 probe. Runs only on Windows; elsewhere it is a stub, so that the
//! workspace still builds. Usage: see `docs/p0/hardware-test-procedure.md`.

#[cfg(windows)]
mod probe;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    probe::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("utsushi-probe runs only on Windows");
    std::process::exit(1);
}
