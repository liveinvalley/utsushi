//! The command line (P1 instruction 5.4).

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

pub const USAGE: &str = "\
usage: utsushi-solo --password-file <path> [--bind <addr:port>] [--output <n>]
                    [--name <s>] [--max-clients <n>] [--trusted-source <ip>]...
                    [--log-keys] [--log <path>]

  --bind            address to listen on (default 127.0.0.1:5900)
  --password-file   file holding the VNC password (first 8 bytes count)
  --output          output number in DXGI order (default: the primary output)
  --name            desktop name sent to clients (default utsushi)
  --max-clients     connections at once (default 8)
  --trusted-source  address whose failed logins are never delayed (repeatable)
  --log-keys        log every key event: the log then contains typed text
  --log             also write the log to this file

The log level comes from UTSUSHI_LOG (error, warn, info, debug, trace;
default info).";

pub const DEFAULT_BIND: &str = "127.0.0.1:5900";

/// `utsushi::net::DEFAULT_MAX_CLIENTS`, which this file cannot name on Linux
/// (`utsushi` is a Windows-only dependency here); a test on Windows checks it.
pub const DEFAULT_MAX_CLIENTS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub bind: SocketAddr,
    pub password_file: PathBuf,
    pub output: Option<u32>,
    pub name: String,
    pub max_clients: usize,
    pub trusted_sources: Vec<IpAddr>,
    pub log_keys: bool,
    pub log: Option<PathBuf>,
}

/// Parses the arguments after the program name. `Err` carries the message to
/// print; `Ok(None)` means `--help`.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Options>, String> {
    let mut bind = DEFAULT_BIND.parse().expect("valid default");
    let mut password_file = None;
    let mut output = None;
    let mut name = "utsushi".to_owned();
    let mut max_clients = DEFAULT_MAX_CLIENTS;
    let mut trusted_sources = Vec::new();
    let mut log_keys = false;
    let mut log = None;

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--bind" => bind = parse_value(&arg, &value()?)?,
            "--password-file" => password_file = Some(PathBuf::from(value()?)),
            "--output" => output = Some(parse_value(&arg, &value()?)?),
            "--name" => name = value()?,
            "--max-clients" => {
                max_clients = parse_value(&arg, &value()?)?;
                if max_clients == 0 {
                    return Err("--max-clients must be at least 1".into());
                }
            }
            "--trusted-source" => trusted_sources.push(parse_value(&arg, &value()?)?),
            "--log-keys" => log_keys = true,
            "--log" => log = Some(PathBuf::from(value()?)),
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    let password_file = password_file.ok_or("--password-file is required")?;
    Ok(Some(Options {
        bind,
        password_file,
        output,
        name,
        max_clients,
        trusted_sources,
        log_keys,
        log,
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

    #[test]
    fn defaults() {
        let o = parse(args(&["--password-file", "p.txt"])).unwrap().unwrap();
        assert_eq!(o.bind, "127.0.0.1:5900".parse().unwrap());
        assert_eq!(o.password_file, PathBuf::from("p.txt"));
        assert_eq!(o.output, None);
        assert_eq!(o.name, "utsushi");
        assert_eq!(o.max_clients, 8);
        assert!(o.trusted_sources.is_empty());
        assert!(!o.log_keys);
        assert_eq!(o.log, None);
    }

    #[test]
    fn every_option() {
        let o = parse(args(&[
            "--bind",
            "0.0.0.0:5901",
            "--password-file",
            "p",
            "--output",
            "1",
            "--name",
            "desk",
            "--max-clients",
            "3",
            "--trusted-source",
            "10.0.0.1",
            "--trusted-source",
            "::1",
            "--log-keys",
            "--log",
            "solo.log",
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(o.bind, "0.0.0.0:5901".parse().unwrap());
        assert_eq!(o.output, Some(1));
        assert_eq!(o.name, "desk");
        assert_eq!(o.max_clients, 3);
        assert_eq!(
            o.trusted_sources,
            vec![
                "10.0.0.1".parse::<IpAddr>().unwrap(),
                "::1".parse().unwrap()
            ]
        );
        assert!(o.log_keys);
        assert_eq!(o.log, Some(PathBuf::from("solo.log")));
    }

    #[test]
    fn errors() {
        assert!(parse(args(&[])).is_err(), "no password file");
        assert!(parse(args(&["--password-file"])).is_err());
        assert!(parse(args(&["--password-file", "p", "--bind", "nowhere"])).is_err());
        assert!(parse(args(&["--password-file", "p", "--max-clients", "0"])).is_err());
        assert!(parse(args(&["--password-file", "p", "--frobnicate"])).is_err());
        assert_eq!(parse(args(&["--help"])), Ok(None));
    }

    #[cfg(windows)]
    #[test]
    fn max_clients_default_matches_the_server() {
        assert_eq!(DEFAULT_MAX_CLIENTS, utsushi::net::DEFAULT_MAX_CLIENTS);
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
