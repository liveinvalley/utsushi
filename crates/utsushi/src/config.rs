//! The configuration file of the service (P3 instruction §3.8, P3
//! specifications §3, P4 instruction §3.6); `docs/configuration.md` describes it
//! for its readers. Platform-independent, so that it is tested on Linux.
//!
//! A message names the listener and the key, or the line where the file is not
//! TOML, and nothing else of the file: no value, and nothing of the files it names.
//! The messages of the `toml` crate quote the file, so they are never passed on.

#![forbid(unsafe_code)]

mod keys;

use std::net::{IpAddr, SocketAddr};
use std::path::Path;

use toml::{Table, Value};
use utsushi_fb::scale::MAX_SCALE;
use utsushi_os::service::desk::Policy;
use utsushi_rfb::keys::{Millis, Override};
use utsushi_session::binding::Rebind;
use utsushi_session::folded::Folded;
use utsushi_session::select::Selector;

use crate::cli;
use crate::net::{DEFAULT_MAX_CLIENTS, Security, X509Plain};
use crate::rights::{self, Kind, Unread};

pub use utsushi_os::service::monitor::Monitor;

/// The interval of `keysym_toggle_debounce_ms` if the file does not say.
/// Guacamole's own repeats have less than 1 ms between a release and the next
/// press, a fast double press by hand has more than 100 ms (measured).
pub const DEFAULT_DEBOUNCE: Millis = 50;

/// What a client may ask for with the shared flag of its `ClientInit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedFlag {
    /// The flag does not count.
    AlwaysShared,
    /// A client that asks for exclusive access closes the others of its listener.
    Honor,
    /// Such a client is refused while others are connected.
    RefuseExclusive,
}

/// One `[[listener]]`. No `Debug`, since it holds the password.
#[derive(Clone)]
pub struct Listener {
    /// Also the desktop name that clients see.
    pub name: String,
    pub bind: SocketAddr,
    /// `security` and the keys that go with it. Never logged.
    pub security: Security,
    pub select: Vec<Selector>,
    pub rebind: Rebind,
    pub monitor: Monitor,
    /// From 1 to 16; above 1 only if `view_only`.
    pub scale: u32,
    /// `update`, in milliseconds. `None`: on every change.
    pub interval: Option<u32>,
    pub max_clients: usize,
    pub trusted_sources: Vec<IpAddr>,
    pub view_only: bool,
    pub input: Policy,
    pub shared_flag: SharedFlag,
    /// Meets `table_ok` of `utsushi_rfb::keys`.
    pub keysym_overrides: Vec<Override>,
    /// For the entries with `repeat = false`.
    pub debounce: Millis,
}

/// Reads a file of the given kind, or says why not. [`rights::read`] for the
/// service: it refuses a file that others than SYSTEM and Administrators can
/// change, or read where that matters (design §13).
trait Read: Fn(&Path, Kind) -> Result<Vec<u8>, Unread> {}

impl<F: Fn(&Path, Kind) -> Result<Vec<u8>, Unread>> Read for F {}

/// Reads the configuration file and the files it names. `Err` carries
/// the message to print; the service then does not start.
pub fn load(path: &Path) -> Result<Vec<Listener>, String> {
    load_with(path, rights::read)
}

fn load_with(path: &Path, read: impl Read) -> Result<Vec<Listener>, String> {
    let bytes = read(path, Kind::Config).map_err(|e| match e {
        Unread::Io(e) => format!("the configuration file cannot be read: {}", e.kind()),
        Unread::TooOpen(open) => format!("the configuration file: {open}"),
    })?;
    let text = str::from_utf8(&bytes).map_err(|_| "the configuration file is not UTF-8")?;
    parse(text, read)
}

/// The listeners of a command line.
pub fn listeners(from: &cli::Listeners) -> Result<Vec<Listener>, String> {
    listeners_with(from, rights::read)
}

fn listeners_with(from: &cli::Listeners, read: impl Read) -> Result<Vec<Listener>, String> {
    let one = match from {
        cli::Listeners::File(path) => return load_with(path, read),
        cli::Listeners::One(one) => one,
    };
    // The path is of the command line, and not of a file.
    let named = one.password_file.display();
    let contents = read(&one.password_file, Kind::Secret).map_err(|e| match e {
        Unread::Io(e) => format!("cannot read the password file {named}: {e}"),
        Unread::TooOpen(open) => format!("the password file {named}: {open}"),
    })?;
    Ok(vec![Listener {
        name: one.name.clone(),
        bind: one.bind,
        security: Security::Vnc {
            password: cli::password(&contents)?,
        },
        select: vec![Selector::Console],
        rebind: Rebind::Follow,
        monitor: Monitor::All,
        scale: 1,
        interval: None,
        max_clients: one.max_clients,
        trusted_sources: one.trusted_sources.clone(),
        view_only: false,
        input: Policy::Shared,
        shared_flag: SharedFlag::AlwaysShared,
        keysym_overrides: Vec::new(),
        debounce: DEFAULT_DEBOUNCE,
    }])
}

