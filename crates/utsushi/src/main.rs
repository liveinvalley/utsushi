//! `utsushi service …` (P2 instruction §3.7): the Windows service.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use utsushi::cli;

fn main() -> ExitCode {
    let options = match cli::parse(std::env::args().skip(1)) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{}", cli::USAGE);
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("utsushi: {message}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    run(options)
}

#[cfg(windows)]
fn run(options: cli::Options) -> ExitCode {
    utsushi::os::service::run(options)
}

#[cfg(not(windows))]
fn run(_: cli::Options) -> ExitCode {
    eprintln!("utsushi: the service runs only on Windows");
    ExitCode::FAILURE
}
