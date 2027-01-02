//! Measures utsushi as a VNC client, and records what other clients do (P5
//! instruction, stage 1). README.md has the commands. Never shipped.

mod bench;
mod client;
mod compare;
mod content;
mod decode;
mod overlap;
mod play;
mod record;
mod serve;
#[cfg(windows)]
mod show;
mod trial;
mod typing;
mod wire;

use std::collections::HashMap;
use std::process::ExitCode;
use std::time::Duration;

const USAGE: &str = "usage:
  rfb-measure client --address <host:port> --password-file <file> --encoding raw|zrle|tight|jpeg
              [--seconds 10] [--ahead] [--last-rect] [--rtt-ms 0] [--content <kind>] [--save <png>]
              [--no-draw] [--type <times a second>] [--play <file>]
  rfb-measure compare --picture <png> --content <kind> | --with <png> [--mean 16]
  rfb-measure pointer --without <png> --with <png> --at <x>,<y> [--crop <png>]
  rfb-measure record --listen <ip:port> --to <host:port> [--mbit <rate>]
  rfb-measure serve --listen <ip:port> --password-file <file> --content <kind>
              [--size 1920x1080] [--rate 60] [--seconds <until the frame stays>] [--debug]
  rfb-measure show --content <kind> [--size 1920x1080|screen] [--rate 60] [--seconds 60]
              [--hold 0]   (Windows)
  rfb-measure bench
  rfb-measure overlap
  rfb-measure trial [--pictures <png>,<png>]
kinds of content: text, desktop, full, video, still";

type Given = HashMap<String, String>;

fn options(args: impl Iterator<Item = String>) -> Result<Given, String> {
    let mut given = Given::new();
    let mut args = args;
    while let Some(a) = args.next() {
        let key = a.strip_prefix("--").ok_or(format!("unexpected: {a}"))?;
        let value = if ["ahead", "debug", "no-draw", "last-rect"].contains(&key) {
            String::new()
        } else {
            args.next().ok_or(format!("--{key} needs a value"))?
        };
        given.insert(key.into(), value);
    }
    Ok(given)
}

fn number(given: &Given, key: &str, default: f64) -> Result<f64, String> {
    given.get(key).map_or(Ok(default), |v| {
        v.parse().map_err(|_| format!("--{key}: not a number"))
    })
}

fn size(given: &Given) -> Result<(u32, u32), String> {
    let size = given.get("size").map_or("1920x1080", String::as_str);
    // The size that the screen has.
    if size == "screen" {
        return Ok((0, 0));
    }
    let parts = size.split_once('x');
    parts
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .ok_or("--size: like 1920x1080".into())
}

fn needed(given: &Given, key: &str) -> Result<String, String> {
    given.get(key).cloned().ok_or(format!("--{key} is missing"))
}

fn password(given: &Given) -> Result<Vec<u8>, String> {
    let text = std::fs::read_to_string(needed(given, "password-file")?)
        .map_err(|e| format!("--password-file: {e}"))?;
    Ok(text.trim_end().as_bytes().to_vec())
}

/// The encoding asked for, and what goes with it in every case.
fn encodings(name: &str, last_rect: bool) -> Result<Vec<i32>, String> {
    let mut list = match name {
        "raw" => vec![],
        "zrle" => vec![wire::ZRLE],
        "tight" => vec![wire::TIGHT],
        // JPEG quality 8 of 9, as TigerVNC asks for.
        "jpeg" => vec![wire::TIGHT, -24],
        _ => return Err(format!("--encoding: {name}")),
    };
    list.extend([wire::COPY_RECT, wire::RAW, wire::DESKTOP_SIZE, wire::CURSOR]);
    list.extend(last_rect.then_some(wire::LAST_RECT));
    Ok(list)
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or(USAGE)?;
    let given = options(args)?;
    let result = match command.as_str() {
        "client" => client::run(&client::Options {
            address: needed(&given, "address")?,
            password: password(&given)?,
            encodings: encodings(
                &needed(&given, "encoding")?,
                given.contains_key("last-rect"),
            )?,
            seconds: number(&given, "seconds", 10.0)?,
            ahead: given.contains_key("ahead"),
            rtt: Duration::from_secs_f64(number(&given, "rtt-ms", 0.0)? / 1e3),
            no_draw: given.contains_key("no-draw"),
            typing: given
                .contains_key("type")
                .then(|| number(&given, "type", 4.0))
                .transpose()?,
            play: given
                .get("play")
                .map(|file| {
                    let text = std::fs::read_to_string(file).map_err(|e| format!("--play: {e}"))?;
                    play::parse(&text)
                })
                .transpose()?,
            content: given.get("content").cloned(),
            save: given.get("save").cloned(),
        }),
        "record" => record::run(&record::Options {
            listen: needed(&given, "listen")?,
            to: needed(&given, "to")?,
            bits_per_second: match number(&given, "mbit", 0.0)? {
                0.0 => None,
                n => Some(n * 1e6),
            },
        }),
        "serve" => {
            let (width, height) = size(&given)?;
            let kind = needed(&given, "content")?;
            let content = content::Content::new(&kind, width as usize, height as usize);
            let level = if given.contains_key("debug") {
                tracing_subscriber::filter::LevelFilter::DEBUG
            } else {
                tracing_subscriber::filter::LevelFilter::INFO
            };
            tracing_subscriber::fmt().with_max_level(level).init();
            serve::run(
                &needed(&given, "listen")?,
                password(&given)?,
                content.ok_or(USAGE)?,
                number(&given, "rate", 60.0)?,
                given
                    .contains_key("seconds")
                    .then(|| number(&given, "seconds", 0.0))
                    .transpose()?,
            )
        }
        #[cfg(windows)]
        "show" => show::run(
            &needed(&given, "content")?,
            size(&given)?,
            number(&given, "rate", 60.0)?,
            number(&given, "seconds", 60.0)?,
            number(&given, "hold", 0.0)?,
        ),
        "compare" => compare::run(
            &needed(&given, "picture")?,
            given.get("content").map(String::as_str),
            given.get("with").map(String::as_str),
            number(&given, "mean", 16.0)?,
        ),
        "pointer" => {
            let at = needed(&given, "at")?;
            let at = at.split_once(',');
            let at = at.and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
            compare::pointer(
                &needed(&given, "without")?,
                &needed(&given, "with")?,
                at.ok_or("--at: like 500,133")?,
                given.get("crop").map(String::as_str),
            )
        }
        "bench" => {
            bench::run();
            Ok(())
        }
        "overlap" => overlap::run(),
        "trial" => match given.get("pictures") {
            Some(files) => trial::rule(files),
            None => {
                trial::run();
                Ok(())
            }
        },
        _ => return Err(USAGE.into()),
    };
    result.map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