/// What to warn of, for each listener by its name.
pub fn warnings(listeners: &[Listener]) -> Vec<String> {
    let mut warnings = Vec::new();
    for l in listeners {
        for (selector, _, who) in TRUSTED {
            if l.select.contains(&selector) {
                warnings.push(format!(
                    "listener {:?}: {:?} is in select: {who} can bring the clients of this listener to a session of their own (docs/configuration.md)",
                    l.name,
                    selector_text(&selector)
                ));
            }
        }
        // The rest is about VNC Authentication: X509Plain counts the whole password,
        // and encrypts.
        let Security::Vnc { password } = &l.security else {
            continue;
        };
        if password.len() < 8 {
            warnings.push(format!(
                "listener {:?}: the password is shorter than 8 bytes: it can be found by trying (design §13)",
                l.name
            ));
        }
        if password.len() > 8 {
            warnings.push(format!(
                "listener {:?}: the password is longer than 8 bytes; VNC authentication uses only the first 8",
                l.name
            ));
        }
        if !l.bind.ip().is_loopback() {
            warnings.push(format!(
                "listener {:?}: listening on a non-loopback address: VNC traffic, including keystrokes, is not encrypted (design §13); security = \"x509plain\" encrypts it",
                l.name
            ));
        }
    }
    warnings
}

/// [`load`] from the text of the file. `read` reads a file that it names.
fn parse(text: &str, read: impl Read) -> Result<Vec<Listener>, String> {
    let file: Table = text
        .parse()
        .map_err(|e: toml::de::Error| syntax_error(text, e.span().map_or(0, |s| s.start)))?;
    if let Some(key) = file.keys().find(|key| *key != "listener") {
        return Err(format!("{key:?}: unknown key outside a listener"));
    }
    let tables = match file.get("listener") {
        Some(Value::Array(tables)) if !tables.is_empty() => tables,
        Some(Value::Array(_)) | None => return Err("there is no [[listener]]".into()),
        Some(_) => return Err("listener: must be written [[listener]]".into()),
    };
    let mut listeners: Vec<Listener> = Vec::new();
    for (i, table) in tables.iter().enumerate() {
        let Value::Table(table) = table else {
            return Err("listener: must be written [[listener]]".into());
        };
        let listener = parse_listener(table, &read)
            .and_then(|new| match listeners.iter().find_map(|l| clash(l, &new)) {
                Some(key) => Err(format!("{key}: the same as another listener's")),
                None => Ok(new),
            })
            .map_err(|message| match table.get("name") {
                Some(Value::String(name)) if !name.is_empty() => {
                    format!("listener {name:?}: {message}")
                }
                _ => format!("listener {}: {message}", i + 1),
            })?;
        listeners.push(listener);
    }
    Ok(listeners)
}

/// Says where the text stops being TOML: the line, and the last
/// `[[listener]]` up to it.
fn syntax_error(text: &str, at: usize) -> String {
    let line = 1 + text.bytes().take(at).filter(|b| *b == b'\n').count();
    let listeners = text
        .lines()
        .take(line)
        .filter(|l| l.trim_start().starts_with("[[listener]]"))
        .count();
    match listeners {
        0 => format!("not valid TOML in line {line}, before the first listener"),
        n => format!("listener {n}: not valid TOML in line {line}"),
    }
}

/// The key that two listeners must not share, if they do.
fn clash(a: &Listener, b: &Listener) -> Option<&'static str> {
    if a.name == b.name {
        Some("name")
    } else if a.bind == b.bind {
        Some("bind")
    } else {
        None
    }
}

/// The selectors that follow whoever connects by RDP, each with the key that
/// must declare the trust in them, and who they are (ADR-023).
const TRUSTED: [(Selector, &str, &str); 2] = [
    (
        Selector::RdpActive,
        "trust_all_rdp_users",
        "every user who can sign in by RDP",
    ),
    (
        Selector::RdpSignin,
        "trust_all_rdp_clients",
        "everyone who can connect by RDP, without an account too,",
    ),
];

/// As the file writes it. Only for the selectors of [`TRUSTED`].
fn selector_text(selector: &Selector) -> &'static str {
    match selector {
        Selector::RdpActive => "rdp:active",
        Selector::RdpSignin => "rdp:signin",
        _ => "",
    }
}

const KEYS: [&str; 22] = [
    "name",
    "bind",
    "security",
    "username",
    "certificate_file",
    "private_key_file",
    "password_file",
    "select",
    "trust_all_rdp_users",
    "trust_all_rdp_clients",
    "rebind",
    "monitor",
    "scale",
    "update",
    "max_clients",
    "trusted_sources",
    "view_only",
    "input",
    "shared_flag",
    "keyboard",
    "keysym_toggle_debounce_ms",
    "keysym_overrides",
];

