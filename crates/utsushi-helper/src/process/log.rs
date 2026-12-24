//! The helper's log goes to the service as `Log` messages, so that the
//! service writes one log file (P2 instruction §3.1). The level comes from
//! `UTSUSHI_LOG`, which the helper inherits from the service.

use std::fmt::Write as _;
use std::str::FromStr;
use std::sync::Arc;

use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;
use utsushi::helper::Outbox;
use utsushi_ipc::control::{HelperMessage, LogLevel, MAX_LOG_TEXT};

use super::publish::push;

struct PipeLog(Arc<Outbox<HelperMessage>>);

struct Text(String);

impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.0.push_str(value);
        } else {
            let _ = write!(self.0, " {}={value}", field.name());
        }
    }
}

impl<S: Subscriber> Layer<S> for PipeLog {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let mut text = Text(String::new());
        event.record(&mut text);
        let level = match *event.metadata().level() {
            Level::ERROR => LogLevel::Error,
            Level::WARN => LogLevel::Warn,
            Level::INFO => LogLevel::Info,
            Level::DEBUG => LogLevel::Debug,
            Level::TRACE => LogLevel::Trace,
        };
        let mut text = text.0.into_bytes();
        text.truncate(MAX_LOG_TEXT);
        push(&self.0, HelperMessage::Log { level, text });
    }
}

/// Sends every log line at the level of `UTSUSHI_LOG` (default info) to the
/// service.
pub fn init(outbox: Arc<Outbox<HelperMessage>>) {
    let level = std::env::var("UTSUSHI_LOG")
        .ok()
        .and_then(|v| LevelFilter::from_str(&v).ok())
        .unwrap_or(LevelFilter::INFO);
    tracing_subscriber::registry()
        .with(level)
        .with(PipeLog(outbox))
        .init();
}
