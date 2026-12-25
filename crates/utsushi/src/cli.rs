//! The command line of the service (P2 instruction §3.7). Platform-independent,
//! so that it is tested on Linux.

#![forbid(unsafe_code)]

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use crate::net::DEFAULT_MAX_CLIENTS;

pub const USAGE: &str = "\
usage: utsushi service --config <path> --log <path>
       utsushi service --bind <addr:port> --password-file <path> --log <path>
                       [--name <s>] [--max-clients <n>] [--trusted-source <ip>]...

  --config          configuration file: the listeners, and which session each
                    shows. Not together with the options below, but for --log
  --log             the log file

Without --config, one listener that shows the console:
  --bind            address to listen on, for example 127.0.0.1:5900
  --password-file   file holding the VNC password (first 8 bytes count)
  --name            desktop name sent to clients (default utsushi)
  --max-clients     connections at once (default 8)
  --trusted-source  address whose failed logins are never delayed (repeatable)

Meant to be the binPath of a service created with sc.exe; it runs only under
the service control manager. utsushi-helper.exe is taken from the directory of
utsushi.exe. The log level comes from UTSUSHI_LOG (error, warn, info, debug,
trace; default info).";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub listeners: Listeners,
    pub log: PathBuf,
}

/// Where the listeners come from. [`crate::config::listeners`] makes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listeners {
    /// `--config`.
    File(PathBuf),
    /// The options without `--config`.
    One(One),
}

/// The one listener of the command line. It shows the console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct One {
    pub bind: SocketAddr,
    pub password_file: PathBuf,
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
    let mut config = None;
    let mut log = None;
    // The first option that `--config` replaces.
    let mut replaced = None;
    let mut bind = None;
    let mut password_file = None;
    let mut name = "utsushi".to_owned();
    let mut max_clients = DEFAULT_MAX_CLIENTS;
    let mut trusted_sources = Vec::new();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--config" => config = Some(PathBuf::from(value()?)),
            "--log" => log = Some(PathBuf::from(value()?)),
            "--bind" => bind = Some(parse_value(&arg, &value()?)?),
            "--password-file" => password_file = Some(PathBuf::from(value()?)),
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
        if !matches!(arg.as_str(), "--config" | "--log") {
            replaced.get_or_insert(arg);
        }
    }
    let listeners = match (config, replaced) {
        (Some(_), Some(option)) => {
            return Err(format!(
                "--config cannot be given together with {option}: the configuration file says it for each listener"
            ));
        }
        (Some(path), None) => Listeners::File(path),
        (None, _) => Listeners::One(One {
            bind: bind.ok_or("--config or --bind is required")?,
            password_file: password_file.ok_or("--password-file is required")?,
            name,
            max_clients,
            trusted_sources,
        }),
    };
    Ok(Some(Options {
        listeners,
        log: log.ok_or("--log is required")?,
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

    /// The one listener of a command line without `--config`.
    fn one(options: Options) -> One {
        match options.listeners {
            Listeners::One(one) => one,
            Listeners::File(path) => panic!("{path:?}"),
        }
    }

    #[test]
    fn a_configuration_file() {
        for a in [
            ["service", "--config", "u.toml", "--log", "u.log"],
            ["service", "--log", "u.log", "--config", "u.toml"],
        ] {
            let o = parse(args(&a)).unwrap().unwrap();
            assert_eq!(o.listeners, Listeners::File("u.toml".into()));
            assert_eq!(o.log, PathBuf::from("u.log"));
        }
        let no_log = parse(args(&["service", "--config", "u.toml"]));
        assert_eq!(no_log.unwrap_err(), "--log is required");
        assert!(parse(args(&["service", "--log", "u.log", "--config"])).is_err());
    }

    #[test]
    fn a_configuration_file_replaces_the_other_options() {
        for (option, value) in [
            ("--bind", "127.0.0.1:5900"),
            ("--password-file", "p.txt"),
            // Also with the value that is the default.
            ("--name", "utsushi"),
            ("--max-clients", "8"),
            ("--trusted-source", "::1"),
        ] {
            for a in [
                [
                    "service", "--config", "u.toml", "--log", "u.log", option, value,
                ],
                [
                    "service", option, value, "--log", "u.log", "--config", "u.toml",
                ],
            ] {
                let message = parse(args(&a)).unwrap_err();
                let expected = format!("--config cannot be given together with {option}:");
                assert!(message.starts_with(&expected), "{message}");
            }
        }
    }

    #[test]
    fn defaults() {
        let o = parse(args(&REQUIRED)).unwrap().unwrap();
        assert_eq!(o.log, PathBuf::from("u.log"));
        let o = one(o);
        assert_eq!(o.bind, "127.0.0.1:5900".parse().unwrap());
        assert_eq!(o.password_file, PathBuf::from("p.txt"));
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
        let o = one(parse(a).unwrap().unwrap());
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