/// `Err`: the key, and what is wrong with it.
fn parse_listener(table: &Table, read: impl Read) -> Result<Listener, String> {
    if let Some(key) = table.keys().find(|key| !KEYS.contains(&key.as_str())) {
        return Err(format!("{key:?}: unknown key"));
    }
    let name = required_string(table, "name")?;
    if name.is_empty() {
        return Err("name: must not be empty".into());
    }
    let bind = required_string(table, "bind")?
        .parse()
        .map_err(|_| "bind: must be an address and a port")?;
    let security = parse_security(table, read)?;
    let select = match table.get("select") {
        None => vec![Selector::Console],
        Some(value) => strings(value)
            .and_then(|list| list.into_iter().map(parse_selector).collect())
            .filter(|list: &Vec<Selector>| !list.is_empty())
            .ok_or("select: must be a list of one or more selectors")?,
    };
    for (selector, key, who) in TRUSTED {
        let trusted = match table.get(key) {
            None => false,
            Some(value) => value
                .as_bool()
                .ok_or_else(|| format!("{key}: must be true or false"))?,
        };
        let text = selector_text(&selector);
        match (select.contains(&selector), trusted) {
            (true, false) => {
                return Err(format!(
                    "select: {text:?} needs {key} = true: {who} can bring the clients of this listener to a session of their own (docs/configuration.md)"
                ));
            }
            // Not ignored: whoever reads the file would take the listener for one that follows them.
            (false, true) => return Err(format!("{key}: only with {text:?} in select")),
            _ => {}
        }
    }
    let rebind = match table.get("rebind").map(Value::as_str) {
        None | Some(Some("follow")) => Rebind::Follow,
        Some(Some("on_connect")) => Rebind::OnConnect,
        Some(_) => return Err("rebind: must be \"follow\" or \"on_connect\"".into()),
    };
    let monitor = match table.get("monitor") {
        None => Some(Monitor::All),
        Some(Value::String(s)) if s == "all" => Some(Monitor::All),
        Some(Value::String(s)) if s == "primary" => Some(Monitor::Primary),
        Some(Value::Integer(n)) => usize::try_from(*n).ok().map(Monitor::Index),
        Some(_) => None,
    }
    .ok_or("monitor: must be \"all\", \"primary\" or an integer of at least 0")?;
    let max_clients = match table.get("max_clients") {
        None => Some(DEFAULT_MAX_CLIENTS),
        Some(value) => value
            .as_integer()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n >= 1),
    }
    .ok_or("max_clients: must be an integer of at least 1")?;
    let trusted_sources = match table.get("trusted_sources") {
        None => Vec::new(),
        Some(value) => strings(value)
            .and_then(|list| list.into_iter().map(|s| s.parse().ok()).collect())
            .ok_or("trusted_sources: must be a list of IP addresses")?,
    };
    let view_only = match table.get("view_only") {
        None => false,
        Some(value) => value.as_bool().ok_or("view_only: must be true or false")?,
    };
    let scale = match table.get("scale") {
        None => Some(1),
        Some(value) => value
            .as_integer()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (1..=MAX_SCALE).contains(n)),
    }
    .ok_or("scale: must be an integer from 1 to 16")?;
    if scale > 1 && !view_only {
        // So no place of a pointer is ever scaled back.
        return Err("scale: above 1 only with view_only = true".into());
    }
    let interval = match table.get("update") {
        None => Some(None),
        Some(value) => parse_update(value),
    }
    .ok_or(
        "update: must be { mode = \"on_change\" } or { mode = \"interval\", ms = N }, with N from 100 to 60000",
    )?;
    let input = match table.get("input").map(Value::as_str) {
        None | Some(Some("shared")) => Policy::Shared,
        Some(Some("exclusive")) => Policy::Exclusive,
        Some(Some("first")) => Policy::First,
        Some(_) => return Err("input: must be \"shared\", \"exclusive\" or \"first\"".into()),
    };
    let shared_flag = match table.get("shared_flag").map(Value::as_str) {
        None | Some(Some("always_shared")) => SharedFlag::AlwaysShared,
        Some(Some("honor")) => SharedFlag::Honor,
        Some(Some("refuse_exclusive")) => SharedFlag::RefuseExclusive,
        Some(_) => {
            return Err(
                "shared_flag: must be \"always_shared\", \"honor\" or \"refuse_exclusive\"".into(),
            );
        }
    };
    // There are no fixed layouts (ADR-009), so nothing to keep.
    if !matches!(
        table.get("keyboard").map(Value::as_str),
        None | Some(Some("auto"))
    ) {
        return Err("keyboard: must be \"auto\"".into());
    }
    let debounce = match table.get("keysym_toggle_debounce_ms") {
        None => Some(DEFAULT_DEBOUNCE),
        Some(value) => value.as_integer().and_then(|n| Millis::try_from(n).ok()),
    }
    .ok_or("keysym_toggle_debounce_ms: must be an integer of at least 0")?;
    let keysym_overrides = match table.get("keysym_overrides") {
        None => Vec::new(),
        Some(value) => keys::parse_overrides(value)
            .map_err(|message| format!("keysym_overrides: {message}"))?,
    };
    Ok(Listener {
        name: name.into(),
        bind,
        security,
        select,
        rebind,
        monitor,
        scale,
        interval,
        max_clients,
        trusted_sources,
        view_only,
        input,
        shared_flag,
        keysym_overrides,
        debounce,
    })
}

/// The interval of `update`, if it has one. The outer `None`: not valid.
fn parse_update(value: &Value) -> Option<Option<u32>> {
    let table = value.as_table()?;
    match (table.get("mode")?.as_str()?, table.get("ms"), table.len()) {
        ("on_change", None, 1) => Some(None),
        ("interval", Some(ms), 2) => {
            let ms = u32::try_from(ms.as_integer()?).ok()?;
            (100..=60_000).contains(&ms).then_some(Some(ms))
        }
        _ => None,
    }
}

/// `security`, and the keys that depend on it.
fn parse_security(table: &Table, read: impl Read) -> Result<Security, String> {
    let file = |key: &str, kind: Kind| {
        read(Path::new(required_string(table, key)?), kind).map_err(|e| match e {
            Unread::Io(e) => format!("{key}: cannot be read: {}", e.kind()),
            Unread::TooOpen(open) => format!("{key}: {open}"),
        })
    };
    let password = || {
        cli::password(&file("password_file", Kind::Secret)?)
            .map_err(|message| format!("password_file: {message}"))
    };
    match table.get("security").map(Value::as_str) {
        None | Some(Some("vnc")) => {
            // Not ignored: whoever writes them expects encryption.
            for key in ["username", "certificate_file", "private_key_file"] {
                if table.contains_key(key) {
                    return Err(format!("{key}: only with security = \"x509plain\""));
                }
            }
            Ok(Security::Vnc {
                password: password()?,
            })
        }
        Some(Some("x509plain")) => X509Plain::new(
            required_string(table, "username")?.into(),
            password()?,
            // Public, so anybody may read it. Who can replace it can only make the
            // clients refuse the listener.
            &file("certificate_file", Kind::Public)?,
            &file("private_key_file", Kind::Secret)?,
        )
        .map(Security::X509Plain),
        Some(_) => Err("security: must be \"vnc\" or \"x509plain\"".into()),
    }
}

