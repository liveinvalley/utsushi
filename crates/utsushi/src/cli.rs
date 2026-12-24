//! The command line of the service (P2 instruction §3.7). Platform-independent,
//! so that it is tested on Linux.

#![forbid(unsafe_code)]

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use crate::net::DEFAULT_MAX_CLIENTS;

pub const USAGE: &str = "\
usage: utsushi service --bind <addr:port> --password-file <path> --log <path>
                       [--name <s>] [--max-clients <n>] [--trusted-source <ip>]...

  --bind            address to listen on, for example 127.0.0.1:5900
  --password-file   file holding the VNC password (first 8 bytes count)
  --log             the log file
  --name            desktop name sent to clients (default utsushi)
  --max-clients     connections at once (default 8)
  --trusted-source  address whose failed logins are never delayed (repeatable)

Meant to be the binPath of a service created with sc.exe; it runs only under
the service control manager. utsushi-helper.exe is taken from the directory of
utsushi.exe. The log level comes from UTSUSHI_LOG (error, warn, info, debug,
trace; default info).";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub bind: SocketAddr,
    pub password_file: PathBuf,
    pub log: PathBuf,
    pub name: String,
    pub max_clients: usize,
    pub trusted_sources: Vec<IpAddr>,
}

/// Parses the arguments after the program name. `Err` carries the message to
/// print; `Ok(None)` means `--help`.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut args = args.into_iter();
    match args.next().as_deref() {
        Some("service") => {}
        Some("--help" | "-h") => return Ok(None),
        Some(other) => return Err(format!("unknown command: {other}")),
        None => return Err("a command is required".into()),
    }
    let mut bind = None;
    let mut password_file = None;
    let mut log = None;
    let mut name = "utsushi".to_owned();
    let mut max_clients = DEFAULT_MAX_CLIENTS;
    let mut trusted_sources = Vec::new();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--bind" => bind = Some(parse_value(&arg, &value()?)?),
            "--password-file" => password_file = Some(PathBuf::from(value()?)),
            "--log" => log = Some(PathBuf::from(value()?)),
            "--name" => name = value()?,
            "--max-clients" => {
                max_clients = parse_value(&arg, &value()?)?;
                if max_clients == 0 {
                    return Err("--max-clients must be at least 1".into());
                }
            }
            "--trusted-source" => trusted_sources.push(parse_value(&arg, &value()?)?),
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    Ok(Some(Options {
        bind: bind.ok_or("--bind is required")?,
        password_file: password_file.ok_or("--password-file is required")?,
        log: log.ok_or("--log is required")?,
        name,
        max_clients,
        trusted_sources,
    }))
}

fn parse_value<T: std::str::FromStr>(arg: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("{arg}: not a valid value: {value}"))
}

/// The password from the contents of the password file: one line; a UTF-8
/// byte-order mark and the line end are not part of it. `Err` if it is empty.
pub fn password(contents: &[u8]) -> Result<Vec<u8>, String> {
    let contents = contents.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(contents);
    let line = contents.split(|&b| b == b'\n').next().unwrap_or_default();
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    if line.is_empty() {
        return Err("the password file holds no password".into());
    }
    Ok(line.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    const REQUIRED: [&str; 7] = [
        "service",
        "--bind",
        "127.0.0.1:5900",
        "--password-file",
        "p.txt",
        "--log",
        "u.log",
    ];

    #[test]
    fn defaults() {
        let o = parse(args(&REQUIRED)).unwrap().unwrap();
        assert_eq!(o.bind, "127.0.0.1:5900".parse().unwrap());
        assert_eq!(o.password_file, PathBuf::from("p.txt"));
        assert_eq!(o.log, PathBuf::from("u.log"));
        assert_eq!(o.name, "utsushi");
        assert_eq!(o.max_clients, 8);
        assert!(o.trusted_sources.is_empty());
    }

    #[test]
    fn every_option() {
        let mut a = args(&REQUIRED);
        a.extend(args(&[
            "--name",
            "desk",
            "--max-clients",
            "3",
            "--trusted-source",
            "10.0.0.1",
            "--trusted-source",
            "::1",
        ]));
        let o = parse(a).unwrap().unwrap();
        assert_eq!(o.name, "desk");
        assert_eq!(o.max_clients, 3);
        assert_eq!(
            o.trusted_sources,
            vec![
                "10.0.0.1".parse::<IpAddr>().unwrap(),
                "::1".parse().unwrap()
            ]
        );
    }

    #[test]
    fn errors() {
        assert!(parse(args(&[])).is_err(), "no command");
        assert!(parse(args(&["serve"])).is_err());
        for skip in [1, 3, 5] {
            let mut a = args(&REQUIRED);
            a.drain(skip..skip + 2);
            assert!(parse(a).is_err(), "without {}", REQUIRED[skip]);
        }
        let with = |extra: &[&str]| {
            let mut a = args(&REQUIRED);
            a.extend(args(extra));
            parse(a)
        };
        assert!(with(&["--bind", "nowhere"]).is_err());
        assert!(with(&["--max-clients", "0"]).is_err());
        assert!(with(&["--frobnicate"]).is_err());
        assert!(with(&["--log-keys"]).is_err(), "not carried over (§3.6)");
        assert_eq!(parse(args(&["--help"])), Ok(None));
        assert_eq!(with(&["--help"]), Ok(None));
    }

    #[test]
    fn password_file_contents() {
        assert_eq!(password(b"secret\r\n").unwrap(), b"secret");
        assert_eq!(password(b"secret\n").unwrap(), b"secret");
        assert_eq!(password(b"\xEF\xBB\xBFsecret").unwrap(), b"secret");
        assert_eq!(password(b"pass word\nsecond line").unwrap(), b"pass word");
        assert!(password(b"").is_err());
        assert!(password(b"\r\n").is_err());
    }
}
