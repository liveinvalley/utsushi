//! Wiring: capture, input and the RFB server in one process.

use std::collections::HashMap;
use std::fs::File;
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use tokio::net::TcpListener;
use tracing::level_filters::LevelFilter;
use tracing::{error, info, warn};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use utsushi::net::{ConnectionId, FrameHub, InputSink, ServerConfig, serve};
use utsushi_helper::Capture;
use utsushi_helper::input::{self, Injector, Key};

use crate::args::{self, Options};
use crate::keyboard::{ConnectionKeys, Injection, Injections};

pub fn main() -> ExitCode {
    let options = match args::parse(std::env::args().skip(1)) {
        Ok(Some(options)) => options,
        Ok(None) => {
            println!("{}", args::USAGE);
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("utsushi-solo: {message}\n\n{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    if let Err(message) = init_log(&options) {
        eprintln!("utsushi-solo: {message}");
        return ExitCode::FAILURE;
    }
    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            error!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// To standard error and, with `--log`, to a file too. The level comes from
/// `UTSUSHI_LOG`.
fn init_log(options: &Options) -> Result<(), String> {
    let level = match std::env::var("UTSUSHI_LOG") {
        Ok(value) => LevelFilter::from_str(&value)
            .map_err(|_| format!("UTSUSHI_LOG: not a level: {value}"))?,
        Err(_) => LevelFilter::INFO,
    };
    let file = match &options.log {
        Some(path) => {
            Some(File::create(path).map_err(|e| format!("cannot create {}: {e}", path.display()))?)
        }
        None => None,
    };
    tracing_subscriber::registry()
        .with(level)
        // Span fields are formatted once and shared by both layers, so colour
        // codes on standard error would end up in the file too.
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(file.is_none())
                .with_writer(std::io::stderr),
        )
        .with(file.map(|f| {
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(Mutex::new(f))
        }))
        .init();
    Ok(())
}

fn run(options: Options) -> Result<(), String> {
    let contents = std::fs::read(&options.password_file).map_err(|e| {
        format!(
            "cannot read the password file {}: {e}",
            options.password_file.display()
        )
    })?;
    // Never logged.
    let password = args::password(&contents)?;
    if password.len() > 8 {
        warn!("the password is longer than 8 bytes; VNC authentication uses only the first 8");
    }
    info!(version = env!("CARGO_PKG_VERSION"), "utsushi-solo starting");
    if !options.bind.ip().is_loopback() {
        warn!(
            bind = %options.bind,
            "listening on a non-loopback address: VNC traffic, including keystrokes, is not encrypted (design §13)"
        );
    }

    let capture = Capture::open(options.output).map_err(|e| format!("capture: {e}"))?;
    let injector = Injector::spawn(capture.geometry()).map_err(|e| format!("input thread: {e}"))?;
    let frames = FrameHub::spawn(capture).map_err(|e| format!("frame thread: {e}"))?;
    let sink = Arc::new(SoloInput {
        injector,
        keyboards: Mutex::new(HashMap::new()),
        log_keys: options.log_keys,
    });

    let mut config = ServerConfig::new(password);
    config.name = options.name;
    config.max_clients = options.max_clients;
    config.trusted_sources = options.trusted_sources;
    config.log_keys = options.log_keys;

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio: {e}"))?;
    runtime.block_on(async {
        let listener = TcpListener::bind(options.bind)
            .await
            .map_err(|e| format!("cannot listen on {}: {e}", options.bind))?;
        let input: Arc<dyn InputSink> = sink.clone();
        tokio::select! {
            result = serve(listener, config, frames, input) => {
                result.map_err(|e| format!("server: {e}"))
            }
            _ = tokio::signal::ctrl_c() => {
                info!("stopping (Ctrl+C)");
                Ok(())
            }
        }
    })?;
    // Nothing a client holds stays pressed after the process ends.
    sink.release_everything();
    Ok(())
}

/// The input of every connection: keys through the temporary mapping (5.3),
/// pointer straight to the injector (5.2).
struct SoloInput {
    injector: Injector,
    keyboards: Mutex<HashMap<ConnectionId, ConnectionKeys>>,
    log_keys: bool,
}

fn key_of(injection: Injection) -> Key {
    match injection {
        Injection::Scancode { code, extended } => Key::Scancode { code, extended },
        Injection::Virtual(vk) => Key::Virtual(vk),
        Injection::Unicode(unit) => Key::Unicode(unit),
    }
}

impl SoloInput {
    fn with_keys(
        &self,
        conn: ConnectionId,
        f: impl FnOnce(&mut ConnectionKeys) -> Injections,
    ) -> bool {
        let injections = {
            let mut keyboards = self.keyboards.lock().unwrap_or_else(|e| e.into_inner());
            f(keyboards.entry(conn).or_default())
        };
        let Some(injections) = injections else {
            return false;
        };
        for (injection, down) in injections {
            self.injector.key(key_of(injection), down);
        }
        true
    }

    fn release_everything(&self) {
        let ids: Vec<ConnectionId> = self
            .keyboards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .copied()
            .collect();
        for id in ids {
            self.connection_closed(id);
        }
        self.injector.release_all_pointers();
        // The input thread sends what is queued before the process ends.
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

impl InputSink for SoloInput {
    fn key(&self, conn: ConnectionId, keysym: u32, down: bool) {
        let mapped = self.with_keys(conn, |k| k.key(keysym, down, input::virtual_key_for));
        if !mapped {
            // Without --log-keys the keysym itself is not logged: it may be
            // typed text.
            if self.log_keys {
                info!(
                    conn = conn.0,
                    keysym = format_args!("{keysym:#x}"),
                    "keysym not mapped; dropped"
                );
            } else {
                info!(
                    conn = conn.0,
                    "a keysym is not mapped; dropped (--log-keys shows which)"
                );
            }
        }
    }

    fn extended_key(&self, conn: ConnectionId, keysym: u32, scancode: u32, down: bool) {
        if !self.with_keys(conn, |k| k.extended_key(scancode, down)) {
            if self.log_keys {
                info!(
                    conn = conn.0,
                    keysym = format_args!("{keysym:#x}"),
                    scancode = format_args!("{scancode:#x}"),
                    "extended key event with an unknown keycode; dropped"
                );
            } else {
                info!(
                    conn = conn.0,
                    "extended key event with an unknown keycode; dropped"
                );
            }
        }
    }

    fn pointer(&self, conn: ConnectionId, x: u16, y: u16, buttons: u8) {
        self.injector.pointer(conn, x, y, buttons);
    }

    fn connection_closed(&self, conn: ConnectionId) {
        let keys = self
            .keyboards
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&conn);
        if let Some(mut keys) = keys {
            for (injection, down) in keys.release_all() {
                self.injector.key(key_of(injection), down);
            }
        }
        self.injector.release_pointer(conn);
    }
}