fn required_string<'a>(table: &'a Table, key: &str) -> Result<&'a str, String> {
    match table.get(key) {
        Some(Value::String(s)) => Ok(s),
        Some(_) => Err(format!("{key}: must be a string")),
        None => Err(format!("{key}: is required")),
    }
}

/// `None` if the value is not an array of strings.
fn strings(value: &Value) -> Option<Vec<&str>> {
    value.as_array()?.iter().map(Value::as_str).collect()
}

/// The grammar of P3 specifications §3.1.
fn parse_selector(text: &str) -> Option<Selector> {
    match text {
        "console" => return Some(Selector::Console),
        "rdp:active" => return Some(Selector::RdpActive),
        "rdp:signin" => return Some(Selector::RdpSignin),
        _ => {}
    }
    if let Some(user) = text.strip_prefix("rdp:user=") {
        let (domain, name) = match user.split_once('\\') {
            Some((domain, name)) => (Some(domain), name),
            None => (None, user),
        };
        // Spaces inside a name are part of it; around it they are a mistake.
        let valid = |part: &str| !part.is_empty() && part.trim() == part;
        return (domain.is_none_or(valid) && valid(name)).then(|| Selector::RdpUser {
            domain: domain.map(Folded::new),
            name: Folded::new(name),
        });
    }
    let id = text.strip_prefix("session=")?;
    // `parse` alone would take a sign.
    if !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let id = id.parse().ok()?;
    (id != 0 && id != u32::MAX).then_some(Selector::Session(id))
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    const REQUIRED: &str =
        "name = \"operate\"\nbind = \"127.0.0.1:5900\"\npassword_file = 'good.pw'\n";

    /// A certificate and its key, new with every call.
    fn certificate() -> (String, String) {
        let made = rcgen::generate_simple_self_signed(["utsushi.test".to_owned()]).unwrap();
        (made.cert.pem(), made.signing_key.serialize_pem())
    }

    /// Fake files. The key is not that of the certificate, since each call makes
    /// new ones.
    fn read(path: &Path, _: Kind) -> Result<Vec<u8>, Unread> {
        match path.to_str() {
            Some("good.pw") => Ok(b"secret\r\n".to_vec()),
            Some("empty.pw") => Ok(b"\r\nhidden".to_vec()),
            Some("long.pw") => Ok(vec![b'x'; 1025]),
            Some("server.pem") => Ok(certificate().0.into_bytes()),
            Some("server.key") => Ok(certificate().1.into_bytes()),
            _ => Err(Unread::Io(io::ErrorKind::NotFound.into())),
        }
    }

    /// Without the check: the folder of a test belongs to whoever runs it.
    fn unchecked(path: &Path, _: Kind) -> Result<Vec<u8>, Unread> {
        Ok(std::fs::read(path)?)
    }

    fn listeners(text: &str) -> Vec<Listener> {
        parse(text, read).unwrap_or_else(|message| panic!("{message}"))
    }

    /// One listener with the required keys and `extra`.
    fn listener(extra: &str) -> Listener {
        listeners(&format!("[[listener]]\n{REQUIRED}{extra}")).remove(0)
    }

    fn vnc_password(l: &Listener) -> &[u8] {
        match &l.security {
            Security::Vnc { password } => password,
            Security::X509Plain(_) => panic!("X509Plain"),
        }
    }

    fn error(text: &str) -> String {
        match parse(text, read) {
            Ok(_) => panic!("accepted: {text}"),
            Err(message) => message,
        }
    }

    fn user(domain: Option<&str>, name: &str) -> Selector {
        Selector::RdpUser {
            domain: domain.map(Folded::new),
            name: Folded::new(name),
        }
    }

    #[test]
    fn required_keys_and_defaults() {
        let l = listener("");
        assert_eq!(l.name, "operate");
        assert_eq!(l.bind, "127.0.0.1:5900".parse().unwrap());
        assert_eq!(vnc_password(&l), b"secret");
        assert_eq!(l.select, [Selector::Console]);
        assert_eq!(l.rebind, Rebind::Follow);
        assert_eq!(l.monitor, Monitor::All);
        assert_eq!((l.scale, l.interval), (1, None));
        assert_eq!(l.max_clients, 8);
        assert!(l.trusted_sources.is_empty());
        assert!(!l.view_only);
        assert_eq!(l.input, Policy::Shared);
        assert_eq!(l.shared_flag, SharedFlag::AlwaysShared);
        assert!(l.keysym_overrides.is_empty());
        assert_eq!(l.debounce, 50);
    }

    #[test]
    fn each_optional_key() {
        let l = listener(r#"select = ["rdp:user=alice", "console"]"#);
        assert_eq!(l.select, [user(None, "alice"), Selector::Console]);
        assert_eq!(listener("rebind = 'follow'").rebind, Rebind::Follow);
        assert_eq!(listener("rebind = 'on_connect'").rebind, Rebind::OnConnect);
        assert_eq!(listener("monitor = 'all'").monitor, Monitor::All);
        assert_eq!(listener("monitor = 'primary'").monitor, Monitor::Primary);
        assert_eq!(listener("monitor = 0").monitor, Monitor::Index(0));
        assert_eq!(listener("monitor = 2").monitor, Monitor::Index(2));
        assert_eq!(listener("scale = 1").scale, 1);
        assert_eq!(listener("scale = 16\nview_only = true").scale, 16);
        assert_eq!(listener("update = { mode = 'on_change' }").interval, None);
        for ms in [100, 60_000] {
            let l = listener(&format!("update = {{ mode = 'interval', ms = {ms} }}"));
            assert_eq!(l.interval, Some(ms));
        }
        assert_eq!(listener("max_clients = 1").max_clients, 1);
        let l = listener("trusted_sources = ['192.0.2.10', '::1']");
        let expected: [IpAddr; 2] = ["192.0.2.10".parse().unwrap(), "::1".parse().unwrap()];
        assert_eq!(l.trusted_sources, expected);
        assert!(listener("trusted_sources = []").trusted_sources.is_empty());
        assert!(listener("view_only = true").view_only);
        assert_eq!(listener("input = 'shared'").input, Policy::Shared);
        assert_eq!(listener("input = 'exclusive'").input, Policy::Exclusive);
        assert_eq!(listener("input = 'first'").input, Policy::First);
        for (value, flag) in [
            ("always_shared", SharedFlag::AlwaysShared),
            ("honor", SharedFlag::Honor),
            ("refuse_exclusive", SharedFlag::RefuseExclusive),
        ] {
            let l = listener(&format!("shared_flag = '{value}'"));
            assert_eq!(l.shared_flag, flag);
        }
        listener("keyboard = 'auto'");
        assert_eq!(listener("keysym_toggle_debounce_ms = 0").debounce, 0);
        let l = listener("[listener.keysym_overrides]\nMuhenkan = 'VK_NONCONVERT'");
        assert_eq!(l.keysym_overrides.len(), 1);
    }

    #[test]
    fn selectors_that_follow_anyone_need_the_declaration() {
        let both = "trust_all_rdp_users = true\ntrust_all_rdp_clients = true\n";
        let l = listener(&format!(
            "select = ['rdp:active', 'rdp:signin', 'console']\n{both}"
        ));
        assert_eq!(
            l.select,
            [Selector::RdpActive, Selector::RdpSignin, Selector::Console]
        );
        let w = warnings(&[l]);
        // And one for the password of the tests, which is short.
        assert_eq!(w.len(), 3, "{w:?}");
        assert!(w[0].starts_with(r#"listener "operate": "rdp:active" is in select"#));
        assert!(w[1].starts_with(r#"listener "operate": "rdp:signin" is in select"#));
        let w = warnings(&[listener("select = ['rdp:user=alice', 'console']")]);
        assert!(!w.iter().any(|w| w.contains("select")), "{w:?}");
        listener("trust_all_rdp_users = false\ntrust_all_rdp_clients = false");

        let of = |extra: &str| error(&format!("[[listener]]\n{REQUIRED}{extra}"));
        for (selector, key, other) in [
            ("rdp:active", "trust_all_rdp_users", "trust_all_rdp_clients"),
            ("rdp:signin", "trust_all_rdp_clients", "trust_all_rdp_users"),
        ] {
            let needs = format!(r#"listener "operate": select: "{selector}" needs {key} = true"#);
            let select = format!("select = ['{selector}', 'console']\n");
            assert!(of(&select).starts_with(&needs));
            assert!(of(&format!("{select}{key} = false")).starts_with(&needs));
            // The declaration of one does not count for the other.
            let message = of(&format!("{select}{other} = true"));
            let only = format!(r#"listener "operate": {other}: only with"#);
            assert!(message.starts_with(&needs) || message.starts_with(&only));
            assert!(of(&format!("{key} = true")).starts_with(&format!(
                r#"listener "operate": {key}: only with "{selector}" in select"#
            )));
            assert_eq!(
                of(&format!("{select}{key} = 'yes'")),
                format!(r#"listener "operate": {key}: must be true or false"#)
            );
        }
    }

    #[test]
    fn selectors() {
        for (text, selector) in [
            ("console", Selector::Console),
            ("rdp:active", Selector::RdpActive),
            ("rdp:signin", Selector::RdpSignin),
            ("rdp:user=Bob", user(None, "bob")),
            (r"rdp:user=NORTH\Bob", user(Some("north"), "bob")),
            // Split at the first backslash.
            (r"rdp:user=a\b\c", user(Some("a"), r"b\c")),
            ("rdp:user=Ann Lee", user(None, "ann lee")),
            ("rdp:user=ÉMILE", user(None, "émile")),
            ("session=1", Selector::Session(1)),
            ("session=4294967294", Selector::Session(4_294_967_294)),
        ] {
            assert_eq!(parse_selector(text), Some(selector), "{text}");
        }
        for text in [
            "",
            "Console",
            " console",
            "console ",
            "rdp",
            "rdp:",
            "rdp:Active",
            "rdp:user",
            "rdp:user=",
            "rdp:user= bob",
            "rdp:user=bob ",
            r"rdp:user=\bob",
            r"rdp:user=north\",
            r"rdp:user=north \bob",
            "session=",
            "session=0",
            "session=4294967295",
            "session=4294967296",
            "session=-1",
            "session=+1",
            "session= 1",
            "session=x",
        ] {
            assert_eq!(parse_selector(text), None, "{text:?}");
        }
    }

    #[test]
    fn several_listeners() {
        let l = listeners(&format!(
            "# Two.\n[[listener]]\n{REQUIRED}\n[[listener]]\nname = 'view'\n\
             bind = '127.0.0.1:5901'\npassword_file = 'good.pw'\n"
        ));
        let names: Vec<&str> = l.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["operate", "view"]);
    }

    /// Every refusal of a key, with the whole message: so none has a value.
    #[test]
    fn each_refused_value() {
        const SELECT: &str = "select: must be a list of one or more selectors";
        const REBIND: &str = r#"rebind: must be "follow" or "on_connect""#;
        const MONITOR: &str = r#"monitor: must be "all", "primary" or an integer of at least 0"#;
        const SCALE: &str = "scale: must be an integer from 1 to 16";
        const UPDATE: &str = r#"update: must be { mode = "on_change" } or { mode = "interval", ms = N }, with N from 100 to 60000"#;
        const MAX_CLIENTS: &str = "max_clients: must be an integer of at least 1";
        const TRUSTED: &str = "trusted_sources: must be a list of IP addresses";
        const INPUT: &str = r#"input: must be "shared", "exclusive" or "first""#;
        const FLAG: &str = r#"shared_flag: must be "always_shared", "honor" or "refuse_exclusive""#;
        const DEBOUNCE: &str = "keysym_toggle_debounce_ms: must be an integer of at least 0";
        const BIND: &str = "bind: must be an address and a port";
        for (line, message) in [
            ("bind = 'localhost:5900'", BIND),
            ("bind = '127.0.0.1'", BIND),
            ("bind = ''", BIND),
            ("bind = 5900", "bind: must be a string"),
            (
                "password_file = 'none.pw'",
                "password_file: cannot be read: entity not found",
            ),
            (
                "password_file = 'empty.pw'",
                "password_file: the password file holds no password",
            ),
            ("password_file = 1", "password_file: must be a string"),
            ("select = []", SELECT),
            ("select = 'console'", SELECT),
            ("select = ['console', 'other']", SELECT),
            ("select = ['console', 1]", SELECT),
            ("rebind = 'never'", REBIND),
            ("rebind = true", REBIND),
            ("monitor = 'second'", MONITOR),
            ("monitor = -1", MONITOR),
            ("monitor = 1.0", MONITOR),
            ("scale = 0", SCALE),
            ("scale = 17\nview_only = true", SCALE),
            ("scale = 0.5", SCALE),
            ("scale = '3'", SCALE),
            ("scale = 3", "scale: above 1 only with view_only = true"),
            ("update = 'interval'", UPDATE),
            ("update = {}", UPDATE),
            ("update = { mode = 'never' }", UPDATE),
            ("update = { mode = 'interval' }", UPDATE),
            ("update = { mode = 'interval', ms = 99 }", UPDATE),
            ("update = { mode = 'interval', ms = 60001 }", UPDATE),
            ("update = { mode = 'interval', ms = -1 }", UPDATE),
            ("update = { mode = 'interval', ms = 1000, s = 1 }", UPDATE),
            ("update = { mode = 'on_change', ms = 1000 }", UPDATE),
            ("max_clients = 0", MAX_CLIENTS),
            ("max_clients = -1", MAX_CLIENTS),
            ("max_clients = '8'", MAX_CLIENTS),
            ("trusted_sources = ['host']", TRUSTED),
            ("trusted_sources = ['192.0.2.0/24']", TRUSTED),
            ("trusted_sources = '192.0.2.10'", TRUSTED),
            ("view_only = 1", "view_only: must be true or false"),
            ("input = 'last'", INPUT),
            ("input = true", INPUT),
            ("shared_flag = 'never'", FLAG),
            ("keyboard = 'ja-jp'", r#"keyboard: must be "auto""#),
            ("keyboard = 1", r#"keyboard: must be "auto""#),
            ("keysym_toggle_debounce_ms = -1", DEBOUNCE),
            ("keysym_toggle_debounce_ms = '50'", DEBOUNCE),
            (
                "keysym_overrides = 'hidden'",
                "keysym_overrides: must be written [listener.keysym_overrides]",
            ),
            (
                "keysym_overrides = { a = 'hidden' }",
                r#"keysym_overrides: "a": the key must be the name of a virtual key, or a number from 1 to 254"#,
            ),
            // Of no phase, and mistyped.
            ("password = 'hidden'", r#""password": unknown key"#),
            ("max_client = 3", r#""max_client": unknown key"#),
        ] {
            let key = line.split(' ').next().unwrap();
            let others: String = REQUIRED
                .lines()
                .filter(|l| l.split(' ').next() != Some(key))
                .map(|l| format!("{l}\n"))
                .collect();
            assert_eq!(
                error(&format!("[[listener]]\n{others}{line}\n")),
                format!("listener \"operate\": {message}"),
                "{line}"
            );
        }
    }

    #[test]
    fn each_required_key_is_missed() {
        for (missing, message) in [
            ("name", "listener 1: name: is required"),
            ("bind", "listener \"operate\": bind: is required"),
            (
                "password_file",
                "listener \"operate\": password_file: is required",
            ),
        ] {
            let others: Vec<&str> = REQUIRED
                .lines()
                .filter(|l| !l.starts_with(missing))
                .collect();
            assert_eq!(
                error(&format!("[[listener]]\n{}", others.join("\n"))),
                message
            );
        }
    }

    #[test]
    fn a_listener_without_a_usable_name_is_named_by_its_place() {
        let second = |name: &str| {
            error(&format!(
                "[[listener]]\n{REQUIRED}[[listener]]\nname = {name}\nbind = '127.0.0.1:5901'\n"
            ))
        };
        assert_eq!(second("''"), "listener 2: name: must not be empty");
        assert_eq!(second("7"), "listener 2: name: must be a string");
        // A line break in a name does not make a second log line.
        assert_eq!(
            second(r#""a\nb""#),
            r#"listener "a\nb": password_file: is required"#
        );
    }

    #[test]
    fn listeners_that_clash() {
        let second = |name: &str, bind: &str| {
            error(&format!(
                "[[listener]]\n{REQUIRED}[[listener]]\nname = '{name}'\nbind = '{bind}'\n\
                 password_file = 'good.pw'\n"
            ))
        };
        assert_eq!(
            second("operate", "127.0.0.1:5901"),
            "listener \"operate\": name: the same as another listener's"
        );
        assert_eq!(
            second("view", "127.0.0.1:5900"),
            "listener \"view\": bind: the same as another listener's"
        );
    }

    #[test]
    fn the_top_level() {
        assert_eq!(error(""), "there is no [[listener]]");
        assert_eq!(error("listener = []"), "there is no [[listener]]");
        for text in ["listener = 1", "listener = ['hidden']", "[listener]"] {
            assert_eq!(error(text), "listener: must be written [[listener]]");
        }
        assert_eq!(
            error(&format!("log = 'hidden'\n[[listener]]\n{REQUIRED}")),
            "\"log\": unknown key outside a listener"
        );
    }

    /// The messages of the `toml` crate quote the file; ours do not.
    #[test]
    fn text_that_is_not_toml() {
        let first = format!("[[listener]]\n{REQUIRED}");
        assert_eq!(
            error("hidden\n[[listener]]\n"),
            "not valid TOML in line 1, before the first listener"
        );
        assert_eq!(
            error(&format!("{first}select = hidden\n[[listener]]\n")),
            "listener 1: not valid TOML in line 5"
        );
        assert_eq!(
            error(&format!("{first}[[listener]]\nname = 'é\nbind = ''")),
            "listener 2: not valid TOML in line 6"
        );
        // A key that comes twice, and an integer that TOML cannot hold.
        for line in ["name = 'hidden'", "max_clients = 99999999999999999999"] {
            assert_eq!(
                error(&format!("{first}{line}")),
                "listener 1: not valid TOML in line 5"
            );
        }
    }

    const X509PLAIN: &str = "security = 'x509plain'\nusername = 'operator'\n\
        certificate_file = 'server.pem'\nprivate_key_file = 'server.key'\n";

    #[test]
    fn x509plain() {
        let (certificate, key) = certificate();
        let read = |path: &Path, kind: Kind| match path.to_str() {
            Some("server.pem") => Ok(certificate.clone().into_bytes()),
            Some("server.key") => Ok(key.clone().into_bytes()),
            _ => read(path, kind),
        };
        let text = format!("[[listener]]\n{REQUIRED}{X509PLAIN}");
        let mut l = parse(&text, read).ok().unwrap().remove(0);
        assert!(matches!(l.security, Security::X509Plain(_)));
        assert_eq!(format!("{:?}", l.security), "X509Plain", "no secrets");
        // It is encrypted, so there is nothing to warn of.
        l.bind = "0.0.0.0:5900".parse().unwrap();
        assert!(warnings(&[l]).is_empty());
        assert!(matches!(
            listener("security = 'vnc'").security,
            Security::Vnc { .. }
        ));
    }

    #[test]
    fn x509plain_mistakes() {
        let wrong = |old: &str, new: &str| {
            let keys = format!("{REQUIRED}{X509PLAIN}");
            assert!(keys.contains(old), "{old}");
            let message = error(&format!("[[listener]]\n{}", keys.replace(old, new)));
            let message = message.strip_prefix("listener \"operate\": ");
            message.expect("names the listener").to_owned()
        };
        assert_eq!(
            wrong("'x509plain'", "'tls'"),
            "security: must be \"vnc\" or \"x509plain\""
        );
        assert_eq!(
            wrong("security = 'x509plain'\n", ""),
            "username: only with security = \"x509plain\""
        );
        assert_eq!(
            wrong("username = 'operator'\n", ""),
            "username: is required"
        );
        assert_eq!(wrong("'operator'", "''"), "username: must not be empty");
        assert_eq!(
            wrong("good.pw", "long.pw"),
            "password_file: more than 1024 bytes"
        );
        assert_eq!(
            wrong("certificate_file = 'server.pem'\n", ""),
            "certificate_file: is required"
        );
        assert_eq!(
            wrong("server.key", "none"),
            "private_key_file: cannot be read: entity not found"
        );
        assert_eq!(
            wrong("server.pem", "good.pw"),
            "certificate_file: holds no certificate in PEM form"
        );
        assert_eq!(
            wrong("server.key", "server.pem"),
            "private_key_file: holds no unencrypted private key in PEM form"
        );
        assert_eq!(
            wrong("name = \"operate\"", "name = \"operate\""),
            "private_key_file: not the key of the certificate"
        );
    }

    #[test]
    fn warnings_name_the_listener() {
        let mut quiet = listener("");
        quiet.security = Security::Vnc {
            password: b"12345678".to_vec(),
        };
        let mut long = listener("");
        long.name = "long".into();
        long.security = Security::Vnc {
            password: b"123456789".to_vec(),
        };
        let mut open = quiet.clone();
        open.name = "open".into();
        open.bind = "0.0.0.0:5901".parse().unwrap();
        let mut short = quiet.clone();
        short.name = "short".into();
        short.security = Security::Vnc {
            password: b"1234567".to_vec(),
        };
        assert!(warnings(&[quiet.clone()]).is_empty());
        let w = warnings(&[quiet, long, open, short]);
        assert_eq!(w.len(), 3);
        assert!(w[0].starts_with("listener \"long\": the password is longer"));
        assert!(w[1].starts_with("listener \"open\": listening on a non-loopback"));
        assert!(w[2].starts_with("listener \"short\": the password is shorter"));
        assert!(!w[1].contains("0.0.0.0") && !w[0].contains("123456789"));
        assert!(!w[2].contains("1234567"));
    }

    #[test]
    fn each_file_is_read_as_what_it_is() {
        let (certificate, key) = certificate();
        let asked = std::cell::RefCell::new(Vec::new());
        let read = |path: &Path, kind: Kind| {
            asked.borrow_mut().push((path.to_owned(), kind));
            match path.to_str() {
                Some("server.pem") => Ok(certificate.clone().into_bytes()),
                Some("server.key") => Ok(key.clone().into_bytes()),
                _ => read(path, kind),
            }
        };
        let text = format!("[[listener]]\n{REQUIRED}{X509PLAIN}");
        assert!(parse(&text, read).is_ok());
        let asked = asked.into_inner();
        let kind = |name: &str| {
            let of_name: Vec<Kind> = asked
                .iter()
                .filter(|(path, _)| path == Path::new(name))
                .map(|(_, kind)| *kind)
                .collect();
            assert_eq!(of_name.len(), 1, "{name}");
            of_name[0]
        };
        assert_eq!(kind("good.pw"), Kind::Secret);
        assert_eq!(kind("server.key"), Kind::Secret);
        assert_eq!(kind("server.pem"), Kind::Public);
    }

    #[test]
    fn a_file_that_is_too_open_stops_the_start() {
        use crate::rights::{Reason, TooOpen};
        let too_open = |kind_refused: Kind| {
            move |path: &Path, kind: Kind| {
                if kind == kind_refused {
                    Err(Unread::TooOpen(TooOpen {
                        folder: false,
                        reason: Reason::Changes("S-1-5-32-545".into()),
                    }))
                } else {
                    unchecked(path, kind)
                }
            }
        };
        let text = format!("[[listener]]\n{REQUIRED}");
        let message = parse(&text, too_open(Kind::Secret)).err().unwrap();
        assert!(
            message.starts_with(
                "listener \"operate\": password_file: S-1-5-32-545 may change the file; "
            ),
            "{message}"
        );
        assert!(message.contains("icacls"), "{message}");
        assert!(!message.contains("good.pw"), "no value of the file");

        let config = Path::new("utsushi.toml");
        let message = load_with(config, too_open(Kind::Config)).err().unwrap();
        assert!(
            message.starts_with("the configuration file: S-1-5-32-545 may change the file; "),
            "{message}"
        );
        let one = cli::One {
            bind: "127.0.0.1:5900".parse().unwrap(),
            password_file: "password.txt".into(),
            name: "desk".into(),
            max_clients: 3,
            trusted_sources: Vec::new(),
        };
        let message = listeners_with(&cli::Listeners::One(one), too_open(Kind::Secret))
            .err()
            .unwrap();
        assert!(
            message.starts_with("the password file password.txt: S-1-5-32-545 may change"),
            "{message}"
        );
    }

    #[test]
    fn load_reads_the_files() {
        let dir = std::env::temp_dir().join(format!("utsushi-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("utsushi.toml");
        let password = dir.join("operate.pw");
        std::fs::write(&password, "secret\n").unwrap();
        // With the byte-order mark that Windows editors write.
        let text = format!(
            "\u{feff}[[listener]]\nname = 'operate'\nbind = '127.0.0.1:5900'\npassword_file = '{}'\n",
            password.display()
        );
        std::fs::write(&config, &text).unwrap();
        let load = |path: &Path| load_with(path, unchecked);
        let loaded = load(&config);
        let from_options = listeners_with(&cli::Listeners::File(config.clone()), unchecked);
        let mut monitors = Vec::new();
        for value in ["'all'", "'primary'", "0"] {
            std::fs::write(&config, format!("{text}monitor = {value}\n")).unwrap();
            monitors.push(load(&config).ok().unwrap()[0].monitor);
        }
        let one = cli::One {
            bind: "127.0.0.1:5900".parse().unwrap(),
            password_file: password.clone(),
            name: "desk".into(),
            max_clients: 3,
            trusted_sources: vec!["::1".parse().unwrap()],
        };
        let one = listeners_with(&cli::Listeners::One(one), unchecked);
        std::fs::write(&config, b"name = '\xFF'").unwrap();
        let not_utf8 = load(&config);
        std::fs::remove_dir_all(&dir).unwrap();
        let missing = load(&config);

        assert_eq!(vnc_password(&loaded.ok().unwrap()[0]), b"secret");
        assert_eq!(from_options.ok().unwrap()[0].name, "operate");
        assert_eq!(
            monitors,
            [Monitor::All, Monitor::Primary, Monitor::Index(0)]
        );
        let one = one.ok().unwrap().remove(0);
        assert_eq!((one.name.as_str(), one.max_clients), ("desk", 3));
        assert_eq!(vnc_password(&one), b"secret");
        assert_eq!(one.select, [Selector::Console]);
        assert_eq!(one.trusted_sources.len(), 1);
        assert_eq!(
            not_utf8.err().unwrap(),
            "the configuration file is not UTF-8"
        );
        assert_eq!(
            missing.err().unwrap(),
            "the configuration file cannot be read: entity not found"
        );
    }
}
